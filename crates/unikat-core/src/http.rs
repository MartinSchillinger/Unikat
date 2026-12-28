//! The HTTP client, with a time limit for every wait.

use std::pin::pin;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use futures_util::stream;
use reqwest::header::CONTENT_LENGTH;
use reqwest::redirect::{Action, Attempt, Policy};
use reqwest::{Body, Client, ClientBuilder, RequestBuilder, Response};
use url::{Host, Url};

use crate::{Error, Result};

/// How long to wait for a connection.
const CONNECT: Duration = Duration::from_secs(10);

/// How long a server may be silent. There is no limit for a whole transfer:
/// a large one on a slow line may take as long as it needs.
const SILENCE: Duration = Duration::from_secs(60);

/// How much an answer may have that is read into the memory as a whole.
const LONGEST_ANSWER: usize = 64 * 1024 * 1024;

const MAX_REDIRECTS: usize = 10;

pub(crate) fn client() -> Result<Client> {
    client_within(SILENCE)
}

/// [`client`] with another limit, for tests.
pub(crate) fn client_within(silence: Duration) -> Result<Client> {
    build(builder().read_timeout(silence))
}

fn builder() -> ClientBuilder {
    Client::builder()
        .user_agent(concat!("Unikat/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(CONNECT)
        .redirect(Policy::custom(follow))
}

fn build(builder: ClientBuilder) -> Result<Client> {
    builder.build().map_err(|error| Error::Internal(describe(error)))
}

/// Sends large bodies. The limit of [`client`] also counts while a body is
/// sent, which would cut off slow lines, so this has one of its own.
#[derive(Debug, Clone)]
pub(crate) struct Uploader {
    http: Client,
    silence: Duration,
}

impl Uploader {
    pub fn new() -> Result<Self> {
        Self::within(SILENCE)
    }

    /// The same with another limit, for tests.
    pub fn within(silence: Duration) -> Result<Self> {
        Ok(Self { http: build(builder())?, silence })
    }

    pub fn http(&self) -> &Client {
        &self.http
    }

    /// Sends the request with this body, and waits for the head of the answer.
    /// The rest of the answer is up to [`Self::read`].
    pub async fn send(&self, request: RequestBuilder, body: Arc<Vec<u8>>) -> Result<Response> {
        const PIECE: usize = 16 * 1024;
        let sent = Arc::new(AtomicUsize::new(0));
        let length = body.len();
        let pieces = {
            let sent = sent.clone();
            (0..length).step_by(PIECE).map(move |start| {
                sent.store(start + 1, Ordering::Relaxed);
                Ok::<_, std::convert::Infallible>(body[start..(start + PIECE).min(length)].to_vec())
            })
        };
        let request = request.header(CONTENT_LENGTH, length).body(Body::wrap_stream(stream::iter(pieces)));
        let mut answer = pin!(request.send());
        let (mut before, mut quiet) = (0, 0);
        loop {
            match tokio::time::timeout(self.silence, &mut answer).await {
                Ok(answer) => return answer.map_err(offline),
                Err(_) => {
                    let now = sent.load(Ordering::Relaxed);
                    quiet = if now == before { quiet + 1 } else { 0 };
                    // The system still sends the end of the body after it took
                    // all of it in, and does not say how far it is.
                    if quiet >= if now + PIECE > length { 3 } else { 1 } {
                        return Err(silent());
                    }
                    before = now;
                }
            }
        }
    }

    /// The whole answer, like [`read`].
    pub async fn read(&self, response: Response) -> Result<Vec<u8>> {
        // Answers to uploads are short.
        tokio::time::timeout(self.silence, read(response)).await.unwrap_or_else(|_| Err(silent()))
    }
}

fn silent() -> Error {
    Error::Offline("the server does not answer".into())
}

/// Follows redirects, but never to an open connection: file contents and
/// tokens travel along.
fn follow(attempt: Attempt) -> Action {
    if attempt.previous().len() >= MAX_REDIRECTS {
        attempt.error("too many redirects")
    } else if is_secure(attempt.url()) {
        attempt.follow()
    } else {
        attempt.error("redirected to an unencrypted connection")
    }
}

/// Whether nobody on the way can read along: the connection is encrypted, or
/// does not leave this computer.
pub(crate) fn is_secure(url: &Url) -> bool {
    match url.scheme() {
        "https" => true,
        "http" => match url.host() {
            Some(Host::Domain(name)) => name == "localhost",
            Some(Host::Ipv4(ip)) => ip.is_loopback(),
            Some(Host::Ipv6(ip)) => ip.is_loopback(),
            None => false,
        },
        _ => false,
    }
}

/// The whole answer. One that is too long is an error: it could fill the
/// memory.
pub(crate) async fn read(mut response: Response) -> Result<Vec<u8>> {
    let mut body = Vec::new();
    while let Some(piece) = response.chunk().await.map_err(offline)? {
        if body.len() + piece.len() > LONGEST_ANSWER {
            return Err(Error::Refused("the answer is too long".into()));
        }
        body.extend_from_slice(&piece);
    }
    Ok(body)
}

/// The connection failed.
pub(crate) fn offline(error: reqwest::Error) -> Error {
    Error::Offline(describe(error))
}

/// What went wrong, without the address: those of downloads hold a key to
/// the file.
fn describe(error: reqwest::Error) -> String {
    let error = error.without_url();
    if error.is_timeout() {
        return "the server does not answer".into();
    }
    // The outermost error only says that something failed.
    let mut cause: &dyn std::error::Error = &error;
    while let Some(deeper) = cause.source() {
        cause = deeper;
    }
    cause.to_string()
}

#[cfg(test)]
mod tests {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use wiremock::matchers::path;
    use wiremock::{Mock, MockServer, ResponseTemplate};

    use super::*;

    #[test]
    fn only_encrypted_or_local_connections_are_secure() {
        for url in ["https://graph.microsoft.com/", "http://localhost:81/", "http://127.0.0.1/", "http://[::1]/"] {
            assert!(is_secure(&Url::parse(url).unwrap()), "{url}");
        }
        for url in [
            "http://graph.microsoft.com/",
            "http://localhost.example/",
            "http://127.0.0.1.example/",
            "ftp://localhost/",
        ] {
            assert!(!is_secure(&Url::parse(url).unwrap()), "{url}");
        }
    }

    #[tokio::test]
    async fn redirects_never_lead_to_an_open_connection() {
        let server = MockServer::start().await;
        let to = |target: &str| ResponseTemplate::new(302).insert_header("Location", target);
        Mock::given(path("/ok")).respond_with(to("/end")).mount(&server).await;
        Mock::given(path("/end")).respond_with(ResponseTemplate::new(200)).mount(&server).await;
        Mock::given(path("/open")).respond_with(to("http://192.0.2.1/")).mount(&server).await;
        Mock::given(path("/loop")).respond_with(to("/loop")).mount(&server).await;
        let http = client().unwrap();
        let get = |path: &str| http.get(format!("{}{path}", server.uri())).send();
        assert_eq!(get("/ok").await.unwrap().status(), 200);
        assert!(get("/open").await.unwrap_err().is_redirect());
        assert!(get("/loop").await.unwrap_err().is_redirect());
    }

    /// Answers with ten bytes, `pause` apart, of which only `sent` come.
    async fn dripping(pause: Duration, sent: usize) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/secret-path", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            assert!(stream.read(&mut [0; 4096]).await.unwrap() > 0);
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 10\r\n\r\n").await.unwrap();
            for _ in 0..sent {
                tokio::time::sleep(pause).await;
                stream.write_all(b"x").await.unwrap();
            }
            std::future::pending::<()>().await;
        });
        url
    }

    #[tokio::test]
    async fn slow_downloads_go_on_and_silent_ones_end() {
        const SHORT: Duration = Duration::from_millis(400);
        let http = client_within(SHORT).unwrap();
        let started = std::time::Instant::now();
        let body = read(http.get(dripping(SHORT / 4, 10).await).send().await.unwrap()).await.unwrap();
        assert_eq!(body.len(), 10);
        assert!(started.elapsed() > SHORT * 2, "longer than a silence may take");

        let answer = http.get(dripping(SHORT / 4, 3).await).send().await.unwrap();
        let error = read(answer).await.unwrap_err();
        assert!(matches!(&error, Error::Offline(_)), "{error:?}");
        assert!(!error.to_string().contains("secret-path"));
    }

    /// Reads so many bytes per pause, and answers once it has the whole body.
    async fn sipping(pause: Duration, body: usize, reads: usize) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut left = body;
            for _ in 0..reads {
                if left == 0 {
                    break;
                }
                tokio::time::sleep(pause).await;
                let mut piece = vec![0; body / 10];
                left = left.saturating_sub(stream.read(&mut piece).await.unwrap());
            }
            if left == 0 {
                stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok").await.unwrap();
            }
            std::future::pending::<()>().await;
        });
        url
    }

    #[tokio::test]
    async fn slow_uploads_go_on_and_silent_ones_end() {
        const SHORT: Duration = Duration::from_millis(300);
        // More than the system takes in at once.
        const BODY: usize = 20_000_000;
        let uploads = Uploader::within(SHORT).unwrap();
        let started = std::time::Instant::now();
        let send = |url: String| uploads.send(uploads.http().put(url), Arc::new(vec![7; BODY]));
        let answer = send(sipping(SHORT / 4, BODY, 200).await).await;
        let answer = uploads.read(answer.unwrap()).await.unwrap();
        assert_eq!(answer, b"ok");
        assert!(started.elapsed() > SHORT * 2, "longer than a silence may take");
        assert!(matches!(send(sipping(SHORT / 4, BODY, 2).await).await, Err(Error::Offline(_))));
    }
}
