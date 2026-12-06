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
