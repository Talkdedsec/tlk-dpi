# tlk-dpi

Windows için DPI (derin paket inceleme) aşma aracı. WinDivert üzerinden giden
paketleri yakalar, TLS ve HTTP el sıkışmalarını DPI'ın eşleştiremeyeceği
biçimde parçalar.

Etkileşimli menüsü, canlı durum ekranı ve Windows hizmeti olarak çalışma
desteği vardır. Tek bir exe, yanında iki WinDivert dosyası.

```
╭─ tlk-dpi ────────────────────── 0.1.2 ─╮
│                                        │
│  Yontem   Standart (Önerilen)          │
│  Sure     00:04:17  ●                  │
│  Liste    kapali (hepsi islenir)       │
│                                        │
│  Paket     12 480    TLS      312      │
│  Bolme      1 204    HTTP      88      │
│  Sahte      2 408    DNS    1 022      │
│  IPv6         140    QUIC      64      │
│  Atlanan        0                      │
│                                        │
│  ────────────────────────────────────  │
│  ▸ bolme  cdn.example.com              │
│  ▸ dns    api.example.net              │
│  ▸ bolme  media.example.org            │
│                                        │
│  m yontem  ·  q durdur                 │
╰────────────────────────────────────────╯
```

## Gereksinimler

- 64-bit Windows
- Yönetici hakları (WinDivert bir çekirdek sürücüsü yükler)

## Kurulum

Release'teki zip'i bir klasöre çıkarın. Üç dosya **aynı klasörde** durmalıdır:

```
tlk-dpi.exe
WinDivert.dll
WinDivert64.sys
```

Önce kurulumu doğrulayın:

```
tlk-dpi test
```

Her satır yeşil olmalıdır. Değilse çıktı nerede tıkandığını söyler —
bkz. [Sorun giderme](#sorun-giderme).

## Kullanım

```
tlk-dpi                  Doğrudan başlat + canlı durum ekranı
tlk-dpi menu             Önce yöntem menüsünü aç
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
| `enter` | Onayla | — |
| `m` | — | Yöntem menüsünü aç |
| `q` / `Esc` / `Ctrl+C` | Çık | Durdur |

Seçilen yöntem ve QUIC ayarı kaydedilir; menü bir dahaki açılışta son
kullanılan yöntemin üzerinde başlar ve onu `son` etiketiyle işaretler.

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

## Nasıl çalışır

Yalnızca 80 ve 443 portlarına giden **TLS ClientHello** ve **HTTP istekleri**
işlenir. Diğer tüm paketler dokunulmadan geçer.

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
  "dns_port": 1253
}
```

| Alan | Açıklama |
|---|---|
| `method` | Yöntem numarası (1-7) |
| `quic_block` | QUIC Initial paketlerini düşür |
| `dns_server` | Alternatif DNS sunucusu (IPv4). Boş ya da geçersizse varsayılana düşer |
| `dns_port` | DNS portu |

### Alan adı listesi

Exe'nin yanındaki `liste.txt`. **Dosya yoksa ya da boşsa her istek işlenir.**

Liste doluyken yalnızca eşleşen alanlara dokunulur. Bu, her el sıkışmayı
işleme yükünü kaldırır ve bölmeye iyi tepki vermeyen sunucularda sorunsuz
siteleri bozmayı engeller.

```
# satir basina bir alan adi, # ile yorum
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

## Sorun giderme

İlk adım her zaman `tlk-dpi test`.

**Pencere açılır açılmaz kapanıyor.** Başlatma hataları normalde çözümüyle
birlikte ekranda kalır (bkz. [Açılış kontrolü](#açılış-kontrolü)). Yine de
göremiyorsanız yönetici olarak açılmış bir terminalden çalıştırın.

**`WinDivert.dll mimarisi uyusmuyor`.** WinDivert paketinde x86 ve x64
DLL'lerinin adı aynıdır; x86 olanı 64-bit exe ile yüklenmez. Paketin x64
(ya da `x86_64`) klasöründeki `WinDivert.dll` dosyasını kullanın.

**`WinDivertOpen basarisiz`** — kodlar ve anlamları:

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

**`tlk-dpi zaten calisiyor`.** İki örnek aynı filtrelere bağlanınca her
paket iki kez işlenir ve bağlantılar bozulur, bu yüzden engellenir.
`tlk-dpi stop` ile çalışanı durdurun.

**Siteler açılıyor ama bazıları bozuldu.** Bölmeye kötü tepki veren
sunucular olabilir. `liste.txt` ile yalnızca gerçekten engelli alanlara
müdahale edin, ya da `space` ile QUIC engellemeyi kapatıp deneyin.

**Panelde Paket artıyor ama Bölme 0.** Trafik yakalanıyor ama müdahale
edilmiyor. Bir listeniz varsa ve `Atlanan` artıyorsa alan adı listede
eşleşmiyor demektir.

## Kaynaktan derleme

```
cargo build --release
```

`build.rs`, `windivert/` altındaki dosyaları çıktı klasörüne kopyalar ve
DLL'in mimarisi hedefle uyuşmuyorsa derlemeyi durdurur — çalışan ama motoru
hiç başlatamayan bir exe üretilmesini engellemek için.

```
cargo test
```

## Lisans

WinDivert, LGPLv3 ile lisanslıdır, Copyright (C) 2013-2024 basil00.
Kaynak: <https://github.com/basil00/WinDivert>

Bildirim `windivert/LICENSE` içinde, dağıtım paketinde
`WinDivert-LICENSE.txt` olarak yer alır.
