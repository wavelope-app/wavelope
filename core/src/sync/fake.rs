//! A JMAP server on loopback for the tests that need one to misbehave: it answers each method as
//! the test says, and keeps what it was asked.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use serde_json::{Value, json};

use crate::jmap::{self, Client};

/// A call as the server was asked it: the method and its arguments. An upload's are `upload` and
/// its `size`; a download's, `download` and its `path`, answered with its `bytes`.
type Asked = Arc<Mutex<Vec<(String, Value)>>>;

pub struct Fake {
    url: String,
    asked: Asked,
}

impl Fake {
    /// A server that answers each call as `answer` does: what a method gives, or the type of its
    /// error; for an upload or a download, the status it's refused with (`413`). It goes on till
    /// the tests end.
    pub fn start(
        answer: impl Fn(&str, &Value) -> Result<Value, &'static str> + Send + 'static,
    ) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let asked = Asked::default();
        let keeps = asked.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                serve(stream.unwrap(), &keeps, &answer);
            }
        });
        Self { url, asked }
    }

    /// A client signed in to it, with `capabilities`.
    pub fn client(&self, capabilities: &[&str]) -> Client {
        let mut session = jmap::test_session(capabilities, false);
        session.api_url = format!("{}/api", self.url);
        session.upload_url = format!("{}/upload", self.url);
        session.download_url = format!("{}/download/{{blobId}}", self.url);
        Client::offline(session)
    }

    /// The arguments of each call of `method` so far.
    pub fn asked(&self, method: &str) -> Vec<Value> {
        (self.asked.lock().unwrap().iter())
            .filter(|(name, _)| name == method)
            .map(|(_, arguments)| arguments.clone())
            .collect()
    }
}

/// Answers the one request of `stream`.
fn serve(
    mut stream: TcpStream,
    asked: &Asked,
    answer: &impl Fn(&str, &Value) -> Result<Value, &'static str>,
) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut first = String::new();
    reader.read_line(&mut first).unwrap();
    let path = first.split(' ').nth(1).unwrap_or_default().to_string();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':')
            && name.eq_ignore_ascii_case("content-length")
        {
            length = value.trim().parse().unwrap();
        }
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    let ask = |method: &str, arguments: &Value| {
        let kept = (method.to_string(), arguments.clone());
        asked.lock().unwrap().push(kept);
        answer(method, arguments)
    };
    let answered = if path == "/api" {
        let request: Value = serde_json::from_slice(&body).unwrap();
        let answers: Vec<Value> = (request["methodCalls"].as_array().unwrap().iter())
            .map(|call| {
                let method = call[0].as_str().unwrap();
                match ask(method, &call[1]) {
                    Ok(value) => json!([method, value, call[2]]),
                    Err(kind) => json!(["error", {"type": kind}, call[2]]),
                }
            })
            .collect();
        Ok(json!({"methodResponses": answers, "sessionState": "s1"}))
    } else if path == "/upload" {
        ask("upload", &json!({"size": length}))
    } else {
        ask("download", &json!({"path": path}))
    };
    let (status, body) = match answered {
        Ok(value) => match value["bytes"].as_array() {
            Some(bytes) => (
                "200",
                (bytes.iter()).map(|b| b.as_u64().unwrap() as u8).collect(),
            ),
            None => ("200", with_bad_bytes(value.to_string())),
        },
        Err(status) => (status, b"refused".to_vec()),
    };
    let head = format!(
        "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(&[head.into_bytes(), body].concat()).ok();
}

/// What stands for a byte that isn't UTF-8 in an answer.
pub const BAD_BYTE: &str = "<bad byte>";

fn with_bad_bytes(text: String) -> Vec<u8> {
    let parts: Vec<&[u8]> = text.split(BAD_BYTE).map(str::as_bytes).collect();
    parts.join(&0xff)
}
