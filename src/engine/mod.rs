pub mod dns;
pub mod packet;
pub mod quic;
pub mod stats;
pub mod strategy;
pub mod windivert;

use crate::lang::t;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::blocklist::Blocklist;
use crate::config::{DnsConfig, Profile, Settings};
use stats::Stats;
use windivert::{RecvError, SafeHandle, WinDivertAddress, WinDivertLib};

/// Motoru dışarıdan durdurma yetkisi. Ctrl+C işleyicisine ve arayüze verilir.
///
/// Yalnızca bayrağı indirmek yetmez: döngüler WinDivertRecv içinde süresiz
/// bloke olur ve eşleşen bir sonraki pakete kadar bayrağı görmezler.
/// WinDivertShutdown bekleyen recv'leri hemen serbest bırakır.
#[derive(Clone)]
pub struct ShutdownToken {
    running: Arc<AtomicBool>,
    wd: WinDivertLib,
    handles: Vec<SafeHandle>,
}

impl ShutdownToken {
    pub fn trigger(&self) {
        self.running.store(false, Ordering::SeqCst);
        for h in &self.handles {
            self.wd.shutdown(h.0);
        }
    }
}

pub struct Engine {
    profile: Profile,
    dns_config: DnsConfig,
    running: Arc<AtomicBool>,
    wd: WinDivertLib,
    tcp_handle: SafeHandle,
    dns_handle: Option<SafeHandle>,
    quic_handle: Option<SafeHandle>,
    stats: Arc<Stats>,
    blocklist: Arc<Blocklist>,
}

pub const TCP_LAYER: &str = "TCP 80/443";
pub const DNS_LAYER: &str = "DNS 53";
pub const QUIC_LAYER: &str = "QUIC 443";

/// Motorun açtığı WinDivert filtreleri: (ad, filtre, oncelik).
///
/// Tanılamanın motorla birebir aynı filtreleri denemesi için tek kaynak.
pub fn filters(settings: &Settings) -> Vec<(&'static str, String, i16)> {
    // Sürüm kısıtı yok: ayrıştırıcı IPv4 ve IPv6 başlıklarını ayırt ediyor,
    // tek handle her ikisini de karşılıyor.
    let mut out = vec![(
        TCP_LAYER,
        "outbound and tcp and \
         (tcp.DstPort == 80 or tcp.DstPort == 443) and \
         tcp.PayloadLength > 0"
            .to_string(),
        0i16,
    )];

    if settings.profile().uses_dns_redirect() {
        let a = settings.dns().addr;
        // `ip and` burada kasıtlı: yönlendirme hedef adresi birebir yazıyor
        // ve yapılandırılmış sunucu IPv4. IPv6 DNS trafiğine dokunulmuyor.
        out.push((
            DNS_LAYER,
            format!(
                "(outbound and ip and udp and udp.DstPort == 53) or \
                 (inbound and ip and udp and ip.SrcAddr == {}.{}.{}.{} and \
                  udp.SrcPort == {})",
                a[0],
                a[1],
                a[2],
                a[3],
                settings.dns().port
            ),
            -1,
        ));
    }

    if settings.quic_block {
        out.push((
            QUIC_LAYER,
            "outbound and udp and udp.DstPort == 443".to_string(),
            -2,
        ));
    }

    out
}

/// Her adımı tek tek dener ve sonucunu bildirir. Motor başlamadığında
/// hangi aşamada tıkandığını göstermek için.
pub fn diagnose(settings: &Settings) -> Vec<(String, Result<(), String>)> {
    let mut report = Vec::new();

    match windivert::dll_path() {
        Ok(p) => report.push((format!("WinDivert.dll: {}", p.display()), Ok(()))),
        Err(e) => {
            report.push((
                t("WinDivert.dll bulunamadı", "WinDivert.dll not found").to_string(),
                Err(e),
            ));
            return report;
        }
    }

    let wd = match WinDivertLib::load() {
        Ok(w) => {
            report.push((
                t(
                    "DLL yüklendi, simgeler çözüldü",
                    "DLL loaded, symbols resolved",
                )
                .to_string(),
                Ok(()),
            ));
            w
        }
        Err(e) => {
            report.push((
                t(
                    "DLL yüklendi, simgeler çözüldü",
                    "DLL loaded, symbols resolved",
                )
                .to_string(),
                Err(e),
            ));
            return report;
        }
    };

    let anticheat = windivert::active_anticheat_drivers();
    if anticheat.is_empty() {
        report.push((
            t(
                "Çakışan anti-cheat sürücüsü yok",
                "No conflicting anti-cheat driver",
            )
            .to_string(),
            Ok(()),
        ));
    } else {
        report.push((
            t(
                "Çakışan anti-cheat sürücüsü",
                "Conflicting anti-cheat driver",
            )
            .to_string(),
            Err(trf!(
                "Aktif: {} \u{2014} oyun/anti-cheat kapatılmadan WinDivert açılamaz.",
                "Active: {} \u{2014} WinDivert cannot open until the game/anti-cheat is closed.",
                anticheat.join(", ")
            )),
        ));
    }

    let layer_filters = filters(settings);
    let mut attempted_open = false;
    for (idx, (name, filter, prio)) in layer_filters.into_iter().enumerate() {
        // Filtreyi önce ayrı doğrula: WinDivertOpen yetki istediği için
        // sözdizimi hatası ile yetki hatası aksi halde ayırt edilemez.
        report.push((
            trf!("{} filtresi geçerli", "{} filter is valid", name),
            wd.compile_filter(&filter, 0),
        ));

        // Kurtarma yalnizca ilk katmanda (tek sefer) denenir; sonrakiler
        // ayni hatada tekrar cleanup dongusune girmez.
        attempted_open = true;
        let result = match wd.open_layer(&filter, 0, prio, 0, idx == 0) {
            Ok(h) => {
                wd.close(h);
                Ok(())
            }
            Err(e) => Err(e),
        };
        report.push((trf!("{} katmanı açıldı", "{} layer opened", name), result));
    }

    if attempted_open {
        windivert::stop_driver();
    }

    report
}

impl Engine {
    pub fn new(settings: &Settings) -> Result<Self, String> {
        let wd = WinDivertLib::load()?;
        let profile = settings.profile();
        let dns_config = settings.dns();

        let mut tcp_handle = None;
        let mut dns_handle = None;
        let mut quic_handle = None;
        let mut opened: Vec<SafeHandle> = Vec::new();

        for (name, filter, prio) in filters(settings) {
            let handle = match wd.open_layer(&filter, 0, prio, 0, opened.is_empty()) {
                Ok(h) => SafeHandle(h),
                Err(e) => {
                    // Açılan handle'lar hata halinde sızmamalı
                    for h in &opened {
                        wd.close(h.0);
                    }
                    if !opened.is_empty() {
                        windivert::stop_driver();
                    }
                    return Err(format!("{} \u{2014} {}", name, e));
                }
            };
            opened.push(handle);

            match name {
                TCP_LAYER => tcp_handle = Some(handle),
                DNS_LAYER => dns_handle = Some(handle),
                QUIC_LAYER => quic_handle = Some(handle),
                _ => {}
            }
        }

        let tcp_handle = tcp_handle.expect("TCP katmani her zaman acilir");

        Ok(Self {
            profile,
            dns_config,
            running: Arc::new(AtomicBool::new(true)),
            wd,
            tcp_handle,
            dns_handle,
            quic_handle,
            stats: Arc::new(Stats::new()),
            blocklist: Arc::new(Blocklist::load()),
        })
    }

    pub fn stats(&self) -> Arc<Stats> {
        Arc::clone(&self.stats)
    }

    /// Yüklü liste girdisi sayısı. 0 ise her istek işlenir.
    pub fn blocklist_size(&self) -> usize {
        self.blocklist.len()
    }

    pub fn shutdown_token(&self) -> ShutdownToken {
        ShutdownToken {
            running: Arc::clone(&self.running),
            wd: self.wd.clone(),
            handles: self.all_handles(),
        }
    }

    fn all_handles(&self) -> Vec<SafeHandle> {
        let mut handles = vec![self.tcp_handle];
        handles.extend(self.dns_handle);
        handles.extend(self.quic_handle);
        handles
    }

    pub fn run(self) -> Result<(), String> {
        let dns_thread = self.dns_handle.map(|h| {
            let wd = self.wd.clone();
            let cfg = self.dns_config.clone();
            let flag = Arc::clone(&self.running);
            let stats = Arc::clone(&self.stats);
            std::thread::spawn(move || dns::dns_redirect_loop(&wd, h, &cfg, &flag, &stats))
        });

        let quic_thread = self.quic_handle.map(|h| {
            let wd = self.wd.clone();
            let flag = Arc::clone(&self.running);
            let stats = Arc::clone(&self.stats);
            std::thread::spawn(move || quic::quic_block_loop(&wd, h, &flag, &stats))
        });

        let mut buf = vec![0u8; 65535];
        let mut addr = WinDivertAddress::new();
        let mut result = Ok(());

        while self.running.load(Ordering::Relaxed) {
            match self.wd.recv(self.tcp_handle.0, &mut buf, &mut addr) {
                Ok(len) => {
                    strategy::process_packet(
                        &self.wd,
                        self.tcp_handle.0,
                        &buf[..len],
                        &addr,
                        &self.profile,
                        &self.stats,
                        &self.blocklist,
                    );
                }
                Err(RecvError::Shutdown) => break,
                Err(RecvError::Failed(msg)) => {
                    if !self.running.load(Ordering::Relaxed) {
                        break;
                    }
                    result = Err(msg);
                    break;
                }
            }
        }

        // Yardımcı thread'ler de recv'de bloke olabilir; önce onları uyandır.
        self.running.store(false, Ordering::SeqCst);
        for h in self.all_handles() {
            self.wd.shutdown(h.0);
        }
        if let Some(t) = dns_thread {
            let _ = t.join();
        }
        if let Some(t) = quic_thread {
            let _ = t.join();
        }
        for h in self.all_handles() {
            self.wd.close(h.0);
        }
        windivert::stop_driver();

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings(method: usize, quic: bool) -> Settings {
        Settings {
            method,
            quic_block: quic,
            ..Default::default()
        }
    }

    /// Filtreler WinDivert'in kendi derleyicisinden geçmeli. Sürücüyü
    /// açmak yönetici hakkı ister, bu doğrulama istemez.
    #[test]
    fn tum_filtreler_derlenir() {
        let wd = WinDivertLib::load_from("windivert/WinDivert.dll".as_ref())
            .expect("windivert/ altindaki DLL yuklenmeli");

        // Hatali filtreyi gercekten yakaladigini once dogrula, yoksa
        // asagidaki gecisler anlamsiz olur
        assert!(wd.compile_filter("outbound and bunyokki == 1", 0).is_err());
        assert!(wd.compile_filter("outbound and and", 0).is_err());

        for method in 1..=7 {
            for quic in [true, false] {
                let s = settings(method, quic);
                for (name, filter, _) in filters(&s) {
                    assert!(
                        wd.compile_filter(&filter, 0).is_ok(),
                        "yontem {} quic {} \u{2014} {} filtresi derlenmedi: {}",
                        method,
                        quic,
                        name,
                        filter
                    );
                }
            }
        }
    }

    #[test]
    fn filtre_kumesi_ayarlara_gore_degisir() {
        // DNS yonlendirmesi olmayan profil (7 = yalnizca TTL)
        let names: Vec<&str> = filters(&settings(7, false))
            .into_iter()
            .map(|(n, _, _)| n)
            .collect();
        assert_eq!(names, vec![TCP_LAYER]);

        let names: Vec<&str> = filters(&settings(1, true))
            .into_iter()
            .map(|(n, _, _)| n)
            .collect();
        assert_eq!(names, vec![TCP_LAYER, DNS_LAYER, QUIC_LAYER]);

        // TCP ve QUIC filtreleri surum kisiti tasimamali (IPv6 de kapsanir)
        for (name, filter, _) in filters(&settings(1, true)) {
            if name == DNS_LAYER {
                assert!(filter.contains("ip and"), "DNS yolu IPv4'e kisitli kalmali");
            } else {
                assert!(
                    !filter.contains("ip and") && !filter.contains("ipv6"),
                    "{} filtresi surum kisiti tasimamali: {}",
                    name,
                    filter
                );
            }
        }
    }
}
