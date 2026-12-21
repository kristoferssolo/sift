//! The reqwest transport
//!
//! Built without reqwest's `cookies` feature, so there is no cookie store and
//! a `Set-Cookie` from the server is never echoed back. TLS is rustls with the
//! operating system's trust store and the `ring` crypto provider. Redirects
//! are returned, not followed: a
//! followed redirect would be a second request without a rate-limit permit,
//! and reqwest would add a `Referer` to it.

use std::{future::Future, time::Duration};

use reqwest::{Client, ClientBuilder, redirect::Policy};
use rustls::crypto::{CryptoProvider, ring};

use crate::{
    HttpTransport, USER_AGENT,
    error::TransportError,
    message::{HttpRequest, HttpResponse, Method},
};

/// Timeout for one request, from connecting to the end of the body
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(15);

/// [`HttpTransport`] over a shared reqwest client
///
/// Cloning is cheap and shares the connection pool.
#[derive(Clone, Debug)]
pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    /// Build a transport with the Sift User-Agent and [`REQUEST_TIMEOUT`]
    ///
    /// # Errors
    ///
    /// Returns [`TransportError::Http`] when the TLS backend fails to
    /// initialise.
    pub fn new() -> Result<Self, TransportError> {
        Self::from_builder(Client::builder())
    }

    fn from_builder(builder: ClientBuilder) -> Result<Self, TransportError> {
        // reqwest is built without a crypto provider and takes the process
        // default; install ring unless the application already installed one.
        // A concurrent install wins the race just as well, so the result is
        // irrelevant
        if CryptoProvider::get_default().is_none() {
            let _ = ring_provider().install_default();
        }
        builder
            .user_agent(USER_AGENT)
            .timeout(REQUEST_TIMEOUT)
            .redirect(Policy::none())
            .referer(false)
            .build()
            .map(|client| Self { client })
            .map_err(TransportError::Http)
    }
}

impl HttpTransport for ReqwestTransport {
    fn send(
        &self,
        request: HttpRequest,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let client = self.client.clone();
        async move {
            request.validate()?;
            let method = match request.method {
                Method::Get => reqwest::Method::GET,
                Method::Post => reqwest::Method::POST,
            };
            let mut builder = client.request(method, &request.url);
            for (name, value) in &request.headers {
                builder = builder.header(name, value);
            }
            if let Some(body) = request.body {
                builder = builder.body(body);
            }
            let request = builder.build().map_err(TransportError::InvalidRequest)?;
            let response = client.execute(request).await.map_err(classify)?;
            let status = response.status().as_u16();
            let headers = response
                .headers()
                .iter()
                .map(|(name, value)| {
                    let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
                    (name.as_str().to_owned(), value)
                })
                .collect();
            let body = response.bytes().await.map_err(classify)?;
            Ok(HttpResponse {
                status,
                headers,
                body: Vec::from(body),
            })
        }
    }
}

/// The ring crypto provider, chosen over aws-lc-rs so builds need no cmake
#[expect(
    deprecated,
    reason = "rustls 0.23.48 deprecated its ring provider for lacking post-quantum key exchange; ring is the chosen provider and rustls offers no other constructor for it"
)]
fn ring_provider() -> CryptoProvider {
    ring::default_provider()
}

fn classify(error: reqwest::Error) -> TransportError {
    match () {
        () if error.is_timeout() => TransportError::Timeout(error),
        () if error.is_connect() => TransportError::Connect(error),
        () if error.is_builder() => TransportError::InvalidRequest(error),
        () => TransportError::Http(error),
    }
}

#[cfg(test)]
mod tests {
    use std::{
        io::{BufRead, BufReader, Write},
        net::TcpListener,
        thread,
    };

    use tokio::runtime::{Builder, Runtime};

    use super::*;

    const RESPONSE: &[u8] = b"HTTP/1.1 200 OK\r\n\
        Set-Cookie: POESESSID=minted; Path=/\r\n\
        X-Rate-Limit-Policy: trade-search-request-limit\r\n\
        Content-Length: 2\r\n\
        Connection: close\r\n\r\nok";
    const REDIRECT: &[u8] = b"HTTP/1.1 302 Found\r\n\
        Location: /api/trade/elsewhere\r\n\
        Content-Length: 0\r\n\
        Connection: close\r\n\r\n";

    fn runtime() -> Runtime {
        Builder::new_current_thread().enable_all().build().unwrap()
    }

    /// Serve `count` loopback connections with `response` and return each
    /// request's head
    fn serve(count: usize, response: &'static [u8]) -> (String, thread::JoinHandle<Vec<String>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            (0..count)
                .map(|_| {
                    let (mut stream, _) = listener.accept().unwrap();
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut head = String::new();
                    while !head.ends_with("\r\n\r\n") {
                        assert_ne!(reader.read_line(&mut head).unwrap(), 0);
                    }
                    stream.write_all(response).unwrap();
                    head.to_ascii_lowercase()
                })
                .collect()
        });
        (
            format!("http://{address}/api/trade/search/Standard"),
            server,
        )
    }

    #[test]
    fn sends_the_sift_user_agent_and_never_echoes_cookies() {
        let (url, server) = serve(2, RESPONSE);
        let transport = ReqwestTransport::from_builder(Client::builder().no_proxy()).unwrap();
        let runtime = runtime();

        let first = runtime
            .block_on(transport.send(HttpRequest::get(&url).header("Accept", "application/json")))
            .unwrap();
        assert_eq!(first.status, 200);
        assert_eq!(
            first.header("x-rate-limit-policy"),
            Some("trade-search-request-limit")
        );
        assert_eq!(first.body, b"ok");
        runtime
            .block_on(transport.send(HttpRequest::get(&url)))
            .unwrap();

        let requests = server.join().unwrap();
        let user_agent = format!("user-agent: {}\r\n", USER_AGENT.to_ascii_lowercase());
        for head in &requests {
            assert!(head.contains(&user_agent), "{head}");
            assert!(!head.contains("cookie:"), "{head}");
            assert!(
                !head.contains("origin:") && !head.contains("referer:"),
                "{head}"
            );
        }
    }

    #[test]
    fn redirects_are_returned_instead_of_followed() {
        // The server accepts one connection only, so following the redirect
        // would fail to connect or hang
        let (url, server) = serve(1, REDIRECT);
        let transport = ReqwestTransport::from_builder(Client::builder().no_proxy()).unwrap();
        let response = runtime()
            .block_on(transport.send(HttpRequest::get(&url)))
            .unwrap();
        assert_eq!(response.status, 302);
        assert_eq!(response.header("location"), Some("/api/trade/elsewhere"));
        assert_eq!(server.join().unwrap().len(), 1);
    }

    #[test]
    fn forbidden_headers_fail_before_anything_is_sent() {
        let transport = ReqwestTransport::new().unwrap();
        let request = HttpRequest::get("http://127.0.0.1:9/").header("Origin", "https://x.test");
        let result = runtime().block_on(transport.send(request));
        assert!(matches!(result, Err(TransportError::ForbiddenHeader(name)) if name == "Origin"));
    }

    #[test]
    fn user_agent_names_the_crate_version() {
        assert_eq!(USER_AGENT, format!("Sift/{}", env!("CARGO_PKG_VERSION")));
    }
}
