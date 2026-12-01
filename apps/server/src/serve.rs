//! Serving the router on a socket, with limits that make it safe to expose
//! without a reverse proxy: a client that is slow to send its request head,
//! or that sits idle between requests, is disconnected, and only so many
//! connections are open at once. (A body that stops arriving is handled in
//! the router: see `Config::body_idle_timeout`.)

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use axum::body::Body;
use axum::extract::ConnectInfo;
use axum::Router;
use hyper::body::Incoming;
use hyper::Request;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::net::TcpListener;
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
}

impl Default for ServeConfig {
    fn default() -> Self {
        Self { header_timeout: Duration::from_secs(15), max_connections: 512 }
    }
}

/// Serve `router` on `listener` until the task is dropped.
pub async fn serve(listener: TcpListener, router: Router, config: ServeConfig) -> std::io::Result<()> {
    let slots = Arc::new(Semaphore::new(config.max_connections.max(1)));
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
        let router = router.clone();
        tokio::spawn(async move {
            let _slot = slot;
            let service = hyper::service::service_fn(move |req: Request<Incoming>| {
                let router = router.clone();
                async move {
                    let mut req = req.map(Body::new);
                    // The peer address feeds the per-client rate limits.
                    req.extensions_mut().insert(ConnectInfo::<SocketAddr>(peer));
                    router.oneshot(req).await
                }
            });
            let mut http = hyper::server::conn::http1::Builder::new();
            http.timer(TokioTimer::new()).header_read_timeout(config.header_timeout);
            if let Err(e) = http.serve_connection(TokioIo::new(stream), service).await {
                tracing::debug!(%peer, "connection ended: {e}");
            }
        });
    }
}
