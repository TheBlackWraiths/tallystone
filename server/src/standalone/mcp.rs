//! `tallystone-server mcp`: lets an AI app on this computer use a community's boards.
//!
//! The AI app starts this program and talks MCP with it, one JSON message per line on
//! stdin and stdout. Each message goes to the server's MCP address over the same
//! encrypted peer-to-peer connection as tallystone:// links, so neither side needs
//! port forwarding, and no port is opened on this computer.
//!
//! Only MCP messages may go to stdout.

use super::peer::Dialer;
use serde_json::{json, Value};
use std::io::{BufRead, Write};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncReadExt;

/// Longest answer read from the server.
const MAX_ANSWER: u64 = 64 * 1024 * 1024;
/// Time for a whole request, connecting included.
const TIMEOUT: Duration = Duration::from_secs(50);

/// Runs until the AI app closes stdin.
pub fn run(peer: iroh::EndpointId, key: &str) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e| e.to_string())?;
    let (tx, mut rx) = tokio::sync::mpsc::channel::<String>(16);
    // Reading stdin blocks, so it gets a thread of its own.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            let Ok(line) = line else { break };
            if !line.trim().is_empty() && tx.blocking_send(line).is_err() {
                break;
            }
        }
    });
    rt.block_on(async move {
        let server = Arc::new(Dialer::new(peer).await?);
        let key: Arc<str> = key.into();
        let mut running = tokio::task::JoinSet::new();
        while let Some(line) = rx.recv().await {
            while running.try_join_next().is_some() {}
            let (server, key) = (server.clone(), key.clone());
            // Side by side, so a slow request doesn't hold up the others.
            running.spawn(async move {
                if let Some(answer) = answer(&server, &key, &line).await {
                    let mut out = std::io::stdout().lock();
                    let _ = writeln!(out, "{answer}").and_then(|_| out.flush());
                }
            });
        }
        while running.join_next().await.is_some() {}
        server.close().await;
        Ok(())
    })
}

async fn answer(server: &Dialer, key: &str, line: &str) -> Option<Value> {
    let fail = |id: &Value, code: i64, message: &str| Some(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }));
    let Ok(msg) = serde_json::from_str::<Value>(line) else { return fail(&Value::Null, -32700, "Invalid JSON") };
    if msg.is_object() && msg.get("id").is_none() {
        return None; // notifications need no answer, and the server has no use for them
    }
    // The server hands out no id of its own, so a refused message is answered under its own.
    let id = &msg["id"];
    match tokio::time::timeout(TIMEOUT, send(server, key, &msg.to_string())).await {
        Ok(Ok(v)) => Some(v),
        Ok(Err(e)) => fail(id, -32000, &e),
        Err(_) => fail(id, -32000, "The Tallystone server took too long to answer"),
    }
}

async fn send(server: &Dialer, key: &str, body: &str) -> Result<Value, String> {
    let (mut tx, rx) = server.open().await.ok_or("Couldn't reach the Tallystone server. Check the id, and that the server is running with peer-to-peer links on.")?;
    let lost = "The connection to the Tallystone server was lost. The request may or may not have gone through.";
    let head = format!(
        "POST /api/ext/v1/mcp HTTP/1.0\r\nHost: tallystone\r\nAuthorization: Bearer {key}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    tx.write_all(head.as_bytes()).await.map_err(|_| lost)?;
    tx.write_all(body.as_bytes()).await.map_err(|_| lost)?;
    // The server closes the connection after its answer (HTTP/1.0).
    let mut out = Vec::new();
    rx.take(MAX_ANSWER).read_to_end(&mut out).await.map_err(|_| lost)?;
    let _ = tx.finish();
    parse_answer(&out).ok_or(lost)?
}

/// The MCP message in an HTTP answer, or what went wrong. None if it was cut off.
fn parse_answer(raw: &[u8]) -> Option<Result<Value, String>> {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n")?;
    let head = std::str::from_utf8(&raw[..split]).ok()?;
    let body = &raw[split + 4..];
    let length = head.lines().filter_map(|l| l.split_once(':')).find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.trim().parse::<usize>().ok());
    if length.is_some_and(|n| n != body.len()) {
        return None;
    }
    let status: u16 = head.split_whitespace().nth(1)?.parse().ok()?;
    let v: Value = serde_json::from_slice(body).unwrap_or(Value::Null);
    Some(if v["jsonrpc"] == "2.0" {
        Ok(v)
    } else if status == 404 {
        Err("This Tallystone server is too old for AI apps. Update it, then try again.".into())
    } else {
        Err(v["error"].as_str().map(String::from).unwrap_or_else(|| format!("The Tallystone server answered with error {status}")))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_are_read_or_explained() {
        let http = |status: &str, body: &str| format!("HTTP/1.0 {status}\r\ncontent-length: {}\r\n\r\n{body}", body.len());
        let ok = parse_answer(http("200 OK", r#"{"jsonrpc":"2.0","id":1,"result":{}}"#).as_bytes());
        assert_eq!(ok.unwrap().unwrap()["id"], 1);
        // Protocol errors are passed on as they are; the API's own become a message.
        assert!(parse_answer(http("400 Bad Request", r#"{"jsonrpc":"2.0","id":1,"error":{"code":-32022}}"#).as_bytes()).unwrap().is_ok());
        assert_eq!(parse_answer(http("401 Unauthorized", r#"{"error":"Bad key"}"#).as_bytes()).unwrap().unwrap_err(), "Bad key");
        assert!(parse_answer(http("404 Not Found", r#"{"error":"Unknown"}"#).as_bytes()).unwrap().unwrap_err().contains("too old"));
        // Cut off halfway.
        assert!(parse_answer(b"HTTP/1.0 200 OK\r\nContent-Length: 50\r\n\r\n{").is_none());
        assert!(parse_answer(b"").is_none());
    }
}
