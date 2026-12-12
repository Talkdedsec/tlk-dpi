use crate::lang::t;
use std::io::{stdout, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use crossterm::{
    cursor,
    event::{self, poll, Event, KeyCode, KeyEventKind, KeyModifiers},
    queue,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{self, ClearType},
};

use crate::config::Profile;
use crate::engine::stats::Stats;
use crate::engine::ShutdownToken;
use crate::ui::style;
use crate::ui::{clock, group, pad_to, VERSION};

/// Çerçeve içi genişlik
const INNER: usize = 40;
/// Toplam satır sayısı: kenarlıklar + içerik
const HEIGHT: usize = 22;
const REFRESH: Duration = Duration::from_millis(200);

/// Canlı durum ekranının çıkış nedeni.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DashboardAction {
    /// Kullanıcı durdurdu veya motor kendi kendine bitti.
    Quit,
    /// Kullanıcı yöntem/QUIC menüsüne dönmek istedi (`m`).
    OpenMenu,
}

/// Motor çalışırken canlı durum ekranı. Kullanıcı q/Esc/Ctrl+C ile
/// durdurduğunda, `m` ile menüyü açmak istediğinde veya motor kendi
/// kendine bittiğinde döner.
pub fn run(
    profile: Profile,
    blocklist_size: usize,
    stats: &Stats,
    token: &ShutdownToken,
    done: &AtomicBool,
) -> DashboardAction {
    let start = Instant::now();
    let mut out = stdout();
    let mut frame: u64 = 0;
    let mut needs_clear = true;

    // Menüdeki seçim tuşunun bırakılması gibi artakalan olaylar burada
    // çıkış komutu sanılmasın
    crate::ui::drain_input();

    loop {
        if done.load(Ordering::Relaxed) {
            return DashboardAction::Quit;
        }

        draw(
            &mut out,
            profile,
            blocklist_size,
            stats,
            start.elapsed().as_secs(),
            frame,
            &mut needs_clear,
        );
        frame += 1;

        if poll(REFRESH).unwrap_or(false) {
            match event::read() {
                Ok(Event::Key(ke)) if ke.kind == KeyEventKind::Press => {
                    if let Some(action) = action_for_key(ke.code, ke.modifiers) {
                        token.trigger();
                        return action;
                    }
                }
                Ok(Event::Resize(_, _)) => needs_clear = true,
                _ => {}
            }
        }
    }
}

fn action_for_key(code: KeyCode, modifiers: KeyModifiers) -> Option<DashboardAction> {
    let quit = matches!(code, KeyCode::Char('q' | 'Q') | KeyCode::Esc)
        || (code == KeyCode::Char('c') && modifiers.contains(KeyModifiers::CONTROL));
    if quit {
        return Some(DashboardAction::Quit);
    }
    if matches!(code, KeyCode::Char('m' | 'M')) && !modifiers.contains(KeyModifiers::CONTROL) {
        return Some(DashboardAction::OpenMenu);
    }
    None
}

fn draw<W: Write>(
    out: &mut W,
    profile: Profile,
    blocklist_size: usize,
    stats: &Stats,
    secs: u64,
    frame: u64,
    needs_clear: &mut bool,
) {
    let (tw, th) = terminal::size().unwrap_or((80, 24));

    if *needs_clear {
        queue!(out, terminal::Clear(ClearType::All)).ok();
        *needs_clear = false;
    }

    // Çerçeve sığmıyorsa sade metne düş
    if (tw as usize) < INNER + 2 || (th as usize) < HEIGHT {
        draw_compact(out, profile, stats, secs);
        return;
    }

    let left = ((tw as usize) - (INNER + 2)) / 2;
    let top = ((th as usize) - HEIGHT) / 2;
    let mut y = top as u16;

    // ── Üst kenarlık (başlık + sürüm gömülü) ──
    let head = format!("\u{2500} {} ", "tlk-dpi");
    let tail = format!(" {} \u{2500}", VERSION);
    let fill = INNER.saturating_sub(head.chars().count() + tail.chars().count());
    queue!(
        out,
        cursor::MoveTo(left as u16, y),
        SetForegroundColor(style::DIM),
        Print("\u{256d}"),
        Print(&head),
        ResetColor,
    )
    .ok();
    queue!(
        out,
        SetForegroundColor(style::DIM),
        Print("\u{2500}".repeat(fill)),
        Print(&tail),
        Print("\u{256e}"),
        ResetColor,
    )
    .ok();
    y += 1;

    row(out, left, y, "");
    y += 1;

    // ── Profil + süre ──
    let dot = pulse_dot(frame);
    row_colored(
        out,
        left,
        y,
        &format!("  {:<9}", t("Yöntem", "Method")),
        profile.name(),
        style::MID,
        style::BRIGHT,
    );
    y += 1;

    let sure = format!("{}  {}", clock(secs), dot.1);
    row_colored(
        out,
        left,
        y,
        &format!("  {:<9}", t("Süre", "Uptime")),
        &sure,
        style::MID,
        dot.0,
    );
    y += 1;

    // ── Liste durumu ──
    let liste = if blocklist_size == 0 {
        t("kapalı (hepsi işlenir)", "off (all processed)").to_string()
    } else {
        trf!("{} alan", "{} domains", group(blocklist_size as u64))
    };
    row_colored(
        out,
        left,
        y,
        &format!("  {:<9}", t("Liste", "List")),
        &liste,
        style::MID,
        if blocklist_size == 0 {
            style::DIM
        } else {
            style::BRIGHT
        },
    );
    y += 1;

    row(out, left, y, "");
    y += 1;

    // ── Sayaçlar: solda islem, sagda protokol ──
    let grid = [
        (
            Some((t("Paket", "Packets"), stats.get(&stats.packets))),
            Some(("TLS", stats.get(&stats.tls))),
        ),
        (
            Some((t("Bölme", "Split"), stats.get(&stats.split))),
            Some(("HTTP", stats.get(&stats.http))),
        ),
        (
            Some((t("Sahte", "Fake"), stats.get(&stats.fake))),
            Some(("DNS", stats.get(&stats.dns))),
        ),
        (
            Some(("IPv6", stats.get(&stats.v6))),
            Some(("QUIC", stats.get(&stats.quic))),
        ),
        (
            Some((t("Atlanan", "Skipped"), stats.get(&stats.skipped))),
            None,
        ),
    ];
    for (a, b) in grid {
        stat_row(out, left, y, a, b);
        y += 1;
    }

    row(out, left, y, "");
    y += 1;

    // ── Ayırıcı ──
    let sep = format!("  {}", "\u{2500}".repeat(INNER - 4));
    row_dim(out, left, y, &sep);
    y += 1;

    // ── Son olaylar (en yeni en altta) ──
    let events = stats.recent();
    let blanks = 6usize.saturating_sub(events.len());
    for slot in 0usize..6 {
        match slot.checked_sub(blanks).and_then(|i| events.get(i)) {
            Some((kind, host)) => {
                let host = pad_to(host, INNER - 11);
                row_colored(
                    out,
                    left,
                    y,
                    &format!("  \u{25b8} {:<7}", kind),
                    &host,
                    style::DIM,
                    style::MID,
                );
            }
            None => row(out, left, y, ""),
        }
        y += 1;
    }

    row(out, left, y, "");
    y += 1;

    // ── İpucu ──
    row_dim(
        out,
        left,
        y,
        t(
            "  m yöntem/dil  \u{00b7}  q durdur",
            "  m method/language  \u{00b7}  q stop",
        ),
    );
    y += 1;

    // ── Alt kenarlık ──
    queue!(
        out,
        cursor::MoveTo(left as u16, y),
        SetForegroundColor(style::DIM),
        Print("\u{2570}"),
        Print("\u{2500}".repeat(INNER)),
        Print("\u{256f}"),
        ResetColor,
    )
    .ok();

    out.flush().ok();
}

/// Nabız atan durum noktası — motorun canlı olduğunu gösterir.
/// 200 ms'lik 10 kareyle 2 saniyelik bir döngü oluşur.
fn pulse_dot(frame: u64) -> (Color, &'static str) {
    let phase = (frame % 10) as f32 / 10.0;
    let wave = (1.0 - (phase * std::f32::consts::TAU).cos()) / 2.0;
    (style::success_at(0.45 + 0.55 * wave), "\u{25cf}")
}

fn row<W: Write>(out: &mut W, left: usize, y: u16, text: &str) {
    frame_line(out, left, y, |o| {
        queue!(o, Print(pad_to(text, INNER))).ok();
    });
}

fn row_dim<W: Write>(out: &mut W, left: usize, y: u16, text: &str) {
    frame_line(out, left, y, |o| {
        queue!(
            o,
            SetForegroundColor(style::DIM),
            Print(pad_to(text, INNER)),
            ResetColor,
        )
        .ok();
    });
}

fn row_colored<W: Write>(
    out: &mut W,
    left: usize,
    y: u16,
    label: &str,
    value: &str,
    label_color: Color,
    value_color: Color,
) {
    let used = label.chars().count() + value.chars().count();
    let tail = INNER.saturating_sub(used);
    frame_line(out, left, y, |o| {
        queue!(
            o,
            SetForegroundColor(label_color),
            Print(label),
            SetForegroundColor(value_color),
            Print(value),
            ResetColor,
            Print(" ".repeat(tail)),
        )
        .ok();
    });
}

/// Sayaç hücresi; None boş bırakılır.
type Cell = Option<(&'static str, u64)>;

fn stat_row<W: Write>(out: &mut W, left: usize, y: u16, a: Cell, b: Cell) {
    let (la, va) = match a {
        Some((l, v)) => (format!("  {:<7}", l), format!("{:>9}", group(v))),
        None => ("  ".to_string() + &" ".repeat(7), " ".repeat(9)),
    };
    let (lb, vb) = match b {
        Some((l, v)) => (format!("    {:<5}", l), format!("{:>7}", group(v))),
        None => (" ".repeat(9), " ".repeat(7)),
    };
    let used = la.chars().count() + va.chars().count() + lb.chars().count() + vb.chars().count();
    let tail = INNER.saturating_sub(used);

    frame_line(out, left, y, |o| {
        queue!(
            o,
            SetForegroundColor(style::MID),
            Print(&la),
            SetForegroundColor(style::BRIGHT),
            Print(&va),
            SetForegroundColor(style::MID),
            Print(&lb),
            SetForegroundColor(style::BRIGHT),
            Print(&vb),
            ResetColor,
            Print(" ".repeat(tail)),
        )
        .ok();
    });
}

/// Satırı yan kenarlıklarla sarmala.
fn frame_line<W: Write>(out: &mut W, left: usize, y: u16, body: impl FnOnce(&mut W)) {
    queue!(
        out,
        cursor::MoveTo(left as u16, y),
        SetForegroundColor(style::DIM),
        Print("\u{2502}"),
        ResetColor,
    )
    .ok();
    body(out);
    queue!(
        out,
        SetForegroundColor(style::DIM),
        Print("\u{2502}"),
        ResetColor,
    )
    .ok();
}

/// Çerçevenin sığmadığı küçük terminaller için sade görünüm.
fn draw_compact<W: Write>(out: &mut W, profile: Profile, stats: &Stats, secs: u64) {
    queue!(out, cursor::MoveTo(0, 0), terminal::Clear(ClearType::All)).ok();
    let lines = [
        format!("tlk-dpi {}", VERSION),
        profile.name().to_string(),
        trf!("süre    {}", "uptime  {}", clock(secs)),
        trf!("paket   {}", "packets {}", group(stats.get(&stats.packets))),
        trf!("bölme   {}", "split   {}", group(stats.get(&stats.split))),
        trf!("sahte   {}", "fake    {}", group(stats.get(&stats.fake))),
        format!("dns     {}", group(stats.get(&stats.dns))),
        format!("quic    {}", group(stats.get(&stats.quic))),
        t("m yöntem/dil  q durdur", "m method/language  q stop").to_string(),
    ];
    for (i, line) in lines.iter().enumerate() {
        queue!(out, cursor::MoveTo(0, i as u16), Print(line)).ok();
    }
    out.flush().ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{drawn_rows, visible_lines};

    #[test]
    fn ingilizce_cerceve_bozulmaz_turkce_kalmaz() {
        crate::lang::set(crate::lang::Lang::En);
        let mut buf: Vec<u8> = Vec::new();
        for p in Profile::all() {
            draw(&mut buf, *p, 0, &Stats::new(), 0, 0, &mut true);
        }
        let lines = visible_lines(&buf);
        for line in lines.iter().filter(|l| l.contains('\u{2502}')) {
            assert_eq!(line.chars().count(), INNER + 2, "{}", line);
        }
        let text = lines.join("\n");
        for word in [
            "Method",
            "Uptime",
            "Packets",
            "Skipped",
            "off (all processed)",
            "q stop",
        ] {
            assert!(text.contains(word), "{} yok", word);
        }
        assert!(!text.contains(|c| "çğıöşüÇĞİÖŞÜ".contains(c)), "{}", text);
    }

    #[test]
    fn kucuk_panel_hizali_ve_dar() {
        for l in [crate::lang::Lang::Tr, crate::lang::Lang::En] {
            crate::lang::set(l);
            let mut buf: Vec<u8> = Vec::new();
            draw_compact(&mut buf, Profile::Standard, &Stats::new(), 0);
            let lines = visible_lines(&buf);
            assert!(lines.iter().all(|s| s.chars().count() <= 27), "{:?}", lines);
            // Ad ve sürümden sonraki altı satır: değerler aynı sütunda
            for s in &lines[2..8] {
                assert_eq!(s.chars().position(|c| c == '0'), Some(8), "{:?}", s);
            }
        }
    }

    #[test]
    fn cerceve_satirlari_esit_genislikte() {
        let stats = Stats::new();
        stats.record("bolme", "cdn.example.com".to_string());
        let mut buf: Vec<u8> = Vec::new();
        let mut needs_clear = true;

        // terminal::size() testte başarısız olur ve 80x24'e düşer
        draw(
            &mut buf,
            Profile::Standard,
            12,
            &stats,
            4 * 60 + 17,
            0,
            &mut needs_clear,
        );

        let lines = visible_lines(&buf);
        assert_eq!(lines.len(), HEIGHT, "beklenen satir sayisi");

        for (i, line) in lines.iter().enumerate() {
            assert_eq!(
                line.chars().count(),
                INNER + 2,
                "satir {} genisligi yanlis: {:?}",
                i,
                line
            );
        }

        // Üst ve alt kenarlık köşeleri
        assert!(lines[0].starts_with('\u{256d}') && lines[0].ends_with('\u{256e}'));
        let last = lines.last().unwrap();
        assert!(last.starts_with('\u{2570}') && last.ends_with('\u{256f}'));

        // Başlık, sürüm, süre ve olay satırı yerinde
        assert!(lines[0].contains("tlk-dpi"));
        assert!(lines[0].contains(VERSION));
        assert!(lines[3].contains("00:04:17"));
        assert!(lines.iter().any(|l| l.contains("cdn.example.com")));
        assert!(lines.iter().any(|l| l.contains("QUIC")));
        assert!(lines.iter().any(|l| l.contains("IPv6")));
        assert!(lines.iter().any(|l| l.contains("Atlanan")));
        assert!(
            lines
                .iter()
                .any(|l| l.contains("Liste") && l.contains("12")),
            "liste girdi sayisi gorunmeli"
        );

        // HEIGHT gerçekte çizilen satır aralığıyla uyuşmalı
        let rows = drawn_rows(&buf);
        let span = rows.iter().max().unwrap() - rows.iter().min().unwrap() + 1;
        assert_eq!(span as usize, HEIGHT, "HEIGHT cizilen araliktan farkli");
    }

    #[test]
    fn sayac_bicimleme() {
        assert_eq!(group(0), "0");
        assert_eq!(group(999), "999");
        assert_eq!(group(12480), "12 480");
        assert_eq!(group(1022333), "1 022 333");
        assert_eq!(clock(0), "00:00:00");
        assert_eq!(clock(3661), "01:01:01");
        assert_eq!(pad_to("abc", 5), "abc  ");
        assert_eq!(pad_to("abcdef", 3), "abc");
    }

    #[test]
    fn panel_tuslari_cikis_ve_menu_ayirir() {
        assert_eq!(
            action_for_key(KeyCode::Char('q'), KeyModifiers::NONE),
            Some(DashboardAction::Quit)
        );
        assert_eq!(
            action_for_key(KeyCode::Esc, KeyModifiers::NONE),
            Some(DashboardAction::Quit)
        );
        assert_eq!(
            action_for_key(KeyCode::Char('c'), KeyModifiers::CONTROL),
            Some(DashboardAction::Quit)
        );
        assert_eq!(
            action_for_key(KeyCode::Char('m'), KeyModifiers::NONE),
            Some(DashboardAction::OpenMenu)
        );
        assert_eq!(
            action_for_key(KeyCode::Char('M'), KeyModifiers::SHIFT),
            Some(DashboardAction::OpenMenu)
        );
        assert_eq!(
            action_for_key(KeyCode::Char('m'), KeyModifiers::CONTROL),
            None
        );
        assert_eq!(action_for_key(KeyCode::Char('x'), KeyModifiers::NONE), None);
    }
}
