//! Yalnızca belirtilen alan adlarına müdahale etme listesi.
//!
//! Liste yoksa ya da boşsa her istek işlenir — önceki davranış budur ve
//! varsayılan olarak korunur. Dosyanın bulunamaması aracı sessizce
//! etkisiz hale getirmemeli.
//!
//! Liste doluyken yalnızca eşleşen adlara dokunulur. Bu hem gereksiz yükü
//! kaldırır hem de bölmeye iyi tepki vermeyen sunucularda sorunsuz
//! siteleri bozmayı engeller.

use std::path::PathBuf;

const FILE_NAME: &str = "liste.txt";

pub struct Blocklist {
    domains: Vec<String>,
}

impl Blocklist {
    /// Listeyi exe'nin yanından oku. Dosya yoksa boş liste döner.
    pub fn load() -> Self {
        let domains = std::fs::read_to_string(path())
            .map(|text| parse(&text))
            .unwrap_or_default();
        Self { domains }
    }

    pub fn len(&self) -> usize {
        self.domains.len()
    }

    pub fn is_empty(&self) -> bool {
        self.domains.is_empty()
    }

    /// Bu host işlenmeli mi?
    ///
    /// Boş liste her şeye izin verir. Eşleşme alan adı etiketi sınırında
    /// yapılır: `example.com` girdisi `www.example.com` ile eşleşir,
    /// `notexample.com` ile eşleşmez.
    pub fn matches(&self, host: &str) -> bool {
        if self.domains.is_empty() {
            return true;
        }

        let lower = host.to_ascii_lowercase();
        // HTTP Host başlığı port taşıyabilir; kök nokta da atılır
        let bare = lower
            .split(':')
            .next()
            .unwrap_or(&lower)
            .trim_end_matches('.');

        self.domains.iter().any(|d| is_suffix_match(bare, d))
    }
}

/// `host`, `domain`in kendisi mi yoksa alt alanı mı?
fn is_suffix_match(host: &str, domain: &str) -> bool {
    if host == domain {
        return true;
    }
    // Etiket sınırı kontrolü olmadan "notexample.com" da eşleşirdi
    host.len() > domain.len()
        && host.ends_with(domain)
        && host.as_bytes()[host.len() - domain.len() - 1] == b'.'
}

pub fn path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(FILE_NAME)))
        .unwrap_or_else(|| PathBuf::from(FILE_NAME))
}

fn parse(text: &str) -> Vec<String> {
    // Not Defteri UTF-8 dosyalara BOM yazar ve U+FEFF Unicode'da boşluk
    // sayılmaz; temizlenmezse ilk satırdan sahte bir girdi uretilir.
    text.trim_start_matches('\u{feff}')
        .lines()
        .map(|line| line.split('#').next().unwrap_or("").trim())
        .filter(|line| !line.is_empty())
        .map(|line| {
            // `*.example.com` zaten sonek eşleşmesine denk
            line.trim_start_matches("*.")
                .trim_matches('.')
                .to_ascii_lowercase()
        })
        .filter(|d| !d.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(entries: &[&str]) -> Blocklist {
        Blocklist {
            domains: entries.iter().map(|e| e.to_string()).collect(),
        }
    }

    #[test]
    fn bos_liste_her_seyi_isler() {
        let empty = list(&[]);
        assert!(empty.is_empty());
        assert!(empty.matches("example.com"));
        assert!(empty.matches("herhangi.bir.sey"));
    }

    #[test]
    fn eslesme_etiket_sinirinda_yapilir() {
        let l = list(&["example.com"]);

        assert!(l.matches("example.com"));
        assert!(l.matches("www.example.com"));
        assert!(l.matches("a.b.example.com"));

        // Sonek olarak benziyor ama alt alan degil
        assert!(!l.matches("notexample.com"));
        assert!(!l.matches("example.com.tr"));
        assert!(!l.matches("example.org"));
        assert!(!l.matches("com"));
    }

    #[test]
    fn buyuk_kucuk_harf_port_ve_kok_nokta() {
        let l = list(&["example.com"]);
        assert!(l.matches("WWW.Example.COM"));
        assert!(l.matches("example.com:443"));
        assert!(l.matches("example.com."), "kok nokta atilmali");
    }

    #[test]
    fn ayristirma_yorum_ve_joker_temizler() {
        let text = "\
# yorum satiri
example.com

  *.cdn.example.net   # satir sonu yorumu
.baslangic-noktasi.org.
!!!
";
        let domains = parse(text);
        assert_eq!(
            domains,
            vec![
                "example.com",
                "cdn.example.net",
                "baslangic-noktasi.org",
                "!!!"
            ]
        );
    }

    /// Not Defteri'nin yazdığı BOM sahte girdi üretmemeli.
    #[test]
    fn bom_yok_sayilir() {
        let with_bom = "\u{feff}# yorum\nexample.com\n";
        assert_eq!(parse(with_bom), vec!["example.com"]);

        // Yalnizca BOM ve yorum iceren dosya bos liste vermeli
        assert!(parse("\u{feff}# sadece yorum\n").is_empty());
    }

    #[test]
    fn joker_alt_alanlari_kapsar() {
        let l = Blocklist {
            domains: parse("*.example.com"),
        };
        assert!(l.matches("www.example.com"));
        // Joker soyulunca kok alan da kapsanir
        assert!(l.matches("example.com"));
    }

    #[test]
    fn dosya_adi_exe_yaninda_aranir() {
        let p = path();
        assert!(p.ends_with(FILE_NAME));
        assert!(p.is_absolute() || p.as_os_str() == FILE_NAME);
    }
}
