//! Public community hosting without port forwarding.
//!
//! The host runs an iroh endpoint (encrypted QUIC with NAT hole punching and a
//! relay fallback) that forwards each incoming stream to the local community
//! server. Members dial the host by its public key and get a local port that
//! tunnels HTTP to it, so the regular sync client works unchanged.

use iroh::{endpoint::presets, endpoint::Connection, Endpoint, EndpointId, SecretKey};
use std::net::SocketAddr;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::{TcpListener, TcpStream};

const ALPN: &[u8] = b"tallystone/tunnel/1";

static HOST: Mutex<Option<Endpoint>> = Mutex::new(None);
/// One local tunnel per community you joined by a tallystone:// link.
static CLIENTS: Mutex<Vec<ClientTunnel>> = Mutex::new(Vec::new());
/// Shared client endpoint (one is enough for any number of peers).
static CLIENT_EP: tokio::sync::Mutex<Option<Endpoint>> = tokio::sync::Mutex::const_new(None);

struct ClientTunnel {
    peer: EndpointId,
    port: u16,
    task: tauri::async_runtime::JoinHandle<()>,
}

fn load_or_create_key(path: &Path) -> Result<SecretKey, String> {
    if let Ok(text) = std::fs::read_to_string(path) {
        if let Ok(k) = text.trim().parse::<SecretKey>() {
            return Ok(k);
        }
    }
    let key = SecretKey::generate();
    let hex: String = key.to_bytes().iter().map(|b| format!("{b:02x}")).collect();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(path, hex).map_err(|e| e.to_string())?;
    Ok(key)
}

async fn pipe(mut tcp: TcpStream, mut send: iroh::endpoint::SendStream, mut recv: iroh::endpoint::RecvStream) {
    let (mut r, mut w) = tcp.split();
    let up = async {
        let _ = tokio::io::copy(&mut r, &mut send).await;
        let _ = send.finish();
    };
    let down = async {
        let _ = tokio::io::copy(&mut recv, &mut w).await;
        let _ = w.shutdown().await;
    };
    tokio::join!(up, down);
}

/// Start accepting peers and forwarding them to `forward` (the local server).
/// The key file keeps the host's id stable, so invite links survive restarts.
pub async fn host_start(key_file: &Path, forward: SocketAddr) -> Result<String, String> {
    if let Some(ep) = HOST.lock().map_err(|_| "busy")?.as_ref() {
        return Ok(ep.id().to_string());
    }
    let key = load_or_create_key(key_file)?;
    let ep = Endpoint::builder(presets::N0)
        .secret_key(key)
        .alpns(vec![ALPN.to_vec()])
        .bind()
        .await
        .map_err(|e| format!("Could not start public hosting: {e}"))?;
    let id = ep.id().to_string();
    let accept = ep.clone();
    tauri::async_runtime::spawn(async move {
        while let Some(incoming) = accept.accept().await {
            tauri::async_runtime::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                while let Ok((send, recv)) = conn.accept_bi().await {
                    tauri::async_runtime::spawn(async move {
                        if let Ok(tcp) = TcpStream::connect(forward).await {
                            pipe(tcp, send, recv).await;
                        }
                    });
                }
            });
        }
    });
    *HOST.lock().map_err(|_| "busy")? = Some(ep);
    Ok(id)
}

pub fn host_id() -> Option<String> {
    HOST.lock().ok()?.as_ref().map(|e| e.id().to_string())
}

pub async fn host_stop() {
    let ep = HOST.lock().ok().and_then(|mut h| h.take());
    if let Some(ep) = ep {
        ep.close().await;
    }
}

/// Whether the host endpoint has reached the relay network (reachable from anywhere).
pub async fn host_online(timeout: Duration) -> bool {
    let ep = HOST.lock().ok().and_then(|h| h.clone());
    match ep {
        Some(ep) => tokio::time::timeout(timeout, ep.online()).await.is_ok(),
        None => false,
    }
}

async fn dial(ep: &Endpoint, peer: EndpointId) -> Option<Connection> {
    tokio::time::timeout(Duration::from_secs(15), ep.connect(peer, ALPN)).await.ok()?.ok()
}

/// Open a local port that tunnels to `peer`. Reconnects on demand if the host
/// goes offline and comes back. Uses `preferred` when it's free, so the address
/// stays the same between runs (tools may be set up with it). Returns the port.
pub async fn client_start(peer: &str, preferred: Option<u16>) -> Result<u16, String> {
    let peer: EndpointId = peer.trim().parse().map_err(|_| "This invite has an invalid community id".to_string())?;
    if let Some(t) = CLIENTS.lock().map_err(|_| "busy")?.iter().find(|t| t.peer == peer) {
        return Ok(t.port);
    }
    let ep = {
        let mut guard = CLIENT_EP.lock().await;
        match guard.as_ref() {
            Some(ep) => ep.clone(),
            None => {
                let ep = Endpoint::bind(presets::N0).await.map_err(|e| format!("Could not start networking: {e}"))?;
                *guard = Some(ep.clone());
                ep
            }
        }
    };
    let listener = match preferred {
        Some(p) => match TcpListener::bind(("127.0.0.1", p)).await {
            Ok(l) => l,
            Err(_) => TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?,
        },
        None => TcpListener::bind("127.0.0.1:0").await.map_err(|e| e.to_string())?,
    };
    let port = listener.local_addr().map_err(|e| e.to_string())?.port();
    let conn: std::sync::Arc<tokio::sync::Mutex<Option<Connection>>> = Default::default();
    let task = tauri::async_runtime::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (ep, conn) = (ep.clone(), conn.clone());
            tauri::async_runtime::spawn(async move {
                let c = {
                    let mut guard = conn.lock().await;
                    let alive = guard.as_ref().is_some_and(|c| c.close_reason().is_none());
                    if !alive {
                        *guard = dial(&ep, peer).await;
                    }
                    guard.clone()
                };
                let Some(c) = c else { return }; // dropping tcp makes the HTTP request fail fast
                match c.open_bi().await {
                    Ok((send, recv)) => pipe(tcp, send, recv).await,
                    Err(_) => {
                        conn.lock().await.take();
                    }
                }
            });
        }
    });
    let mut list = CLIENTS.lock().map_err(|_| "busy")?;
    if let Some(t) = list.iter().find(|t| t.peer == peer) {
        // Another call won the race; keep its tunnel.
        task.abort();
        return Ok(t.port);
    }
    list.push(ClientTunnel { peer, port, task });
    Ok(port)
}

/// Close the tunnel to one community.
pub fn client_stop(peer: &str) {
    let Ok(peer) = peer.trim().parse::<EndpointId>() else { return };
    if let Ok(mut list) = CLIENTS.lock() {
        list.retain(|t| {
            if t.peer == peer {
                t.task.abort();
                false
            } else {
                true
            }
        });
    }
}
