use crate::blocklist::Blocklist;
use crate::config::Profile;
use crate::engine::packet::{self, Layout};
use crate::engine::stats::Stats;
use crate::engine::windivert::{WinDivertAddress, WinDivertHandle, WinDivertLib};
use crate::lang::t;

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
            stats.record(t("bölme", "split"), host);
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
                stats.record(t("sahte", "fake"), host);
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
    let (fake, fake_addr) = build_fake(wd, real_pkt, layout, addr, profile, seed);
    let _ = wd.send(handle, &fake, &fake_addr);
}

/// Sahte paketi ve onunla gönderilecek adresi hazırla.
///
/// Dönen adres kullanılmalı: yakalanan adreste checksum bayrakları kapalı
/// olabilir ve sürücü o durumda bozduğumuz checksum'ı gönderirken onarır.
fn build_fake(
    wd: &WinDivertLib,
    real_pkt: &[u8],
    layout: Layout,
    addr: &WinDivertAddress,
    profile: &Profile,
    seed: u64,
) -> (Vec<u8>, WinDivertAddress) {
    let mut fake = packet::create_fake(real_pkt, layout, seed);
    let mut fake_addr = *addr;

    if let Some(ttl) = profile.fake_ttl() {
        packet::set_hop_limit(&mut fake, layout, ttl);
        // TTL modunda checksum'ı doğru hesapla (paket geçerli ama yolda ölür)
        wd.calc_checksums(&mut fake, &mut fake_addr);
    } else if profile.uses_wrong_checksum() {
        // Önce doğru checksum hesapla, sonra boz
        wd.calc_checksums(&mut fake, &mut fake_addr);
        packet::corrupt_checksum(&mut fake, layout);
    }

    (fake, fake_addr)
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Yöntem 2: sürücü checksum'ı onarmamalı, yalnızca TCP'ninki bozuk olmalı.
    #[test]
    fn bozuk_checksum_surucuye_gecerli_bayrakla_gider() {
        let wd = WinDivertLib::load_from("windivert/WinDivert.dll".as_ref())
            .expect("windivert/ altindaki DLL yuklenmeli");

        let mut v4 = vec![0u8; 40];
        v4[0] = 0x45;
        v4[3] = 44;
        v4[8] = 64;
        v4[9] = 6;
        v4[32] = 0x50;
        v4.extend_from_slice(b"veri");

        let mut v6 = vec![0u8; 60];
        v6[0] = 0x60;
        v6[5] = 24;
        v6[6] = 6;
        v6[7] = 64;
        v6[52] = 0x50;
        v6.extend_from_slice(b"veri");

        for pkt in [v4, v6] {
            let layout = packet::validate_tcp(&pkt).unwrap();
            // Checksum offload: yakalanan adreste bayraklar kapali
            let addr = WinDivertAddress::new();
            let (fake, fake_addr) = build_fake(&wd, &pkt, layout, &addr, &Profile::SplitOnly, 1);

            let flags = u32::from_le_bytes(fake_addr.data[8..12].try_into().unwrap());
            assert_ne!(flags & (1 << 22), 0, "TCPChecksum bayragi acik olmali");

            let mut correct = fake.clone();
            wd.calc_checksums(&mut correct, &mut WinDivertAddress::new());
            let tcp_sum = layout.ip_hdr + 16;
            assert_ne!(fake[tcp_sum..tcp_sum + 2], correct[tcp_sum..tcp_sum + 2]);
            correct[tcp_sum..tcp_sum + 2].copy_from_slice(&fake[tcp_sum..tcp_sum + 2]);
            assert_eq!(
                fake, correct,
                "TCP checksum disinda her sey gecerli kalmali"
            );
        }
    }
}
