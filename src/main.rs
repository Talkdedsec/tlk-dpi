mod blocklist;
mod config;
mod engine;
mod instance;
mod service;
mod ui;

use std::env;
use std::process;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn main() {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        interactive_mode();
        return;
    }

    match args[1].as_str() {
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
    Done { secs: u64, packets: u64, split: u64 },
    Failed(String),
}

fn interactive_mode() {
    if !is_admin() {
        eprintln!("  tlk-dpi yonetici haklari gerektirir.");
        eprintln!("  Sag tik \u{2192} Yonetici olarak calistir");
        ui::hold_console();
        process::exit(1);
    }

    // Kilit kurulamazsa koruma olmadan devam edilir: bir mutex hatası
    // yüzünden aracı hiç çalıştırmamak yanlış olur.
    let _lock = match instance::acquire() {
        instance::Acquired::Held(lock) => Some(lock),
        instance::Acquired::Unavailable => None,
        instance::Acquired::AlreadyRunning => {
            report_already_running();
            return;
        }
    };

    // Logo, menü ve çalışma ekranı tek bir alternate screen içinde yaşar.
    let outcome = {
        let _guard = ui::TermGuard::enter();
        ui::logo::show_animation();
        match ui::menu::show() {
            Some(settings) => run_with_dashboard(&settings),
            None => Outcome::Cancelled,
        }
    };
    // _guard drop → terminal eski haline döner

    match outcome {
        Outcome::Cancelled => {}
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
            print_dll_hint();
            // Explorer'dan calistirildiysa pencere mesajla birlikte kapanirdi
            ui::hold_console();
            process::exit(1);
        }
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
fn run_with_dashboard(settings: &config::Settings) -> Outcome {
    let engine = match engine::Engine::new(settings) {
        Ok(e) => e,
        Err(e) => return Outcome::Failed(e),
    };
    let profile = settings.profile();

    let stats = engine.stats();
    let token = engine.shutdown_token();
    // Motor thread'e tasinmadan once okunmali
    let blocklist_size = engine.blocklist_size();

    // `tlk-dpi stop` baska bir pencereden durdurabilsin
    let remote = token.clone();
    instance::listen_for_stop(move || remote.trigger());

    let done = Arc::new(AtomicBool::new(false));

    let done_writer = Arc::clone(&done);
    let worker = std::thread::spawn(move || {
        let result = engine.run();
        done_writer.store(true, Ordering::SeqCst);
        result
    });

    let started = Instant::now();
    ui::dashboard::run(profile, blocklist_size, &stats, &token, &done);

    match worker.join() {
        Ok(Err(msg)) => Outcome::Failed(msg),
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
        if settings.quic_block { "acik" } else { "kapali" }
    );
    println!();

    let engine = match engine::Engine::new(settings) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("  Baslatilamadi: {}", e);
            print_dll_hint();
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
    if instance::send_stop() {
        println!("  \u{2713} Durdurma sinyali gonderildi.");
        return;
    }

    // Olay yoksa hizmet SCM uzerinden durdurulmayi bekliyor olabilir
    let stopped = std::process::Command::new("sc")
        .args(["stop", "tlk-dpi"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);

    if stopped {
        println!("  \u{2713} Hizmet durduruldu.");
    } else {
        eprintln!("  Calisan tlk-dpi bulunamadi.");
    }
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
        if is_admin() {
            "\u{2713}"
        } else {
            "\u{2717}"
        }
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
        println!("    {} alan \u{2014} yalnizca bunlara mudahale edilir.", list.len());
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

fn print_dll_hint() {
    eprintln!();
    eprintln!("  WinDivert.dll ve WinDivert64.sys dosyalarinin");
    eprintln!("  exe ile ayni klasorde oldugundan emin olun.");
}

fn print_help() {
    println!("  tlk-dpi {} - DPI asma araci", ui::VERSION);
    println!();
    println!("  Kullanim:");
    println!("    tlk-dpi              Etkilesimli menu");
    println!("    tlk-dpi start [-m N] Dogrudan baslat (N: 1-7)");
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
    std::process::Command::new("net")
        .args(["session"])
        .stdout(process::Stdio::null())
        .stderr(process::Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}
