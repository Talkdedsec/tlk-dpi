use crate::lang::{t, Lang};
use serde::{Deserialize, Deserializer, Serialize};
use std::fs;
use std::net::Ipv4Addr;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum Profile {
    Standard,
    SplitOnly,
    TtlDns,
    SplitDns,
    Aggressive,
    AggressiveOnly,
    TtlOnly,
}

impl Profile {
    pub fn name(&self) -> &'static str {
        match self {
            Profile::Standard => t("Standart (Önerilen)", "Standard (Recommended)"),
            Profile::SplitOnly => t("Bölme + Sahte Paket", "Split + Fake Packet"),
            Profile::TtlDns => t("TTL + DNS Yönlendirme", "TTL + DNS Redirect"),
            Profile::SplitDns => t("Bölme + DNS Yönlendirme", "Split + DNS Redirect"),
            Profile::Aggressive => t("Agresif + DNS", "Aggressive + DNS"),
            Profile::AggressiveOnly => t("Agresif (DNS'siz)", "Aggressive (no DNS)"),
            Profile::TtlOnly => t("Yalnızca TTL", "TTL Only"),
        }
    }

    pub fn description(&self) -> &'static str {
        match self {
            Profile::Standard => t(
                "Bölme, sahte paket (TTL=5), DNS",
                "Split, fake packet (TTL=5), DNS",
            ),
            Profile::SplitOnly => t(
                "Bölme, sahte paket (yanlış checksum)",
                "Split, fake packet (bad checksum)",
            ),
            Profile::TtlDns => t("Sahte paket (TTL=3), DNS", "Fake packet (TTL=3), DNS"),
            Profile::SplitDns => t("Bölme, DNS yönlendirme", "Split, DNS redirect"),
            Profile::Aggressive => t(
                "Bölme, sahte paket (TTL=4), DNS",
                "Split, fake packet (TTL=4), DNS",
            ),
            Profile::AggressiveOnly => {
                t("Bölme, sahte paket (TTL=4)", "Split, fake packet (TTL=4)")
            }
            Profile::TtlOnly => t("Sahte paket (TTL=3)", "Fake packet (TTL=3)"),
        }
    }

    pub fn from_index(idx: usize) -> Option<Self> {
        match idx {
            1 => Some(Profile::Standard),
            2 => Some(Profile::SplitOnly),
            3 => Some(Profile::TtlDns),
            4 => Some(Profile::SplitDns),
            5 => Some(Profile::Aggressive),
            6 => Some(Profile::AggressiveOnly),
            7 => Some(Profile::TtlOnly),
            _ => None,
        }
    }

    pub fn index(&self) -> usize {
        match self {
            Profile::Standard => 1,
            Profile::SplitOnly => 2,
            Profile::TtlDns => 3,
            Profile::SplitDns => 4,
            Profile::Aggressive => 5,
            Profile::AggressiveOnly => 6,
            Profile::TtlOnly => 7,
        }
    }

    pub fn all() -> &'static [Profile] {
        &[
            Profile::Standard,
            Profile::SplitOnly,
            Profile::TtlDns,
            Profile::SplitDns,
            Profile::Aggressive,
            Profile::AggressiveOnly,
            Profile::TtlOnly,
        ]
    }

    pub fn uses_dns_redirect(&self) -> bool {
        matches!(
            self,
            Profile::Standard | Profile::TtlDns | Profile::SplitDns | Profile::Aggressive
        )
    }

    pub fn uses_split(&self) -> bool {
        matches!(
            self,
            Profile::Standard
                | Profile::SplitOnly
                | Profile::SplitDns
                | Profile::Aggressive
                | Profile::AggressiveOnly
        )
    }

    pub fn uses_fake_packet(&self) -> bool {
        matches!(
            self,
            Profile::Standard
                | Profile::SplitOnly
                | Profile::TtlDns
                | Profile::Aggressive
                | Profile::AggressiveOnly
                | Profile::TtlOnly
        )
    }

    pub fn fake_ttl(&self) -> Option<u8> {
        match self {
            Profile::Standard => Some(5),
            Profile::TtlDns | Profile::TtlOnly => Some(3),
            Profile::Aggressive | Profile::AggressiveOnly => Some(4),
            _ => None,
        }
    }

    pub fn uses_wrong_checksum(&self) -> bool {
        matches!(self, Profile::SplitOnly)
    }

    pub fn split_position(&self) -> usize {
        match self {
            Profile::Aggressive | Profile::AggressiveOnly => 2,
            _ => 4,
        }
    }

    pub fn load_saved() -> Option<Self> {
        Self::from_index(Settings::load().method)
    }
}

/// Diskteki ayarlar. Eski sürümlerin yalnızca `method` içeren dosyaları
/// serde varsayılanlarıyla sorunsuz okunur.
#[derive(Serialize, Deserialize, Clone)]
pub struct Settings {
    pub method: usize,
    /// QUIC (UDP 443) el sıkışmalarını düşür — tarayıcı TCP/TLS'e döner,
    /// böylece bölme ve sahte paket yöntemleri devreye girebilir.
    #[serde(default = "yes")]
    pub quic_block: bool,
    #[serde(default)]
    pub dns_server: String,
    #[serde(default = "default_dns_port")]
    pub dns_port: u16,
    /// Yoksa ya da tanınmıyorsa Windows'un dili kullanılır.
    #[serde(
        default,
        deserialize_with = "known_lang",
        skip_serializing_if = "Option::is_none"
    )]
    pub lang: Option<Lang>,
}

/// Tanınmayan bir dil bütün dosyayı bozuk saydırmasın.
fn known_lang<'de, D: Deserializer<'de>>(d: D) -> Result<Option<Lang>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?
        .as_str()
        .and_then(Lang::from_code))
}

fn yes() -> bool {
    true
}

fn default_dns_port() -> u16 {
    1253
}

const DEFAULT_DNS_SERVER: [u8; 4] = [77, 88, 8, 8];

impl Default for Settings {
    fn default() -> Self {
        Self {
            method: 1,
            quic_block: true,
            dns_server: String::new(),
            dns_port: default_dns_port(),
            lang: None,
        }
    }
}

impl Settings {
    pub fn lang(&self) -> Lang {
        self.lang.unwrap_or_else(Lang::detect)
    }

    pub fn load() -> Self {
        Self::load_from(&config_path())
    }

    fn load_from(path: &Path) -> Self {
        fs::read(path)
            .ok()
            .and_then(|data| serde_json::from_slice(&data).ok())
            .unwrap_or_default()
    }

    /// Dosya var ama okunamıyor mu? `load` bu durumda sessizce varsayılana
    /// düşer ve kullanıcının seçimi kaybolmuş görünür.
    pub fn is_broken() -> bool {
        Self::is_broken_at(&config_path())
    }

    fn is_broken_at(path: &Path) -> bool {
        fs::read(path).is_ok_and(|data| serde_json::from_slice::<Self>(&data).is_err())
    }

    /// Bozuk dosyayı `config.json.bozuk` adıyla kenara al; dosya yokken
    /// varsayılan (Standart) geçerlidir.
    pub fn reset() -> std::io::Result<()> {
        Self::reset_at(&config_path())
    }

    fn reset_at(path: &Path) -> std::io::Result<()> {
        fs::rename(path, path.with_extension("json.bozuk"))
    }

    pub fn save(&self) {
        self.save_to(&config_path());
    }

    fn save_to(&self, path: &Path) {
        if let Ok(data) = serde_json::to_string_pretty(self) {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(path, data);
        }
    }

    pub fn profile(&self) -> Profile {
        Profile::from_index(self.method).unwrap_or(Profile::Standard)
    }

    /// Boş veya geçersiz adres varsayılana düşer — elle düzenlenen bir
    /// dosyadaki yazım hatası motoru çalışmaz hale getirmemeli.
    pub fn dns(&self) -> DnsConfig {
        let addr = self
            .dns_server
            .parse::<Ipv4Addr>()
            .map(|ip| ip.octets())
            .unwrap_or(DEFAULT_DNS_SERVER);
        DnsConfig {
            addr,
            port: self.dns_port,
        }
    }
}

#[derive(Clone)]
pub struct DnsConfig {
    pub addr: [u8; 4],
    pub port: u16,
}

impl Default for DnsConfig {
    fn default() -> Self {
        Self {
            addr: DEFAULT_DNS_SERVER,
            port: default_dns_port(),
        }
    }
}

fn config_path() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        let mut path = PathBuf::from(appdata);
        path.push("tlk-dpi");
        path.push("config.json");
        path
    } else {
        PathBuf::from("config.json")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standart_varsayilan_kalir_secim_kalici_olur() {
        let dir = std::env::temp_dir().join(format!("tlk-dpi-ayar-{}", std::process::id()));
        let path = dir.join("config.json");

        // Hic secim yapilmadi: her acilis Standart
        assert_eq!(Settings::load_from(&path).profile(), Profile::Standard);
        assert!(
            !Settings::is_broken_at(&path),
            "olmayan dosya bozuk sayilmaz"
        );

        // Secim sonraki acilislarda korunur
        let mut s = Settings::load_from(&path);
        s.method = Profile::Aggressive.index();
        s.save_to(&path);
        assert_eq!(Settings::load_from(&path).profile(), Profile::Aggressive);
        assert!(!Settings::is_broken_at(&path));

        // Dil secimi korunur; dili olmayan eski dosya bozuk sayilmaz
        assert_eq!(Settings::load_from(&path).lang, None);
        s.lang = Some(Lang::En);
        s.save_to(&path);
        assert_eq!(Settings::load_from(&path).lang(), Lang::En);
        assert_eq!(Settings::load_from(&path).profile(), Profile::Aggressive);

        fs::write(&path, r#"{"method":5,"lang":"de"}"#).unwrap();
        assert!(!Settings::is_broken_at(&path));
        assert_eq!(Settings::load_from(&path).lang, None);
        assert_eq!(Settings::load_from(&path).method, 5);

        // Bozuk dosya fark edilir; sifirlama icerigi kenara alir
        fs::write(&path, "{ method: ").unwrap();
        assert!(Settings::is_broken_at(&path));
        Settings::reset_at(&path).unwrap();
        assert!(!Settings::is_broken_at(&path));
        assert_eq!(Settings::load_from(&path).profile(), Profile::Standard);
        assert!(dir.join("config.json.bozuk").exists());

        fs::remove_dir_all(&dir).unwrap();
    }
}
