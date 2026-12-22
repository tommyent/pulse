//! The one door to the network. Readers take an `HttpClient`, so tests feed them made-up replies; the app passes the
//! real client.

use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub method: &'static str,
    pub url: String,
    pub headers: Vec<(&'static str, String)>,
    pub body: Option<Vec<u8>>,
    pub timeout: Duration,
}

impl Request {
    /// Every provider call is bounded, so a hung proxy can't stall a refresh.
    pub const TIMEOUT: Duration = Duration::from_secs(15);

    pub fn get(url: impl Into<String>) -> Request {
        Request { method: "GET", url: url.into(), headers: Vec::new(), body: None, timeout: Self::TIMEOUT }
    }

    pub fn post(url: impl Into<String>, content_type: &str, body: Vec<u8>) -> Request {
        Request {
            method: "POST",
            url: url.into(),
            headers: vec![("Content-Type", content_type.to_owned())],
            body: Some(body),
            timeout: Self::TIMEOUT,
        }
    }

    pub fn header(mut self, name: &'static str, value: impl Into<String>) -> Request {
        self.headers.push((name, value.into()));
        self
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    pub status: u16,
    pub body: Vec<u8>,
}

/// What every implementation guarantees: redirects are never followed (a credential must not travel to another
/// host), no cookies or responses are stored, and any HTTP status comes back as a `Response`. `Err` is a transport
/// failure (offline, timeout, TLS) in words.
pub trait HttpClient: Send + Sync {
    fn send(&self, req: &Request) -> Result<Response, String>;
}

/// The real client: ureq with native TLS and the system's own root certificates, the proxy from the usual
/// environment variables, no cookie store (ureq's `cookies` feature is off), no redirects, HTTPS only.
pub struct UreqClient {
    agent: ureq::Agent,
}

/// A larger reply is no usage reply; reading stops there.
const MAX_BODY: u64 = 4 << 20;

impl UreqClient {
    pub fn new() -> UreqClient {
        Self::with_https_only(true)
    }

    fn with_https_only(https_only: bool) -> UreqClient {
        use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
        let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(https_only)
            .max_redirects(0) // a 3xx comes back as a Response; the token never follows it
            .http_status_as_error(false)
            .timeout_global(Some(Request::TIMEOUT))
            .user_agent("Pulse for Windows")
            .build()
            .into();
        UreqClient { agent }
    }
}

impl Default for UreqClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient for UreqClient {
    fn send(&self, req: &Request) -> Result<Response, String> {
        let mut builder = ureq::http::Request::builder().method(req.method).uri(&req.url);
        for (name, value) in &req.headers {
            builder = builder.header(*name, value);
        }
        let result = match &req.body {
            Some(body) => {
                let request = builder.body(body.as_slice()).map_err(|e| e.to_string())?;
                let request = self.agent.configure_request(request).timeout_global(Some(req.timeout)).build();
                self.agent.run(request)
            }
            None => {
                let request = builder.body(()).map_err(|e| e.to_string())?;
                let request = self.agent.configure_request(request).timeout_global(Some(req.timeout)).build();
                self.agent.run(request)
            }
        };
        let mut response = result.map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = if req.method == "HEAD" {
            Vec::new()
        } else {
            response.body_mut().with_config().limit(MAX_BODY).read_to_vec().map_err(|e| e.to_string())?
        };
        Ok(Response { status, body })
    }
}

impl crate::updates::Fetch for UreqClient {
    fn fetch(&self, url: &str, limit: u64, timeout: Duration) -> Result<crate::updates::Fetched, String> {
        use crate::updates::Fetched;
        let request = self.agent.get(url).config().timeout_global(Some(timeout)).build();
        let mut response = request.call().map_err(|e| e.to_string())?;
        let status = response.status();
        if status.is_redirection() {
            let to = response.headers().get("location").and_then(|to| to.to_str().ok());
            return to.map(|to| Fetched::Redirect(to.to_owned())).ok_or_else(|| format!("HTTP {}", status.as_u16()));
        }
        if status.as_u16() != 200 {
            return Err(format!("HTTP {}", status.as_u16()));
        }
        response.body_mut().with_config().limit(limit).read_to_vec().map(Fetched::Body).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod ureq_tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    /// A one-connection-per-reply HTTP server on 127.0.0.1 answering each request with the next canned reply, and
    /// handing back the request lines and headers it saw.
    fn serve(replies: Vec<&'static str>) -> (String, std::thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let handle = std::thread::spawn(move || {
            let mut seen = Vec::new();
            for reply in replies {
                let (mut stream, _) = listener.accept().unwrap();
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut length = 0;
                loop {
                    let mut line = String::new();
                    reader.read_line(&mut line).unwrap();
                    let line = line.trim_end().to_owned();
                    if line.is_empty() {
                        break;
                    }
                    if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length: ") {
                        length = v.parse().unwrap();
                    }
                    seen.push(line);
                }
                let mut body = vec![0; length];
                std::io::Read::read_exact(&mut reader, &mut body).unwrap();
                seen.push(String::from_utf8(body).unwrap());
                stream.write_all(reply.as_bytes()).unwrap();
            }
            seen
        });
        (url, handle)
    }

    #[test]
    fn statuses_come_back_and_redirects_are_not_followed() {
        let (url, server) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:9/steal\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope",
            "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}",
        ]);
        let client = UreqClient::with_https_only(false);
        let get = |path: &str| Request::get(format!("{url}{path}")).header("Authorization", "Bearer made-up");
        assert_eq!(client.send(&get("/usage")).unwrap(), Response { status: 302, body: vec![] }, "not followed");
        assert_eq!(client.send(&get("/usage")).unwrap(), Response { status: 401, body: b"nope".to_vec() });
        let post = Request::post(format!("{url}/token"), "application/x-www-form-urlencoded", b"a=1".to_vec());
        assert_eq!(client.send(&post).unwrap().status, 200);
        let seen = server.join().unwrap();
        assert!(seen.iter().any(|l| l == "GET /usage HTTP/1.1"));
        assert!(seen.iter().any(|l| l == "Authorization: Bearer made-up" || l == "authorization: Bearer made-up"));
        assert!(seen.iter().any(|l| l == "POST /token HTTP/1.1") && seen.last().map(String::as_str) == Some("a=1"));
        assert!(!seen.iter().any(|l| l.contains("/steal")));
    }

    #[test]
    fn a_download_reports_redirects_statuses_and_a_body_over_its_limit() {
        use crate::updates::{Fetch, Fetched};
        let (url, server) = serve(vec![
            "HTTP/1.1 302 Found\r\nLocation: https://cdn.test/a\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
            "HTTP/1.1 404 Not Found\r\nContent-Length: 4\r\nConnection: close\r\n\r\nnope",
            "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfour",
            "HTTP/1.1 200 OK\r\nContent-Length: 5\r\nConnection: close\r\n\r\nfiver",
        ]);
        let client = UreqClient::with_https_only(false);
        let fetch = || client.fetch(&url, 4, Duration::from_secs(5));
        assert_eq!(fetch(), Ok(Fetched::Redirect("https://cdn.test/a".into())));
        assert_eq!(fetch(), Err("HTTP 404".into()));
        assert_eq!(fetch(), Ok(Fetched::Body(b"four".to_vec())));
        assert!(fetch().is_err(), "five bytes, limit four");
        server.join().unwrap();
        assert!(UreqClient::new().fetch("http://127.0.0.1:9/", 4, Duration::from_secs(5)).is_err(), "HTTPS only");
    }

    #[test]
    fn transport_failures_are_errors_and_plain_http_is_refused() {
        let client = UreqClient::with_https_only(false);
        let closed = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap();
        let req = Request { timeout: Duration::from_secs(2), ..Request::get(format!("http://{closed}/")) };
        assert!(client.send(&req).is_err(), "nobody listening");
        assert!(UreqClient::new().send(&Request::get("http://127.0.0.1:9/")).is_err(), "HTTPS only");
    }

    /// Network: run with `--ignored` on a machine online (the Windows VM included) to check native TLS and the system's
    /// roots against the one provider host that needs no credentials, the one agy's probe uses.
    #[test]
    #[ignore]
    fn reaches_a_real_https_host() {
        let probe = Request { method: "HEAD", ..Request::get("https://oauth2.googleapis.com/") };
        let status = UreqClient::new().send(&probe).expect("TLS with the system's roots").status;
        assert!((200..600).contains(&status), "{status}");
    }
}

#[cfg(test)]
pub(crate) mod fake {
    use super::*;
    use std::sync::Mutex;

    type Handler = Box<dyn Fn(&Request) -> Result<Response, String> + Send + Sync>;

    /// Answers with a handler and remembers every request.
    pub struct FakeHttp {
        handler: Handler,
        pub seen: Mutex<Vec<Request>>,
    }

    impl FakeHttp {
        pub fn new(handler: impl Fn(&Request) -> Result<Response, String> + Send + Sync + 'static) -> FakeHttp {
            FakeHttp { handler: Box::new(handler), seen: Mutex::new(Vec::new()) }
        }

        pub fn urls(&self) -> Vec<String> {
            self.seen.lock().unwrap().iter().map(|r| r.url.clone()).collect()
        }
    }

    impl HttpClient for FakeHttp {
        fn send(&self, req: &Request) -> Result<Response, String> {
            self.seen.lock().unwrap().push(req.clone());
            (self.handler)(req)
        }
    }

    pub fn reply(status: u16, body: &str) -> Result<Response, String> {
        Ok(Response { status, body: body.as_bytes().to_vec() })
    }
}
