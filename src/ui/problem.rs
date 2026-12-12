//! Açılışta bulunan bir sorunu, tek tuşla seçilen çözümleriyle gösteren ekran.

use crate::lang::t;
use std::io::{stdout, Write};
use std::sync::atomic::AtomicBool;

use crossterm::{
    cursor,
    event::{
        DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyEventKind, KeyModifiers,
        MouseButton, MouseEventKind,
    },
    execute, queue,
    style::{Print, ResetColor, SetBackgroundColor, SetForegroundColor},
    terminal::{self, ClearType},
};

use crate::ui::{next_event, pad_to, style, VERSION};

const CW: usize = 56;

/// Sorunu göster, seçilen çözümün sırasını döndür. Çıkışta ya da `stop`
/// kalkınca None.
/// Enter ilk (önerilen) çözümü uygular; numara ya da fare tıklaması da seçer.
/// Alternate screen ve raw mode aktif olmalı (TermGuard).
pub fn ask(title: &str, detail: &str, options: &[&str], stop: &AtomicBool) -> Option<usize> {
    let mut out = stdout();
    let _ = execute!(out, EnableMouseCapture);
    crate::ui::drain_input();
    let choice = choose(&mut out, title, detail, options, stop);
    let _ = execute!(out, DisableMouseCapture);
    choice
}

fn choose(
    out: &mut impl Write,
    title: &str,
    detail: &str,
    options: &[&str],
    stop: &AtomicBool,
) -> Option<usize> {
    let mut sel = 0;
    loop {
        let size = terminal::size().unwrap_or((80, 24));
        let first = draw(out, size, title, detail, options, sel);

        // Fare her hareketinde olay üretir; çizime dönmek ekranı titretirdi
        let ev = loop {
            match next_event(stop)? {
                Event::Mouse(me) if me.kind != MouseEventKind::Down(MouseButton::Left) => {}
                ev => break ev,
            }
        };
        match ev {
            Event::Key(ke) if ke.kind == KeyEventKind::Press => match (ke.code, ke.modifiers) {
                (KeyCode::Up | KeyCode::Char('k'), _) => {
                    sel = (sel + options.len() - 1) % options.len();
                }
                (KeyCode::Down | KeyCode::Char('j'), _) => sel = (sel + 1) % options.len(),
                (KeyCode::Enter, _) => return Some(sel),
                (KeyCode::Char('c'), KeyModifiers::CONTROL) => return None,
                (KeyCode::Esc | KeyCode::Char('q' | 'Q'), _) => return None,
                (KeyCode::Char(c), _) => {
                    let idx = c.to_digit(10).and_then(|d| (d as usize).checked_sub(1));
                    if let Some(i) = idx.filter(|i| *i < options.len()) {
                        return Some(i);
                    }
                }
                _ => {}
            },
            Event::Mouse(me) => {
                if let Some(i) = option_at(me.row, first, options.len()) {
                    return Some(i);
                }
            }
            _ => {}
        }
    }
}

/// Tıklanan satır hangi seçenek?
fn option_at(row: u16, first: u16, count: usize) -> Option<usize> {
    row.checked_sub(first)
        .map(usize::from)
        .filter(|i| *i < count)
}

/// Ekranı çizer, ilk seçeneğin satırını döndürür.
fn draw(
    out: &mut impl Write,
    (tw, th): (u16, u16),
    title: &str,
    detail: &str,
    options: &[&str],
    sel: usize,
) -> u16 {
    let width = CW.min(tw as usize);
    let left = (tw as usize - width) / 2;

    // baslik, bos, ayirici, bos, sorun, bos | secenekler | bos, ipucu
    let fixed = 8 + options.len();
    let mut body = wrap(detail, width.saturating_sub(4).max(1));
    // Küçük pencerede açıklama kısalır, seçenekler her zaman görünür
    body.truncate((th as usize).saturating_sub(fixed + 1));
    let height = fixed + body.len() + 1;
    let mut y = (th as usize).saturating_sub(height) as u16 / 2;

    queue!(out, terminal::Clear(ClearType::All)).ok();

    let gap = width.saturating_sub("tlk-dpi".len() + VERSION.len());
    line(out, left, y, style::BRIGHT, "tlk-dpi");
    queue!(
        out,
        SetForegroundColor(style::DIM),
        Print(" ".repeat(gap)),
        Print(VERSION),
        ResetColor
    )
    .ok();
    y += 2;
    line(out, left, y, style::DIM, &"\u{2500}".repeat(width));
    y += 2;
    line(out, left, y, style::BRIGHT, &format!("  {}", title));
    y += 1;
    for text in &body {
        line(out, left, y, style::MID, &format!("  {}", text));
        y += 1;
    }
    y += 1;

    let first = y;
    for (i, label) in options.iter().enumerate() {
        let marker = if i == sel { "\u{25b8}" } else { " " };
        if i == sel {
            queue!(out, SetBackgroundColor(style::SEL_BG)).ok();
        }
        let color = if i == sel { style::BRIGHT } else { style::MID };
        let text = format!("  {} {}  {}", marker, i + 1, label);
        line(out, left, y, color, &pad_to(&text, width));
        y += 1;
    }
    y += 1;

    let hint = t(
        "  enter uygula \u{00b7} tıkla ya da numara seç \u{00b7} q çık",
        "  enter apply \u{00b7} click or pick a number \u{00b7} q quit",
    );
    line(out, left, y, style::DIM, hint);
    out.flush().ok();
    first
}

fn line(out: &mut impl Write, left: usize, y: u16, color: crossterm::style::Color, text: &str) {
    queue!(
        out,
        cursor::MoveTo(left as u16, y),
        SetForegroundColor(color),
        Print(text),
        ResetColor
    )
    .ok();
}

/// Kelime sınırından sar; satıra sığmayan kelimeyi (uzun dosya yolu) böl.
fn wrap(text: &str, width: usize) -> Vec<String> {
    let mut lines = Vec::new();
    for paragraph in text.lines() {
        let mut current = String::new();
        for word in paragraph.split_whitespace() {
            let used = current.chars().count();
            if used > 0 && used + 1 + word.chars().count() > width {
                lines.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            for ch in word.chars() {
                if current.chars().count() == width {
                    lines.push(std::mem::take(&mut current));
                }
                current.push(ch);
            }
        }
        lines.push(current);
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::visible_lines;

    const OPTIONS: &[&str] = &["Dosyalari onar ve devam et", "Cik"];

    #[test]
    fn tiklama_cizilen_secenege_denk_gelir() {
        let mut buf = Vec::new();
        let first = draw(&mut buf, (80, 24), "Baslik", "Aciklama", OPTIONS, 0);

        // Ilk secenegin satiri, cizimdeki gercek konumuyla ayni olmali
        let text = String::from_utf8(buf).unwrap();
        let before = &text[..text.find(OPTIONS[0]).unwrap()];
        let end = before.rfind('H').unwrap();
        let start = before[..end].rfind('[').unwrap() + 1;
        let row: u16 = before[start..end]
            .split(';')
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(row - 1, first);

        assert_eq!(option_at(first, first, 2), Some(0));
        assert_eq!(option_at(first + 1, first, 2), Some(1));
        assert_eq!(option_at(first + 2, first, 2), None);
        assert_eq!(option_at(first - 1, first, 2), None);
    }

    #[test]
    fn uzun_aciklama_kucuk_pencerede_secenekleri_gizlemez() {
        let detail = "C:\\cok\\uzun\\yol\\".repeat(60);
        for size in [(80, 24), (40, 12), (20, 10)] {
            let mut buf = Vec::new();
            let first = draw(&mut buf, size, "Baslik", &detail, OPTIONS, 0);
            assert!(first + 1 < size.1, "{:?} icin secenekler tasti", size);
        }
        let mut buf = Vec::new();
        draw(&mut buf, (80, 24), "Baslik", "Aciklama", OPTIONS, 0);
        let text = visible_lines(&buf).join("\n");
        assert!(text.contains("1  Dosyalari onar") && text.contains("2  Cik"));
    }

    #[test]
    fn sarma_kelimeyi_korur_uzun_yolu_boler() {
        assert_eq!(wrap("bir iki uc", 7), vec!["bir iki", "uc"]);
        assert_eq!(wrap("abcdefgh", 3), vec!["abc", "def", "gh"]);
        assert_eq!(wrap("a\nb", 5), vec!["a", "b"]);
    }
}
