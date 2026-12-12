# Değişiklikler

## 0.2.0 (yayınlanmadı)

**Eklenenler**

- Açılış kontrolü: eksik ya da bozuk WinDivert dosyaları, çalışan başka bir
  örnek, okunamayan ayar dosyası ve başlatma hataları tek tuşluk çözümüyle
  birlikte soruluyor. WinDivert dosyaları bunun için exe'ye de gömüldü.
- Argümansız `tlk-dpi` artık menüyü beklemeden kayıtlı yöntemle (ilk açılışta
  Standart) başlıyor. Menü `tlk-dpi menu` ile ya da panelde `m` ile açılıyor.
- Program artık İngilizce de konuşuyor. Dil Windows'tan alınıyor, menüde `l` ile
  değişiyor ve hatırlanıyor. Hizmet günlüğü de kurulumdaki dille yazılıyor.
- Türkçe metinler artık Türkçe harflerle yazılıyor ("Bolme" yerine "Bölme").
- Açılış logosu artık göz kırpan yıldız. Herhangi bir tuş atlar.
- Çift tıklayınca Windows yönetici izni soruyor.
- WinDivert'i engelleyen anti-cheat sürücüleri tanınıp adıyla bildiriliyor;
  takılı kalmış sürücü kaydı otomatik temizleniyor.

**Düzeltmeler**

- Güvenlik: `WinDivert.dll` artık yalnızca exe'nin klasöründen yükleniyor.
  Önceden orada yoksa çalışma dizinine de bakılıyordu; yönetici haklarıyla
  çalışan program oradaki yabancı bir DLL'i yükleyebilirdi.
- Yönetici hakkı artık `net session` ile değil doğrudan Windows'a sorularak
  anlaşılıyor; "Server" hizmeti kapalıyken araç hiç açılmıyordu.

- Hizmet kurulurken seçilen yöntemi ve QUIC ayarını okumuyor, hep
  varsayılanla çalışıyordu. Özel DNS sunucusu ve portu da artık hizmete
  aktarılıyor. Kurulu hizmeti yeniden kurun: `tlk-dpi service install`.
- Çalışan hizmet yeniden kurulurken eskisinin kapanması beklenmiyordu;
  kurulum başarısız olup hizmet silinmiş kalabiliyordu.
- `tlk-dpi stop`, menü ekranında bekleyen örneği kapatamıyordu.
- Yeni cargo sürümlerinde derleme, WinDivert dosyalarını exe'nin yanına değil
  `build` klasörüne kopyalıyordu.
- Yöntem 2'nin sahte paketi: sürücü bozulan checksum'ı onarabiliyor, IPv4'te
  ise bozuk IP başlığı yüzünden paket ilk yönlendiricide düşüyordu. Artık
  yalnızca TCP checksum'ı bozuluyor ve öyle gönderiliyor.

## 0.1.2

**Eklenenler**

- Tek örnek koruması. İki kopya aynı filtrelere bağlanınca her paket iki kez
  işleniyordu: bölünmüş segmentler yeniden bölünüyor, sahte paketler iki kez
  gidiyordu. Adlandırılmış bir mutex engelliyor; hizmet de aynı kilidi alıyor.
  Ad alanı önce `Global\` (hizmet ile etkileşimli uygulamanın birbirini
  görmesi için), reddedilirse `Local\`.
- `tlk-dpi stop` artık ön planda çalışan örneği de durduruyor, yalnızca
  hizmeti değil. `status` ön plandaki örneği bildiriyor.
- Alan adı listesi (`liste.txt`). Dosya yoksa ya da boşsa her istek işlenir —
  varsayılan davranış değişmedi. Panelde liste durumu ve atlanan istek
  sayacı var.
- README ve bu dosya.

**Düzeltmeler**

- Liste dosyasındaki UTF-8 BOM sahte bir girdi üretiyordu. Not Defteri BOM
  yazar ve U+FEFF Unicode'da boşluk sayılmaz.
- `acquire()` yalnızca mutex'i *oluşturabildiği* ad alanını görüyordu.
  `Global\`ı oluşturamayan bir süreç `Local\`a düşüp, yönetici bir örnek
  çalışırken kendini tek sanabiliyordu.

## 0.1.1

**Eklenenler**

- IPv6 desteği. Önceki sürümde IPv6 trafiği hiç işlenmiyordu; bağlantı IPv6
  üzerinden kuruluyorsa aşma devreye girmiyordu. Ayrıştırıcı artık iki
  sürümü ayırt ediyor:
  - IPv6 başlığı sabit 40 bayt, IPv4'te IHL alanından okunuyor
  - IPv6 Payload Length başlığı *hariç* tutuyor, IPv4 Total Length dahil
    ediyor; bölmede yanlış alan yazılsa her IPv6 paketi bozulurdu
  - IPv6'da başlık checksum'ı yok ve hop limit 7. ofsette; IPv4 ofsetlerini
    körlemesine bozmak kaynak adresi bozardı, bu yüzden sahte pakette TCP
    checksum'ı bozuluyor
- Durum ekranında IPv6 sayacı.
- Tanılama filtreleri `WinDivertHelperCompileFilter` ile ayrıca doğruluyor.
  `WinDivertOpen` yönetici hakkı istediği için sözdizimi hatası ile yetki
  hatası birbirine karışıyordu.

**Düzeltmeler**

- `strategy.rs` yorumlarındaki bozuk Türkçe karakterler.

## 0.1.0

İlk çalışan sürüm.

**Özellikler**

- 7 yöntem: TCP segment bölme (host adının ortasından), düşük TTL ya da
  bozuk checksum ile sahte paket enjeksiyonu, DNS yönlendirme.
- QUIC engelleme: UDP 443'teki Initial paketleri düşürülür, tarayıcı
  TCP/TLS'e döner ve yöntemler devreye girer.
- Etkileşimli menü ve canlı durum ekranı; logo, menü ve panel aynı
  alternate screen içinde yaşar.
- Windows hizmeti olarak çalışma (ayarlar kurulumda komut satırına gömülür,
  çünkü LocalSystem'in `APPDATA`'sı kullanıcınınkinden farklıdır).
- `tlk-dpi test` tanılama komutu.
- Yapılandırılabilir DNS sunucusu.

**Düzeltmeler**

- Motor hiç başlamıyordu: paketlenen `WinDivert.dll` 32-bit, exe 64-bitti.
  `build.rs` artık mimari uyuşmazlığında derlemeyi durduruyor, çalışma
  anında da PE başlığı okunup açıkça bildiriliyor.
- Ctrl+C donması. `recv` süresiz bloke olduğu için bayrak indirmek
  yetmiyordu; `WinDivertShutdown` bekleyen çağrıları serbest bırakıyor.
- IPv6 paketleri bozuluyordu. Filtre sürüm kısıtı taşımadığı için IPv6
  paketleri de yakalanıyor ve IPv4 varsayan ayrıştırıcı bozuk paket
  üretiyordu.
- DNS yönlendirmesi tek sunucu varsayıyordu; birden fazla DNS tanımlıysa
  yanıtlar yanlış kaynak adresiyle yazılıyordu.
- Paket ayrıştırıcıda panik riski: kısa ya da bozuk paket süreci düşürürdü.
- Sahte paket payload'u sıfır dizisiydi; hiçbir ayrıştırıcıyı tatmin
  etmediği için DPI onu yok sayıyor ve sahte paket etkisiz kalıyordu. Artık
  uzunluğu koruyan, zararsız bir SNI taşıyan geçerli ClientHello üretiliyor.
- Açılışta hata kodu ile çıkan bozuk hizmet oluşturuluyordu.
- Explorer'dan çalıştırıldığında hata mesajı pencere kapanırken kayboluyordu.
