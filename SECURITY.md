# Security Policy

## Reporting a vulnerability

Please do **not** open a public issue for security problems.

- Use **Security > Report a vulnerability** on this repository (private vulnerability reporting), or
- email **talkdedsec@proton.me**.

Include the app version, your Windows version, the steps to reproduce and what you expected to happen. You will get a reply within 7 days.

## Scope

- The tool runs with administrator rights and loads a kernel driver (WinDivert).
- It parses packets from the network: TLS ClientHello, HTTP requests, DNS and QUIC.
- `service install` registers a Windows service that runs as LocalSystem from the folder the exe is in. Keep that folder somewhere only administrators can write to.
- It loads `WinDivert.dll` from its own folder and reads `config.json` and `liste.txt`.

Bugs in WinDivert itself belong to [basil00/WinDivert](https://github.com/basil00/WinDivert). A site that still does not open is not a security problem; open a normal issue.

## Supported versions

Only the latest release receives fixes.

---

# Güvenlik Politikası

## Güvenlik açığı bildirme

Güvenlik sorunları için lütfen herkese açık issue **açmayın**.

- Bu depoda **Security > Report a vulnerability** (özel güvenlik açığı bildirimi) yolunu kullanın, ya da
- **talkdedsec@proton.me** adresine e-posta gönderin.

Uygulama sürümünü, Windows sürümünüzü, yeniden üretme adımlarını ve beklediğiniz davranışı yazın. 7 gün içinde yanıt alırsınız.

## Kapsam

- Araç yönetici haklarıyla çalışır ve bir çekirdek sürücüsü (WinDivert) yükler.
- Ağdan gelen paketleri ayrıştırır: TLS ClientHello, HTTP istekleri, DNS ve QUIC.
- `service install`, exe'nin bulunduğu klasörden LocalSystem olarak çalışan bir Windows hizmeti kurar. O klasörü yalnızca yöneticilerin yazabildiği bir yerde tutun.
- `WinDivert.dll` dosyasını kendi klasöründen yükler; `config.json` ve `liste.txt` dosyalarını okur.

WinDivert'in kendi hataları [basil00/WinDivert](https://github.com/basil00/WinDivert) deposuna aittir. Hâlâ açılmayan bir site güvenlik sorunu değildir; normal issue açın.

## Desteklenen sürümler

Yalnızca en son sürüm düzeltme alır.
