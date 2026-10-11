use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const FILES: [&str; 2] = ["WinDivert.dll", "WinDivert64.sys"];

fn main() {
    let out_dir = env::var("OUT_DIR").unwrap();
    let target_dir = Path::new(&out_dir)
        .ancestors()
        .nth(3)
        .expect("target dizini bulunamadi")
        .to_path_buf();

    for file in FILES {
        let src = Path::new("windivert").join(file);

        // Dosya bazinda bildirilmeli: dizin icindeki bir dosyanin uzerine
        // yazmak dizinin mtime'ini degistirmiyor ve kopya guncellenmiyor.
        println!("cargo:rerun-if-changed={}", src.display());

        if !src.exists() {
            println!(
                "cargo:warning={} yok \u{2014} exe yaninda WinDivert dosyalari olmayacak",
                src.display()
            );
            continue;
        }

        if let Err(e) = fs::copy(&src, target_dir.join(file)) {
            println!("cargo:warning={} kopyalanamadi: {}", src.display(), e);
        }
    }

    check_dll_arch(&PathBuf::from("windivert").join("WinDivert.dll"));
}

/// Paketlenen DLL hedef mimariyle uyuşmuyorsa derlemeyi durdur.
///
/// WinDivert paketinde x86 ve x64 DLL'lerinin adı aynıdır. Yanlış olanı
/// kopyalamak çalışan ama motoru hiç başlatamayan bir exe üretir ve
/// belirtisi yalnızca "LoadLibraryExW failed" olur.
fn check_dll_arch(dll: &Path) {
    let Ok(data) = fs::read(dll) else { return };
    let Some(machine) = pe_machine(&data) else {
        println!("cargo:warning={} gecerli bir DLL degil", dll.display());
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
            "{} mimarisi hedefle uyusmuyor (DLL 0x{:04x}, hedef {} 0x{:04x}).\n\
             WinDivert paketinin dogru klasorundeki WinDivert.dll dosyasini kopyalayin.",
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
