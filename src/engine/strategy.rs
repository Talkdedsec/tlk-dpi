use crate::config::Profile;
use crate::engine::packet;
use crate::engine::stats::Stats;
use crate::engine::windivert::{WinDivertAddress, WinDivertHandle, WinDivertLib};

/// Yakalanan TCP veri paketini profile'a gÃ¶re iÅŸle ve gÃ¶nder.
pub fn process_packet(
    wd: &WinDivertLib,
    handle: WinDivertHandle,
    buf: &[u8],
    addr: &WinDivertAddress,
    profile: &Profile,
    stats: &Stats,
) {
    Stats::bump(&stats.packets);

    // IPv6 ve bozuk paketlere dokunma â€” baÅŸlÄ±k ofsetleri geÃ§ersiz olur.
    let (ip_h, tcp_h) = match packet::validate_ipv4_tcp(buf) {
        Some(v) => v,
        None => {
            let _ = wd.send(handle, buf, addr);
            return;
        }
    };

    let payload = &buf[ip_h + tcp_h..];
    if payload.is_empty() {
        let _ = wd.send(handle, buf, addr);
        return;
    }

    // Sadece TLS ClientHello veya HTTP isteklerini iÅŸle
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

    // BÃ¶lme noktasÄ± host adÄ±nÄ±n ortasÄ±: bÃ¶ylece hiÃ§bir segment adÄ±n
    // tamamÄ±nÄ± taÅŸÄ±maz ve yeniden birleÅŸtirme yapmayan DPI eÅŸleÅŸtiremez.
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

    let seed = packet::tcp_seq(buf, ip_h) as u64;

    if should_split {
        Stats::bump(&stats.split);
        if let Some(host) = packet::extract_host(payload) {
            stats.record("bolme", host);
        }

        let (pkt1, pkt2) = packet::split_segment(buf, ip_h, tcp_h, split_pos);

        // Ä°lk segment: Ã¶nce sahte paket (varsa), sonra gerÃ§ek
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, &pkt1, (ip_h, tcp_h), addr, profile, seed);
        }
        send_with_checksums(wd, handle, pkt1, addr);

        // Ä°kinci segment
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, &pkt2, (ip_h, tcp_h), addr, profile, seed ^ 1);
        }
        send_with_checksums(wd, handle, pkt2, addr);
    } else {
        // BÃ¶lme yok, ama sahte paket olabilir
        if profile.uses_fake_packet() {
            Stats::bump(&stats.fake);
            send_fake(wd, handle, buf, (ip_h, tcp_h), addr, profile, seed);
            if let Some(host) = packet::extract_host(payload) {
                stats.record("sahte", host);
            }
        }
        let _ = wd.send(handle, buf, addr);
    }
}

/// Sahte paket oluÅŸturup gÃ¶nder
fn send_fake(
    wd: &WinDivertLib,
    handle: WinDivertHandle,
    real_pkt: &[u8],
    hdr: (usize, usize),
    addr: &WinDivertAddress,
    profile: &Profile,
    seed: u64,
) {
    let (ip_h, tcp_h) = hdr;
    let mut fake = packet::create_fake(real_pkt, ip_h, tcp_h, seed);

    if let Some(ttl) = profile.fake_ttl() {
        packet::set_ip_ttl(&mut fake, ttl);
        // TTL modunda checksum'Ä± doÄŸru hesapla (paket geÃ§erli ama yolda Ã¶lÃ¼r)
        let mut fake_addr = *addr;
        wd.calc_checksums(&mut fake, &mut fake_addr);
    } else if profile.uses_wrong_checksum() {
        // Ã–nce doÄŸru checksum hesapla, sonra boz
        let mut fake_addr = *addr;
        wd.calc_checksums(&mut fake, &mut fake_addr);
        packet::corrupt_ip_checksum(&mut fake);
    }

    let _ = wd.send(handle, &fake, addr);
}

/// Checksum'larÄ± hesaplayÄ±p paketi gÃ¶nder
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
