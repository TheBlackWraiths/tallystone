//! Peer-to-peer links for the standalone server.
//!
//! The same tunnel the app uses when you host from it: an iroh endpoint
//! (encrypted QUIC with NAT hole punching and a relay fallback) that forwards
//! every incoming stream to the local HTTP server. Members join with a
//! `tallystone://<id>/join/<code>` link and need no port forwarding.

use iroh::{endpoint::presets, Endpoint, SecretKey};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpStream;

/// Must match the app's tunnel protocol.
const ALPN: &[u8] = b"tallystone/tunnel/1";
/// Streams one peer may have open at once. An app uses a handful (sync, long-poll,
/// file transfers); this leaves plenty of room.
const MAX_STREAMS_PER_PEER: usize = 64;

pub fn key_file(data_dir: &Path) -> PathBuf {
    data_dir.join("peer.key")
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

/// The community's peer id, without starting networking (for `invite`).
/// The key is created on first use so the id stays the same from then on.
pub fn id(data_dir: &Path) -> Option<String> {
    load_or_create_key(&key_file(data_dir)).ok().map(|k| k.public().to_string())
}

pub struct Peer {
    pub id: String,
    rt: tokio::runtime::Runtime,
    ep: Endpoint,
}

impl Peer {
    /// Wait until the endpoint has reached the relay network, so the link
    /// works from anywhere. Returns false on timeout.
    pub fn wait_online(&self, timeout: Duration) -> bool {
        (self.online_checker())(timeout)
    }

    /// Same as `wait_online`, but usable from another thread.
    pub fn online_checker(&self) -> impl FnOnce(Duration) -> bool + Send + 'static {
        let (handle, ep) = (self.rt.handle().clone(), self.ep.clone());
        move |timeout| handle.block_on(async move { tokio::time::timeout(timeout, ep.online()).await.is_ok() })
    }

    /// Stop accepting peers (before a restart, so the next run can bind the same id).
    pub fn close(self) {
        let ep = self.ep.clone();
        self.rt.block_on(async move { ep.close().await });
        self.rt.shutdown_timeout(Duration::from_secs(2));
    }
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

/// Start accepting peers and forward them to the local server at `forward`.
pub fn start(data_dir: &Path, forward: SocketAddr) -> Result<Peer, String> {
    let key = load_or_create_key(&key_file(data_dir))?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|e| e.to_string())?;
    let ep = rt.block_on(async {
        Endpoint::builder(presets::N0)
            .secret_key(key)
            .alpns(vec![ALPN.to_vec()])
            .bind()
            .await
            .map_err(|e| format!("Could not start peer-to-peer links: {e}"))
    })?;
    let id = ep.id().to_string();
    let accept = ep.clone();
    rt.spawn(async move {
        while let Some(incoming) = accept.accept().await {
            tokio::spawn(async move {
                let Ok(conn) = incoming.await else { return };
                // Each stream is a connection to the local server: one peer can't open
                // more than its share of them.
                let open = Arc::new(AtomicUsize::new(0));
                while let Ok((send, recv)) = conn.accept_bi().await {
                    if open.fetch_add(1, Ordering::SeqCst) >= MAX_STREAMS_PER_PEER {
                        open.fetch_sub(1, Ordering::SeqCst);
                        drop((send, recv)); // refused: the app retries later
                        continue;
                    }
                    let open = open.clone();
                    tokio::spawn(async move {
                        if let Ok(tcp) = TcpStream::connect(forward).await {
                            pipe(tcp, send, recv).await;
                        }
                        open.fetch_sub(1, Ordering::SeqCst);
                    });
                }
            });
        }
    });
    Ok(Peer { id, rt, ep })
}

/// The server id in a tallystone:// link, or the id itself.
pub fn id_from(target: &str) -> Result<iroh::EndpointId, String> {
    let t = target.trim();
    let t = t.strip_prefix("tallystone://").unwrap_or(t);
    let id = t.split(['/', '?', '#']).next().unwrap_or("");
    id.parse().map_err(|_| format!("\"{target}\" isn't a tallystone:// link or server id"))
}

/// A connection to one server, made when first needed and again after it drops
/// (the server restarted, or the network changed).
pub struct Dialer {
    peer: iroh::EndpointId,
    ep: Endpoint,
    conn: tokio::sync::Mutex<Option<iroh::endpoint::Connection>>,
}

impl Dialer {
    pub async fn new(peer: iroh::EndpointId) -> Result<Self, String> {
        let ep = Endpoint::bind(presets::N0).await.map_err(|e| format!("Couldn't start peer-to-peer networking: {e}"))?;
        Ok(Dialer { peer, ep, conn: Default::default() })
    }

    async fn connection(&self) -> Option<iroh::endpoint::Connection> {
        let mut guard = self.conn.lock().await;
        if !guard.as_ref().is_some_and(|c| c.close_reason().is_none()) {
            *guard = tokio::time::timeout(Duration::from_secs(20), self.ep.connect(self.peer, ALPN)).await.ok().and_then(|r| r.ok());
        }
        guard.clone()
    }

    /// A stream to the server's HTTP port.
    pub async fn open(&self) -> Option<(iroh::endpoint::SendStream, iroh::endpoint::RecvStream)> {
        // A stream only fails to open when the connection is gone: dial again, once.
        for _ in 0..2 {
            if let Ok(streams) = self.connection().await?.open_bi().await {
                return Some(streams);
            }
        }
        None
    }

    pub async fn close(&self) {
        self.ep.close().await;
    }
}

/// Serve `listen` on this computer and send everything to the server `peer`, over
/// the same encrypted peer-to-peer connection as tallystone:// links. Neither side
/// needs port forwarding. Runs until the program is stopped.
pub fn connect(peer: iroh::EndpointId, listen: SocketAddr, ready: impl FnOnce(SocketAddr) + Send + 'static) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().map_err(|e| e.to_string())?;
    rt.block_on(async move {
        let listener = tokio::net::TcpListener::bind(listen).await.map_err(|e| format!("Couldn't use {listen}: {e}. Pick another with --port."))?;
        let addr = listener.local_addr().map_err(|e| e.to_string())?;
        let server = Arc::new(Dialer::new(peer).await?);
        // Connect once up front, so a wrong id or an offline server shows at once.
        server.connection().await.ok_or("Couldn't reach that server. Check the id, and that the server is running with peer-to-peer links on.")?;
        ready(addr);
        loop {
            let (tcp, _) = listener.accept().await.map_err(|e| e.to_string())?;
            let server = server.clone();
            tokio::spawn(async move {
                if let Some((send, recv)) = server.open().await {
                    pipe(tcp, send, recv).await;
                }
            });
        }
    })
}
