mod blocklist;
mod config;
mod engine;
mod instance;
mod service;
mod ui;

use std::env;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = env::args().collect();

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
                        eprintln!("Bilinmeyen service komutu: {}", args[2]);
                        process::exit(1);
                    }
                }
            } else {
                eprintln!("Kullanim: tlk-dpi service [install|remove]");
                process::exit(1);
            }
        }
        "status" | "durum" => status_mode(),
        "test" | "dogrula" => diagnose_mode(),
        "--help" | "-h" | "help" | "yardim" => print_help(),
        _ => {
            eprintln!("Bilinmeyen komut: {}", args[1]);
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
        eprintln!("  tlk-dpi yonetici haklari gerektirir.");
        eprintln!("  Sag tik \u{2192} Yonetici olarak calistir");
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
            println!("  \u{25b8} Durduruldu.");
            println!(
                "  \u{25b8} Sure {}  \u{00b7}  paket {}  \u{00b7}  bolme {}",
                ui::clock(secs),
                ui::group(packets),
                ui::group(split)
            );
            println!();
            ui::hold_console();
        }
        Outcome::Failed(msg) => {
            eprintln!();
            eprintln!("  Baslatilamadi: {}", msg);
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
    let mut detail = "Iki ornek paketleri iki kez isler ve baglantilari bozar.";
    loop {
        match instance::acquire() {
            instance::Acquired::Held(lock) => return Some(Some(lock)),
            instance::Acquired::Unavailable => return Some(None),
            instance::Acquired::AlreadyRunning => {}
        }

        let _guard = ui::TermGuard::enter();
        let options = ["Calisani durdur ve devam et", "Cik"];
        // Kilit henüz bizde değil: bu ekranı durduracak bir sinyal yok
        let stop = AtomicBool::new(false);
        if ui::problem::ask("tlk-dpi zaten calisiyor", detail, &options, &stop) != Some(0) {
            return None;
        }
        if !stop_running_instance() {
            detail = "Calisan ornek durdurulamadi. Penceresini kapatip tekrar deneyin.";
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
                    "WinDivert dosyalari eksik ya da bozuk",
                    msg,
                    "Dosyalari onar ve devam et",
                    engine::windivert::restore_files,
                )
            } else if config::Settings::is_broken() {
                (
                    "Ayar dosyasi okunamiyor",
                    "Eski dosya config.json.bozuk adiyla saklanir.".to_string(),
                    "Standart ayarlara don ve devam et",
                    || config::Settings::reset().map_err(|e| format!("Sifirlanamadi: {}", e)),
                )
            } else {
                return true;
            };

        let detail = fix_error.take().unwrap_or(detail);
        if ui::problem::ask(title, &detail, &[label, "Cik"], stop) != Some(0) {
            return false;
        }
        fix_error = fix().err();
    }
}

/// Motor başlamadı ya da çalışırken durdu: tekrar denensin mi?
fn retry_after_failure(msg: &str, stop: &AtomicBool) -> bool {
    let mut options = vec!["Tekrar dene"];
    // Anti-cheat açıkken sürücüyü sıfırlamak işe yaramaz, oyunun kapanması gerekir
    if engine::windivert::active_anticheat_drivers().is_empty() {
        options.push("WinDivert surucusunu sifirla ve tekrar dene");
    }
    options.push("Cik");

    match ui::problem::ask("Baslatilamadi", msg, &options, stop) {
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
    eprintln!("  tlk-dpi zaten calisiyor.");
    eprintln!("  Iki ornek paketleri iki kez isler ve baglantilari bozar.");
    eprintln!();
    eprintln!("  Calisan ornegi durdurmak icin: tlk-dpi stop");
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
        eprintln!("  tlk-dpi yonetici haklari gerektirir.");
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
            eprintln!("Gecersiz yontem numarasi: {}", n);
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
    println!("  \u{25b8} Yontem: {}", profile.name());
    println!("  \u{25b8} {}", profile.description());
    println!(
        "  \u{25b8} QUIC engelle: {}",
        if settings.quic_block {
            "acik"
        } else {
            "kapali"
        }
    );
    println!();

    let engine = match engine::Engine::new(settings) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("  Baslatilamadi: {}", e);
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

    println!("  \u{25b8} Aktif. Durdurmak icin Ctrl+C");
    println!("  \u{25b8} Bu pencereyi kapatmak da durdurur.");
    println!();

    let done = Arc::new(AtomicBool::new(false));
    let reporter = spawn_reporter(Arc::clone(&stats), Arc::clone(&done));

    let result = engine.run();

    done.store(true, Ordering::SeqCst);
    let _ = reporter.join();
    eprintln!();

    if let Err(msg) = result {
        eprintln!("  Hata: {}", msg);
        process::exit(1);
    }

    println!(
        "  \u{25b8} Durduruldu. Islenen paket: {}",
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
                "\r  \u{25b8} paket {}  bolme {}  dns {}  quic {}   ",
                ui::group(stats.get(&stats.packets)),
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
        println!("  \u{2713} Durdurma sinyali gonderildi.");
    } else {
        eprintln!("  Calisan tlk-dpi bulunamadi.");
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
    println!("  tlk-dpi durum:");

    if instance::is_running() {
        println!("  \u{25b8} Calisiyor");
    } else {
        println!("  \u{25b8} Calismiyor");
    }

    let output = std::process::Command::new("sc")
        .args(["query", "tlk-dpi"])
        .output();
    match output {
        Ok(o) if o.status.success() => {
            let text = String::from_utf8_lossy(&o.stdout);
            if text.contains("RUNNING") {
                println!("  \u{25b8} Hizmet: Calisiyor");
            } else if text.contains("STOPPED") {
                println!("  \u{25b8} Hizmet: Durdurulmus");
            } else {
                println!("  \u{25b8} Hizmet durumu bilinmiyor");
            }
        }
        _ => println!("  \u{25b8} Hizmet kurulu degil."),
    }

    if let Some(profile) = config::Profile::load_saved() {
        println!("  \u{25b8} Son yontem: {}", profile.name());
    }
}

/// Motorun hangi aşamada tıkandığını adım adım göster.
fn diagnose_mode() {
    let settings = config::Settings::load();

    println!();
    println!("  tlk-dpi {} \u{2014} dogrulama", ui::VERSION);
    println!();
    println!(
        "  {} Yonetici haklari",
        if is_admin() { "\u{2713}" } else { "\u{2717}" }
    );
    if !is_admin() {
        println!("    WinDivert surucusu yonetici olmadan acilamaz.");
    }

    let list = blocklist::Blocklist::load();
    println!("  \u{25b8} Liste: {}", blocklist::path().display());
    if list.is_empty() {
        println!("    Yok ya da bos \u{2014} her istek islenir.");
        println!("    Yalnizca belirli alanlara dokunmak icin bu dosyaya");
        println!("    satir basina bir alan adi yazin (# yorum, *. joker).");
    } else {
        println!(
            "    {} alan \u{2014} yalnizca bunlara mudahale edilir.",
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
        println!("  Motor bu haliyle baslamaz.");
    } else {
        println!("  Her sey hazir.");
    }
    println!();
    ui::hold_console();
}

fn needs_dll_hint(msg: &str) -> bool {
    msg.contains("WinDivert.dll")
        || msg.contains("WinDivert64.sys")
        || msg.contains("bulunamadi")
        || msg.contains("yuklenemedi")
        || msg.contains("(kod 2)")
        || msg.contains("(kod 126)")
}

fn maybe_print_dll_hint(msg: &str) {
    if needs_dll_hint(msg) {
        eprintln!();
        eprintln!("  WinDivert.dll ve WinDivert64.sys dosyalarinin");
        eprintln!("  exe ile ayni klasorde oldugundan emin olun.");
    }
}

fn print_help() {
    println!("  tlk-dpi {} - DPI asma araci", ui::VERSION);
    println!();
    println!("  Kullanim:");
    println!("    tlk-dpi              Dogrudan baslat (kayitli/Standart yontem)");
    println!("    tlk-dpi menu         Yontem secim menusu");
    println!("    tlk-dpi start [-m N] Konsol modunda baslat (N: 1-7)");
    println!("    tlk-dpi stop         Durdur");
    println!("    tlk-dpi status       Durum goster");
    println!("    tlk-dpi test         Kurulumu dogrula");
    println!("    tlk-dpi service install  Hizmet kur (acilista baslar)");
    println!("    tlk-dpi service remove   Hizmeti kaldir");
    println!();
    println!("  Yontemler:");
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
    fn dll_ipucu_yalnizca_dosya_hatalarinda_gosterilir() {
        assert!(needs_dll_hint("WinDivert.dll bulunamadi."));
        assert!(needs_dll_hint("WinDivertOpen bulunamadi: symbol not found"));
        assert!(needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen basarisiz (kod 2): WinDivert64.sys bulunamadi"
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen basarisiz (kod -2144206838 / FWP_E_IN_USE): Anti-cheat surucusu aktif"
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen basarisiz (kod -2144206839 / FWP_E_ALREADY_EXISTS): Onceki WinDivert WFP alt katmanlari temizlenmemis."
        ));
        assert!(!needs_dll_hint(
            "TCP 80/443 \u{2014} WinDivertOpen basarisiz (kod 5): Yonetici haklari gerekli."
        ));
    }
}
