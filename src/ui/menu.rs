use std::io::{stdout, Write};

use crossterm::{
    cursor,
    event::{self, Event, KeyCode, KeyEventKind, KeyModifiers},
    execute, queue,
    style::{Print, ResetColor, SetBackgroundColor, SetForegroundColor},
    terminal::{self, ClearType},
};

use crate::config::{Profile, Settings};
use crate::ui::style;
use crate::ui::{pad_to, VERSION};

/// İçerik genişliği — en uzun profil açıklaması girintisiyle birlikte sığmalı
/// (`aciklamalar_sigar` testi bunu sınar).
const CW: usize = 44;

/// Menüyü göster. Seçim yapılırsa Some(Settings), çıkışta None döner.
/// Alternate screen ve raw mode aktif olmalı (TermGuard).
pub fn show() -> Option<Settings> {
    let profiles = Profile::all();
    let mut settings = Settings::load();
    let saved = settings.profile();

    // Son kullanılan yöntemin üzerinde başla
    let mut sel = profiles.iter().position(|p| *p == saved).unwrap_or(0);

    let mut out = stdout();
    draw(&mut out, profiles, sel, saved, &settings);

    loop {
        let ev = match event::read() {
            Ok(ev) => ev,
            Err(_) => return None,
        };

        let mut confirm = None;
        match ev {
            Event::Resize(_, _) => {}
            Event::Key(ke) if ke.kind == KeyEventKind::Press => {
                match (ke.code, ke.modifiers) {
                    (KeyCode::Up | KeyCode::Char('k'), _) => {
                        sel = if sel > 0 { sel - 1 } else { profiles.len() - 1 };
                    }
                    (KeyCode::Down | KeyCode::Char('j'), _) => {
                        sel = if sel < profiles.len() - 1 { sel + 1 } else { 0 };
                    }
                    (KeyCode::Char(' '), _) => settings.quic_block = !settings.quic_block,
                    (KeyCode::Enter, _) => confirm = Some(profiles[sel]),
                    (KeyCode::Char('c'), KeyModifiers::CONTROL) => return None,
                    (KeyCode::Esc, _) => return None,
                    (KeyCode::Char('q' | 'Q'), _) => return None,
                    (KeyCode::Char(c), _) => {
                        if let Some(idx) = c.to_digit(10).map(|d| d as usize) {
                            if idx >= 1 && idx <= profiles.len() {
                                confirm = Some(profiles[idx - 1]);
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => continue,
        }

        if let Some(chosen) = confirm {
            settings.method = chosen.index();
            settings.save();
            return Some(settings);
        }

        draw(&mut out, profiles, sel, saved, &settings);
    }
}

fn draw(
    out: &mut impl Write,
    profiles: &[Profile],
    sel: usize,
    saved: Profile,
    settings: &Settings,
) {
    let (tw, th) = terminal::size().unwrap_or((80, 24));

    // başlık(1) blank(1) ayirici(1) blank(1) ogeler(n) blank(1)
    // ayirici(1) blank(1) aciklama(1) quic(1) blank(1) ipucu(1)
    let total_lines = profiles.len() + 11;

    execute!(out, terminal::Clear(ClearType::All)).ok();

    if (th as usize) < total_lines || (tw as usize) < CW + 2 {
        draw_compact(out, profiles, sel);
        return;
    }

    let top = ((th as usize) - total_lines) / 2;
    let left = ((tw as usize) - CW) / 2;
    let pad = " ".repeat(left);

    let mut y = top as u16;

    // ── Başlık ──
    let gap = CW.saturating_sub("tlk-dpi".len() + VERSION.len());
    queue!(
        out,
        cursor::MoveTo(0, y),
        Print(&pad),
        SetForegroundColor(style::BRIGHT),
        Print("tlk-dpi"),
        SetForegroundColor(style::DIM),
        Print(" ".repeat(gap)),
        Print(VERSION),
        ResetColor,
    )
    .ok();
    y += 2;

    separator(out, &pad, y);
    y += 2;

    // ── Seçenekler ──
    for (i, p) in profiles.iter().enumerate() {
        let label = if i == sel {
            format!("  \u{25b8} {}  {}", i + 1, p.name())
        } else {
            format!("    {}  {}", i + 1, p.name())
        };
        let marker = if saved == *p { "son" } else { "" };
        let gap = CW.saturating_sub(label.chars().count() + marker.chars().count() + 2);

        queue!(out, cursor::MoveTo(0, y), Print(&pad)).ok();
        if i == sel {
            queue!(out, SetBackgroundColor(style::SEL_BG)).ok();
        }
        queue!(
            out,
            SetForegroundColor(if i == sel { style::BRIGHT } else { style::MID }),
            Print(&label),
            Print(" ".repeat(gap)),
            SetForegroundColor(style::DIM),
            Print(marker),
            Print("  "),
            ResetColor,
        )
        .ok();
        y += 1;
    }
    y += 1;

    separator(out, &pad, y);
    y += 2;

    // ── Seçilinin açıklaması ──
    queue!(
        out,
        cursor::MoveTo(0, y),
        Print(&pad),
        SetForegroundColor(style::MID),
        Print(pad_to(&format!("  {}", profiles[sel].description()), CW)),
        ResetColor,
    )
    .ok();
    y += 1;

    // ── QUIC anahtarı ──
    let state = if settings.quic_block { "acik" } else { "kapali" };
    let label = "  QUIC engelle";
    let gap = CW.saturating_sub(label.chars().count() + state.chars().count() + 2);
    queue!(
        out,
        cursor::MoveTo(0, y),
        Print(&pad),
        SetForegroundColor(style::MID),
        Print(label),
        Print(" ".repeat(gap)),
        SetForegroundColor(if settings.quic_block {
            style::BRIGHT
        } else {
            style::DIM
        }),
        Print(state),
        Print("  "),
        ResetColor,
    )
    .ok();
    y += 2;

    // ── Klavye ipuçları ──
    queue!(
        out,
        cursor::MoveTo(0, y),
        Print(&pad),
        SetForegroundColor(style::DIM),
        Print("  \u{2191}\u{2193} sec \u{00b7} enter onayla \u{00b7} space QUIC \u{00b7} q cik"),
        ResetColor,
    )
    .ok();

    out.flush().ok();
}

fn separator(out: &mut impl Write, pad: &str, y: u16) {
    queue!(
        out,
        cursor::MoveTo(0, y),
        Print(pad),
        SetForegroundColor(style::DIM),
        Print("\u{2500}".repeat(CW)),
        ResetColor,
    )
    .ok();
}

/// Ortalanmış düzenin sığmadığı küçük terminaller için sade liste.
fn draw_compact(out: &mut impl Write, profiles: &[Profile], sel: usize) {
    queue!(
        out,
        cursor::MoveTo(0, 0),
        SetForegroundColor(style::BRIGHT),
        Print(format!("tlk-dpi {}", VERSION)),
        ResetColor,
    )
    .ok();

    for (i, p) in profiles.iter().enumerate() {
        let marker = if i == sel { "\u{25b8}" } else { " " };
        queue!(
            out,
            cursor::MoveTo(0, (i + 1) as u16),
            SetForegroundColor(if i == sel { style::BRIGHT } else { style::MID }),
            Print(format!("{} {}  {}", marker, i + 1, p.name())),
            ResetColor,
        )
        .ok();
    }

    queue!(
        out,
        cursor::MoveTo(0, (profiles.len() + 2) as u16),
        SetForegroundColor(style::DIM),
        Print("\u{2191}\u{2193} sec  enter onayla  q cik"),
        ResetColor,
    )
    .ok();

    out.flush().ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{drawn_rows, visible_lines};

    fn render(settings: &Settings) -> Vec<u8> {
        let mut buf = Vec::new();
        // terminal::size() testte 80x24'e düşer
        draw(&mut buf, Profile::all(), 0, Profile::Standard, settings);
        buf
    }

    #[test]
    fn duzen_sabiti_cizilen_araliga_uyar() {
        let buf = render(&Settings::default());
        let rows = drawn_rows(&buf);
        let span = rows.iter().max().unwrap() - rows.iter().min().unwrap() + 1;
        assert_eq!(
            span as usize,
            Profile::all().len() + 11,
            "total_lines cizilen araliktan farkli"
        );
    }

    /// Açıklamalar pad_to ile kesilir; CW daralırsa sessizce kırpılırlar.
    #[test]
    fn aciklamalar_sigar() {
        for p in Profile::all() {
            let needed = 2 + p.description().chars().count();
            assert!(
                needed <= CW,
                "{:?} aciklamasi {} karakter, CW {}",
                p,
                needed,
                CW
            );
            let row = 4 + p.name().chars().count() + 5;
            assert!(row <= CW, "{:?} adi satira sigmiyor", p);
        }
    }

    #[test]
    fn quic_durumu_ve_son_isareti_gorunur() {
        let acik = visible_lines(&render(&Settings::default())).join("\n");
        assert!(acik.contains("QUIC engelle"));
        assert!(acik.contains("acik"));
        assert!(acik.contains("son"), "son kullanilan yontem isaretlenmeli");
        assert!(acik.contains(VERSION));

        let kapali_cfg = Settings {
            quic_block: false,
            ..Default::default()
        };
        let kapali = visible_lines(&render(&kapali_cfg)).join("\n");
        assert!(kapali.contains("kapali"));
    }
}
