use crossterm::style::Color;

const fn gray(v: u8) -> Color {
    Color::Rgb { r: v, g: v, b: v }
}

/// Seçili öğe, başlık, sayı değerleri
pub const BRIGHT: Color = gray(210);
/// Normal metin, etiketler
pub const MID: Color = gray(120);
/// Ayırıcılar, kenarlıklar, ipuçları
pub const DIM: Color = gray(55);
/// Açılış logosunun rengi (marka yeşili #B6FF00)
pub const BRAND: (u8, u8, u8) = (182, 255, 0);
/// Açılış logosunun başlığı
pub const ACCENT: Color = gray(180);
/// Seçili satır arka planı
pub const SEL_BG: Color = Color::Rgb {
    r: 30,
    g: 30,
    b: 34,
};
/// Çalışıyor göstergesi
const SUCCESS: (u8, u8, u8) = (110, 170, 120);

/// Çalışıyor rengini verilen parlaklık oranıyla (0.0–1.0) döndür.
pub fn success_at(factor: f32) -> Color {
    let f = factor.clamp(0.0, 1.0);
    Color::Rgb {
        r: (SUCCESS.0 as f32 * f) as u8,
        g: (SUCCESS.1 as f32 * f) as u8,
        b: (SUCCESS.2 as f32 * f) as u8,
    }
}
