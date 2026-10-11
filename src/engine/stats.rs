use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

const MAX_EVENTS: usize = 6;

/// Motor sayaçları. Motor thread'leri yazar, arayüz thread'i okur.
pub struct Stats {
    pub packets: AtomicU64,
    pub tls: AtomicU64,
    pub http: AtomicU64,
    pub split: AtomicU64,
    pub fake: AtomicU64,
    pub dns: AtomicU64,
    pub quic: AtomicU64,
    /// IPv6 üzerinden işlenen istekler
    pub v6: AtomicU64,
    /// Listede olmadığı için dokunulmadan geçen istekler
    pub skipped: AtomicU64,
    events: Mutex<VecDeque<(&'static str, String)>>,
}

impl Stats {
    pub fn new() -> Self {
        Self {
            packets: AtomicU64::new(0),
            tls: AtomicU64::new(0),
            http: AtomicU64::new(0),
            split: AtomicU64::new(0),
            fake: AtomicU64::new(0),
            dns: AtomicU64::new(0),
            quic: AtomicU64::new(0),
            v6: AtomicU64::new(0),
            skipped: AtomicU64::new(0),
            events: Mutex::new(VecDeque::with_capacity(MAX_EVENTS)),
        }
    }

    pub fn get(&self, counter: &AtomicU64) -> u64 {
        counter.load(Ordering::Relaxed)
    }

    pub fn bump(counter: &AtomicU64) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    pub fn record(&self, kind: &'static str, host: String) {
        if let Ok(mut q) = self.events.lock() {
            if q.len() == MAX_EVENTS {
                q.pop_front();
            }
            q.push_back((kind, host));
        }
    }

    pub fn recent(&self) -> Vec<(&'static str, String)> {
        self.events
            .lock()
            .map(|q| q.iter().cloned().collect())
            .unwrap_or_default()
    }
}
