//! One HTTP request to the SCORMCraft server, wherever the studio runs: in the
//! browser it is a `fetch` from the server's own origin; in the Mac app it
//! goes to the server running inside the app (see `crate::desktop`); in the
//! in-browser studio at /try it is answered inside the page (see `crate::try_mode`).

/// A request: method, path from the server's root (`/api/v1/...`),
/// headers and an optional body.
#[derive(Debug, Clone)]
// A native build without the desktop feature (the tests) has no sender to read them.
#[cfg_attr(all(not(feature = "desktop"), not(feature = "try"), not(target_arch = "wasm32")), allow(dead_code))]
pub struct Req {
    pub method: &'static str,
    pub path: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
}

/// The answer: status, headers (names in lowercase) and body.
#[derive(Debug, Clone)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Resp {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }
}

impl Req {
    pub fn new(method: &'static str, path: impl Into<String>) -> Self {
        Req { method, path: path.into(), headers: Vec::new(), body: None }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Self {
        self.headers.push((name, value.into()));
        self
    }

    pub fn body(mut self, bytes: Vec<u8>) -> Self {
        self.body = Some(bytes);
        self
    }
}

/// Send `req`; `Err` only when no answer came back at all.
pub async fn send(req: Req) -> Result<Resp, String> {
    #[cfg(feature = "desktop")]
    {
        crate::desktop::server::send(req).await
    }
    #[cfg(all(feature = "try", not(feature = "desktop")))]
    {
        crate::try_mode::send(req).await
    }
    #[cfg(all(not(feature = "desktop"), not(feature = "try"), target_arch = "wasm32"))]
    {
        browser(req).await
    }
    #[cfg(all(not(feature = "desktop"), not(feature = "try"), not(target_arch = "wasm32")))]
    {
        let _ = req;
        Err("no SCORMCraft server to reach".into())
    }
}

#[cfg(all(not(feature = "desktop"), not(feature = "try"), target_arch = "wasm32"))]
async fn browser(req: Req) -> Result<Resp, String> {
    use gloo_net::http::{Method, RequestBuilder};
    let method = match req.method {
        "POST" => Method::POST,
        "PUT" => Method::PUT,
        "DELETE" => Method::DELETE,
        "PATCH" => Method::PATCH,
        _ => Method::GET,
    };
    let mut b = RequestBuilder::new(&req.path).method(method);
    for (k, v) in &req.headers {
        b = b.header(k, v);
    }
    let request = match req.body {
        Some(bytes) => b.body(web_sys::js_sys::Uint8Array::from(bytes.as_slice())),
        None => b.build(),
    }
    .map_err(|e| e.to_string())?;
    let res = request.send().await.map_err(|e| e.to_string())?;
    let headers = res.headers().entries().map(|(k, v)| (k.to_ascii_lowercase(), v)).collect();
    Ok(Resp { status: res.status(), headers, body: res.binary().await.map_err(|e| e.to_string())? })
}
