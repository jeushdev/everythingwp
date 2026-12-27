//! A small, careful web client. It times each part of a request separately, checks the
//! final numeric address right when it connects, and limits time, size and redirects.

mod cookies;
pub mod guard;

use cookies::Jar;
use guard::Named;
use http_body_util::{BodyExt, Full};
use hyper::body::{Bytes, Incoming};
use hyper::header::{HeaderMap, HeaderName, HeaderValue};
use hyper_util::rt::TokioIo;
use rustls::pki_types::ServerName;
use std::collections::HashMap;
use std::io::Read;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::task::JoinSet;
use url::Url;

pub const USER_AGENT: &str = concat!("everythingwp/", env!("CARGO_PKG_VERSION"), " (WordPress speed audit)");
pub const MAX_REDIRECTS: usize = 8;

#[derive(Clone, Debug, PartialEq)]
pub enum NetError {
    /// Our own safety rules said no.
    Refused(String),
    /// The site didn't answer properly.
    Failed(String),
}

impl std::fmt::Display for NetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (NetError::Refused(s) | NetError::Failed(s)) = self;
        f.write_str(s)
    }
}

fn failed(s: impl Into<String>) -> NetError {
    NetError::Failed(s.into())
}

#[derive(Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    pub body: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { time: Duration::from_secs(30), body: 10 << 20 }
    }
}

pub struct Request<'a> {
    pub method: &'a str,
    pub url: Url,
    pub headers: Vec<(&'a str, String)>,
    pub body: Vec<u8>,
    pub limits: Limits,
}

impl Request<'_> {
    pub fn get(url: Url) -> Self {
        Request { method: "GET", url, headers: vec![], body: vec![], limits: Limits::default() }
    }
}

pub struct Response {
    pub url: Url,
    pub status: u16,
    pub headers: HeaderMap,
    /// The body with compression removed.
    pub body: Vec<u8>,
    /// Bytes that travelled for the body.
    pub sent_bytes: u64,
    pub connect_ms: f64,
    pub trip_ms: f64,
    pub server_ms: f64,
    /// From the first part of the answer to the last.
    pub body_ms: f64,
    /// The body was larger than the limit and was cut off.
    pub cut: bool,
}

impl Response {
    #[cfg(test)]
    pub fn empty(url: &str) -> Self {
        Response {
            url: url.parse().expect("a fixed address"),
            status: 200,
            headers: HeaderMap::new(),
            body: vec![],
            sent_bytes: 0,
            connect_ms: 0.0,
            trip_ms: 0.0,
            server_ms: 0.0,
            body_ms: 0.0,
            cut: false,
        }
    }

    /// A header as text. Repeated headers are joined with commas.
    pub fn header(&self, name: &str) -> Option<String> {
        let all: Vec<String> =
            self.headers.get_all(name).iter().map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned()).collect();
        (!all.is_empty()).then(|| all.join(", "))
    }
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }
}

/// A page after following redirects, and the time they took.
pub struct Followed {
    pub response: Response,
    pub redirects: usize,
    pub redirect_ms: f64,
}

type Known = HashMap<(String, u16), Vec<SocketAddr>>;

#[derive(Clone)]
pub struct Client {
    named: Arc<Named>,
    /// Numeric addresses already used for a name. Keeping them means a hostile site can't
    /// switch a name to a private address later, and finding the server is timed once.
    known: Arc<Mutex<Known>>,
    tls: tokio_rustls::TlsConnector,
    proxy: Option<Url>,
}

impl Client {
    pub fn new(named: Named) -> Result<Self, String> {
        let mut roots = rustls::RootCertStore::empty();
        roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
        for cert in rustls_native_certs::load_native_certs().certs {
            let _ = roots.add(cert);
        }
        // ring builds everywhere without extra tools. Its only gap here is post-quantum keys.
        #[allow(deprecated)]
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let mut config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| e.to_string())?
            .with_root_certificates(roots)
            .with_no_client_auth();
        config.alpn_protocols = vec![b"http/1.1".to_vec()];
        // Every timed visit should look like a first visit.
        config.resumption = rustls::client::Resumption::disabled();
        let proxy = match std::env::var("EVERYTHINGWP_PROXY") {
            Ok(p) if !p.is_empty() => {
                Some(Url::parse(&p).map_err(|_| "EVERYTHINGWP_PROXY isn't a valid address.".to_string())?)
            }
            _ => None,
        };
        Ok(Client {
            named: Arc::new(named),
            known: Arc::default(),
            tls: tokio_rustls::TlsConnector::from(Arc::new(config)),
            proxy,
        })
    }

    /// True when requests go through a proxy, so connection times mean little.
    pub fn proxied(&self) -> bool {
        self.proxy.is_some()
    }

    /// One request, no redirects followed.
    pub async fn send(&self, request: Request<'_>) -> Result<Response, NetError> {
        let time = request.limits.time;
        match tokio::time::timeout(time, self.send_inner(request)).await {
            Ok(r) => r,
            Err(_) => Err(failed(format!("The site took longer than {} seconds to answer.", time.as_secs()))),
        }
    }

    /// Follows redirects, checking every address on the way. Only for requests without secrets.
    pub async fn follow(&self, url: Url, headers: &[(&str, String)], limits: Limits) -> Result<Followed, NetError> {
        self.travel("GET", url, headers, limits).await
    }

    /// The same, for only the headers. The server doesn't send the file itself.
    pub async fn look(&self, url: Url, headers: &[(&str, String)], limits: Limits) -> Result<Followed, NetError> {
        self.travel("HEAD", url, headers, limits).await
    }

    async fn travel(
        &self,
        method: &str,
        url: Url,
        headers: &[(&str, String)],
        limits: Limits,
    ) -> Result<Followed, NetError> {
        let deadline = Instant::now() + limits.time;
        let mut url = url;
        let mut seen = vec![url.clone()];
        let mut redirect_ms = 0.0;
        // Every visit starts without cookies, as a new visitor does.
        let mut cookies = Jar::default();
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(failed("The site took too long to answer."));
            }
            let mut headers = headers.to_vec();
            headers.extend(cookies.header(&url).map(|c| ("cookie", c)));
            let mut response = self
                .send(Request { method, headers, limits: Limits { time: left, ..limits }, ..Request::get(url.clone()) })
                .await
                .map_err(|e| match e {
                    // A site must not be able to talk people into opening their own network.
                    NetError::Refused(why) if seen.len() > 1 => {
                        NetError::Refused(format!("The site redirected somewhere unsafe. {why}"))
                    }
                    e => e,
                })?;
            // A browser keeps its connection for the next address on the same server.
            if seen.iter().rev().skip(1).any(|s| s.origin() == url.origin()) {
                response.connect_ms = 0.0;
            }
            let next = redirect_target(&response);
            let Some(next) = next else {
                return Ok(Followed { response, redirects: seen.len() - 1, redirect_ms });
            };
            redirect_ms += response.connect_ms + response.server_ms;
            let next = next?;
            // Asking for the same address again makes sense only with a new cookie.
            let changed = cookies.store(&response);
            if seen.len() > MAX_REDIRECTS || (seen.contains(&next) && !changed) {
                return Err(failed("The address keeps redirecting and never reaches a page."));
            }
            seen.push(next.clone());
            url = next;
        }
    }

    async fn send_inner(&self, request: Request<'_>) -> Result<Response, NetError> {
        guard::check_url(&request.url).map_err(NetError::Refused)?;
        let url = request.url.clone();
        let host = url.host_str().unwrap_or_default().to_string();
        let port = url.port_or_known_default().unwrap_or(80);

        let start = Instant::now();
        let (tcp, trip_ms) = self.connect(&host, port).await?;
        if url.scheme() == "https" {
            let bare = host.trim_start_matches('[').trim_end_matches(']').to_string();
            let name = ServerName::try_from(bare).map_err(|_| failed("The website name isn't valid."))?;
            let stream = self.tls.connect(name, tcp).await.map_err(|e| failed(tls_message(&e)))?;
            exchange(stream, request, start, trip_ms).await
        } else {
            exchange(tcp, request, start, trip_ms).await
        }
    }

    async fn connect(&self, host: &str, port: u16) -> Result<(TcpStream, f64), NetError> {
        if let Some(proxy) = &self.proxy {
            return self.connect_by_proxy(proxy, host, port).await;
        }
        let known = self.known.lock().ok().and_then(|k| k.get(&(host.to_string(), port)).cloned());
        let addresses = match known {
            Some(a) => a,
            None => {
                let bare = host.trim_start_matches('[').trim_end_matches(']');
                let found: Vec<SocketAddr> = tokio::net::lookup_host((bare, port))
                    .await
                    .map_err(|_| failed(format!("No website was found at {}.", crate::text::clean(host, 80))))?
                    .collect();
                self.permit(host, port, found)?
            }
        };
        let mut tries = JoinSet::new();
        for (i, address) in addresses.into_iter().take(6).enumerate() {
            tries.spawn(async move {
                // Try the next address if the first is slow, as browsers do.
                tokio::time::sleep(Duration::from_millis(250 * i as u64)).await;
                let start = Instant::now();
                let tcp = tokio::time::timeout(Duration::from_secs(10), TcpStream::connect(address)).await;
                (tcp, millis(start), address)
            });
        }
        while let Some(done) = tries.join_next().await {
            if let Ok((Ok(Ok(tcp)), trip, address)) = done {
                let _ = tcp.set_nodelay(true);
                if let Ok(mut known) = self.known.lock() {
                    known.insert((host.to_string(), port), vec![address]);
                }
                return Ok((tcp, trip));
            }
        }
        Err(failed("The website didn't accept a connection."))
    }

    fn permit(&self, host: &str, port: u16, found: Vec<SocketAddr>) -> Result<Vec<SocketAddr>, NetError> {
        let allowed: Vec<SocketAddr> =
            found.iter().copied().filter(|a| self.named.allows(host, port, a.ip())).collect();
        if allowed.is_empty() {
            return Err(NetError::Refused(format!(
                "{} is inside a private network, so it wasn't opened.",
                crate::text::clean(host, 80)
            )));
        }
        Ok(allowed)
    }

    /// Only used when EVERYTHINGWP_PROXY is set. The proxy finds the server itself, so we
    /// check the name's numeric address too whenever this computer can look it up.
    async fn connect_by_proxy(&self, proxy: &Url, host: &str, port: u16) -> Result<(TcpStream, f64), NetError> {
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        if let Ok(found) = tokio::net::lookup_host((bare, port)).await {
            self.permit(host, port, found.collect())?;
        }
        let proxy_host = proxy.host_str().unwrap_or_default();
        let proxy_port = proxy.port_or_known_default().unwrap_or(80);
        let start = Instant::now();
        let mut tcp =
            TcpStream::connect((proxy_host, proxy_port)).await.map_err(|_| failed("The proxy didn't answer."))?;
        let trip = millis(start);
        tcp.write_all(format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").as_bytes())
            .await
            .map_err(|_| failed("The proxy didn't answer."))?;
        let mut head = Vec::new();
        while !head.ends_with(b"\r\n\r\n") {
            let byte = tcp.read_u8().await.map_err(|_| failed("The proxy closed the connection."))?;
            head.push(byte);
            if head.len() > 8192 {
                return Err(failed("The proxy's answer was too long."));
            }
        }
        if head.split(|b| *b == b' ').nth(1) != Some(b"200") {
            return Err(failed("The proxy didn't allow this website."));
        }
        Ok((tcp, trip))
    }
}

fn millis(start: Instant) -> f64 {
    start.elapsed().as_secs_f64() * 1000.0
}

fn tls_message(e: &std::io::Error) -> String {
    let text = e.to_string();
    if text.contains("Expired") {
        "The site's security certificate has expired.".into()
    } else if text.contains("NotValidForName") {
        "The site's security certificate is for a different name.".into()
    } else if text.contains("certificate") {
        "The site's security certificate isn't trusted.".into()
    } else {
        "A secure connection couldn't be made.".into()
    }
}

/// Where a redirect points, or None when the response is the page itself.
pub fn redirect_target(r: &Response) -> Option<Result<Url, NetError>> {
    if !matches!(r.status, 301 | 302 | 303 | 307 | 308) {
        return None;
    }
    let place = r.header("location")?;
    Some(match r.url.join(place.trim()) {
        Ok(mut u) => {
            u.set_fragment(None);
            guard::check_url(&u).map(|()| u).map_err(NetError::Refused)
        }
        Err(_) => Err(failed("The address redirects somewhere that isn't valid.")),
    })
}

async fn exchange<S>(stream: S, request: Request<'_>, start: Instant, trip_ms: f64) -> Result<Response, NetError>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (mut sender, connection) = hyper::client::conn::http1::Builder::new()
        .max_buf_size(128 * 1024)
        .handshake(TokioIo::new(stream))
        .await
        .map_err(|_| failed("The website closed the connection."))?;
    let connect_ms = millis(start);
    let url = request.url.clone();
    let host = match url.port() {
        Some(p) => format!("{}:{p}", url.host_str().unwrap_or_default()),
        None => url.host_str().unwrap_or_default().to_string(),
    };
    let target = &url[url::Position::BeforePath..url::Position::AfterQuery];
    let mut built = hyper::Request::builder().method(request.method).uri(target);
    let headers = built.headers_mut().ok_or_else(|| failed("The address isn't valid."))?;
    let mut set = |name: &str, value: &str| {
        if let (Ok(n), Ok(v)) = (HeaderName::try_from(name), HeaderValue::from_str(value)) {
            headers.insert(n, v);
        }
    };
    set("host", &host);
    set("user-agent", USER_AGENT);
    set("accept", "text/html,application/xhtml+xml,*/*;q=0.8");
    set("accept-encoding", "gzip, br");
    set("connection", "close");
    for (name, value) in &request.headers {
        set(name, value);
    }
    let built = built.body(Full::new(Bytes::from(request.body))).map_err(|_| failed("The address isn't valid."))?;

    // The connection is driven in its own task, which ends when this one is dropped.
    let mut tasks = JoinSet::new();
    tasks.spawn(connection);
    let sent = Instant::now();
    let response = sender.send_request(built).await.map_err(|e| {
        failed(if e.is_parse() {
            "The website's answer wasn't valid."
        } else {
            "The website closed the connection without answering."
        })
    })?;
    let server_ms = millis(sent);
    let (head, body) = response.into_parts();
    // Nobody reads what comes with a redirect, and some servers end it badly.
    let redirect = head.status.is_redirection() && head.headers.contains_key("location");
    let (raw, cut) = if redirect { (vec![], false) } else { read_body(body, request.limits.body).await? };
    let body_ms = millis(sent) - server_ms;
    let encoding =
        head.headers.get("content-encoding").and_then(|v| v.to_str().ok()).unwrap_or("").to_ascii_lowercase();
    let sent_bytes = raw.len() as u64;
    let (body, cut_more) = unpack(raw, &encoding, request.limits.body);
    Ok(Response {
        url,
        status: head.status.as_u16(),
        headers: head.headers,
        body,
        sent_bytes,
        connect_ms,
        trip_ms,
        server_ms,
        body_ms,
        cut: cut || cut_more,
    })
}

async fn read_body(mut body: Incoming, limit: usize) -> Result<(Vec<u8>, bool), NetError> {
    let mut out = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else {
            return Err(failed("The website stopped answering halfway."));
        };
        if let Some(data) = frame.data_ref() {
            let room = limit - out.len();
            out.extend_from_slice(&data[..data.len().min(room)]);
            if data.len() > room {
                return Ok((out, true));
            }
        }
    }
    Ok((out, false))
}

/// Removes compression without letting a small download unpack into something huge.
fn unpack(raw: Vec<u8>, encoding: &str, limit: usize) -> (Vec<u8>, bool) {
    let mut out = Vec::new();
    let cap = limit as u64 + 1;
    match encoding.trim() {
        "gzip" | "x-gzip" => drop(flate2::read::MultiGzDecoder::new(&raw[..]).take(cap).read_to_end(&mut out)),
        "br" => drop(brotli::Decompressor::new(&raw[..], 4096).take(cap).read_to_end(&mut out)),
        _ => return (raw, false),
    }
    let cut = out.len() > limit;
    out.truncate(limit);
    (out, cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn a_compression_bomb_is_cut_off() {
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
        gz.write_all(&vec![0u8; 5 << 20]).unwrap();
        let raw = gz.finish().unwrap();
        assert!(raw.len() < 10_000);
        let (out, cut) = unpack(raw, "gzip", 1 << 20);
        assert_eq!(out.len(), 1 << 20);
        assert!(cut);
    }
}
