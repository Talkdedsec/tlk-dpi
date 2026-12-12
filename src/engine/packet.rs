#![allow(dead_code)]
//! IP, TCP ve UDP paket başlıklarını okuma/yazma yardımcıları.
//! Tüm ağ alanları big-endian (network byte order).
//!
//! IPv4 ve IPv6 başlıkları üç önemli noktada ayrışır ve bu modül farkı
//! `Layout` arkasında saklar:
//!   - IPv6 başlığı sabit 40 bayttır, IPv4'te IHL alanından okunur
//!   - IPv6'nın uzunluk alanı başlığı *hariç* tutar, IPv4'ün Total Length'i dahil eder
//!   - IPv6'da başlık checksum'ı yoktur; hop limit de farklı ofsettedir
//!
//! Sabit ofsetli okuyucular sınır kontrolü yapmaz. Çağırmadan önce paketi
//! `validate_tcp` / `validate_udp` ile doğrula — WinDivert kısa ya da
//! beklenmedik paket teslim ettiğinde aksi halde panik oluşur.

const IPV4_MIN_HDR: usize = 20;
const IPV6_HDR: usize = 40;
const TCP_MIN_HDR: usize = 20;
const UDP_HDR: usize = 8;

const PROTO_TCP: u8 = 6;
const PROTO_UDP: u8 = 17;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IpVersion {
    V4,
    V6,
}

/// Doğrulanmış paketin başlık düzeni.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Layout {
    pub version: IpVersion,
    pub ip_hdr: usize,
    pub transport_hdr: usize,
}

impl Layout {
    pub fn payload_offset(&self) -> usize {
        self.ip_hdr + self.transport_hdr
    }

    pub fn is_v6(&self) -> bool {
        self.version == IpVersion::V6
    }
}

/// IPv4 başlık uzunluğu (IHL alanı × 4)
pub fn ip_header_len(pkt: &[u8]) -> usize {
    if pkt.is_empty() {
        return 0;
    }
    ((pkt[0] & 0x0F) as usize) * 4
}

/// Paket IPv4 mü ve IP başlığı tam mı?
pub fn is_ipv4(pkt: &[u8]) -> bool {
    if pkt.len() < IPV4_MIN_HDR || (pkt[0] >> 4) != 4 {
        return false;
    }
    let ip_h = ip_header_len(pkt);
    ip_h >= IPV4_MIN_HDR && ip_h <= pkt.len()
}

/// IP başlığını çöz: (sürüm, başlık uzunluğu, taşınan protokol).
///
/// IPv6 uzantı başlıkları (Next Header 6/17 dışında) desteklenmez; bu
/// paketler None döner ve çağıran onlara dokunmadan geçirir.
fn ip_header(pkt: &[u8]) -> Option<(IpVersion, usize, u8)> {
    match pkt.first()? >> 4 {
        4 => {
            if !is_ipv4(pkt) {
                return None;
            }
            Some((IpVersion::V4, ip_header_len(pkt), pkt[9]))
        }
        6 => {
            if pkt.len() < IPV6_HDR {
                return None;
            }
            Some((IpVersion::V6, IPV6_HDR, pkt[6]))
        }
        _ => None,
    }
}

/// TCP paketini doğrula (IPv4 veya IPv6).
pub fn validate_tcp(pkt: &[u8]) -> Option<Layout> {
    let (version, ip_hdr, proto) = ip_header(pkt)?;
    if proto != PROTO_TCP || ip_hdr + TCP_MIN_HDR > pkt.len() {
        return None;
    }
    let transport_hdr = tcp_header_len(pkt, ip_hdr);
    if transport_hdr < TCP_MIN_HDR || ip_hdr + transport_hdr > pkt.len() {
        return None;
    }
    Some(Layout {
        version,
        ip_hdr,
        transport_hdr,
    })
}

/// UDP paketini doğrula (IPv4 veya IPv6).
pub fn validate_udp(pkt: &[u8]) -> Option<Layout> {
    let (version, ip_hdr, proto) = ip_header(pkt)?;
    if proto != PROTO_UDP || ip_hdr + UDP_HDR > pkt.len() {
        return None;
    }
    Some(Layout {
        version,
        ip_hdr,
        transport_hdr: UDP_HDR,
    })
}

/// IPv4 + UDP paketini doğrula. DNS yönlendirmesi adresleri birebir
/// yazdığı için yalnızca IPv4 ile çalışır.
pub fn validate_ipv4_udp(pkt: &[u8]) -> Option<usize> {
    validate_udp(pkt)
        .filter(|l| l.version == IpVersion::V4)
        .map(|l| l.ip_hdr)
}

/// Paketin IP uzunluk alanını gerçek boyutuna göre güncelle.
///
/// IPv4 Total Length başlığı içerir, IPv6 Payload Length içermez.
pub fn set_ip_length(pkt: &mut [u8], layout: Layout) {
    let len = pkt.len();
    match layout.version {
        IpVersion::V4 => {
            let bytes = (len as u16).to_be_bytes();
            pkt[2] = bytes[0];
            pkt[3] = bytes[1];
        }
        IpVersion::V6 => {
            let bytes = ((len - IPV6_HDR) as u16).to_be_bytes();
            pkt[4] = bytes[0];
            pkt[5] = bytes[1];
        }
    }
}

/// Hop limit / TTL yaz. IPv4'te ofset 8, IPv6'da 7.
pub fn set_hop_limit(pkt: &mut [u8], layout: Layout, value: u8) {
    match layout.version {
        IpVersion::V4 => pkt[8] = value,
        IpVersion::V6 => pkt[7] = value,
    }
}

/// Sahte paketin hedefe ulaşmasını engellemek için checksum'ı boz.
///
/// TCP checksum'ı bozulur, IP'ninki değil: bozuk IP başlığını ilk
/// yönlendirici atar ve sahte paket DPI'a hiç ulaşmazdı. TCP checksum'ına
/// yalnızca uç nokta bakar.
pub fn corrupt_checksum(pkt: &mut [u8], layout: Layout) {
    // Tek bit: iki baytı birden çevirmek 0x0000 ile 0xFFFF'i eş sayan
    // birler tümleyeni toplamında geçerli bir değere denk gelebilir
    pkt[layout.ip_hdr + 16] ^= 0x01;
}

/// TCP başlık uzunluğu (Data Offset alanı × 4)
pub fn tcp_header_len(pkt: &[u8], ip_hdr: usize) -> usize {
    if pkt.len() < ip_hdr + 13 {
        return 0;
    }
    ((pkt[ip_hdr + 12] >> 4) as usize) * 4
}

/// TCP payload dilimi
pub fn tcp_payload(pkt: &[u8]) -> &[u8] {
    let ip_h = ip_header_len(pkt);
    let tcp_h = tcp_header_len(pkt, ip_h);
    let offset = ip_h + tcp_h;
    if offset >= pkt.len() {
        &[]
    } else {
        &pkt[offset..]
    }
}

/// IP toplam uzunluğu oku
pub fn ip_total_length(pkt: &[u8]) -> u16 {
    u16::from_be_bytes([pkt[2], pkt[3]])
}

/// IP toplam uzunluğu yaz
pub fn set_ip_total_length(pkt: &mut [u8], len: u16) {
    let bytes = len.to_be_bytes();
    pkt[2] = bytes[0];
    pkt[3] = bytes[1];
}

/// IP TTL oku
pub fn ip_ttl(pkt: &[u8]) -> u8 {
    pkt[8]
}

/// IP TTL yaz
pub fn set_ip_ttl(pkt: &mut [u8], ttl: u8) {
    pkt[8] = ttl;
}

/// IP kaynak adres
pub fn ip_src(pkt: &[u8]) -> [u8; 4] {
    [pkt[12], pkt[13], pkt[14], pkt[15]]
}

/// IP hedef adres
pub fn ip_dst(pkt: &[u8]) -> [u8; 4] {
    [pkt[16], pkt[17], pkt[18], pkt[19]]
}

/// IP hedef adres yaz
pub fn set_ip_dst(pkt: &mut [u8], addr: [u8; 4]) {
    pkt[16..20].copy_from_slice(&addr);
}

/// IP kaynak adres yaz
pub fn set_ip_src(pkt: &mut [u8], addr: [u8; 4]) {
    pkt[12..16].copy_from_slice(&addr);
}

/// IP protokolü (6=TCP, 17=UDP)
pub fn ip_protocol(pkt: &[u8]) -> u8 {
    pkt[9]
}

/// TCP kaynak port
pub fn tcp_src_port(pkt: &[u8], ip_hdr: usize) -> u16 {
    u16::from_be_bytes([pkt[ip_hdr], pkt[ip_hdr + 1]])
}

/// TCP hedef port
pub fn tcp_dst_port(pkt: &[u8], ip_hdr: usize) -> u16 {
    u16::from_be_bytes([pkt[ip_hdr + 2], pkt[ip_hdr + 3]])
}

/// TCP sıra numarası oku
pub fn tcp_seq(pkt: &[u8], ip_hdr: usize) -> u32 {
    u32::from_be_bytes([
        pkt[ip_hdr + 4],
        pkt[ip_hdr + 5],
        pkt[ip_hdr + 6],
        pkt[ip_hdr + 7],
    ])
}

/// TCP sıra numarası yaz
pub fn set_tcp_seq(pkt: &mut [u8], ip_hdr: usize, seq: u32) {
    let bytes = seq.to_be_bytes();
    pkt[ip_hdr + 4..ip_hdr + 8].copy_from_slice(&bytes);
}

/// TCP bayrakları (offset 13: CWR ECE URG ACK PSH RST SYN FIN)
pub fn tcp_flags(pkt: &[u8], ip_hdr: usize) -> u8 {
    pkt[ip_hdr + 13]
}

/// PSH bayrağını temizle
pub fn clear_psh(pkt: &mut [u8], ip_hdr: usize) {
    pkt[ip_hdr + 13] &= !0x08;
}

/// UDP kaynak port
pub fn udp_src_port(pkt: &[u8], ip_hdr: usize) -> u16 {
    u16::from_be_bytes([pkt[ip_hdr], pkt[ip_hdr + 1]])
}

/// UDP hedef port
pub fn udp_dst_port(pkt: &[u8], ip_hdr: usize) -> u16 {
    u16::from_be_bytes([pkt[ip_hdr + 2], pkt[ip_hdr + 3]])
}

/// UDP hedef port yaz
pub fn set_udp_dst_port(pkt: &mut [u8], ip_hdr: usize, port: u16) {
    let bytes = port.to_be_bytes();
    pkt[ip_hdr + 2] = bytes[0];
    pkt[ip_hdr + 3] = bytes[1];
}

/// UDP kaynak port yaz
pub fn set_udp_src_port(pkt: &mut [u8], ip_hdr: usize, port: u16) {
    let bytes = port.to_be_bytes();
    pkt[ip_hdr] = bytes[0];
    pkt[ip_hdr + 1] = bytes[1];
}

/// IP checksum alanını boz (sahte paket için)
pub fn corrupt_ip_checksum(pkt: &mut [u8]) {
    pkt[10] ^= 0xFF;
    pkt[11] ^= 0xFF;
}

/// TLS ClientHello mu? (Content-Type 0x16, Handshake-Type 0x01)
pub fn is_tls_client_hello(payload: &[u8]) -> bool {
    payload.len() > 5 && payload[0] == 0x16 && payload[5] == 0x01
}

/// QUIC Initial paketi mi?
///
/// Uzun başlık biçimi: ilk baytta header(0x80) ve fixed(0x40) bitleri set,
/// paket tipi (0x30) Initial için 0. Başlık koruması yalnızca alt 4 biti
/// maskeler (RFC 9001 §5.4.1), üst yarı açıkta olduğu için güvenle okunur.
pub fn is_quic_initial(payload: &[u8]) -> bool {
    if payload.len() < 5 || payload[0] & 0xF0 != 0xC0 {
        return false;
    }
    // Sürüm 0 = Version Negotiation, gerçek bir el sıkışma başlatmaz
    u32::from_be_bytes([payload[1], payload[2], payload[3], payload[4]]) != 0
}

/// HTTP isteği mi?
pub fn is_http_request(payload: &[u8]) -> bool {
    const METHODS: &[&[u8]] = &[
        b"GET ",
        b"POST ",
        b"HEAD ",
        b"PUT ",
        b"DELETE ",
        b"CONNECT ",
        b"OPTIONS ",
        b"PATCH ",
    ];
    METHODS.iter().any(|m| payload.starts_with(m))
}

/// TLS ClientHello içindeki SNI hostname'in payload içi konumunu bul.
/// (başlangıç ofseti, uzunluk) döner.
pub fn sni_range(payload: &[u8]) -> Option<(usize, usize)> {
    // TLS Record:  ContentType(1) + Version(2) + Length(2) = 5 byte
    // Handshake:   Type(1) + Length(3) + ClientHello başlangıcı
    if payload.len() < 44 {
        return None;
    }

    let mut pos: usize = 5; // TLS record header'ı atla
    pos += 1; // Handshake type
    pos += 3; // Handshake length

    // ClientHello:
    // ProtocolVersion(2) + Random(32)
    pos += 2 + 32;
    if pos >= payload.len() {
        return None;
    }

    // SessionID
    let session_id_len = payload[pos] as usize;
    pos += 1 + session_id_len;
    if pos + 2 > payload.len() {
        return None;
    }

    // CipherSuites
    let cipher_suites_len = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
    pos += 2 + cipher_suites_len;
    if pos >= payload.len() {
        return None;
    }

    // CompressionMethods
    let comp_methods_len = payload[pos] as usize;
    pos += 1 + comp_methods_len;
    if pos + 2 > payload.len() {
        return None;
    }

    // Extensions
    let extensions_len = u16::from_be_bytes([payload[pos], payload[pos + 1]]) as usize;
    pos += 2;
    let extensions_end = pos + extensions_len;

    while pos + 4 <= extensions_end && pos + 4 <= payload.len() {
        let ext_type = u16::from_be_bytes([payload[pos], payload[pos + 1]]);
        let ext_len = u16::from_be_bytes([payload[pos + 2], payload[pos + 3]]) as usize;
        pos += 4;

        if ext_type == 0x0000 {
            // ServerNameList: Length(2) + NameType(1) + HostNameLength(2) + HostName
            if pos + 5 > payload.len() {
                return None;
            }
            let name_len = u16::from_be_bytes([payload[pos + 3], payload[pos + 4]]) as usize;
            let start = pos + 5;
            if name_len == 0 || start + name_len > payload.len() {
                return None;
            }
            return Some((start, name_len));
        }

        pos += ext_len;
    }

    None
}

/// HTTP isteğinde "Host:" başlık değerinin payload içi konumunu bul.
/// (başlangıç ofseti, uzunluk) döner.
pub fn host_header_range(payload: &[u8]) -> Option<(usize, usize)> {
    let pattern = b"\r\nHost:";
    let hdr = payload
        .windows(pattern.len())
        .position(|w| w.eq_ignore_ascii_case(pattern))?;

    // "Host:" sonrası boşlukları atla
    let mut start = hdr + pattern.len();
    while start < payload.len() && (payload[start] == b' ' || payload[start] == b'\t') {
        start += 1;
    }

    // Satır sonuna kadar oku
    let mut end = start;
    while end < payload.len() && payload[end] != b'\r' && payload[end] != b'\n' {
        end += 1;
    }

    if end > start {
        Some((start, end - start))
    } else {
        None
    }
}

/// Payload'dan hedef host adını çıkar (gösterim için).
pub fn extract_host(payload: &[u8]) -> Option<String> {
    let (start, len) = if is_tls_client_hello(payload) {
        sni_range(payload)?
    } else {
        host_header_range(payload)?
    };

    let raw = &payload[start..start + len];
    if !raw.iter().all(|b| b.is_ascii_graphic()) {
        return None;
    }
    Some(String::from_utf8_lossy(raw).into_owned())
}

/// TCP segmentini ikiye böl. (pkt1, pkt2) döndürür.
pub fn split_segment(pkt: &[u8], layout: Layout, split_at: usize) -> (Vec<u8>, Vec<u8>) {
    let hdr_total = layout.payload_offset();
    let payload = &pkt[hdr_total..];

    let split_at = split_at.min(payload.len().saturating_sub(1)).max(1);

    // Paket 1: başlıklar + payload[..split_at]
    let mut pkt1 = Vec::with_capacity(hdr_total + split_at);
    pkt1.extend_from_slice(&pkt[..hdr_total]);
    pkt1.extend_from_slice(&payload[..split_at]);
    set_ip_length(&mut pkt1, layout);
    clear_psh(&mut pkt1, layout.ip_hdr);

    // Paket 2: başlıklar + payload[split_at..]
    let remaining = payload.len() - split_at;
    let mut pkt2 = Vec::with_capacity(hdr_total + remaining);
    pkt2.extend_from_slice(&pkt[..hdr_total]);
    pkt2.extend_from_slice(&payload[split_at..]);
    set_ip_length(&mut pkt2, layout);

    // Paket 2'nin TCP sıra numarasını ayarla
    let orig_seq = tcp_seq(pkt, layout.ip_hdr);
    let new_seq = orig_seq.wrapping_add(split_at as u32);
    set_tcp_seq(&mut pkt2, layout.ip_hdr, new_seq);

    (pkt1, pkt2)
}

/// Sahte pakette kullanılan zararsız alan adı. DPI bu adı görüp akışı
/// temiz sayar; engelli olmayan herhangi bir ad ile değiştirilebilir.
const DECOY_HOST: &str = "www.w3.org";

/// Sahte paket oluştur.
///
/// Payload uzunluğu gerçeğiyle birebir aynı kalır — DPI'ın aynı TCP sıra
/// aralığını sahte veriyle işlemesi desenkronizasyonun çalışma koşuludur.
/// İçerik yapısal olarak geçerli tutulur: sıfır dizisi hiçbir ayrıştırıcıyı
/// tatmin etmez, dolayısıyla DPI onu yok sayar ve sahte paket etkisiz kalır.
pub fn create_fake(pkt: &[u8], layout: Layout, seed: u64) -> Vec<u8> {
    let mut fake = pkt.to_vec();
    let hdr_total = layout.payload_offset();
    let payload_len = fake.len() - hdr_total;
    let real = &pkt[hdr_total..];

    let decoy = if is_tls_client_hello(real) {
        fake_client_hello(payload_len, seed)
    } else if is_http_request(real) {
        fake_http_request(payload_len)
    } else {
        None
    };

    match decoy {
        Some(body) => fake[hdr_total..].copy_from_slice(&body),
        // Taklit üretilemeyecek kadar kısa payload — eski davranışa dön
        None => fake[hdr_total..].fill(0),
    }
    fake
}

/// Verilen uzunlukta, zararsız SNI taşıyan geçerli bir TLS ClientHello üret.
/// Artan yer `padding` uzantısıyla (RFC 7685) doldurulur.
fn fake_client_hello(total: usize, seed: u64) -> Option<Vec<u8>> {
    // 5 kayit + 4 el sikisma + 43 sabit govde + 9 SNI cercevesi + 4 padding
    let overhead = 65 + DECOY_HOST.len();
    let pad_len = total.checked_sub(overhead)?;

    let mut out = Vec::with_capacity(total);

    // TLS kaydı
    out.push(0x16);
    out.extend_from_slice(&[0x03, 0x01]);
    out.extend_from_slice(&((total - 5) as u16).to_be_bytes());

    // El sıkışma başlığı
    out.push(0x01);
    let hs_len = total - 9;
    out.extend_from_slice(&[(hs_len >> 16) as u8, (hs_len >> 8) as u8, hs_len as u8]);

    // ClientHello gövdesi
    out.extend_from_slice(&[0x03, 0x03]);
    let mut random = [0u8; 32];
    fill_pseudorandom(&mut random, seed);
    out.extend_from_slice(&random);
    out.push(0x00); // session_id uzunlugu
    out.extend_from_slice(&[0x00, 0x02, 0x13, 0x01]); // TLS_AES_128_GCM_SHA256
    out.extend_from_slice(&[0x01, 0x00]); // sikistirma: null

    // Uzantılar
    let ext_len = 9 + DECOY_HOST.len() + 4 + pad_len;
    out.extend_from_slice(&(ext_len as u16).to_be_bytes());

    // server_name
    out.extend_from_slice(&[0x00, 0x00]);
    out.extend_from_slice(&((5 + DECOY_HOST.len()) as u16).to_be_bytes());
    out.extend_from_slice(&((3 + DECOY_HOST.len()) as u16).to_be_bytes());
    out.push(0x00); // host_name tipi
    out.extend_from_slice(&(DECOY_HOST.len() as u16).to_be_bytes());
    out.extend_from_slice(DECOY_HOST.as_bytes());

    // padding
    out.extend_from_slice(&[0x00, 0x15]);
    out.extend_from_slice(&(pad_len as u16).to_be_bytes());
    out.resize(total, 0);

    debug_assert_eq!(out.len(), total);
    Some(out)
}

/// Verilen uzunlukta, zararsız Host taşıyan geçerli bir HTTP isteği üret.
fn fake_http_request(total: usize) -> Option<Vec<u8>> {
    const HEAD: &str = "GET / HTTP/1.1\r\nHost: ";
    const PAD_HDR: &str = "\r\nX-P: ";
    const TAIL: &str = "\r\n\r\n";

    let overhead = HEAD.len() + DECOY_HOST.len() + PAD_HDR.len() + TAIL.len();
    let pad_len = total.checked_sub(overhead)?;

    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(HEAD.as_bytes());
    out.extend_from_slice(DECOY_HOST.as_bytes());
    out.extend_from_slice(PAD_HDR.as_bytes());
    out.extend(std::iter::repeat_n(b'a', pad_len));
    out.extend_from_slice(TAIL.as_bytes());

    debug_assert_eq!(out.len(), total);
    Some(out)
}

/// ClientHello.random alanı için ucuz değişkenlik. Kriptografik değil;
/// amaç sahte paketin sabit bir parmak izi taşımaması.
fn fill_pseudorandom(buf: &mut [u8], seed: u64) {
    let mut x = seed | 1;
    for byte in buf.iter_mut() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *byte = (x >> 24) as u8;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Gerçek bir ClientHello'nun payload'ı; SNI "example.com" taşır.
    /// `pad` kadar ek uzantı baytı ekler — gerçek tarayıcı ClientHello'ları
    /// birkaç yüz bayttır, 72 baytlık asgari biçim gerçekçi değildir.
    fn real_client_hello(pad: usize) -> Vec<u8> {
        let host = b"example.com";
        let mut ext = Vec::new();
        ext.extend_from_slice(&[0x00, 0x00]);
        ext.extend_from_slice(&((5 + host.len()) as u16).to_be_bytes());
        ext.extend_from_slice(&((3 + host.len()) as u16).to_be_bytes());
        ext.push(0x00);
        ext.extend_from_slice(&(host.len() as u16).to_be_bytes());
        ext.extend_from_slice(host);

        if pad > 0 {
            ext.extend_from_slice(&[0x00, 0x15]);
            ext.extend_from_slice(&(pad as u16).to_be_bytes());
            ext.extend(std::iter::repeat_n(0u8, pad));
        }

        let mut body = Vec::new();
        body.extend_from_slice(&[0x03, 0x03]);
        body.extend_from_slice(&[0x11; 32]);
        body.push(0x00);
        body.extend_from_slice(&[0x00, 0x02, 0x13, 0x01]);
        body.extend_from_slice(&[0x01, 0x00]);
        body.extend_from_slice(&(ext.len() as u16).to_be_bytes());
        body.extend_from_slice(&ext);

        let mut out = vec![0x16, 0x03, 0x01];
        out.extend_from_slice(&((body.len() + 4) as u16).to_be_bytes());
        out.push(0x01);
        let l = body.len();
        out.extend_from_slice(&[(l >> 16) as u8, (l >> 8) as u8, l as u8]);
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn sni_ayristirma() {
        let ch = real_client_hello(200);
        assert!(is_tls_client_hello(&ch));
        let (start, len) = sni_range(&ch).expect("SNI bulunamadi");
        assert_eq!(&ch[start..start + len], b"example.com");
        assert_eq!(extract_host(&ch).as_deref(), Some("example.com"));
    }

    #[test]
    fn host_basligi_ayristirma() {
        let req = b"GET /a HTTP/1.1\r\nAccept: */*\r\nHost:  blocked.site\r\n\r\n";
        let (start, len) = host_header_range(req).expect("Host bulunamadi");
        assert_eq!(&req[start..start + len], b"blocked.site");
        assert_eq!(extract_host(req).as_deref(), Some("blocked.site"));
    }

    #[test]
    fn sahte_client_hello_gecerli_ve_ayni_uzunlukta() {
        // Gerçek ClientHello uzunlukları aralığını tara
        for total in 75..600 {
            let fake = fake_client_hello(total, 0xdead_beef).expect("uretilemedi");
            assert_eq!(fake.len(), total, "uzunluk {} korunmadi", total);
            assert!(is_tls_client_hello(&fake));

            // Kendi ayrıştırıcımız sahte paketteki zararsız adı bulabilmeli:
            // DPI da aynı yapıyı görmeli, yoksa sahte paket etkisiz kalır.
            let (start, len) = sni_range(&fake).expect("sahte SNI bulunamadi");
            assert_eq!(&fake[start..start + len], DECOY_HOST.as_bytes());

            // Kayıt ve el sıkışma uzunlukları gövdeyle tutarlı olmalı
            let record_len = u16::from_be_bytes([fake[3], fake[4]]) as usize;
            assert_eq!(record_len, total - 5);
            let hs_len = ((fake[6] as usize) << 16) | ((fake[7] as usize) << 8) | fake[8] as usize;
            assert_eq!(hs_len, total - 9);
        }
        // Taklit için yer kalmayan uzunluklar reddedilmeli
        assert!(fake_client_hello(74, 1).is_none());
    }

    #[test]
    fn sahte_http_gecerli_ve_ayni_uzunlukta() {
        for total in 43..400 {
            let fake = fake_http_request(total).expect("uretilemedi");
            assert_eq!(fake.len(), total);
            assert!(is_http_request(&fake));
            assert_eq!(extract_host(&fake).as_deref(), Some(DECOY_HOST));
            assert!(fake.ends_with(b"\r\n\r\n"));
        }
        assert!(fake_http_request(42).is_none());
    }

    /// IPv4 + TCP paketi (20 + 20 bayt başlık)
    fn v4_tcp_packet_with(payload: &[u8]) -> Vec<u8> {
        let mut pkt = vec![0u8; 40];
        pkt[0] = 0x45;
        pkt[9] = PROTO_TCP;
        pkt[32] = 0x50; // TCP data offset = 5
        pkt.extend_from_slice(payload);
        let total = pkt.len() as u16;
        pkt[2..4].copy_from_slice(&total.to_be_bytes());
        pkt
    }

    /// IPv6 + TCP paketi (40 + 20 bayt başlık)
    fn v6_tcp_packet_with(payload: &[u8]) -> Vec<u8> {
        let mut pkt = vec![0u8; 60];
        pkt[0] = 0x60;
        pkt[6] = PROTO_TCP; // Next Header
        pkt[7] = 64; // Hop Limit
        pkt[52] = 0x50; // TCP data offset (40 + 12)
        pkt.extend_from_slice(payload);
        let plen = (pkt.len() - IPV6_HDR) as u16;
        pkt[4..6].copy_from_slice(&plen.to_be_bytes());
        pkt
    }

    #[test]
    fn ip_surumleri_ayirt_edilir() {
        assert_eq!(
            validate_tcp(&v4_tcp_packet_with(b"x")),
            Some(Layout {
                version: IpVersion::V4,
                ip_hdr: 20,
                transport_hdr: 20
            })
        );
        assert_eq!(
            validate_tcp(&v6_tcp_packet_with(b"x")),
            Some(Layout {
                version: IpVersion::V6,
                ip_hdr: 40,
                transport_hdr: 20
            })
        );

        // IPv6 uzanti basligi (Next Header = Hop-by-Hop) desteklenmiyor;
        // bu paketler dokunulmadan gecmeli
        let mut ext = v6_tcp_packet_with(b"x");
        ext[6] = 0;
        assert!(validate_tcp(&ext).is_none());

        // IPv6 basligi icin fazla kisa
        assert!(validate_tcp(&[0x60u8; 30]).is_none());
        // Bilinmeyen surum
        assert!(validate_tcp(&[0x50u8; 60]).is_none());
        assert!(validate_tcp(&[]).is_none());

        // IHL alani pakete sigmayan uzunluk bildiriyor
        let mut lying = vec![0u8; 24];
        lying[0] = 0x4f;
        assert!(!is_ipv4(&lying));
        assert!(validate_tcp(&lying).is_none());
    }

    #[test]
    fn dns_yolu_yalnizca_ipv4_kabul_eder() {
        let mut v4 = v4_tcp_packet_with(b"x");
        v4[9] = PROTO_UDP;
        assert_eq!(validate_ipv4_udp(&v4), Some(20));

        // IPv6 UDP reddedilmeli: yonlendirme adresleri birebir yaziyor
        let mut v6 = v6_tcp_packet_with(b"x");
        v6[6] = PROTO_UDP;
        assert!(validate_udp(&v6).is_some());
        assert!(validate_ipv4_udp(&v6).is_none());
    }

    #[test]
    fn ipv6_uzunluk_alani_baslik_haric_yazilir() {
        let pkt = v6_tcp_packet_with(b"abcdefghij");
        let layout = validate_tcp(&pkt).unwrap();
        let (p1, p2) = split_segment(&pkt, layout, 4);

        assert_eq!(&p1[60..], b"abcd");
        assert_eq!(&p2[60..], b"efghij");
        assert_eq!(tcp_seq(&p2, 40), tcp_seq(&pkt, 40).wrapping_add(4));

        // IPv6 Payload Length 40 baytlik basligi HARIC tutar.
        // IPv4'un Total Length'i ile karistirilsa paket boyu yazilirdi.
        for p in [&p1, &p2] {
            let field = u16::from_be_bytes([p[4], p[5]]) as usize;
            assert_eq!(field, p.len() - IPV6_HDR);
            assert_ne!(field, p.len());
        }
    }

    #[test]
    fn ipv6_hop_limit_ve_checksum_ofsetleri() {
        let mut pkt = v6_tcp_packet_with(b"veri");
        let layout = validate_tcp(&pkt).unwrap();
        let src_before = pkt[8..24].to_vec();

        set_hop_limit(&mut pkt, layout, 3);
        assert_eq!(pkt[7], 3, "IPv6 hop limit ofset 7'de");
        assert_eq!(pkt[8], src_before[0], "ofset 8 kaynak adresin parcasi");

        corrupt_checksum(&mut pkt, layout);
        // IPv6'da baslik checksum'i yoktur; IPv4 ofsetleri korlemesine
        // bozulsa kaynak adres bozulurdu
        assert_eq!(&pkt[8..24], &src_before[..], "kaynak adres korunmali");
        assert_ne!([pkt[56], pkt[57]], [0, 0], "TCP checksum bozulmali");
    }

    #[test]
    fn ipv4_ofsetleri_korunur() {
        let mut pkt = v4_tcp_packet_with(b"veri");
        let layout = validate_tcp(&pkt).unwrap();

        set_hop_limit(&mut pkt, layout, 5);
        assert_eq!(pkt[8], 5, "IPv4 TTL ofset 8'de");

        corrupt_checksum(&mut pkt, layout);
        assert_eq!([pkt[10], pkt[11]], [0, 0], "IP checksum korunmali");
        assert_ne!([pkt[36], pkt[37]], [0, 0], "TCP checksum bozulmali");

        set_ip_length(&mut pkt, layout);
        assert_eq!(ip_total_length(&pkt) as usize, pkt.len());
    }

    #[test]
    fn sahte_paket_payload_uzunlugunu_korur() {
        for pkt in [
            v4_tcp_packet_with(&real_client_hello(200)),
            v6_tcp_packet_with(&real_client_hello(200)),
        ] {
            let layout = validate_tcp(&pkt).unwrap();
            let hdr = layout.payload_offset();

            let fake = create_fake(&pkt, layout, 7);
            assert_eq!(fake.len(), pkt.len(), "payload uzunlugu korunmali");
            assert_eq!(&fake[..hdr], &pkt[..hdr], "basliklar degismemeli");
            assert_eq!(extract_host(&fake[hdr..]).as_deref(), Some(DECOY_HOST));
            assert_ne!(&fake[hdr..], &pkt[hdr..], "gercek payload sizmamali");
        }
    }

    #[test]
    fn taklit_sigmazsa_sifirlamaya_doner() {
        // 72 baytlik asgari ClientHello, 75 bayt isteyen taklide yetmez
        let pkt = v4_tcp_packet_with(&real_client_hello(0));
        assert_eq!(pkt.len() - 40, 72);

        let fake = create_fake(&pkt, validate_tcp(&pkt).unwrap(), 7);
        assert_eq!(fake.len(), pkt.len());
        assert!(fake[40..].iter().all(|b| *b == 0));
    }

    #[test]
    fn quic_initial_tanima() {
        // Uzun başlık + fixed bit + tip Initial, sürüm 1
        assert!(is_quic_initial(&[0xc3, 0x00, 0x00, 0x00, 0x01]));
        // QUIC v2
        assert!(is_quic_initial(&[0xc0, 0x6b, 0x33, 0x43, 0xcf]));
        // Sürüm 0 = Version Negotiation
        assert!(!is_quic_initial(&[0xc0, 0x00, 0x00, 0x00, 0x00]));
        // Handshake paketi (tip 2), Initial degil
        assert!(!is_quic_initial(&[0xe0, 0x00, 0x00, 0x00, 0x01]));
        // Kısa başlık (kurulmus baglanti) — dokunulmamali
        assert!(!is_quic_initial(&[0x40, 0x00, 0x00, 0x00, 0x01]));
        assert!(!is_quic_initial(&[0xc0, 0x00]));
    }

    #[test]
    fn bolme_sira_numarasini_kaydirir() {
        let mut pkt = v4_tcp_packet_with(b"abcdefghij");
        set_tcp_seq(&mut pkt, 20, 1000);
        let layout = validate_tcp(&pkt).unwrap();

        let (p1, p2) = split_segment(&pkt, layout, 4);
        assert_eq!(&p1[40..], b"abcd");
        assert_eq!(&p2[40..], b"efghij");
        assert_eq!(tcp_seq(&p1, 20), 1000);
        assert_eq!(tcp_seq(&p2, 20), 1004);
        assert_eq!(ip_total_length(&p1) as usize, p1.len());
        assert_eq!(ip_total_length(&p2) as usize, p2.len());
    }
}
