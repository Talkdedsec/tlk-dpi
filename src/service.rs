use crate::lang::{self, t, Lang};
use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

use crate::config::Settings;
use crate::engine::windivert::{self, query_service_state};
use crate::engine::{Engine, ShutdownToken};
use crate::instance;

pub const SERVICE_NAME: &str = "tlk-dpi";

/// Ayarlar hizmetin komut satırına gömülür.
///
/// Hizmet LocalSystem olarak çalışır ve o hesabın APPDATA'sı kullanıcınınkinden
/// farklıdır — config.json'u okumak sessizce yanlış profille çalışmaya yol
/// açardı. Argümanla taşımak bu belirsizliği tamamen ortadan kaldırır;
/// karşılığında ayar değişikliği yeniden kurulum gerektirir.
/// Başarıyı döndürür; çağıran çıkış kodunu buna göre ayarlar.
pub fn install() -> bool {
    let exe = match std::env::current_exe() {
        Ok(p) => p,
        Err(e) => {
            errln!(
                "  \u{2717} Exe yolu alınamadı: {}",
                "  \u{2717} Could not get the exe path: {}",
                e
            );
            return false;
        }
    };

    let settings = Settings::load();
    let bin_path = format!(
        "\"{}\" service run {}",
        exe.display(),
        service_args(&settings).join(" ")
    );

    // Varsa önceki kurulumu temizle
    stop_and_wait();
    let _ = Command::new("sc").args(["delete", SERVICE_NAME]).output();

    let created = Command::new("sc")
        .args([
            "create",
            SERVICE_NAME,
            "binPath=",
            &bin_path,
            "start=",
            "auto",
            "DisplayName=",
            "tlk-dpi",
        ])
        .output();

    match created {
        Ok(o) if o.status.success() => outln!(
            "  \u{2713} Hizmet kuruldu.",
            "  \u{2713} Service installed."
        ),
        Ok(o) => {
            let detail = decode_oem(&o.stdout) + &decode_oem(&o.stderr);
            errln!(
                "  \u{2717} Hizmet kurulamadı: {}",
                "  \u{2717} Could not install the service: {}",
                detail.trim()
            );
            errln!(
                "  Yönetici haklarıyla çalıştırmayı deneyin.",
                "  Try running it as administrator."
            );
            return false;
        }
        Err(e) => {
            errln!(
                "  \u{2717} sc komutu çalıştırılamadı: {}",
                "  \u{2717} Could not run sc: {}",
                e
            );
            return false;
        }
    }

    let _ = Command::new("sc")
        .args([
            "description",
            SERVICE_NAME,
            t("DPI aşma hizmeti", "DPI bypass service"),
        ])
        .output();

    outln!(
        "  \u{25b8} Yöntem: {}",
        "  \u{25b8} Method: {}",
        settings.profile().name()
    );
    outln!(
        "  \u{25b8} QUIC engelle: {}",
        "  \u{25b8} Block QUIC: {}",
        if settings.quic_block {
            t("açık", "on")
        } else {
            t("kapalı", "off")
        }
    );
    outln!(
        "  \u{25b8} Ayar değiştirince yeniden kurun.",
        "  \u{25b8} Install again after changing a setting."
    );
    outln!(
        "  \u{25b8} Günlük: {}",
        "  \u{25b8} Log: {}",
        log_path().display()
    );

    match Command::new("sc").args(["start", SERVICE_NAME]).output() {
        Ok(o) if o.status.success() => {
            outln!(
                "  \u{2713} Hizmet başlatıldı.",
                "  \u{2713} Service started."
            );
            true
        }
        Ok(o) => {
            errln!(
                "  \u{2717} Hizmet başlatılamadı: {}",
                "  \u{2717} Could not start the service: {}",
                decode_oem(&o.stdout).trim()
            );
            errln!(
                "  Günlüğü kontrol edin: {}",
                "  Check the log: {}",
                log_path().display()
            );
            false
        }
        Err(e) => {
            errln!(
                "  \u{2717} sc start çalıştırılamadı: {}",
                "  \u{2717} Could not run sc start: {}",
                e
            );
            false
        }
    }
}

/// Hizmeti durdur ve gerçekten durmasını bekle.
///
/// `sc stop` beklemeden döner. Süreç kapanmadan silinen hizmet yalnızca
/// silinmek üzere işaretlenir ve ardından gelen `sc create` 1072 ile
/// başarısız olur: eski hizmet gider, yenisi kurulmaz.
fn stop_and_wait() {
    let _ = Command::new("sc").args(["stop", SERVICE_NAME]).output();
    for _ in 0..75 {
        if query_service_state(SERVICE_NAME) != windivert::ServiceState::ActiveOrPending {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

pub fn remove() -> bool {
    stop_and_wait();

    match Command::new("sc").args(["delete", SERVICE_NAME]).output() {
        Ok(o) if o.status.success() => {
            outln!(
                "  \u{2713} Hizmet kaldırıldı.",
                "  \u{2713} Service removed."
            );
            true
        }
        Ok(o) => {
            errln!(
                "  \u{2717} Hizmet kaldırılamadı: {}",
                "  \u{2717} Could not remove the service: {}",
                decode_oem(&o.stdout).trim()
            );
            false
        }
        Err(e) => {
            errln!(
                "  \u{2717} sc komutu çalıştırılamadı: {}",
                "  \u{2717} Could not run sc: {}",
                e
            );
            false
        }
    }
}

define_windows_service!(ffi_service_main, service_main);

/// SCM giriş noktası. Yalnızca Hizmet Denetim Yöneticisi tarafından
/// başlatıldığında çalışır; elle çağrılırsa dispatcher hata döner.
pub fn run() {
    if let Err(e) = service_dispatcher::start(SERVICE_NAME, ffi_service_main) {
        log(&trf!(
            "dispatcher başlatılamadı: {}",
            "could not start the dispatcher: {}",
            e
        ));
        errln!(
            "Bu komut Hizmet Denetim Yöneticisi içindir.",
            "This command is for the Service Control Manager."
        );
        errln!(
            "Elle başlatmak için: tlk-dpi start",
            "To start by hand: tlk-dpi start"
        );
        std::process::exit(1);
    }
}

fn service_main(_arguments: Vec<OsString>) {
    if let Err(e) = serve() {
        log(&trf!("hizmet hatası: {}", "service error: {}", e));
    }
}

fn serve() -> Result<(), windows_service::Error> {
    // Durdurma isteği motor kurulmadan da gelebilir; bayrak o yarışı kapatır.
    let token: Arc<Mutex<Option<ShutdownToken>>> = Arc::new(Mutex::new(None));
    let stop_requested = Arc::new(AtomicBool::new(false));

    let handler_token = Arc::clone(&token);
    let handler_stop = Arc::clone(&stop_requested);
    let status_handle =
        service_control_handler::register(SERVICE_NAME, move |control| match control {
            ServiceControl::Stop | ServiceControl::Shutdown => {
                handler_stop.store(true, Ordering::SeqCst);
                if let Ok(guard) = handler_token.lock() {
                    if let Some(t) = guard.as_ref() {
                        t.trigger();
                    }
                }
                ServiceControlHandlerResult::NoError
            }
            ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
            _ => ServiceControlHandlerResult::NotImplemented,
        })?;

    let report = |state: ServiceState, accept: ServiceControlAccept, exit: ServiceExitCode| {
        status_handle.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accept,
            exit_code: exit,
            checkpoint: 0,
            wait_hint: Duration::from_secs(10),
            process_id: None,
        })
    };

    report(
        ServiceState::StartPending,
        ServiceControlAccept::empty(),
        ServiceExitCode::Win32(0),
    )?;

    // binPath argümanları sürecin komut satırındadır; service_main'e gelen
    // liste yalnızca StartService çağrısının argümanlarını taşır.
    let args: Vec<String> = std::env::args().collect();
    let settings = parse_service_args(&args);
    lang::set(settings.lang());

    // Etkilesimli bir ornek calisiyorsa hizmet baslamamali: ikisi birden
    // ayni filtrelere baglanirsa her paket iki kez islenir.
    let _lock = match instance::acquire() {
        instance::Acquired::Held(lock) => Some(lock),
        instance::Acquired::Unavailable => None,
        instance::Acquired::AlreadyRunning => {
            log(t(
                "başka bir tlk-dpi örneği çalışıyor, hizmet başlatılmadı",
                "another tlk-dpi is running, service not started",
            ));
            report(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                ServiceExitCode::Win32(1),
            )?;
            return Ok(());
        }
    };

    let engine = match Engine::new(&settings) {
        Ok(e) => e,
        Err(msg) => {
            log(&trf!(
                "motor başlatılamadı: {}",
                "could not start the engine: {}",
                msg
            ));
            report(
                ServiceState::Stopped,
                ServiceControlAccept::empty(),
                // ERROR_SERVICE_SPECIFIC_ERROR yerine genel hata: ayrinti gunlukte
                ServiceExitCode::Win32(1),
            )?;
            return Ok(());
        }
    };

    // `tlk-dpi stop` hizmeti de durdurabilsin
    let remote = engine.shutdown_token();
    instance::listen_for_stop(move || remote.trigger());

    if let Ok(mut guard) = token.lock() {
        *guard = Some(engine.shutdown_token());
    }

    log(&trf!(
        "başladı \u{2014} yöntem {}, quic engelle {}",
        "started \u{2014} method {}, block quic {}",
        settings.profile().name(),
        settings.quic_block
    ));

    report(
        ServiceState::Running,
        ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN,
        ServiceExitCode::Win32(0),
    )?;

    // Motor kurulurken durdurma geldiyse hiç çalıştırmadan çık
    let exit = if stop_requested.load(Ordering::SeqCst) {
        ServiceExitCode::Win32(0)
    } else {
        match engine.run() {
            Ok(()) => {
                log(t("durduruldu", "stopped"));
                ServiceExitCode::Win32(0)
            }
            Err(msg) => {
                log(&trf!("motor hatası: {}", "engine error: {}", msg));
                ServiceExitCode::Win32(1)
            }
        }
    };

    report(ServiceState::Stopped, ServiceControlAccept::empty(), exit)?;
    Ok(())
}

/// Ayarları hizmetin komut satırına çevir; `parse_service_args` geri okur.
fn service_args(settings: &Settings) -> Vec<String> {
    // Ham dns_server değil ayrıştırılmış adres yazılır: config.json'daki
    // serbest metin SYSTEM komut satırına argüman sokamamalı.
    let dns = settings.dns();
    let mut args = vec![
        "-m".to_string(),
        settings.method.to_string(),
        "--dns".to_string(),
        Ipv4Addr::from(dns.addr).to_string(),
        "--dns-port".to_string(),
        dns.port.to_string(),
        // LocalSystem kullanıcının dilini bilmez; günlük onun dilinde yazılsın
        "--lang".to_string(),
        settings.lang().code().to_string(),
    ];
    if !settings.quic_block {
        args.push("--no-quic".to_string());
    }
    args
}

/// Hizmet komut satırındaki bayrakları ayarlara çevir.
fn parse_service_args(args: &[String]) -> Settings {
    let mut settings = Settings::default();

    for (i, arg) in args.iter().enumerate() {
        match arg.as_str() {
            "-m" | "--method" => {
                if let Some(n) = args.get(i + 1).and_then(|v| v.parse::<usize>().ok()) {
                    settings.method = n;
                }
            }
            "--dns" => {
                if let Some(addr) = args.get(i + 1) {
                    settings.dns_server = addr.clone();
                }
            }
            "--dns-port" => {
                if let Some(port) = args.get(i + 1).and_then(|v| v.parse().ok()) {
                    settings.dns_port = port;
                }
            }
            "--lang" => settings.lang = args.get(i + 1).and_then(|v| Lang::from_code(v)),
            "--no-quic" => settings.quic_block = false,
            _ => {}
        }
    }
    settings
}

/// Hizmet konsolsuz çalışır; stdout hiçbir yere gitmez.
/// ProgramData makine genelinde ve LocalSystem için yazılabilir.
pub fn log_path() -> PathBuf {
    let base = std::env::var("PROGRAMDATA").unwrap_or_else(|_| "C:\\ProgramData".to_string());
    PathBuf::from(base).join("tlk-dpi").join("service.log")
}

fn log(message: &str) {
    let path = log_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{} {}", now(), message);
    }
}

/// `sc` çıktısını konsolun OEM kod sayfasından çevir.
///
/// Yakalanan çıktı UTF-8 değil, sistemin OEM kod sayfasındadır (Türkçe
/// Windows'ta CP857); doğrudan basmak "Erişim" yerine "Eri?im" verir.
fn decode_oem(bytes: &[u8]) -> String {
    use windows_sys::Win32::Globalization::{MultiByteToWideChar, CP_OEMCP, MB_ERR_INVALID_CHARS};

    if bytes.is_empty() {
        return String::new();
    }

    let needed = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        )
    };
    if needed <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }

    let mut wide = vec![0u16; needed as usize];
    let written = unsafe {
        MultiByteToWideChar(
            CP_OEMCP,
            MB_ERR_INVALID_CHARS,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            needed,
        )
    };
    if written <= 0 {
        return String::from_utf8_lossy(bytes).into_owned();
    }

    String::from_utf16_lossy(&wide[..written as usize])
}

/// Yerel saat damgası. Hizmet günlüğünün tek başına okunabilir olması için
/// gerekli; Olay Görüntüleyici yalnızca başlat/durdur olaylarını damgalar.
fn now() -> String {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;

    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hizmet_argumanlari_ayristirilir() {
        let s = parse_service_args(&["service".into(), "run".into()]);
        assert_eq!(s.method, 1);
        assert!(s.quic_block, "varsayilan QUIC engelleme acik");

        let s = parse_service_args(&["run".into(), "-m".into(), "5".into(), "--no-quic".into()]);
        assert_eq!(s.method, 5);
        assert!(!s.quic_block);

        // Bozuk deger varsayilani bozmamali
        let s = parse_service_args(&["-m".into(), "abc".into()]);
        assert_eq!(s.method, 1);
    }

    #[test]
    fn kurulan_ayarlar_hizmette_aynen_okunur() {
        let saved = Settings {
            method: 5,
            quic_block: false,
            dns_server: "9.9.9.9".into(),
            dns_port: 9953,
            lang: Some(Lang::En),
        };
        let s = parse_service_args(&service_args(&saved));
        assert_eq!(s.method, 5);
        assert!(!s.quic_block);
        assert_eq!(s.dns().addr, [9, 9, 9, 9]);
        assert_eq!(s.dns().port, 9953);
        assert_eq!(s.lang, Some(Lang::En));

        // Serbest metin komut satirina sizmamali
        let dirty = Settings {
            dns_server: "1.1.1.1 --no-quic".into(),
            ..Settings::default()
        };
        assert!(!service_args(&dirty).join(" ").contains("--no-quic"));
    }

    #[test]
    fn gunluk_yolu_programdata_altinda() {
        let p = log_path();
        assert!(p.ends_with("tlk-dpi\\service.log"), "{:?}", p);
        assert!(p.is_absolute());
    }
}
