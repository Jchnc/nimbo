//! One-shot HTTP listener that receives the OAuth redirect on `127.0.0.1`.

use std::net::Ipv4Addr;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio::task::JoinSet;

use crate::error::{AuthError, Result};

/// Upper bound for the request line we are willing to read.
const MAX_REQUEST_LINE: u64 = 8 * 1024;

/// A bound loopback listener waiting for the authorization redirect.
#[derive(Debug)]
pub(crate) struct Loopback {
    listener: TcpListener,
    port: u16,
}

impl Loopback {
    /// Binds a random free port on the loopback interface.
    pub async fn bind() -> Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .map_err(AuthError::Loopback)?;
        let port = listener.local_addr().map_err(AuthError::Loopback)?.port();
        Ok(Self { listener, port })
    }

    /// The `redirect_uri` to register with the authorization request.
    pub fn redirect_uri(&self) -> String {
        format!("http://{}:{}", Ipv4Addr::LOCALHOST, self.port)
    }

    /// Serves connections until the redirect arrives, then returns the authorization code.
    ///
    /// Connections are handled concurrently because browsers may open idle
    /// speculative connections ahead of the real request.
    pub async fn wait_for_code(self, expected_state: &str) -> Result<String> {
        let (outcomes, mut results) = mpsc::unbounded_channel();
        let mut connections = JoinSet::new();
        loop {
            tokio::select! {
                accepted = self.listener.accept() => {
                    let (stream, _) = accepted.map_err(AuthError::Loopback)?;
                    connections.spawn(serve(stream, expected_state.to_owned(), outcomes.clone()));
                }
                Some(outcome) = results.recv() => return outcome,
            }
        }
    }
}

async fn serve(
    mut stream: TcpStream,
    expected_state: String,
    outcomes: mpsc::UnboundedSender<Result<String>>,
) {
    let Ok(line) = read_request_line(&mut stream).await else {
        return;
    };
    let outcome = evaluate(parse_callback(&line), &expected_state);
    let response = match &outcome {
        None => response("404 Not Found", "Not found", "Nothing to see here."),
        Some(Ok(_)) => response("200 OK", "Signed in", "You can close this window."),
        Some(Err(_)) => response(
            "400 Bad Request",
            "Sign-in failed",
            "You can close this window and try again.",
        ),
    };
    let _ = stream.write_all(response.as_bytes()).await;
    let _ = stream.shutdown().await;
    if let Some(outcome) = outcome {
        let _ = outcomes.send(outcome);
    }
}

async fn read_request_line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut reader = BufReader::new(stream.take(MAX_REQUEST_LINE));
    let mut line = String::new();
    reader.read_line(&mut line).await?;
    Ok(line)
}

/// What a request to the loopback server asks for.
#[derive(Debug, PartialEq, Eq)]
enum Callback {
    Code {
        code: String,
        state: Option<String>,
    },
    Error {
        error: String,
        state: Option<String>,
    },
    Other,
}

fn parse_callback(request_line: &str) -> Callback {
    let mut parts = request_line.split_whitespace();
    let (Some("GET"), Some(target)) = (parts.next(), parts.next()) else {
        return Callback::Other;
    };
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    if path != "/" {
        return Callback::Other;
    }
    let (mut code, mut error, mut state) = (None, None, None);
    for (key, value) in url::form_urlencoded::parse(query.as_bytes()) {
        let slot = match key.as_ref() {
            "code" => &mut code,
            "error" => &mut error,
            "state" => &mut state,
            _ => continue,
        };
        *slot = Some(value.into_owned());
    }
    match (code, error) {
        (_, Some(error)) => Callback::Error { error, state },
        (Some(code), None) => Callback::Code { code, state },
        (None, None) => Callback::Other,
    }
}

/// Decides the sign-in outcome; `None` means the request is unrelated and ignored.
fn evaluate(callback: Callback, expected_state: &str) -> Option<Result<String>> {
    let (state, result) = match callback {
        Callback::Other => return None,
        Callback::Code { code, state } => (state, Ok(code)),
        Callback::Error { error, state } => {
            let error = if error == "access_denied" {
                AuthError::AccessDenied
            } else {
                AuthError::AuthorizationFailed(error)
            };
            (state, Err(error))
        }
    };
    if state.as_deref() != Some(expected_state) {
        return Some(Err(AuthError::StateMismatch));
    }
    Some(result)
}

fn response(status: &str, title: &str, message: &str) -> String {
    let body = format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title}</title>\
         <style>body{{font:16px system-ui,sans-serif;display:grid;place-items:center;\
         height:100vh;margin:0}}</style></head><body><main><h1>{title}</h1>\
         <p>{message}</p></main></body></html>"
    );
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_code_and_state() {
        let parsed = parse_callback("GET /?code=4%2Fabc&state=xyz&scope=a HTTP/1.1\r\n");
        assert_eq!(
            parsed,
            Callback::Code {
                code: "4/abc".into(),
                state: Some("xyz".into())
            }
        );
    }

    #[test]
    fn parses_error() {
        let parsed = parse_callback("GET /?error=access_denied&state=xyz HTTP/1.1");
        assert_eq!(
            parsed,
            Callback::Error {
                error: "access_denied".into(),
                state: Some("xyz".into())
            }
        );
    }

    #[test]
    fn ignores_unrelated_requests() {
        assert_eq!(parse_callback("GET /favicon.ico HTTP/1.1"), Callback::Other);
        assert_eq!(parse_callback("POST /?code=a HTTP/1.1"), Callback::Other);
        assert_eq!(parse_callback("GET / HTTP/1.1"), Callback::Other);
        assert_eq!(parse_callback(""), Callback::Other);
    }

    #[test]
    fn evaluates_state_and_errors() {
        let code = |state: Option<&str>| Callback::Code {
            code: "c".into(),
            state: state.map(Into::into),
        };
        assert!(matches!(evaluate(code(Some("s")), "s"), Some(Ok(c)) if c == "c"));
        assert!(matches!(
            evaluate(code(Some("other")), "s"),
            Some(Err(AuthError::StateMismatch))
        ));
        assert!(matches!(
            evaluate(code(None), "s"),
            Some(Err(AuthError::StateMismatch))
        ));
        let denied = Callback::Error {
            error: "access_denied".into(),
            state: Some("s".into()),
        };
        assert!(matches!(
            evaluate(denied, "s"),
            Some(Err(AuthError::AccessDenied))
        ));
    }

    async fn send(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).await.unwrap();
        reply
    }

    #[tokio::test]
    async fn receives_code_over_http() {
        let server = Loopback::bind().await.unwrap();
        let port = server.port;
        let waiting = tokio::spawn(server.wait_for_code("good"));

        let idle = TcpStream::connect((Ipv4Addr::LOCALHOST, port))
            .await
            .unwrap();
        let reply = send(port, "GET /favicon.ico HTTP/1.1\r\nHost: x\r\n\r\n").await;
        assert!(reply.starts_with("HTTP/1.1 404"));
        let reply = send(
            port,
            "GET /?code=abc&state=good HTTP/1.1\r\nHost: x\r\n\r\n",
        )
        .await;
        assert!(reply.starts_with("HTTP/1.1 200"));
        assert!(reply.contains("You can close this window."));

        assert_eq!(waiting.await.unwrap().unwrap(), "abc");
        drop(idle);
    }

    #[tokio::test]
    async fn rejects_wrong_state_over_http() {
        let server = Loopback::bind().await.unwrap();
        let port = server.port;
        let waiting = tokio::spawn(server.wait_for_code("good"));

        let reply = send(port, "GET /?code=abc&state=evil HTTP/1.1\r\n\r\n").await;
        assert!(reply.starts_with("HTTP/1.1 400"));
        assert!(matches!(
            waiting.await.unwrap(),
            Err(AuthError::StateMismatch)
        ));
    }

    #[tokio::test]
    async fn reports_denied_consent_over_http() {
        let server = Loopback::bind().await.unwrap();
        let port = server.port;
        let waiting = tokio::spawn(server.wait_for_code("good"));

        send(
            port,
            "GET /?error=access_denied&state=good HTTP/1.1\r\n\r\n",
        )
        .await;
        assert!(matches!(
            waiting.await.unwrap(),
            Err(AuthError::AccessDenied)
        ));
    }
}
