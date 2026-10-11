use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::engine::packet;
use crate::engine::stats::Stats;
use crate::engine::windivert::{RecvError, SafeHandle, WinDivertAddress, WinDivertLib};

/// QUIC el sıkışmalarını engelleme döngüsü (ayrı thread'de çalışır).
///
/// Tarayıcılar HTTP/3'ü UDP 443 üzerinden kurar ve bu trafiğe TCP tabanlı
/// bölme/sahte paket yöntemleri uygulanamaz — QUIC'in ClientHello'su
/// şifrelidir. Initial paketini düşürmek tarayıcıyı TCP/TLS'e düşürür,
/// böylece mevcut yöntemler devreye girer.
///
/// Yalnızca Initial düşürülür: kurulmuş bağlantıların kısa başlıklı
/// paketlerine dokunulmaz, dolayısıyla QUIC kullanan diğer akışlar kesilmez.
pub fn quic_block_loop(
    wd: &WinDivertLib,
    safe_handle: SafeHandle,
    running: &Arc<AtomicBool>,
    stats: &Stats,
) {
    let handle = safe_handle.0;
    let mut buf = vec![0u8; 65535];
    let mut addr = WinDivertAddress::new();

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

        let pkt = &buf[..len];
        let layout = match packet::validate_udp(pkt) {
            Some(l) => l,
            None => {
                let _ = wd.send(handle, pkt, &addr);
                continue;
            }
        };

        // Paketi yeniden enjekte etmemek onu düşürmek demektir.
        if packet::is_quic_initial(&pkt[layout.payload_offset()..]) {
            Stats::bump(&stats.quic);
        } else {
            let _ = wd.send(handle, pkt, &addr);
        }
    }
}
