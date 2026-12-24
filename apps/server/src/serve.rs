//! Serving the router on a socket, with limits that make it safe to expose
//! without a reverse proxy: a client that is slow to send its request head,
//! or that sits idle between requests, is disconnected, and only so many
//! connections are open at once. (A body that stops arriving is handled in
//! the router: see `Config::body_idle_timeout`.) A client that does not read
//! the response is cut off after a write timeout, a request body that
//! arrives slower than a minimum rate is refused, and one address may hold
//! only so many connections.

use std::collections::HashMap;
use std::future::Future;
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use hyper::body::{Body as HttpBody, Frame, Incoming};
use hyper::Request;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::net::TcpListener;
use tokio::time::{Instant, Sleep};
use tokio::sync::Semaphore;
use tower::ServiceExt;

/// What [`serve`] enforces.
#[derive(Debug, Clone, Copy)]
pub struct ServeConfig {
    /// The most a client may take to send a request's headers, and the most
    /// an idle connection is kept between requests.
    pub header_timeout: Duration,
    /// Connections open at once. Past it, new ones wait to be accepted.
    pub max_connections: usize,
    /// How long a write to a client may make no progress (the client is not
    /// reading its response) before the connection is dropped.
    pub write_timeout: Duration,
    /// The slowest a request body may arrive, in bytes a second, once the
    /// grace period is used up. 0 turns the check off.
    pub min_body_rate: u64,
    /// Time a body may spend waiting before the minimum rate applies.
    pub body_grace: Duration,
    /// Connections one address may hold at once. 0 is no limit (use it
    /// behind a reverse proxy, where every client shares one address).
    pub max_connections_per_ip: usize,
}

impl Default for ServeConfig {
    fn default() -> Self {
        Self {
            header_timeout: Duration::from_secs(15),
            max_connections: 512,
            write_timeout: Duration::from_secs(30),
            min_body_rate: 1024,
            body_grace: Duration::from_secs(10),
            max_connections_per_ip: 0,
        }
    }
}

/// Serve `router` on `listener` until the task is dropped.
pub async fn serve(listener: TcpListener, router: Router, config: ServeConfig) -> std::io::Result<()> {
    let slots = Arc::new(Semaphore::new(config.max_connections.max(1)));
    let per_ip: Arc<Mutex<HashMap<IpAddr, usize>>> = Arc::default();
    loop {
        // A slot first, then accept: at the cap, the connection waits in
        // the operating system's queue and costs no file descriptor.
        let slot = slots.clone().acquire_owned().await.map_err(std::io::Error::other)?;
        let (stream, peer) = match listener.accept().await {
            Ok(conn) => conn,
            Err(e) => {
                // Out of descriptors or a client that gave up: carry on.
                tracing::warn!("accept failed: {e}");
                tokio::time::sleep(Duration::from_millis(100)).await;
                continue;
            }
        };
        let ip = peer.ip().to_canonical();
        if config.max_connections_per_ip > 0 {
            let mut m = per_ip.lock().unwrap_or_else(|e| e.into_inner());
            let n = m.entry(ip).or_insert(0);
            if *n >= config.max_connections_per_ip {
                tracing::debug!(%peer, "too many connections from one address");
                continue;
            }
            *n += 1;
        }
        let router = router.clone();
        let guard = IpGuard { map: per_ip.clone(), ip, counted: config.max_connections_per_ip > 0 };
        tokio::spawn(async move {
            let _slot = slot;
            let _guard = guard;
            let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                let router = router.clone();
                async move {
                    let (parts, body) = req.into_parts();
                    let body = if config.min_body_rate > 0 {
                        Body::new(MinRate::new(body, config.min_body_rate, config.body_grace))
                    } else {
                        Body::new(body)
                    };
                    let mut req = Request::from_parts(parts, body);
                    // The peer address feeds the per-client rate limits.
                    req.extensions_mut().insert(ConnectInfo::<SocketAddr>(peer));
                    router.oneshot(req).await
                }
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(TokioTimer::new()).header_read_timeout(config.header_timeout);
            if let Err(e) = http.serve_connection(TokioIo::new(WriteTimeout::new(stream, config.write_timeout)), service).with_upgrades().await {
                tracing::debug!(%peer, "connection ended: {e}");
            }
        });
    }
}

/// Gives back a connection's place in the per-address count.
struct IpGuard {
    map: Arc<Mutex<HashMap<IpAddr, usize>>>,
    ip: IpAddr,
    counted: bool,
}

impl Drop for IpGuard {
    fn drop(&mut self) {
        if !self.counted {
            return;
        }
        let mut m = self.map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(n) = m.get_mut(&self.ip) {
            *n -= 1;
            if *n == 0 {
                m.remove(&self.ip);
            }
        }
    }
}

/// A stream whose writes fail if they make no progress for `limit`.
struct WriteTimeout<T> {
    inner: T,
    limit: Duration,
    stalled: Option<Pin<Box<Sleep>>>,
}

impl<T> WriteTimeout<T> {
    fn new(inner: T, limit: Duration) -> Self {
        Self { inner, limit, stalled: None }
    }

    /// A write came back pending: start (or check) the clock.
    fn check(stalled: &mut Option<Pin<Box<Sleep>>>, limit: Duration, cx: &mut Context<'_>) -> std::io::Result<()> {
        let sleep = stalled.get_or_insert_with(|| Box::pin(tokio::time::sleep(limit)));
        if sleep.as_mut().poll(cx).is_ready() {
            return Err(std::io::Error::new(std::io::ErrorKind::TimedOut, "the client is not reading its response"));
        }
        Ok(())
    }
}

impl<T: AsyncRead + Unpin> AsyncRead for WriteTimeout<T> {
    fn poll_read(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_read(cx, buf)
    }
}

impl<T: AsyncWrite + Unpin> AsyncWrite for WriteTimeout<T> {
    fn poll_write(mut self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_write(cx, buf) {
            Poll::Pending => match Self::check(&mut this.stalled, this.limit, cx) {
                Ok(()) => Poll::Pending,
                Err(e) => Poll::Ready(Err(e)),
            },
            ready => {
                this.stalled = None;
                ready
            }
        }
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_flush(cx) {
            Poll::Pending => match Self::check(&mut this.stalled, this.limit, cx) {
                Ok(()) => Poll::Pending,
                Err(e) => Poll::Ready(Err(e)),
            },
            ready => {
                this.stalled = None;
                ready
            }
        }
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.inner).poll_shutdown(cx)
    }
}

/// A request body that must arrive at a minimum rate: time spent waiting
/// for it may not exceed `grace` plus one second per `rate` bytes received.
/// Time the handler spends not reading does not count.
struct MinRate {
    inner: Incoming,
    rate: u64,
    grace: Duration,
    received: u64,
    waited: Duration,
    waiting: Option<(Instant, Pin<Box<Sleep>>)>,
}

impl MinRate {
    fn new(inner: Incoming, rate: u64, grace: Duration) -> Self {
        Self { inner, rate, grace, received: 0, waited: Duration::ZERO, waiting: None }
    }

    fn budget(&self) -> Duration {
        self.grace + Duration::from_secs_f64(self.received as f64 / self.rate as f64)
    }
}

impl HttpBody for MinRate {
    type Data = <Incoming as HttpBody>::Data;
    type Error = Box<dyn std::error::Error + Send + Sync>;

    fn poll_frame(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        let this = &mut *self;
        match Pin::new(&mut this.inner).poll_frame(cx) {
            Poll::Ready(item) => {
                if let Some((since, _)) = this.waiting.take() {
                    this.waited += since.elapsed();
                }
                if let Some(Ok(frame)) = &item {
                    if let Some(d) = frame.data_ref() {
                        this.received += hyper::body::Buf::remaining(d) as u64;
                    }
                }
                if this.waited > this.budget() {
                    return Poll::Ready(Some(Err("the request body is arriving too slowly".into())));
                }
                Poll::Ready(item.map(|r| r.map_err(Into::into)))
            }
            Poll::Pending => {
                let left = this.budget().saturating_sub(this.waited);
                let (since, sleep) = this.waiting.get_or_insert_with(|| {
                    let now = Instant::now();
                    (now, Box::pin(tokio::time::sleep_until(now + left)))
                });
                let _ = since;
                if sleep.as_mut().poll(cx).is_ready() {
                    return Poll::Ready(Some(Err("the request body is arriving too slowly".into())));
                }
                Poll::Pending
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> hyper::body::SizeHint {
        self.inner.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncWriteExt;

    #[tokio::test]
    async fn a_writer_nobody_reads_times_out() {
        let (a, _b) = tokio::io::duplex(64);
        let mut w = WriteTimeout::new(a, Duration::from_millis(200));
        let started = std::time::Instant::now();
        let err = w.write_all(&[0u8; 10_000]).await.unwrap_err();
        assert_eq!(err.kind(), std::io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(3));
    }

    #[tokio::test]
    async fn a_reading_peer_is_not_timed_out() {
        let (a, mut b) = tokio::io::duplex(64);
        let mut w = WriteTimeout::new(a, Duration::from_millis(300));
        let reader = tokio::spawn(async move {
            let mut total = 0;
            let mut buf = [0u8; 32];
            while total < 2_000 {
                tokio::time::sleep(Duration::from_millis(5)).await;
                total += tokio::io::AsyncReadExt::read(&mut b, &mut buf).await.unwrap();
            }
        });
        w.write_all(&[1u8; 2_000]).await.unwrap();
        reader.await.unwrap();
    }
}
