//! Patched in: ends requests that arrive too slowly, so they can't hold a thread for hours.
use std::io::{Error, ErrorKind, Read, Result};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Slow starts are fine; after this the average speed counts.
const GRACE: Duration = Duration::from_secs(30);
const MIN_BYTES_PER_SEC: u64 = 1024;

/// Shared between a request body and its `Request`.
pub(crate) struct Pace {
    /// Set when the body was given up on. What's left of it is still in the socket, so
    /// nothing more may be read from this connection.
    dead: Arc<AtomicBool>,
    deadline: Mutex<Option<Instant>>,
}

impl Pace {
    pub(crate) fn new(dead: Arc<AtomicBool>) -> Arc<Pace> {
        Arc::new(Pace { dead, deadline: Mutex::new(None) })
    }

    pub(crate) fn set_deadline(&self, at: Instant) {
        *self.deadline.lock().unwrap_or_else(|e| e.into_inner()) = Some(at);
    }
}

pub(crate) struct PacedReader<R> {
    inner: R,
    pace: Arc<Pace>,
    started: Option<Instant>,
    got: u64,
}

impl<R> PacedReader<R> {
    pub(crate) fn new(inner: R, pace: Arc<Pace>) -> Self {
        PacedReader { inner, pace, started: None, got: 0 }
    }
}

impl<R: Read> Read for PacedReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> Result<usize> {
        let late = || Error::new(ErrorKind::TimedOut, "The request took too long to arrive");
        if self.pace.dead.load(Ordering::SeqCst) {
            return Err(late());
        }
        let spent = self.started.get_or_insert_with(Instant::now).elapsed();
        let deadline = *self.pace.deadline.lock().unwrap_or_else(|e| e.into_inner());
        let crawling = spent > GRACE && self.got < spent.as_secs() * MIN_BYTES_PER_SEC;
        if crawling || deadline.map_or(false, |d| Instant::now() >= d) {
            self.pace.dead.store(true, Ordering::SeqCst);
            return Err(late());
        }
        match self.inner.read(buf) {
            Ok(n) => {
                self.got += n as u64;
                Ok(n)
            }
            Err(e) => {
                if e.kind() != ErrorKind::Interrupted {
                    self.pace.dead.store(true, Ordering::SeqCst);
                }
                Err(e)
            }
        }
    }
}
