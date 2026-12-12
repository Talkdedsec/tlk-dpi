use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const FILES: [&str; 2] = ["WinDivert.dll", "WinDivert64.sys"];

fn main() {
    let out_dir = env::var("OUT_DIR").unwrap();
    // OUT_DIR derinligi cargo surumune gore degisir; `build` klasorunun ustu sabittir
    let target_dir = Path::new(&out_dir)
        .ancestors()
        .find(|p| p.file_name().is_some_and(|n| n == "build"))
        .and_then(Path::parent)
        .expect("target directory not found")
        .to_path_buf();

    for file in FILES {
        let src = Path::new("windivert").join(file);

        // Dosya bazinda bildirilmeli: dizin icindeki bir dosyanin uzerine
        // yazmak dizinin mtime'ini degistirmiyor ve kopya guncellenmiyor.
        println!("cargo:rerun-if-changed={}", src.display());

        if !src.exists() {
            println!(
                "cargo:warning={} is missing \u{2014} the WinDivert files will not be next to the exe",
                src.display()
            );
            continue;
        }

        if let Err(e) = fs::copy(&src, target_dir.join(file)) {
            println!("cargo:warning={} could not be copied: {}", src.display(), e);
        }
    }

    check_dll_arch(&PathBuf::from("windivert").join("WinDivert.dll"));
    embed_uac_manifest();
}

/// Windows'ta çift tıklandığında otomatik UAC yönetici istemi açılması için
/// uygulama manifestini release `tlk-dpi` çalıştırılabilirine göm.
///
/// Debug/test derlemelerine eklenmez; böylece `cargo test` yönetici yetkisi
/// istemeden normal terminalde koşmaya devam eder.
fn embed_uac_manifest() {
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    if env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }

    let manifest = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap())
        .join("assets")
        .join("tlk-dpi.exe.manifest");
    println!("cargo:rerun-if-changed={}", manifest.display());

    if !manifest.exists() {
        panic!("UAC manifest not found: {}", manifest.display());
    }

    if env::var("PROFILE").as_deref() != Ok("release") {
        return;
    }

    println!("cargo:rustc-link-arg-bin=tlk-dpi=/MANIFEST:EMBED");
    println!("cargo:rustc-link-arg-bin=tlk-dpi=/MANIFESTUAC:NO");
    println!(
        "cargo:rustc-link-arg-bin=tlk-dpi=/MANIFESTINPUT:{}",
        manifest.display()
    );
}

/// Paketlenen DLL hedef mimariyle uyuşmuyorsa derlemeyi durdur.
///
/// WinDivert paketinde x86 ve x64 DLL'lerinin adı aynıdır. Yanlış olanı
/// kopyalamak çalışan ama motoru hiç başlatamayan bir exe üretir ve
/// belirtisi yalnızca "LoadLibraryExW failed" olur.
fn check_dll_arch(dll: &Path) {
    let Ok(data) = fs::read(dll) else { return };
    let Some(machine) = pe_machine(&data) else {
        println!("cargo:warning={} is not a valid DLL", dll.display());
        return;
    };

    let target = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let expected: u16 = match target.as_str() {
        "x86_64" => 0x8664,
        "x86" => 0x014c,
        "aarch64" => 0xaa64,
        _ => return,
    };

    if machine != expected {
        panic!(
            "{} does not match the target architecture (DLL 0x{:04x}, target {} 0x{:04x}).\n\
             Copy WinDivert.dll from the right folder of the WinDivert package.",
            dll.display(),
            machine,
            target,
            expected
        );
    }
}

fn pe_machine(data: &[u8]) -> Option<u16> {
    if data.len() < 0x40 || &data[..2] != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(data[0x3c..0x40].try_into().ok()?) as usize;
    if data.get(pe..pe + 4)? != b"PE\0\0" || data.len() < pe + 6 {
        return None;
    }
    Some(u16::from_le_bytes([data[pe + 4], data[pe + 5]]))
}
