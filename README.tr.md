<div align="center">

<img src="docs/assets/icon.png" width="112" alt="tlk-dpi logosu">

# tlk-dpi

**Windows için DPI aşma aracı. Tek exe, terminalde çalışır.**

TLS ve HTTP el sıkışmalarını, ağdaki filtrenin site adını okuyamayacağı biçimde böler.<br>
Hesap yok, telemetri yok. VPN değildir: trafiği şifrelemez, IP adresinizi gizlemez.

[![CI](https://github.com/Talkdedsec/tlk-dpi/actions/workflows/ci.yml/badge.svg)](https://github.com/Talkdedsec/tlk-dpi/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Talkdedsec/tlk-dpi?label=sürüm&color=B6FF00&labelColor=111111)](https://github.com/Talkdedsec/tlk-dpi/releases/latest)
[![License](https://img.shields.io/badge/lisans-MIT-B6FF00?labelColor=111111)](LICENSE)
[![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-B6FF00?labelColor=111111)](#kurulum)

[Website](https://talkdedsec.github.io/tlk-dpi/) · [İndir](https://github.com/Talkdedsec/tlk-dpi/releases/latest) · [talkdedsec.com](https://talkdedsec.com) · [English](README.md)

<img src="docs/assets/star.gif" width="420" alt="Açılışta çizilen ve göz kırpan ASCII yıldız">

</div>

## Ne yapar

- **El sıkışmayı böler.** TLS ClientHello ve HTTP istekleri host adının ortasından iki TCP segmentine ayrılır.
- **7 yöntem.** Bölme, sahte paket ve DNS yönlendirmenin farklı birleşimleri. İlk açılışta Standart ile başlar, seçiminizi hatırlar.
- **Sorunu çözümüyle sorar.** Eksik dosya, bozuk ayar, çalışan başka örnek ya da takılı sürücü tek tuşla giderilir.
- **Hizmet olarak çalışır.** Tek komutla Windows açılışına eklenir, tek komutla kaldırılır.
- **Yalnızca istediğiniz sitelere dokunur.** `liste.txt` doluyken diğer siteler olduğu gibi geçer.
- **Türkçe ve İngilizce.** Windows'un dilini izler; menüde `l` ile değişir.

| Yöntem menüsü | Durum ekranı |
|---|---|
| <img src="docs/assets/menu-tr.png" width="440" alt="Yedi yöntemin, QUIC ve dil anahtarlarının olduğu yöntem menüsü"> | <img src="docs/assets/status-tr.png" width="400" alt="Yöntem, süre ve sayaçların olduğu durum ekranı, başlangıç anı"> |

## Kurulum

1. [Son sürümden](https://github.com/Talkdedsec/tlk-dpi/releases/latest) `x64` zip dosyasını indirip bir klasöre çıkarın.
2. `tlk-dpi.exe`, `WinDivert.dll` ve `WinDivert64.sys` **aynı klasörde** durmalıdır.
3. `tlk-dpi.exe` dosyasını açın. Windows yönetici izni ister, çünkü WinDivert bir çekirdek sürücüsü yükler.

Exe kod imzalı değildir, SmartScreen uyarısı çıkabilir: "Ek bilgi", sonra "Yine de çalıştır". Antivirüsler de paketleri
değiştiren bir sürücü taşıdığı için uyarabilir. Güvenmek istemiyorsanız [kaynaktan derleyin](#kaynaktan-derleme).

64 bit Windows 10 ya da 11 gerekir. Kurulumu doğrulamak için yönetici terminalinde `tlk-dpi test` çalıştırın; hiç ✗ çıkmamalı, sonda `Her şey hazır.` yazmalıdır.

## Kullanım

```
tlk-dpi                  Doğrudan başlat + canlı durum ekranı
tlk-dpi menu             Önce yöntem ve dil menüsünü aç
tlk-dpi start [-m N]     Doğrudan başlat (N: 1-7)
tlk-dpi stop             Çalışan örneği durdur
tlk-dpi status           Durum göster
tlk-dpi test             Kurulumu doğrula
tlk-dpi service install  Açılışta başlayan hizmet olarak kur
tlk-dpi service remove   Hizmeti kaldır
```

Araç ön planda çalışır: pencere açık kaldıkça etkindir, kapatılınca durur.
Arka plana geçmez — kalıcı çalışma için hizmet kurun.

İlk açılışta **Standart** yöntemle başlar. Durum ekranında `m` ile başka bir
yöntem seçerseniz o kaydedilir ve siz değiştirene kadar her açılışta kullanılır.

### Açılış kontrolü

<img src="docs/assets/problem-tr.png" width="560" alt="Okunamayan ayar dosyası için iki seçenekli açılış kontrolü ekranı">

Açılışta bir sorun bulunursa çözümüyle birlikte sorulur. `enter` önerilen
çözümü uygular; numara tuşu ya da fare tıklaması da seçer.

| Sorun | Çözüm |
|---|---|
| WinDivert dosyaları eksik ya da bozuk | Exe içindeki kopyadan yeniden yazılır |
| Başka bir tlk-dpi çalışıyor | Çalışan durdurulur, bu pencere devam eder |
| `config.json` okunamıyor | Dosya kenara alınır, Standart ayarlara dönülür |
| Motor başlatılamadı | Tekrar denenir ya da WinDivert sürücüsü sıfırlanır |

Sürücüyü sıfırlamak, aynı sürücüyü kullanan başka araçları (GoodbyeDPI gibi)
da durdurur.

### Klavye

| Tuş | Menüde | Durum ekranında |
|---|---|---|
| `↑` `↓` / `j` `k` | Yöntem seç | — |
| `1`–`7` | Yöntemi seç ve başlat | — |
| `space` | QUIC engellemeyi aç/kapat | — |
| `l` | Türkçe ile İngilizce arasında geç | — |
| `enter` | Onayla | — |
| `m` | — | Yöntem ve dil menüsünü aç |
| `q` / `Esc` / `Ctrl+C` | Çık | Durdur |

Seçilen yöntem ve QUIC ayarı kaydedilir; menü bir dahaki açılışta son
kullanılan yöntemin üzerinde başlar ve onu `son` etiketiyle işaretler.
Dil, `l` tuşuna basınca hemen kaydedilir.

## Yöntemler

| # | Yöntem | Bölme | Sahte paket | DNS |
|---|---|---|---|---|
| 1 | Standart (önerilen) | ✓ | TTL=5 | ✓ |
| 2 | Bölme + sahte paket | ✓ | bozuk checksum | — |
| 3 | TTL + DNS yönlendirme | — | TTL=3 | ✓ |
| 4 | Bölme + DNS yönlendirme | ✓ | — | ✓ |
| 5 | Agresif + DNS | ✓ | TTL=4 | ✓ |
| 6 | Agresif (DNS'siz) | ✓ | TTL=4 | — |
| 7 | Yalnızca TTL | — | TTL=3 | — |

1 ile başlayın. İşe yaramazsa 5, sonra 2 ve 3'ü deneyin — hangisinin
tuttuğu ISP'nin DPI donanımına göre değişir.

Bölme her zaman host adının ortasından, tek seferde yapılır. "Agresif"
profiller 1 ve 2'den yalnızca sahte paketin TTL'i ve host adı
bulunamadığında kullanılan yedek bölme konumu (4. bayt yerine 2.) ile
ayrılır.

Hiçbir yöntem her ağda çalışacağını garanti etmez.

## Nasıl çalışır

Yalnızca 80 ve 443 portlarına giden **TLS ClientHello** ve **HTTP istekleri**, bir de aşağıda
anlatıldığı gibi DNS ve QUIC işlenir. Diğer tüm paketler dokunulmadan geçer.

**Segment bölme.** TCP segmenti host adının ortasından ikiye ayrılır.
Hiçbir segment alan adının tamamını taşımadığı için, akışı yeniden
birleştirmeyen bir DPI eşleştirme yapamaz.

**Sahte paket.** Gerçek paketten önce, aynı TCP sıra aralığını kaplayan bir
taklit gönderilir. DPI onu gerçek veri sanıp durumunu bozar; paket hedefe
ulaşmaz çünkü ya TTL'i yolda tükenir ya da checksum'ı geçersizdir.

Taklit **yapısal olarak geçerli** bir ClientHello (ya da HTTP isteği)
olarak üretilir ve zararsız bir alan adı (`www.w3.org`) taşır; artan yer
TLS padding uzantısıyla doldurulur. Sıfır dizisi hiçbir ayrıştırıcıyı
tatmin etmediği için DPI onu yok sayardı ve sahte paket etkisiz kalırdı.

**DNS yönlendirme.** Giden DNS sorguları alternatif bir sunucuya çevrilir,
yanıtlar istemciye orijinal sunucudan gelmiş gibi yazılır. Sorgular istemci
kaynak portuna göre eşlenir, böylece birden fazla DNS sunucusu tanımlıysa
yanıtlar doğru adresle döner. Yalnızca IPv4.

**QUIC engelleme.** Tarayıcılar HTTP/3'ü UDP 443 üzerinden kurar ve QUIC'in
ClientHello'su şifreli olduğu için yukarıdaki yöntemler uygulanamaz. QUIC
*Initial* paketleri düşürülür, tarayıcı TCP/TLS'e döner ve yöntemler devreye
girer. Kurulmuş bağlantıların paketlerine dokunulmaz.

IPv4 ve IPv6 desteklenir (DNS yönlendirmesi hariç).

## Yapılandırma

### Ayarlar

`%APPDATA%\tlk-dpi\config.json` — menüden yapılan seçimler buraya yazılır,
elle de düzenlenebilir.

```json
{
  "method": 1,
  "quic_block": true,
  "dns_server": "77.88.8.8",
  "dns_port": 1253,
  "lang": "tr"
}
```

| Alan | Açıklama |
|---|---|
| `method` | Yöntem numarası (1-7) |
| `quic_block` | QUIC Initial paketlerini düşür |
| `dns_server` | Alternatif DNS sunucusu (IPv4). Boş ya da geçersizse varsayılana düşer |
| `dns_port` | DNS portu |
| `lang` | `tr` ya da `en`. Yazılmamışsa Windows'un dili kullanılır |

### Alan adı listesi

Exe'nin yanındaki `liste.txt`. **Dosya yoksa ya da boşsa her istek işlenir.**

Liste doluyken yalnızca eşleşen alanlara dokunulur. Bu, her el sıkışmayı
işleme yükünü kaldırır ve bölmeye iyi tepki vermeyen sunucularda sorunsuz
siteleri bozmayı engeller.

```
# satır başına bir alan adı, # ile yorum
example.com
*.cdn.example.net
```

Eşleşme alan adı etiketi sınırında yapılır: `example.com` girdisi
`example.com` ve `www.example.com` ile eşleşir, `notexample.com` ile
eşleşmez. Büyük/küçük harf, port ve kök nokta göz ardı edilir.

## Hizmet

```
tlk-dpi service install
```

Açılışta otomatik başlayan bir Windows hizmeti kurar. Hizmet
**o anki ayarı komut satırına gömer**: ayarı değiştirdikten sonra yeniden
kurun. Hizmet LocalSystem olarak çalışır ve o hesabın `APPDATA`'sı
kullanıcınınkinden farklı olduğu için `config.json`'u okumak sessizce
yanlış profille çalışmaya yol açardı.

Hizmet konsolsuz çalıştığından günlüğü dosyaya yazar:
`C:\ProgramData\tlk-dpi\service.log`

`tlk-dpi stop` hem hizmeti hem ön planda çalışan örneği durdurur.

Hizmet exe'nin bulunduğu klasörden çalışır: kurduktan sonra klasörü taşımayın ve yalnızca yöneticilerin
yazabildiği bir yerde tutun.

## Sorun giderme

İlk adım her zaman `tlk-dpi test`.

**Pencere açılır açılmaz kapanıyor.** Başlatma hataları normalde çözümüyle
birlikte ekranda kalır (bkz. [Açılış kontrolü](#açılış-kontrolü)). Yine de
göremiyorsanız yönetici olarak açılmış bir terminalden çalıştırın.

**`WinDivert.dll mimarisi uyuşmuyor`.** WinDivert paketinde x86 ve x64
DLL'lerinin adı aynıdır; x86 olanı 64-bit exe ile yüklenmez. Paketin x64
(ya da `x86_64`) klasöründeki `WinDivert.dll` dosyasını kullanın.

**`WinDivertOpen başarısız`** — kodlar ve anlamları:

| Kod | Anlamı |
|---|---|
| 5 | Yönetici hakkı gerekli |
| 2 | `WinDivert64.sys` bulunamadı, exe ile aynı klasörde olmalı |
| 87 | Geçersiz filtre ya da uyumsuz WinDivert sürümü |
| 577 | Sürücü imzası reddedildi (Secure Boot / imza zorlaması) |
| 1275 | Sürücü bir ilke tarafından engellendi (güvenlik yazılımı) |
| 1058 | WinDivert hizmeti devre dışı |
| 1060 | WinDivert hizmeti kayıtlı değil |
| 1072 | Önceki sürücü silinme aşamasında — yeniden başlatın |
| 654, 1725, 1753 | Sürücü yanıt vermiyor ya da eski sürüm yüklü — yeniden başlatın |

**`tlk-dpi zaten çalışıyor`.** İki örnek aynı filtrelere bağlanınca her
paket iki kez işlenir ve bağlantılar bozulur, bu yüzden engellenir.
`tlk-dpi stop` ile çalışanı durdurun.

**Siteler açılıyor ama bazıları bozuldu.** Bölmeye kötü tepki veren
sunucular olabilir. `liste.txt` ile yalnızca gerçekten engelli alanlara
müdahale edin, ya da `space` ile QUIC engellemeyi kapatıp deneyin.

**Panelde Paket artıyor ama Bölme 0.** Trafik yakalanıyor ama müdahale
edilmiyor. Bir listeniz varsa ve `Atlanan` artıyorsa alan adı listede
eşleşmiyor demektir.

## Kaynaktan derleme

```bash
git clone https://github.com/Talkdedsec/tlk-dpi
cd tlk-dpi
cargo test
cargo build --release
```

Rust (MSVC araç zinciri) gerekir. `build.rs`, `windivert/` altındaki dosyaları `target/release` klasörüne kopyalar ve
DLL'in mimarisi hedefle uyuşmuyorsa derlemeyi durdurur.

## Gizlilik

- Hesap, telemetri ve güncelleme denetimi yoktur.
- **1, 3, 4 ve 5 numaralı yöntemler (varsayılan Standart dahil) IPv4 DNS sorgularınızı Yandex DNS'e (`77.88.8.8:1253`) gönderir.**
  Sorgular şifresizdir; Yandex ve aradaki ağ hangi alan adlarını sorduğunuzu görebilir. Başka bir sunucu için
  [`config.json`](#ayarlar) içindeki `dns_server` ve `dns_port` alanlarını değiştirin ya da DNS'siz bir yöntem (2, 6, 7) seçin.
- Ayarlar `%APPDATA%\tlk-dpi\config.json`, hizmet günlüğü `C:\ProgramData\tlk-dpi\service.log` dosyasındadır.

## Güvenlik

Bkz. [SECURITY.md](SECURITY.md).

## Lisans

tlk-dpi [MIT](LICENSE) lisanslıdır.

Paketteki WinDivert 2.2.0 ayrı bir projedir: Copyright (C) [basil00](https://github.com/basil00/WinDivert), LGPLv3 ya da GPLv2.
Tam metin [windivert/LICENSE](windivert/LICENSE) dosyasında. Kullanılan Rust kütüphanelerinin lisansları
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt) dosyasında.

Sahte paket ve TTL yöntemleri yeni değildir; aynı alandaki bilinen araç
[GoodbyeDPI](https://github.com/ValdikSS/GoodbyeDPI)'dır. tlk-dpi ondan bağımsız, Rust ile yazılmıştır.
