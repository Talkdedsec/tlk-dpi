use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::config::DnsConfig;
use crate::engine::packet;
use crate::engine::stats::Stats;
use crate::engine::windivert::{RecvError, SafeHandle, WinDivertAddress, WinDivertLib};

const PENDING_TTL: Duration = Duration::from_secs(30);
const PENDING_MAX: usize = 4096;

/// Giden sorguları istemci kaynak portuna göre hatırlar; yanıt dönünce
/// hangi DNS sunucusunun taklit edilmesi gerektiğini bu tablodan bulur.
/// Sistemde birden fazla DNS sunucusu tanımlıysa tek bir adresi
/// hatırlamak yanıtların yanlış kaynakla yazılmasına yol açar.
struct Pending {
    map: HashMap<u16, ([u8; 4], Instant)>,
}

impl Pending {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
        }
    }

    fn remember(&mut self, client_port: u16, server: [u8; 4]) {
        if self.map.len() >= PENDING_MAX {
            self.prune();
        }
        self.map.insert(client_port, (server, Instant::now()));
    }

    fn lookup(&self, client_port: u16) -> Option<[u8; 4]> {
        self.map.get(&client_port).map(|(ip, _)| *ip)
    }

    fn prune(&mut self) {
        let now = Instant::now();
        self.map
            .retain(|_, (_, seen)| now.duration_since(*seen) < PENDING_TTL);
        // Hepsi tazeyse yine de yer açmak gerekir.
        if self.map.len() >= PENDING_MAX {
            self.map.clear();
        }
    }
}

/// DNS yönlendirme döngüsü (ayrı thread'de çalışır).
/// Giden DNS sorgularını (port 53) alternatif DNS sunucusuna yönlendirir.
/// Gelen yanıtları orijinal kaynak adresiyle geri gönderir.
pub fn dns_redirect_loop(
    wd: &WinDivertLib,
    safe_handle: SafeHandle,
    dns_cfg: &DnsConfig,
    running: &Arc<AtomicBool>,
    stats: &Stats,
) {
    let handle = safe_handle.0;
    let mut buf = vec![0u8; 65535];
    let mut addr = WinDivertAddress::new();
    let mut pending = Pending::new();

    while running.load(Ordering::Relaxed) {
        let len = match wd.recv(handle, &mut buf, &mut addr) {
            Ok(len) => len,
            Err(RecvError::Shutdown) => break,
            Err(RecvError::Failed(_)) => {
                if !running.load(Ordering::Relaxed) {
                    break;
                }
                std::thread::sleep(Duration::from_millis(10));
                continue;
            }
        };

        let outbound = addr.outbound();
        let pkt = &mut buf[..len];

        let ip_h = match packet::validate_ipv4_udp(pkt) {
            Some(h) => h,
            None => {
                let _ = wd.send(handle, pkt, &addr);
                continue;
            }
        };

        if outbound {
            // Giden DNS sorgusu (port 53 → alternatif DNS'e yönlendir)
            if packet::udp_dst_port(pkt, ip_h) != 53 {
                let _ = wd.send(handle, pkt, &addr);
                continue;
            }

            let client_port = packet::udp_src_port(pkt, ip_h);
            pending.remember(client_port, packet::ip_dst(pkt));

            packet::set_ip_dst(pkt, dns_cfg.addr);
            packet::set_udp_dst_port(pkt, ip_h, dns_cfg.port);

            let mut send_addr = addr;
            wd.calc_checksums(pkt, &mut send_addr);
            let _ = wd.send(handle, pkt, &send_addr);
            Stats::bump(&stats.dns);
        } else {
            // Gelen yanıt (alternatif DNS'ten) — kaynağı orijinal sunucu gibi göster
            let from_alt = packet::udp_src_port(pkt, ip_h) == dns_cfg.port
                && packet::ip_src(pkt) == dns_cfg.addr;

            if !from_alt {
                let _ = wd.send(handle, pkt, &addr);
                continue;
            }

            let client_port = packet::udp_dst_port(pkt, ip_h);
            match pending.lookup(client_port) {
                Some(orig) => {
                    packet::set_ip_src(pkt, orig);
                    packet::set_udp_src_port(pkt, ip_h, 53);

                    let mut send_addr = addr;
                    wd.calc_checksums(pkt, &mut send_addr);
                    let _ = wd.send(handle, pkt, &send_addr);
                }
                None => {
                    let _ = wd.send(handle, pkt, &addr);
                }
            }
        }
    }
}
