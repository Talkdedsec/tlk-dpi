//! Açılış logosu: göz kırpan yıldız.

use std::io::{stdout, Write};
use std::time::{Duration, Instant};

use crossterm::{
    cursor,
    event::{self, poll, Event, KeyEventKind},
    queue,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{self, ClearType},
};

use crate::ui::style;

/// Üç kare: göz açık, yarı kapalı, kapalı. `---` satırıyla ayrılır.
const STAR: &str = include_str!("../../assets/yildiz.txt");
const TITLE: &str = "tlk-dpi";
const SHIMMER_WIDTH: usize = 10;

struct Star {
    frames: Vec<Vec<&'static str>>,
    width: usize,
    height: usize,
}

impl Star {
    fn load() -> Self {
        let frames: Vec<Vec<&str>> = STAR
            .split("\n---")
            .map(|frame| {
                frame
                    .lines()
                    .map(str::trim_end)
                    .filter(|l| !l.is_empty())
                    .collect()
            })
            .collect();
        let width = frames[0].iter().map(|l| l.len()).max().unwrap_or(0);
        let height = frames[0].len();
        Self {
            frames,
            width,
            height,
        }
    }
}

/// Animasyonu oynat; herhangi bir tuş atlar. Sığmayan pencerede hiç başlamaz.
pub fn show_animation() {
    let mut out = stdout();
    let size = terminal::size().unwrap_or((80, 24));
    queue!(out, terminal::Clear(ClearType::All)).ok();
    let _ = play(&mut out, size);
    out.flush().ok();
    // Artakalan tuşlar sonraki ekrana girdi olarak düşüp çıkışa yol açmamalı
    crate::ui::drain_input();
}

/// None: kullanıcı atladı ya da pencere küçük.
fn play(out: &mut impl Write, (tw, th): (u16, u16)) -> Option<()> {
    let star = Star::load();
    // Yıldız + boşluk + başlık
    let total = star.height + 2;
    let left = (tw as usize).checked_sub(star.width)? / 2;
    let top = (th as usize).checked_sub(total)? / 2;
    let (open, half, closed) = (&star.frames[0], &star.frames[1], &star.frames[2]);

    // 1 — ortadan açılma
    let mid = star.height / 2;
    for spread in 0..=mid {
        let rows = mid - spread..(mid + spread + 1).min(star.height);
        draw(out, open, rows, left, top, None);
        wait(28)?;
    }

    // 2 — parlama
    for center in 0..star.width + SHIMMER_WIDTH {
        draw(out, open, 0..star.height, left, top, Some(center));
        wait(10)?;
    }

    // 3 — başlık
    queue!(
        out,
        cursor::MoveTo(
            (tw as usize - TITLE.len()) as u16 / 2,
            (top + star.height + 1) as u16
        ),
        SetForegroundColor(style::ACCENT),
        Print(TITLE),
        ResetColor
    )
    .ok();
    out.flush().ok();
    wait(400)?;

    // 4 — iki kez göz kırpma
    for pause in [180, 700] {
        for (frame, ms) in [(half, 45), (closed, 110), (half, 45), (open, pause)] {
            draw(out, frame, 0..star.height, left, top, None);
            wait(ms)?;
        }
    }
    Some(())
}

/// Verilen satırları çiz. `shimmer` parlamanın bulunduğu sütundur.
fn draw(
    out: &mut impl Write,
    frame: &[&str],
    rows: std::ops::Range<usize>,
    left: usize,
    top: usize,
    shimmer: Option<usize>,
) {
    for i in rows {
        queue!(out, cursor::MoveTo(left as u16, (top + i) as u16)).ok();
        let mut current = None;
        for (col, ch) in frame[i].chars().enumerate() {
            let color = shimmer_color(col, shimmer);
            if current != Some(color) {
                queue!(out, SetForegroundColor(color)).ok();
                current = Some(color);
            }
            queue!(out, Print(ch)).ok();
        }
    }
    queue!(out, ResetColor).ok();
    out.flush().ok();
}

/// Marka yeşili; parlamaya yaklaştıkça beyaza döner.
fn shimmer_color(col: usize, shimmer: Option<usize>) -> Color {
    let (r, g, b) = style::BRAND;
    let distance = shimmer.map_or(SHIMMER_WIDTH, |c| c.abs_diff(col));
    let glow = SHIMMER_WIDTH.saturating_sub(distance * 2);
    let mix = |v: u8| v + ((255 - v) as usize * glow / SHIMMER_WIDTH) as u8;
    Color::Rgb {
        r: mix(r),
        g: mix(g),
        b: mix(b),
    }
}

/// Bekle; bu sırada tuşa basılırsa None.
fn wait(ms: u64) -> Option<()> {
    let end = Instant::now() + Duration::from_millis(ms);
    loop {
        let left = end.saturating_duration_since(Instant::now());
        if !poll(left).unwrap_or(false) {
            // Konsol yoksa poll beklemeden döner
            std::thread::sleep(end.saturating_duration_since(Instant::now()));
            return Some(());
        }
        if let Ok(Event::Key(ke)) = event::read() {
            if ke.kind == KeyEventKind::Press {
                return None;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kareler_ayni_boyda_ve_yalnizca_gozler_degisir() {
        let star = Star::load();
        assert_eq!(star.frames.len(), 3);
        assert!(star.height + 2 <= 24 && star.width <= 80, "80x24'e sigmali");

        for frame in &star.frames {
            assert_eq!(frame.len(), star.height);
            assert!(frame.iter().all(|l| l.is_ascii()));
            // Satir boyu degisirse onceki kareden iz kalir
            for (row, open) in frame.iter().zip(&star.frames[0]) {
                assert_eq!(row.len(), open.len());
            }
        }
        for (i, frame) in star.frames.iter().enumerate().skip(1) {
            let changed = frame
                .iter()
                .zip(&star.frames[0])
                .filter(|(a, b)| a != b)
                .count();
            assert!((1..=4).contains(&changed), "kare {} gozleri oynatmali", i);
        }
    }

    #[test]
    fn kucuk_pencerede_cizmeden_cikar() {
        let mut buf = Vec::new();
        assert!(play(&mut buf, (30, 24)).is_none());
        assert!(play(&mut buf, (80, 15)).is_none());
        assert!(buf.is_empty());
    }
}
