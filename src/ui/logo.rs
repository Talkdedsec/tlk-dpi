#![allow(dead_code)]

use std::io::{stdout, Write};
use std::time::Duration;

use crossterm::{
    cursor,
    event::{self, poll, Event, KeyEventKind},
    execute, queue,
    style::{Color, Print, ResetColor, SetForegroundColor},
    terminal::{self, ClearType},
};

use crate::ui::style;

const BRAILLE_MAP: [[u8; 4]; 2] = [
    [0x01, 0x02, 0x04, 0x40],
    [0x08, 0x10, 0x20, 0x80],
];

/// Gözün braille satır sayısı genişliğinin kabaca %30'u kadar olur.
/// Yüksekliğe sığan en büyük genişliği bulmak için tersi kullanılır.
const WIDTH_PER_ROW: usize = 3;

type BrailleRow = Vec<(char, u8)>;

pub fn show_animation() {
    let mut out = stdout();
    let (tw, th) = terminal::size().unwrap_or((80, 24));

    execute!(out, terminal::Clear(ClearType::All)).ok();

    // Başlık ve alt çizgi için 5 satır ayrılır; altına sığmıyorsa animasyon atlanır.
    let usable_h = (th as usize).saturating_sub(6);
    if usable_h < 4 {
        return;
    }

    let logo_w = ((tw as usize) * 50 / 100)
        .min(52)
        .min(usable_h * WIDTH_PER_ROW)
        .max(18);
    let frame = match generate_eye(logo_w) {
        Some(f) => f,
        None => return,
    };

    if frame.len() + 5 > th as usize {
        return;
    }

    let eye_h = frame.len();
    let total_h = eye_h + 5;
    let top = (th as usize).saturating_sub(total_h) / 2;
    let mut skip = false;

    // 1 — iris reveal
    iris_reveal(&mut out, &frame, top, tw, &mut skip);
    if !skip { sleep(350); }

    // 2 — shimmer
    shimmer(&mut out, &frame, top, tw, &mut skip);
    if !skip { sleep(250); }

    // 3 — breathe
    breathe(&mut out, &frame, top, tw, &mut skip);
    if !skip { sleep(400); }

    // 4 — blink
    blink(&mut out, &frame, top, tw, &mut skip);
    if !skip { sleep(500); }

    // 5 — title
    let title = "tlk-dpi";
    let tx = (tw as usize).saturating_sub(title.len()) / 2;
    let ty = top + eye_h + 1;
    title_reveal(&mut out, title, tx, ty, &mut skip);

    if skip {
        draw_eye(&mut out, &frame, top, tw, 1.0, None);
        out.flush().ok();
        execute!(
            out,
            cursor::MoveTo(tx as u16, ty as u16),
            SetForegroundColor(style::ACCENT),
            Print(title),
            ResetColor,
        )
        .ok();
    }

    // 6 — underline
    let line_w = title.len() + 6;
    let lx = (tw as usize).saturating_sub(line_w) / 2;
    let ly = ty + 1;
    underline_expand(&mut out, line_w, lx, ly, &mut skip);

    if skip {
        execute!(
            out,
            cursor::MoveTo(lx as u16, ly as u16),
            SetForegroundColor(style::DIM),
            Print("\u{2500}".repeat(line_w)),
            ResetColor,
        )
        .ok();
    }

    out.flush().ok();
    if !skip {
        let _ = poll(Duration::from_millis(800));
    }
    // Atlanmış olsun ya da olmasın kuyruk boşaltılmalı: artakalan tuşlar
    // menüye girdi olarak düşüp kazara çıkışa yol açıyor.
    crate::ui::drain_input();
}

// ── Fazlar ─────────────────────────────────────────────

fn iris_reveal(out: &mut impl Write, rows: &[BrailleRow], top: usize, tw: u16, skip: &mut bool) {
    let h = rows.len();
    let mid = h / 2;

    for spread in 0..=mid {
        if eat(skip) {
            draw_eye(out, rows, top, tw, 1.0, None);
            out.flush().ok();
            return;
        }

        let rt = mid.saturating_sub(spread);
        let rb = (mid + spread).min(h - 1);

        for i in 0..h {
            queue!(out, cursor::MoveTo(0, (top + i) as u16), terminal::Clear(ClearType::CurrentLine)).ok();
            if i >= rt && i <= rb {
                let edge = i == rt || i == rb;
                write_line(out, &rows[i], tw, if edge { 1.3 } else { 0.9 }, None);
            }
        }
        out.flush().ok();
        if !*skip { sleep(28); }
    }

    if !*skip {
        draw_eye(out, rows, top, tw, 1.0, None);
        out.flush().ok();
    }
}

fn shimmer(out: &mut impl Write, rows: &[BrailleRow], top: usize, tw: u16, skip: &mut bool) {
    let cols = rows.first().map_or(0, |r| r.len());
    if cols == 0 {
        return;
    }

    let wave_w: usize = 8;
    let total = cols + wave_w;

    for step in 0..total {
        if eat(skip) {
            draw_eye(out, rows, top, tw, 1.0, None);
            out.flush().ok();
            return;
        }
        let center = step as isize - (wave_w as isize / 2);
        draw_eye(out, rows, top, tw, 1.0, Some((center, wave_w)));
        out.flush().ok();
        if !*skip { sleep(10); }
    }

    draw_eye(out, rows, top, tw, 1.0, None);
    out.flush().ok();
}

fn breathe(out: &mut impl Write, rows: &[BrailleRow], top: usize, tw: u16, skip: &mut bool) {
    let frames: usize = 16;
    for _ in 0..2 {
        for f in 0..frames {
            if eat(skip) {
                draw_eye(out, rows, top, tw, 1.0, None);
                out.flush().ok();
                return;
            }
            let t = f as f32 / frames as f32;
            let wave = (1.0 - (t * std::f32::consts::TAU).cos()) / 2.0;
            let factor = 0.80 + 0.38 * wave;
            draw_eye(out, rows, top, tw, factor, None);
            out.flush().ok();
            if !*skip { sleep(32); }
        }
    }
    draw_eye(out, rows, top, tw, 1.0, None);
    out.flush().ok();
}

fn blink(out: &mut impl Write, rows: &[BrailleRow], top: usize, tw: u16, skip: &mut bool) {
    let h = rows.len();
    let half = h / 2;

    for sq in 1..=half {
        if eat(skip) { restore(out, rows, top, tw); return; }
        draw_squeeze(out, rows, top, sq, h - sq, tw);
        out.flush().ok();
        let t = sq as f32 / half as f32;
        sleep((22.0 * (1.5 - t)) as u64);
    }

    sleep(55);

    for sq in (0..half).rev() {
        if eat(skip) { restore(out, rows, top, tw); return; }
        draw_squeeze(out, rows, top, sq, h - sq, tw);
        out.flush().ok();
        let t = sq as f32 / half as f32;
        sleep((22.0 * (0.5 + t)) as u64);
    }
}

fn title_reveal(out: &mut impl Write, title: &str, tx: usize, ty: usize, skip: &mut bool) {
    let caret = '\u{2588}';

    for _ in 0..2 {
        if eat(skip) { return; }
        execute!(
            out,
            cursor::MoveTo(tx as u16, ty as u16),
            SetForegroundColor(style::MID),
            Print(caret),
            ResetColor,
        )
        .ok();
        if !*skip { sleep(220); }

        if eat(skip) { return; }
        execute!(out, cursor::MoveTo(tx as u16, ty as u16), Print(' ')).ok();
        if !*skip { sleep(180); }
    }

    for (i, ch) in title.chars().enumerate() {
        if eat(skip) { return; }
        execute!(
            out,
            cursor::MoveTo((tx + i) as u16, ty as u16),
            SetForegroundColor(style::ACCENT),
            Print(ch),
            SetForegroundColor(style::MID),
            Print(caret),
            ResetColor,
        )
        .ok();
        if !*skip { sleep(60); }
    }

    if !*skip { sleep(350); }
    execute!(out, cursor::MoveTo((tx + title.len()) as u16, ty as u16), Print(' ')).ok();
    out.flush().ok();
}

fn underline_expand(out: &mut impl Write, width: usize, lx: usize, ly: usize, skip: &mut bool) {
    let half = width / 2;
    let center = lx + half;

    for step in 0..=half {
        if eat(skip) { return; }
        let left = center.saturating_sub(step);
        let right = (center + step).min(lx + width - 1);

        queue!(out, cursor::MoveTo(left as u16, ly as u16)).ok();
        for pos in left..=right {
            let edge = step > 0 && (pos == left || pos == right);
            let g: u8 = if edge { 120 } else { 50 };
            queue!(out, SetForegroundColor(Color::Rgb { r: g, g, b: g }), Print("\u{2500}")).ok();
        }
        queue!(out, ResetColor).ok();
        out.flush().ok();
        if !*skip { sleep(14); }
    }
}

// ── Cizim ──────────────────────────────────────────────

fn draw_eye(
    out: &mut impl Write,
    rows: &[BrailleRow],
    top: usize,
    tw: u16,
    factor: f32,
    shimmer: Option<(isize, usize)>,
) {
    for (i, row) in rows.iter().enumerate() {
        queue!(out, cursor::MoveTo(0, (top + i) as u16), terminal::Clear(ClearType::CurrentLine)).ok();
        write_line(out, row, tw, factor, shimmer);
    }
}

fn write_line(
    out: &mut impl Write,
    line: &BrailleRow,
    tw: u16,
    factor: f32,
    shimmer: Option<(isize, usize)>,
) {
    let pad = (tw as usize).saturating_sub(line.len()) / 2;
    queue!(out, Print(" ".repeat(pad))).ok();

    let mut prev: Option<Color> = None;
    for (col, &(ch, bright)) in line.iter().enumerate() {
        if ch == ' ' {
            if prev.is_some() { queue!(out, ResetColor).ok(); prev = None; }
            queue!(out, Print(' ')).ok();
            continue;
        }

        let base = (bright as f32 / 255.0) * 160.0 + 55.0;

        let (boost, tint) = match shimmer {
            Some((center, width)) => {
                let dist = (col as isize - center).abs() as f32;
                let half_w = width as f32 / 2.0;
                if dist < half_w {
                    let p = 1.0 - dist / half_w;
                    (p * 50.0, (p * 14.0) as u8)
                } else {
                    (0.0, 0)
                }
            }
            None => (0.0, 0),
        };

        let g = ((base + boost) * factor).clamp(0.0, 230.0) as u8;
        let r = g.saturating_sub(tint / 2);
        let b = (g as u16 + tint as u16).min(240) as u8;
        let color = Color::Rgb { r, g, b };

        if prev != Some(color) {
            queue!(out, SetForegroundColor(color)).ok();
            prev = Some(color);
        }
        queue!(out, Print(ch)).ok();
    }

    if prev.is_some() { queue!(out, ResetColor).ok(); }
}

fn draw_squeeze(
    out: &mut impl Write,
    rows: &[BrailleRow],
    top: usize,
    clip_top: usize,
    clip_bot: usize,
    tw: u16,
) {
    for (i, row) in rows.iter().enumerate() {
        queue!(out, cursor::MoveTo(0, (top + i) as u16), terminal::Clear(ClearType::CurrentLine)).ok();
        if i >= clip_top && i < clip_bot {
            write_line(out, row, tw, 1.0, None);
        }
    }
}

fn restore(out: &mut impl Write, rows: &[BrailleRow], top: usize, tw: u16) {
    draw_eye(out, rows, top, tw, 1.0, None);
    out.flush().ok();
}

// ── Prosedürel göz ────────────────────────────────────

fn generate_eye(target_w: usize) -> Option<Vec<BrailleRow>> {
    let px_w = target_w * 2;
    let px_h = (px_w * 3 / 5 / 4) * 4;
    if px_w == 0 || px_h == 0 { return None; }

    let canvas = paint_eye(px_w, px_h);

    let cols = px_w / 2;
    let rows = px_h / 4;
    let mut all: Vec<BrailleRow> = Vec::new();

    for ry in 0..rows {
        let mut line: BrailleRow = Vec::new();
        for cx in 0..cols {
            let mut dots = 0u8;
            let mut sum = 0u32;
            let mut cnt = 0u32;

            for dc in 0..2usize {
                for dr in 0..4usize {
                    let px = cx * 2 + dc;
                    let py = ry * 4 + dr;
                    if px < px_w && py < px_h {
                        let luma = canvas[py][px];
                        if luma < 210 {
                            dots |= BRAILLE_MAP[dc][dr];
                            sum += (255 - luma) as u32;
                            cnt += 1;
                        }
                    }
                }
            }

            if dots == 0 {
                line.push((' ', 0));
            } else {
                let ch = char::from_u32(0x2800 + dots as u32).unwrap_or(' ');
                let avg = if cnt > 0 { (sum / cnt) as u8 } else { 0 };
                line.push((ch, avg));
            }
        }
        all.push(line);
    }

    let first = all.iter().position(|r| r.iter().any(|(c, _)| *c != ' '))?;
    let last = all.iter().rposition(|r| r.iter().any(|(c, _)| *c != ' '))? + 1;
    Some(all[first..last].to_vec())
}

fn paint_eye(w: usize, h: usize) -> Vec<Vec<u8>> {
    let mut c = vec![vec![255u8; w]; h];

    let cx = w as f32 / 2.0;
    let cy = h as f32 / 2.0;
    let eye_hw = w as f32 * 0.47;
    let lid_up = h as f32 * 0.44;
    let lid_dn = h as f32 * 0.38;
    let rim_w = (h as f32 * 0.06).max(1.5);
    let iris_r = h as f32 * 0.34;
    let pupil_r = iris_r * 0.38;

    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 - cx;
            let fy = y as f32 - cy;
            let nx = fx / eye_hw;
            if nx.abs() >= 1.0 { continue; }

            let s = (1.0 - nx * nx).sqrt();
            let upper = -lid_up * s;
            let lower = lid_dn * s;
            if fy < upper || fy > lower { continue; }

            let d_up = fy - upper;
            let d_dn = lower - fy;
            let d_h = (1.0 - nx.abs()) * eye_hw;
            let edge = d_up.min(d_dn).min(d_h);

            if edge < rim_w {
                let t = (edge / rim_w).clamp(0.0, 1.0);
                c[y][x] = lerp(45, 155, t * t);
                continue;
            }

            let dist = (fx * fx + fy * fy).sqrt();

            if dist <= pupil_r {
                c[y][x] = 18;
            } else if dist <= iris_r {
                let t = (dist - pupil_r) / (iris_r - pupil_r);
                let angle = fy.atan2(fx);
                let radial = (angle * 10.0).sin() * 6.0;
                let base = lerp(28, 140, t) as f32 + radial;
                c[y][x] = base.clamp(15.0, 175.0) as u8;
            } else {
                c[y][x] = 225;
            }
        }
    }
    c
}

fn lerp(a: u8, b: u8, t: f32) -> u8 {
    (a as f32 + (b as f32 - a as f32) * t.clamp(0.0, 1.0)) as u8
}

// ── Yardimci ───────────────────────────────────────────

fn eat(skip: &mut bool) -> bool {
    if *skip { return true; }
    if poll(Duration::from_millis(0)).unwrap_or(false) {
        if let Ok(Event::Key(ke)) = event::read() {
            if ke.kind == KeyEventKind::Press {
                *skip = true;
                return true;
            }
        }
    }
    false
}

fn sleep(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}
