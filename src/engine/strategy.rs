use crate::blocklist::Blocklist;
use crate::config::Profile;
use crate::engine::packet::{self, Layout};
use crate::engine::stats::Stats;
use crate::engine::windivert::{WinDivertAddress, WinDivertHandle, WinDivertLib};

/// Yakalanan TCP veri paketini profile göre işle ve gönder.
pub fn process_packet(
    wd: &WinDivertLib,
    handle: WinDivertHandle,
    buf: &[u8],
    addr: &WinDivertAddress,
    profile: &Profile,
    stats: &Stats,
    blocklist: &Blocklist,
) {
    Stats::bump(&stats.packets);

    // Bozuk paketler ve IPv6 uzantı başlığı taşıyan paketler olduğu gibi geçer.
    let layout = match packet::validate_tcp(buf) {
        Some(l) => l,
        None => {
            let _ = wd.send(handle, buf, addr);
            return;
        }
    };

    let payload = &buf[layout.payload_offset()..];
    if payload.is_empty() {
        let _ = wd.send(handle, buf, addr);
        return;
    }

    // Sadece TLS ClientHello veya HTTP isteklerini işle
    let is_tls = packet::is_tls_client_hello(payload);
    let is_http = packet::is_http_request(payload);

    if !is_tls && !is_http {
        let _ = wd.send(handle, buf, addr);
        return;
    }

    if is_tls {
        Stats::bump(&stats.tls);
    } else {
        Stats::bump(&stats.http);
    }

    if layout.is_v6() {
        Stats::bump(&stats.v6);
    }

    let host = packet::extract_host(payload);

    // Liste doluysa yalnızca eşleşen adlara dokun. Host çıkarılamadıysa
    // eşleştiremeyiz, dolayısıyla paket olduğu gibi geçer.
    if !blocklist.is_empty() {
        let allowed = host.as_deref().is_some_and(|h| blocklist.matches(h));
        if !allowed {
            Stats::bump(&stats.skipped);
            let _ = wd.send(handle, buf, addr);
            return;
        }
    }

    // Bölme noktası host adının ortası: böylece hiçbir segment adın
    // tamamını taşımaz ve yeniden birleştirme yapmayan DPI eşleştiremez.
    let split_pos = if profile.uses_split() {
        let found = if is_tls {
            packet::sni_range(payload)
        } else {
            packet::host_header_range(payload)
        };
        found
            .map(|(start, len)| start + len / 2)
            .unwrap_or(profile.split_position())
    } else {
        0
    };

    let should_split = profile.uses_split() && split_pos > 0 && split_pos < payload.len();

    let seed = packet::tcp_seq(buf, layout.ip_hdr) as u64;

    if should_split {
        Stats::bump(&stats.split);
        if let Some(host) = host {
            stats.record("bolme", host);
        }

        let (pkt1, pkt2) = packet::split_segment(buf, layout, split_pos);

        // İlk segment: önce sahte paket (varsa), sonra gerçek
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, &pkt1, layout, addr, profile, seed);
        }
        send_with_checksums(wd, handle, pkt1, addr);

        // İkinci segment
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, &pkt2, layout, addr, profile, seed ^ 1);
        }
        send_with_checksums(wd, handle, pkt2, addr);
    } else {
        // Bölme yok, ama sahte paket olabilir
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, buf, layout, addr, profile, seed);
            if let Some(host) = host {
                stats.record("sahte", host);
            }
        }
        let _ = wd.send(handle, buf, addr);
    }
}

/// Sahte paket oluşturup gönder
fn send_fake(
    wd: &WinDivertLib,
    handle: WinDivertHandle,
    real_pkt: &[u8],
    layout: Layout,
    addr: &WinDivertAddress,
    profile: &Profile,
    seed: u64,
) {
    let mut fake = packet::create_fake(real_pkt, layout, seed);

    if let Some(ttl) = profile.fake_ttl() {
        packet::set_hop_limit(&mut fake, layout, ttl);
        // TTL modunda checksum'ı doğru hesapla (paket geçerli ama yolda ölür)
        let mut fake_addr = *addr;
        wd.calc_checksums(&mut fake, &mut fake_addr);
    } else if profile.uses_wrong_checksum() {
        // Önce doğru checksum hesapla, sonra boz
        let mut fake_addr = *addr;
        wd.calc_checksums(&mut fake, &mut fake_addr);
        packet::corrupt_checksum(&mut fake, layout);
    }

    let _ = wd.send(handle, &fake, addr);
}

/// Checksum'ları hesaplayıp paketi gönder
fn send_with_checksums(
    wd: &WinDivertLib,
    handle: WinDivertHandle,
    mut pkt: Vec<u8>,
    addr: &WinDivertAddress,
) {
    let mut send_addr = *addr;
    wd.calc_checksums(&mut pkt, &mut send_addr);
    let _ = wd.send(handle, &pkt, &send_addr);
}
