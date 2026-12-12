pub mod dashboard;
pub mod logo;
pub mod menu;
pub mod problem;
pub mod style;

use std::io::{stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crossterm::event::{self, Event};
use crossterm::{cursor, execute, terminal};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Terminal durumunu yöneten koruma yapısı.
/// Drop edildiğinde terminali eski haline döndürür.
pub struct TermGuard;

impl TermGuard {
    pub fn enter() -> Self {
        let mut out = stdout();
        let _ = execute!(out, terminal::EnterAlternateScreen);
        let _ = terminal::enable_raw_mode();
        let _ = execute!(out, cursor::Hide);
        Self
    }
}

impl Drop for TermGuard {
    fn drop(&mut self) {
        let mut out = stdout();
        let _ = execute!(out, cursor::Show);
        let _ = terminal::disable_raw_mode();
        let _ = execute!(out, terminal::LeaveAlternateScreen);
    }
}

/// Bu süreç konsolu tek başına mı tutuyor?
///
/// Explorer'dan (çift tık ya da sağ tık → yönetici olarak çalıştır)
/// başlatıldığında konsol bu süreç için yaratılır ve süreç bitince
/// kapanır — ekrana basılan hata mesajı görülemez. Mevcut bir terminalden
/// çalıştırıldığında ise kabuk da aynı konsola bağlıdır.
pub fn owns_console() -> bool {
    use windows_sys::Win32::System::Console::GetConsoleProcessList;

    let mut pids = [0u32; 4];
    let count = unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) };
    count == 1
}

/// Konsol bizimle birlikte kapanacaksa kullanıcı okuyana kadar bekle.
pub fn hold_console() {
    if !owns_console() {
        return;
    }

    outln!(
        "  Kapatmak için bir tuşa basın...",
        "  Press any key to close..."
    );
    let _ = stdout().flush();

    if terminal::enable_raw_mode().is_ok() {
        drain_input();
        loop {
            match crossterm::event::read() {
                Ok(crossterm::event::Event::Key(ke))
                    if ke.kind == crossterm::event::KeyEventKind::Press =>
                {
                    break
                }
                Err(_) => break,
                _ => {}
            }
        }
        let _ = terminal::disable_raw_mode();
    } else {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
    }
}

/// Sıradaki giriş olayını bekle. `stop` kalkarsa ya da okuma bozulursa None.
///
/// Doğrudan `event::read` süresiz bloke olur; `tlk-dpi stop` o sırada
/// açık duran bir ekranı kapatamazdı.
pub fn next_event(stop: &AtomicBool) -> Option<Event> {
    while !stop.load(Ordering::SeqCst) {
        if event::poll(Duration::from_millis(200)).ok()? {
            return event::read().ok();
        }
    }
    None
}

/// Bekleyen giriş olaylarını at.
///
/// Logo animasyonu tuşa basılarak atlandığında basma/bırakma olayları
/// kuyrukta kalır; temizlenmezse bir sonraki ekran onları kendi girdisi
/// sanar ve menü kazara kapanabilir.
pub fn drain_input() {
    use crossterm::event::{poll, read};

    while poll(Duration::from_millis(0)).unwrap_or(false) {
        if read().is_err() {
            break;
        }
    }
}

/// Metni verilen görünür genişliğe kadar boşlukla doldur.
pub fn pad_to(s: &str, width: usize) -> String {
    let len = s.chars().count();
    if len >= width {
        s.chars().take(width).collect()
    } else {
        let mut out = String::from(s);
        out.push_str(&" ".repeat(width - len));
        out
    }
}

/// Büyük sayıları binlik gruplara ayır: 12480 → "12 480"
pub fn group(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(' ');
        }
        out.push(ch);
    }
    out
}

/// Saniyeyi HH:MM:SS biçimine çevir.
pub fn clock(secs: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}",
        secs / 3600,
        (secs / 60) % 60,
        secs % 60
    )
}

/// Çizilen çıktıdan ANSI kaçışlarını atıp görünür satırları döndür.
/// İmleç konumlandırma (CSI H) yeni satır sayılır.
#[cfg(test)]
pub fn visible_lines(raw: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(raw);
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            current.push(ch);
            continue;
        }
        if chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    if c == 'H' && !current.is_empty() {
                        lines.push(std::mem::take(&mut current));
                    }
                    break;
                }
            }
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    lines
}

/// Çıktıdaki imleç konumlandırmalarının hedeflediği satır numaraları.
/// Düzen sabitlerinin gerçekte çizilen aralıkla uyuştuğunu sınamak için.
#[cfg(test)]
pub fn drawn_rows(raw: &[u8]) -> Vec<u16> {
    let text = String::from_utf8_lossy(raw);
    let mut rows = Vec::new();
    let mut chars = text.chars().peekable();

    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' || chars.peek() != Some(&'[') {
            continue;
        }
        chars.next();
        let mut params = String::new();
        for c in chars.by_ref() {
            if c.is_ascii_alphabetic() {
                if c == 'H' {
                    if let Some(row) = params.split(';').next().and_then(|p| p.parse::<u16>().ok())
                    {
                        rows.push(row - 1);
                    }
                }
                break;
            }
            params.push(c);
        }
    }
    rows
}
