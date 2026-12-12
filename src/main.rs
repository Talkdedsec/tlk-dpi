// Makrolari oteki moduller kullanir, once gelmeli
#[macro_use]
mod lang;

mod blocklist;
mod config;
mod engine;
mod instance;
mod service;
mod ui;

use crate::lang::t;
use std::env;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = env::args().collect();
    lang::set(config::Settings::load().lang());

    if args.len() < 2 {
        interactive_mode(false);
        return;
    }

    match args[1].as_str() {
        "menu" => interactive_mode(true),
        "start" => {
            let method = parse_method_arg(&args[2..]);
            start_mode(method);
        }
        "stop" => stop_mode(),
        "service" => {
            if args.len() > 2 {
                match args[2].as_str() {
                    "install" | "kur" => {
                        if !service::install() {
                            process::exit(1);
                        }
                    }
                    "remove" | "kaldir" => {
                        if !service::remove() {
                            process::exit(1);
                        }
                    }
                    "run" => service::run(),
                    _ => {
                        errln!(
                            "Bilinmeyen service komutu: {}",
                            "Unknown service command: {}",
                            args[2]
                        );
                        process::exit(1);
                    }
                }
            } else {
                errln!(
                    "Kullanım: tlk-dpi service [install|remove]",
                    "Usage: tlk-dpi service [install|remove]"
                );
                process::exit(1);
            }
        }
        "status" | "durum" => status_mode(),
        "test" | "dogrula" => diagnose_mode(),
        "--help" | "-h" | "help" | "yardim" => print_help(),
        _ => {
            errln!("Bilinmeyen komut: {}", "Unknown command: {}", args[1]);
            print_help();
            process::exit(1);
        }
    }
}

/// Etkileşimli oturumun sonucu. Terminal eski haline döndükten sonra
/// raporlanır — alternate screen içinde basılan hiçbir şey kalıcı olmaz.
enum Outcome {
    Cancelled,
    SwitchMethod,
    Done { secs: u64, packets: u64, split: u64 },
    Failed(String),
}

fn interactive_mode(open_menu_first: bool) {
    if !is_admin() {
        errln!(
            "  tlk-dpi yönetici hakları gerektirir.",
            "  tlk-dpi needs administrator rights."
        );
        errln!(
            "  Sağ tık \u{2192} Yönetici olarak çalıştır",
            "  Right-click \u{2192} Run as administrator"
        );
        ui::hold_console();
        process::exit(1);
    }

    let lock = match acquire_or_take_over() {
        Some(lock) => lock,
        None => return,
    };

    // Tek bir durdurma dinleyicisi açılır; yöntem değiştirilse bile
    // `tlk-dpi stop` her zaman güncel motoru durdurur.
    let active_token: Arc<Mutex<Option<engine::ShutdownToken>>> = Arc::new(Mutex::new(None));
    let stop_requested = Arc::new(AtomicBool::new(false));
    {
        let token_slot = Arc::clone(&active_token);
        let stop_flag = Arc::clone(&stop_requested);
        instance::listen_for_stop(move || {
            stop_flag.store(true, Ordering::SeqCst);
            if let Ok(guard) = token_slot.lock() {
                if let Some(t) = guard.as_ref() {
                    t.trigger();
                }
            }
        });
    }

    // Argümansız açılışta doğrudan kayıtlı yöntemle (varsayılan: Standart)
    // başlanır; istenirse panelde `m` veya `tlk-dpi menu` ile menü açılır.
    let outcome = {
        let _guard = ui::TermGuard::enter();
        ui::logo::show_animation();
        if !fix_startup_problems(&stop_requested) {
            return;
        }
        let mut settings = if open_menu_first {
            match ui::menu::show(&stop_requested) {
                Some(s) => s,
                None => return,
            }
        } else {
            config::Settings::load()
        };

        loop {
            if stop_requested.load(Ordering::SeqCst) {
                break Outcome::Cancelled;
            }
            match run_with_dashboard(&settings, &active_token, &stop_requested) {
                Outcome::SwitchMethod => match ui::menu::show(&stop_requested) {
                    Some(next) => settings = next,
                    None => break Outcome::Cancelled,
                },
                Outcome::Failed(msg) => {
                    if !retry_after_failure(&msg, &stop_requested)
                        || !fix_startup_problems(&stop_requested)
                    {
                        break Outcome::Failed(msg);
                    }
                }
                other => break other,
            }
        }
    };
    // _guard drop → terminal eski haline döner

    // Motor durdu: özet ekranında tuş beklerken kilidi tutmak, devralmak
    // isteyen yeni örneği bekletirdi
    drop(lock);

    match outcome {
        Outcome::Cancelled | Outcome::SwitchMethod => {}
        Outcome::Done {
            secs,
            packets,
            split,
        } => {
            println!();
            outln!("  \u{25b8} Durduruldu.", "  \u{25b8} Stopped.");
            outln!(
                "  \u{25b8} Süre {}  \u{00b7}  paket {}  \u{00b7}  bölme {}",
                "  \u{25b8} Uptime {}  \u{00b7}  packets {}  \u{00b7}  splits {}",
                ui::clock(secs),
                ui::group(packets),
                ui::group(split)
            );
            println!();
            ui::hold_console();
        }
        Outcome::Failed(msg) => {
            eprintln!();
            errln!("  Başlatılamadı: {}", "  Could not start: {}", msg);
            maybe_print_dll_hint(&msg);
            // Kullanici hatayi sorun ekraninda gordu ve cikmayi secti
            process::exit(1);
        }
    }
}

/// Tek örnek kilidini al; başka örnek çalışıyorsa durdurmayı öner.
///
/// Dış None: kullanıcı çıktı. İç None: kilit kurulamadı, koruma olmadan
/// devam edilir (bir mutex hatası yüzünden aracı çalıştırmamak yanlış olur).
fn acquire_or_take_over() -> Option<Option<instance::Lock>> {
    let mut detail = t(
        "İki örnek paketleri iki kez işler ve bağlantıları bozar.",
        "Two copies would process every packet twice and break connections.",
    );
    loop {
        match instance::acquire() {
            instance::Acquired::Held(lock) => return Some(Some(lock)),
            instance::Acquired::Unavailable => return Some(None),
            instance::Acquired::AlreadyRunning => {}
        }

        let _guard = ui::TermGuard::enter();
        let options = [
            t(
                "Çalışanı durdur ve devam et",
                "Stop the other one and continue",
            ),
            t("Çık", "Quit"),
        ];
        // Kilit henüz bizde değil: bu ekranı durduracak bir sinyal yok
        let stop = AtomicBool::new(false);
        if ui::problem::ask(
            t("tlk-dpi zaten çalışıyor", "tlk-dpi is already running"),
            detail,
            &options,
            &stop,
        ) != Some(0)
        {
            return None;
        }
        if !stop_running_instance() {
            detail = t(
                "Çalışan örnek durdurulamadı. Penceresini kapatıp tekrar deneyin.",
                "The running copy could not be stopped. Close its window and try again.",
            );
        }
    }
}

/// Çalışan örneğe durma isteği gönder ve kilidi bırakmasını bekle.
fn stop_running_instance() -> bool {
    request_stop();
    for _ in 0..50 {
        if !instance::is_running() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    false
}

/// Motor açılmadan görülebilen sorunları çözümüyle birlikte sor.
/// Kullanıcı çıkmayı seçerse false döner.
fn fix_startup_problems(stop: &AtomicBool) -> bool {
    let mut fix_error = None;
    loop {
        let (title, detail, label, fix): (_, _, _, fn() -> Result<(), String>) =
            if let Err(msg) = engine::windivert::check_files() {
                (
                    t(
                        "WinDivert dosyaları eksik ya da bozuk",
                        "WinDivert files are missing or damaged",
                    ),
                    msg,
                    t(
                        "Dosyaları onar ve devam et",
                        "Repair the files and continue",
                    ),
                    engine::windivert::restore_files,
                )
            } else if config::Settings::is_broken() {
                (
                    t(
                        "Ayar dosyası okunamıyor",
                        "The settings file cannot be read",
                    ),
                    t(
                        "Eski dosya config.json.bozuk adıyla saklanır.",
                        "The old file is kept as config.json.bozuk.",
                    )
                    .to_string(),
                    t(
                        "Standart ayarlara dön ve devam et",
                        "Go back to Standard settings and continue",
                    ),
                    || {
                        config::Settings::reset()
                            .map_err(|e| trf!("Sıfırlanamadı: {}", "Could not reset: {}", e))
                    },
                )
            } else {
                return true;
            };

        let detail = fix_error.take().unwrap_or(detail);
        if ui::problem::ask(title, &detail, &[label, t("Çık", "Quit")], stop) != Some(0) {
            return false;
        }
        fix_error = fix().err();
    }
}

/// Motor başlamadı ya da çalışırken durdu: tekrar denensin mi?
fn retry_after_failure(msg: &str, stop: &AtomicBool) -> bool {
    let mut options = vec![t("Tekrar dene", "Try again")];
    // Anti-cheat açıkken sürücüyü sıfırlamak işe yaramaz, oyunun kapanması gerekir
    if engine::windivert::active_anticheat_drivers().is_empty() {
        options.push(t(
            "WinDivert sürücüsünü sıfırla ve tekrar dene",
            "Reset the WinDivert driver and try again",
        ));
    }
    options.push(t("Çık", "Quit"));

    match ui::problem::ask(t("Başlatılamadı", "Could not start"), msg, &options, stop) {
        Some(0) => true,
        Some(1) if options.len() == 3 => {
            engine::windivert::cleanup_stale_driver();
            true
        }
        _ => false,
    }
}

fn report_already_running() {
    eprintln!();
    errln!(
        "  tlk-dpi zaten çalışıyor.",
        "  tlk-dpi is already running."
    );
    errln!(
        "  İki örnek paketleri iki kez işler ve bağlantıları bozar.",
        "  Two copies would process every packet twice and break connections."
    );
    eprintln!();
    errln!(
        "  Çalışan örneği durdurmak için: tlk-dpi stop",
        "  To stop the running copy: tlk-dpi stop"
    );
    eprintln!();
    ui::hold_console();
}

/// Motoru arka thread'de çalıştırıp canlı durum ekranını göster.
fn run_with_dashboard(
    settings: &config::Settings,
    active_token: &Arc<Mutex<Option<engine::ShutdownToken>>>,
    stop_requested: &Arc<AtomicBool>,
) -> Outcome {
    let engine = match engine::Engine::new(settings) {
        Ok(e) => e,
        Err(e) => return Outcome::Failed(e),
    };
    let profile = settings.profile();

    let stats = engine.stats();
    let token = engine.shutdown_token();
    // Motor thread'e tasinmadan once okunmali
    let blocklist_size = engine.blocklist_size();

    if let Ok(mut guard) = active_token.lock() {
        *guard = Some(token.clone());
    }
    if stop_requested.load(Ordering::SeqCst) {
        token.trigger();
    }

    let done = Arc::new(AtomicBool::new(false));

    let done_writer = Arc::clone(&done);
    let worker = std::thread::spawn(move || {
        let result = engine.run();
        done_writer.store(true, Ordering::SeqCst);
        result
    });

    let started = Instant::now();
    let action = ui::dashboard::run(profile, blocklist_size, &stats, &token, &done);

    let worker_result = worker.join();
    if let Ok(mut guard) = active_token.lock() {
        *guard = None;
    }

    match worker_result {
        Ok(Err(msg)) => Outcome::Failed(msg),
        _ if action == ui::dashboard::DashboardAction::OpenMenu
            && !stop_requested.load(Ordering::SeqCst) =>
        {
            Outcome::SwitchMethod
        }
        _ => Outcome::Done {
            secs: started.elapsed().as_secs(),
            packets: stats.get(&stats.packets),
            split: stats.get(&stats.split),
        },
    }
}

fn start_mode(method: Option<usize>) {
    if !is_admin() {
        errln!(
            "  tlk-dpi yönetici hakları gerektirir.",
            "  tlk-dpi needs administrator rights."
        );
        ui::hold_console();
        process::exit(1);
    }

    let _lock = match instance::acquire() {
        instance::Acquired::Held(lock) => Some(lock),
        instance::Acquired::Unavailable => None,
        instance::Acquired::AlreadyRunning => {
            report_already_running();
            process::exit(1);
        }
    };

    let mut settings = config::Settings::load();
    if let Some(n) = method {
        if config::Profile::from_index(n).is_none() {
            errln!(
                "Geçersiz yöntem numarası: {}",
                "Invalid method number: {}",
                n
            );
            process::exit(1);
        }
        settings.method = n;
    }

    start_plain(&settings);
}

/// Motoru ön planda çalıştır. Bu pencere açık kaldıkça çalışır,
/// kapatılınca durur. Arka plana atmaz.
fn start_plain(settings: &config::Settings) {
    let profile = settings.profile();

    println!();
    println!("  \u{25b8} tlk-dpi");
    outln!(
        "  \u{25b8} Yöntem: {}",
        "  \u{25b8} Method: {}",
        profile.name()
    );
    println!("  \u{25b8} {}", profile.description());
    outln!(
        "  \u{25b8} QUIC engelle: {}",
        "  \u{25b8} Block QUIC: {}",
        if settings.quic_block {
            t("açık", "on")
        } else {
            t("kapalı", "off")
        }
    );
    println!();

    let engine = match engine::Engine::new(settings) {
        Ok(e) => e,
        Err(e) => {
            errln!("  Başlatılamadı: {}", "  Could not start: {}", e);
            maybe_print_dll_hint(&e);
            ui::hold_console();
            process::exit(1);
        }
    };

    let stats = engine.stats();
    let token = engine.shutdown_token();

    let remote = token.clone();
    instance::listen_for_stop(move || remote.trigger());
    ctrlc::set_handler(move || token.trigger()).ok();

    outln!(
        "  \u{25b8} Aktif. Durdurmak için Ctrl+C",
        "  \u{25b8} Active. Press Ctrl+C to stop"
    );
    outln!(
        "  \u{25b8} Bu pencereyi kapatmak da durdurur.",
        "  \u{25b8} Closing this window stops it too."
    );
    println!();

    let done = Arc::new(AtomicBool::new(false));
    let reporter = spawn_reporter(Arc::clone(&stats), Arc::clone(&done));

    let result = engine.run();

    done.store(true, Ordering::SeqCst);
    let _ = reporter.join();
    eprintln!();

    if let Err(msg) = result {
        errln!("  Hata: {}", "  Error: {}", msg);
        process::exit(1);
    }

    outln!(
        "  \u{25b8} Durduruldu. İşlenen paket: {}",
        "  \u{25b8} Stopped. Packets processed: {}",
        ui::group(stats.get(&stats.packets))
    );
}

/// Etkileşimsiz modda tek satırlık canlı sayaç.
fn spawn_reporter(
    stats: Arc<engine::stats::Stats>,
    done: Arc<AtomicBool>,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        while !done.load(Ordering::Relaxed) {
            eprint!(
                "\r  \u{25b8} {} {}  {} {}  dns {}  quic {}   ",
                t("paket", "packets"),
                ui::group(stats.get(&stats.packets)),
                t("bölme", "split"),
                ui::group(stats.get(&stats.split)),
                ui::group(stats.get(&stats.dns)),
                ui::group(stats.get(&stats.quic))
            );
            std::thread::sleep(Duration::from_secs(1));
        }
    })
}

/// Çalışan örneği durdur. Hizmet de etkileşimli örnek de aynı
/// adlandırılmış olayı dinlediği için ikisi için de çalışır.
fn stop_mode() {
    if request_stop() {
        outln!(
            "  \u{2713} Durdurma sinyali gönderildi.",
            "  \u{2713} Stop signal sent."
        );
    } else {
        errln!(
            "  Çalışan tlk-dpi bulunamadı.",
            "  No running tlk-dpi found."
        );
    }
}

fn request_stop() -> bool {
    // Olay yoksa hizmet SCM uzerinden durdurulmayi bekliyor olabilir
    instance::send_stop()
        || std::process::Command::new("sc")
            .args(["stop", "tlk-dpi"])
            .output()
            .is_ok_and(|o| o.status.success())
}

fn status_mode() {
    outln!("  tlk-dpi durum:", "  tlk-dpi status:");

    if instance::is_running() {
        outln!("  \u{25b8} Çalışıyor", "  \u{25b8} Running");
    } else {
        outln!("  \u{25b8} Çalışmıyor", "  \u{25b8} Not running");
    }

    let output = std::process::Command::new("sc")
        .args(["query", "tlk-dpi"])
        .output();
    match output {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            if text.contains("RUNNING") {
                outln!(
                    "  \u{25b8} Hizmet: Çalışıyor",
                    "  \u{25b8} Service: running"
                );
            } else if text.contains("STOPPED") {
                outln!(
                    "  \u{25b8} Hizmet: Durdurulmuş",
                    "  \u{25b8} Service: stopped"
                );
            } else {
                outln!(
                    "  \u{25b8} Hizmet durumu bilinmiyor",
                    "  \u{25b8} Service state unknown"
                );
            }
        }
        _ => outln!(
            "  \u{25b8} Hizmet kurulu değil.",
            "  \u{25b8} Service not installed."
        ),
    }

    if let Some(profile) = config::Profile::load_saved() {
        outln!(
            "  \u{25b8} Son yöntem: {}",
            "  \u{25b8} Last method: {}",
            profile.name()
        );
    }
}

/// Motorun hangi aşamada tıkandığını adım adım göster.
fn diagnose_mode() {
    let settings = config::Settings::load();

    println!();
    outln!(
        "  tlk-dpi {} \u{2014} doğrulama",
        "  tlk-dpi {} \u{2014} setup check",
        ui::VERSION
    );
    println!();
    outln!(
        "  {} Yönetici hakları",
        "  {} Administrator rights",
        if is_admin() { "\u{2713}" } else { "\u{2717}" }
    );
    if !is_admin() {
        outln!(
            "    WinDivert sürücüsü yönetici olmadan açılamaz.",
            "    The WinDivert driver cannot be opened without them."
        );
    }

    let list = blocklist::Blocklist::load();
    outln!(
        "  \u{25b8} Liste: {}",
        "  \u{25b8} List: {}",
        blocklist::path().display()
    );
    if list.is_empty() {
        outln!(
            "    Yok ya da boş \u{2014} her istek işlenir.",
            "    Missing or empty \u{2014} every request is processed."
        );
        outln!(
            "    Yalnızca belirli alanlara dokunmak için bu dosyaya",
            "    To touch only some domains, put one domain per line"
        );
        outln!(
            "    satır başına bir alan adı yazın (# yorum, *. joker).",
            "    in this file (# comment, *. wildcard)."
        );
    } else {
        outln!(
            "    {} alan \u{2014} yalnızca bunlara müdahale edilir.",
            "    {} domains \u{2014} only these are touched.",
            list.len()
        );
    }

    let mut failed = false;
    for (step, result) in engine::diagnose(&settings) {
        match result {
            Ok(()) => println!("  \u{2713} {}", step),
            Err(msg) => {
                failed = true;
                println!("  \u{2717} {}", step);
                println!("    {}", msg);
            }
        }
    }

    println!();
    if failed || !is_admin() {
        outln!(
            "  Motor bu hâliyle başlamaz.",
            "  The engine cannot start like this."
        );
    } else {
        outln!("  Her şey hazır.", "  All ready.");
    }
    println!();
    ui::hold_console();
}

fn needs_dll_hint(msg: &str) -> bool {
    msg.contains("WinDivert.dll")
        || msg.contains("WinDivert64.sys")
        || msg.contains(t("bulunamadı", "not found"))
        || msg.contains(t("(kod 2)", "(code 2)"))
        || msg.contains(t("(kod 126)", "(code 126)"))
}

fn maybe_print_dll_hint(msg: &str) {
    if needs_dll_hint(msg) {
        eprintln!();
        errln!(
            "  WinDivert.dll ve WinDivert64.sys dosyalarının",
            "  Make sure WinDivert.dll and WinDivert64.sys"
        );
        errln!(
            "  exe ile aynı klasörde olduğundan emin olun.",
            "  are in the same folder as the exe."
        );
    }
}

fn print_help() {
    outln!(
        "  tlk-dpi {} - DPI aşma aracı",
        "  tlk-dpi {} - DPI bypass tool",
        ui::VERSION
    );
    println!();
    outln!("  Kullanım:", "  Usage:");
    outln!(
        "    tlk-dpi                  Doğrudan başlat (kayıtlı/Standart yöntem)",
        "    tlk-dpi                  Start right away (saved/Standard method)"
    );
    outln!(
        "    tlk-dpi menu             Yöntem ve dil menüsü",
        "    tlk-dpi menu             Method and language menu"
    );
    outln!(
        "    tlk-dpi start [-m N]     Konsol modunda başlat (N: 1-7)",
        "    tlk-dpi start [-m N]     Start in plain console mode (N: 1-7)"
    );
    outln!(
        "    tlk-dpi stop             Durdur",
        "    tlk-dpi stop             Stop"
    );
    outln!(
        "    tlk-dpi status           Durum göster",
        "    tlk-dpi status           Show the state"
    );
    outln!(
        "    tlk-dpi test             Kurulumu doğrula",
        "    tlk-dpi test             Check the setup"
    );
    outln!(
        "    tlk-dpi service install  Hizmet kur (açılışta başlar)",
        "    tlk-dpi service install  Install as a service (starts with Windows)"
    );
    outln!(
        "    tlk-dpi service remove   Hizmeti kaldır",
        "    tlk-dpi service remove   Remove the service"
    );
    println!();
    outln!("  Yöntemler:", "  Methods:");
    for p in config::Profile::all() {
        println!("    {}. {}", p.index(), p.name());
    }
}

fn parse_method_arg(args: &[String]) -> Option<usize> {
    let mut i = 0;
    while i < args.len() {
        if (args[i] == "-m" || args[i] == "--method") && i + 1 < args.len() {
            return args[i + 1].parse().ok();
        }
        i += 1;
    }
    None
}

fn is_admin() -> bool {
    unsafe { windows_sys::Win32::UI::Shell::IsUserAnAdmin() != 0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dll_ipucu_ingilizcede_de_calisir() {
        lang::set(lang::Lang::En);
        assert!(needs_dll_hint("WinDivertRecv not found: os error 127"));
        assert!(needs_dll_hint("WinDivertOpen failed (code 2): missing"));
        assert!(!needs_dll_hint(
            "WinDivertOpen failed (code 5): Administrator rights are needed."
        ));
    }

    #[test]
    fn dll_ipucu_yalnizca_dosya_hatalarinda_gosterilir() {
        assert!(needs_dll_hint("WinDivert.dll bulunamadı."));
        assert!(needs_dll_hint("WinDivertOpen bulunamadı: symbol not found"));
        assert!(needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen başarısız (kod 2): WinDivert64.sys bulunamadı"
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen başarısız (kod -2144206838 / FWP_E_IN_USE): Anti-cheat sürücüsü aktif"
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen başarısız (kod -2144206839 / FWP_E_ALREADY_EXISTS): Önceki WinDivert WFP alt katmanları temizlenmemiş."
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen başarısız (kod 5): Yönetici hakları gerekli."
        ));
    }
}
