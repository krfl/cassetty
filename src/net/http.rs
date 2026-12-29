//! A small HTTP/1.0 client for audio streams.
//!
//! General purpose clients choke on SHOUTcast servers that answer with an
//! `ICY 200 OK` status line, so streams get their own client. It speaks
//! HTTP/1.0 on purpose: servers never use chunked encoding for 1.0 requests,
//! so the body is just the bytes after the headers until the server stops.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use thiserror::Error;

use crate::USER_AGENT;

const MAX_REDIRECTS: usize = 6;
const MAX_HEADER_BYTES: usize = 32 * 1024;

#[derive(Debug, Error)]
pub enum HttpError {
    #[error("bad url: {0}")]
    BadUrl(String),
    #[error("network: {0}")]
    Io(#[from] io::Error),
    #[error("tls: {0}")]
    Tls(String),
    #[error("server said {0}")]
    Status(u16),
    #[error("unreadable response from server")]
    BadResponse,
    #[error("too many redirects")]
    TooManyRedirects,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Url {
    pub https: bool,
    pub host: String,
    pub port: u16,
    pub path: String,
}

impl Url {
    pub fn parse(s: &str) -> Result<Url, HttpError> {
        let s = s.trim();
        // a CR or LF in a url from the directory would end up in our request line
        if s.chars().any(char::is_control) {
            return Err(HttpError::BadUrl(s.escape_debug().to_string()));
        }
        let (https, rest) = if let Some(r) = s.strip_prefix("https://") {
            (true, r)
        } else if let Some(r) = s.strip_prefix("http://") {
            (false, r)
        } else {
            return Err(HttpError::BadUrl(s.to_string()));
        };
        let (authority, path) = match rest.find(['/', '?']) {
            Some(i) if rest.as_bytes()[i] == b'/' => (&rest[..i], rest[i..].to_string()),
            Some(i) => (&rest[..i], format!("/{}", &rest[i..])),
            None => (rest, "/".to_string()),
        };
        // drop any user:password@ part, we never send credentials
        let authority = authority.rsplit('@').next().unwrap_or(authority);
        if authority.is_empty() {
            return Err(HttpError::BadUrl(s.to_string()));
        }
        let default_port = if https { 443 } else { 80 };
        let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
            // [ipv6]:port
            let end = stripped.find(']').ok_or_else(|| HttpError::BadUrl(s.to_string()))?;
            let host = stripped[..end].to_string();
            let port = stripped[end + 1..]
                .strip_prefix(':')
                .and_then(|p| p.parse().ok())
                .unwrap_or(default_port);
            (host, port)
        } else {
            match authority.rsplit_once(':') {
                Some((h, p)) => match p.parse() {
                    Ok(port) => (h.to_string(), port),
                    Err(_) => return Err(HttpError::BadUrl(s.to_string())),
                },
                None => (authority.to_string(), default_port),
            }
        };
        Ok(Url {
            https,
            host,
            port,
            path: encode_path(&path),
        })
    }

    /// Resolve a Location header against this url.
    pub fn join(&self, location: &str) -> Result<Url, HttpError> {
        if location.starts_with("http://") || location.starts_with("https://") {
            return Url::parse(location);
        }
        if let Some(rest) = location.strip_prefix("//") {
            let scheme = if self.https { "https" } else { "http" };
            return Url::parse(&format!("{scheme}://{rest}"));
        }
        let path = if location.starts_with('/') {
            location.to_string()
        } else {
            let base = match self.path.rfind('/') {
                Some(i) => &self.path[..=i],
                None => "/",
            };
            format!("{base}{location}")
        };
        if path.chars().any(char::is_control) {
            return Err(HttpError::BadUrl(path.escape_debug().to_string()));
        }
        Ok(Url {
            path: encode_path(&path),
            ..self.clone()
        })
    }

    fn host_header(&self) -> String {
        let default = if self.https { 443 } else { 80 };
        if self.port == default {
            self.host.clone()
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

/// Percent-encode what can't go in a request line as is, such as spaces and
/// non-ASCII, leaving existing escapes alone.
fn encode_path(path: &str) -> String {
    let mut out = String::with_capacity(path.len());
    for b in path.bytes() {
        let keep = b.is_ascii_alphanumeric() || b"-._~!$&'()*+,;=:@/?%#[]".contains(&b);
        if keep {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

impl std::fmt::Display for Url {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let scheme = if self.https { "https" } else { "http" };
        write!(f, "{scheme}://{}{}", self.host_header(), self.path)
    }
}

/// The response to a stream request: headers plus a reader for the body.
pub struct Response {
    pub url: Url,
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: Box<dyn Read + Send + Sync>,
}

impl Response {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn content_type(&self) -> String {
        self.header("content-type")
            .map(|v| v.split(';').next().unwrap_or("").trim().to_ascii_lowercase())
            .unwrap_or_default()
    }

    pub fn icy_metaint(&self) -> Option<usize> {
        self.header("icy-metaint")?.trim().parse().ok().filter(|&n| n > 0)
    }
}

trait Conn: Read + Write + Send + Sync {}
impl<T: Read + Write + Send + Sync> Conn for T {}

fn tls_config() -> Arc<rustls::ClientConfig> {
    static CONFIG: OnceLock<Arc<rustls::ClientConfig>> = OnceLock::new();
    CONFIG
        .get_or_init(|| {
            let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
            // rustls marks ring deprecated for having no post-quantum key exchange.
            // Radio streams don't need it, and ring builds without cmake.
            #[allow(deprecated)]
            let provider = Arc::new(rustls::crypto::ring::default_provider());
            let config = rustls::ClientConfig::builder_with_provider(provider)
                .with_safe_default_protocol_versions()
                .expect("ring supports the default protocol versions")
                .with_root_certificates(roots)
                .with_no_client_auth();
            Arc::new(config)
        })
        .clone()
}

fn connect(url: &Url, timeout: Duration) -> Result<Box<dyn Conn>, HttpError> {
    let addrs: Vec<_> = (url.host.as_str(), url.port).to_socket_addrs()?.collect();
    let mut last_err = io::Error::new(io::ErrorKind::NotFound, "host has no addresses");
    let mut tcp = None;
    for addr in addrs {
        match TcpStream::connect_timeout(&addr, timeout) {
            Ok(s) => {
                tcp = Some(s);
                break;
            }
            Err(e) => last_err = e,
        }
    }
    let tcp = tcp.ok_or(last_err)?;
    // a live stream that goes quiet this long has dropped
    tcp.set_read_timeout(Some(Duration::from_secs(15)))?;
    tcp.set_write_timeout(Some(timeout))?;
    tcp.set_nodelay(true)?;
    if !url.https {
        return Ok(Box::new(tcp));
    }
    let name = rustls::pki_types::ServerName::try_from(url.host.clone()).map_err(|e| HttpError::Tls(e.to_string()))?;
    let conn = rustls::ClientConnection::new(tls_config(), name).map_err(|e| HttpError::Tls(e.to_string()))?;
    Ok(Box::new(rustls::StreamOwned::new(conn, tcp)))
}

/// Read one header line, refusing to read without bound.
fn read_line(r: &mut impl BufRead, budget: &mut usize) -> Result<String, HttpError> {
    let mut line = Vec::new();
    loop {
        let buf = r.fill_buf()?;
        if buf.is_empty() {
            return Err(HttpError::BadResponse);
        }
        let (take, done) = match buf.iter().position(|&b| b == b'\n') {
            Some(i) => (i + 1, true),
            None => (buf.len(), false),
        };
        if take > *budget {
            return Err(HttpError::BadResponse);
        }
        *budget -= take;
        line.extend_from_slice(&buf[..take]);
        r.consume(take);
        if done {
            break;
        }
    }
    while line.last().is_some_and(|b| *b == b'\n' || *b == b'\r') {
        line.pop();
    }
    // header values are meant to be ASCII; stations send all sorts, so be lenient
    Ok(String::from_utf8_lossy(&line).into_owned())
}

fn request_once(url: &Url, extra: &[(&str, &str)]) -> Result<Response, HttpError> {
    let mut conn = connect(url, Duration::from_secs(10))?;
    let mut req = format!(
        "GET {} HTTP/1.0\r\nHost: {}\r\nUser-Agent: {}\r\nAccept: */*\r\n",
        url.path,
        url.host_header(),
        USER_AGENT
    );
    for (k, v) in extra {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str("Connection: close\r\n\r\n");
    conn.write_all(req.as_bytes())?;
    conn.flush()?;

    let mut reader = BufReader::with_capacity(16 * 1024, conn);
    let mut budget = MAX_HEADER_BYTES;
    let status_line = read_line(&mut reader, &mut budget)?;
    let status = parse_status(&status_line).ok_or(HttpError::BadResponse)?;
    let mut headers = Vec::new();
    loop {
        let line = read_line(&mut reader, &mut budget)?;
        if line.is_empty() {
            break;
        }
        if let Some((k, v)) = line.split_once(':') {
            headers.push((k.trim().to_string(), v.trim().to_string()));
        }
    }
    Ok(Response {
        url: url.clone(),
        status,
        headers,
        body: Box::new(reader),
    })
}

/// `HTTP/1.1 200 OK` or SHOUTcast's `ICY 200 OK`.
fn parse_status(line: &str) -> Option<u16> {
    let mut parts = line.split_whitespace();
    let proto = parts.next()?;
    if !(proto.starts_with("HTTP/") || proto == "ICY") {
        return None;
    }
    parts.next()?.parse().ok()
}

/// GET a url, following redirects. Non-2xx answers become errors.
pub fn get(url: &str, extra: &[(&str, &str)]) -> Result<Response, HttpError> {
    let mut url = Url::parse(url)?;
    for _ in 0..MAX_REDIRECTS {
        let resp = request_once(&url, extra)?;
        match resp.status {
            200..=299 => return Ok(resp),
            // https to http is followed too: some stations (Radio Swiss Jazz)
            // redirect that way, and a public radio stream has no secrets
            301 | 302 | 303 | 307 | 308 => {
                let loc = resp.header("location").ok_or(HttpError::BadResponse)?.to_string();
                url = url.join(&loc)?;
            }
            s => return Err(HttpError::Status(s)),
        }
    }
    Err(HttpError::TooManyRedirects)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_urls() {
        let u = Url::parse("https://stream.radioparadise.com/aac-320").unwrap();
        assert_eq!(
            (u.https, u.host.as_str(), u.port, u.path.as_str()),
            (true, "stream.radioparadise.com", 443, "/aac-320")
        );
        let u = Url::parse("http://79.120.39.202:9097").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("79.120.39.202", 9097, "/"));
        let u = Url::parse("http://example.com?x=1").unwrap();
        assert_eq!(u.path, "/?x=1");
        let u = Url::parse("http://[::1]:8000/live").unwrap();
        assert_eq!((u.host.as_str(), u.port, u.path.as_str()), ("::1", 8000, "/live"));
        assert!(Url::parse("ftp://x").is_err());
        // spaces and non-ASCII get escaped; existing escapes stay
        assert_eq!(
            Url::parse("http://a.example/my stream.mp3").unwrap().path,
            "/my%20stream.mp3"
        );
        assert_eq!(
            Url::parse("http://a.example/r%C3%A9/é").unwrap().path,
            "/r%C3%A9/%C3%A9"
        );
        // nothing may smuggle a header into the request
        assert!(Url::parse("http://a.example/x\r\nX-Evil: 1").is_err());
    }

    #[test]
    fn joins_redirects() {
        let base = Url::parse("https://a.example/radio/live.mp3").unwrap();
        assert_eq!(base.join("/other").unwrap().to_string(), "https://a.example/other");
        assert_eq!(
            base.join("hi.aac").unwrap().to_string(),
            "https://a.example/radio/hi.aac"
        );
        assert_eq!(
            base.join("//cdn.example/x").unwrap().to_string(),
            "https://cdn.example/x"
        );
        assert_eq!(
            base.join("http://b.example:8000/y").unwrap().to_string(),
            "http://b.example:8000/y"
        );
    }

    #[test]
    fn parses_status_lines() {
        assert_eq!(parse_status("HTTP/1.1 200 OK"), Some(200));
        assert_eq!(parse_status("ICY 200 OK"), Some(200));
        assert_eq!(parse_status("HTTP/1.0 302 Found"), Some(302));
        assert_eq!(parse_status("garbage"), None);
    }
}
