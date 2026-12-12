<div align="center">

<img src="docs/assets/icon.png" width="112" alt="tlk-dpi logo">

# tlk-dpi

**A DPI bypass tool for Windows. One exe, runs in the terminal.**

Splits TLS and HTTP handshakes so a filter on the network cannot read the site name.<br>
No account, no telemetry. Not a VPN: it does not encrypt traffic or hide your IP address.

[![CI](https://github.com/Talkdedsec/tlk-dpi/actions/workflows/ci.yml/badge.svg)](https://github.com/Talkdedsec/tlk-dpi/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Talkdedsec/tlk-dpi?label=release&color=B6FF00&labelColor=111111)](https://github.com/Talkdedsec/tlk-dpi/releases/latest)
[![License](https://img.shields.io/badge/license-MIT-B6FF00?labelColor=111111)](LICENSE)
[![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-B6FF00?labelColor=111111)](#install)

[Website](https://talkdedsec.github.io/tlk-dpi/) · [Download](https://github.com/Talkdedsec/tlk-dpi/releases/latest) · [talkdedsec.com](https://talkdedsec.com) · [Türkçe](README.tr.md)

<img src="docs/assets/star.gif" width="420" alt="The ASCII star that is drawn at startup and blinks">

</div>

## What it does

- **Splits the handshake.** TLS ClientHello and HTTP requests are cut into two TCP segments in the middle of the host name.
- **7 methods.** Different mixes of splitting, fake packets and DNS redirection. Starts with Standard and remembers your choice.
- **Asks with a fix in hand.** A missing file, broken settings, another running copy or a stuck driver is fixed with one key.
- **Runs as a service.** One command adds it to Windows startup, one command removes it.
- **Touches only the sites you want.** With entries in `liste.txt`, every other site passes through unchanged.

The program's own text is in Turkish. The tables below give the English meaning of each method and key.

| Method menu | Status screen |
|---|---|
| <img src="docs/assets/menu.png" width="440" alt="Method menu with seven methods and the QUIC switch"> | <img src="docs/assets/status.png" width="400" alt="Status screen with method, uptime and counters, right after start"> |

## Install

1. Download the `x64` zip from the [latest release](https://github.com/Talkdedsec/tlk-dpi/releases/latest) and extract it to a folder.
2. `tlk-dpi.exe`, `WinDivert.dll` and `WinDivert64.sys` must stay in the **same folder**.
3. Open `tlk-dpi.exe`. Windows asks for administrator rights, because WinDivert loads a kernel driver.

The exe is not code-signed, so SmartScreen may warn: "More info", then "Run anyway". Antivirus software may also warn,
since the program carries a driver that changes packets. If you would rather not trust it, [build it from source](#build-from-source).

Requires 64-bit Windows 10 or 11. To check the setup, run `tlk-dpi test` in an administrator terminal; it should show no ✗ and end with `Her sey hazir` (all ready).

## Use

```
tlk-dpi                  Start right away + live status screen
tlk-dpi menu             Open the method menu first
tlk-dpi start [-m N]     Start directly (N: 1-7)
tlk-dpi stop             Stop the running copy
tlk-dpi status           Show the state
tlk-dpi test             Check the setup
tlk-dpi service install  Install as a service that starts with Windows
tlk-dpi service remove   Remove the service
```

The tool runs in the foreground: it works while the window is open and stops when you close it.
It does not move to the background. Install the service for permanent use.

The first start uses the **Standard** method. If you pick another one with `m` on the status screen, it is saved
and used at every start until you change it.

### Startup check

<img src="docs/assets/problem.png" width="560" alt="Startup check with two options for an unreadable settings file">

If something is wrong at startup, the tool asks with a fix ready. `enter` applies the suggested fix; a number key
or a mouse click also works.

| Problem | Fix |
|---|---|
| WinDivert files missing or damaged | Written again from the copy inside the exe |
| Another tlk-dpi is running | The running one is stopped, this window goes on |
| `config.json` cannot be read | The file is set aside, Standard settings return |
| The engine could not start | Tries again, or resets the WinDivert driver |

Resetting the driver also stops other tools that use it, such as GoodbyeDPI.

### Keys

| Key | In the menu | On the status screen |
|---|---|---|
| `↑` `↓` / `j` `k` | Choose a method | — |
| `1`–`7` | Choose a method and start | — |
| `space` | QUIC blocking on/off | — |
| `enter` | Confirm | — |
| `m` | — | Open the method menu |
| `q` / `Esc` / `Ctrl+C` | Quit | Stop |

The method and the QUIC setting are saved. Next time the menu opens on the last used method and marks it `son` (last).

## Methods

| # | Method (name in the program) | Split | Fake packet | DNS |
|---|---|---|---|---|
| 1 | Standard (Standart, recommended) | ✓ | TTL=5 | ✓ |
| 2 | Split + fake packet (Bölme + Sahte Paket) | ✓ | bad checksum | — |
| 3 | TTL + DNS redirect (TTL + DNS Yönlendirme) | — | TTL=3 | ✓ |
| 4 | Split + DNS redirect (Bölme + DNS Yönlendirme) | ✓ | — | ✓ |
| 5 | Aggressive + DNS (Agresif + DNS) | ✓ | TTL=4 | ✓ |
| 6 | Aggressive, no DNS: Agresif (DNS'siz) | ✓ | TTL=4 | — |
| 7 | TTL only (Yalnızca TTL) | — | TTL=3 | — |

Start with 1. If it does not help, try 5, then 2 and 3. Which one works depends on the DPI hardware of your provider.

The split is always made once, in the middle of the host name. The "Aggressive" profiles differ from 1 and 2 only in the
TTL of the fake packet and in the fallback split position used when no host name is found (byte 2 instead of byte 4).

No method is guaranteed to work on every network.

## How it works

Only **TLS ClientHello** and **HTTP requests** going to ports 80 and 443 are processed, plus DNS and QUIC as described
below. All other packets pass through unchanged.

**Segment splitting.** The TCP segment is cut in two in the middle of the host name. No segment carries the whole name,
so a DPI box that does not reassemble the stream cannot match it.

**Fake packet.** Before the real packet, a decoy covering the same TCP sequence range is sent. The DPI box takes it for
real data; the server never accepts it, because its TTL runs out on the way or its checksum is invalid.

The decoy is a **structurally valid** ClientHello (or HTTP request) that carries a harmless name (`www.w3.org`). The
remaining space is filled with the TLS padding extension. A run of zeros would satisfy no parser and be ignored.

**DNS redirection.** Outgoing DNS queries are sent to another server, and answers are rewritten as if they came from the
original one. Queries are matched by client source port, so answers return to the right address even with several DNS
servers configured. IPv4 only.

**QUIC blocking.** Browsers open HTTP/3 over UDP 443, and QUIC's ClientHello is encrypted, so the methods above do not
apply. QUIC *Initial* packets are dropped, the browser falls back to TCP/TLS and the methods take effect. Packets of
established connections are left alone.

IPv4 and IPv6 are supported (except DNS redirection).

## Configuration

### Settings

`%APPDATA%\tlk-dpi\config.json` holds the choices made in the menu. You can also edit it by hand.

```json
{
  "method": 1,
  "quic_block": true,
  "dns_server": "77.88.8.8",
  "dns_port": 1253
}
```

| Field | Meaning |
|---|---|
| `method` | Method number (1-7) |
| `quic_block` | Drop QUIC Initial packets |
| `dns_server` | Alternative DNS server (IPv4). Falls back to the default if empty or invalid |
| `dns_port` | DNS port |

### Domain list

`liste.txt` next to the exe. **If the file is missing or empty, every request is processed.**

With entries in the list, only matching domains are touched. This saves the work of processing every handshake and keeps
servers that react badly to splitting from breaking.

```
# one domain per line, # starts a comment
example.com
*.cdn.example.net
```

Matching follows domain labels: `example.com` matches `example.com` and `www.example.com`, not `notexample.com`. Case,
port and the trailing dot are ignored.

## Service

```
tlk-dpi service install
```

Installs a Windows service that starts with the system. The service **stores the current settings in its command line**:
install it again after changing a setting. It runs as LocalSystem, whose `APPDATA` differs from yours, so reading
`config.json` there would silently use the wrong profile.

The service has no console and writes its log to `C:\ProgramData\tlk-dpi\service.log`.

`tlk-dpi stop` stops both the service and a copy running in the foreground.

The service runs from the folder the exe is in: do not move the folder after installing, and keep it somewhere only
administrators can write to.

## Troubleshooting

The first step is always `tlk-dpi test`.

**The window closes at once.** Startup errors normally stay on screen with a fix (see [Startup check](#startup-check)).
If you still cannot see them, run the tool from a terminal opened as administrator.

**`WinDivert.dll mimarisi uyusmuyor`** (wrong DLL architecture). The x86 and x64 DLLs in the WinDivert package share one
name, and the x86 one does not load into a 64-bit exe. Use `WinDivert.dll` from the x64 (or `x86_64`) folder.

**`WinDivertOpen basarisiz`** (WinDivertOpen failed), by code:

| Code | Meaning |
|---|---|
| 5 | Administrator rights needed |
| 2 | `WinDivert64.sys` not found; it must be in the same folder as the exe |
| 87 | Invalid filter or incompatible WinDivert version |
| 577 | Driver signature rejected (Secure Boot / signature enforcement) |
| 1275 | Driver blocked by a policy (security software) |
| 1058 | The WinDivert service is disabled |
| 1060 | The WinDivert service is not registered |
| 1072 | The previous driver is being deleted; restart Windows |
| 654, 1725, 1753 | The driver does not answer or an old version is loaded; restart Windows |

**`tlk-dpi zaten calisiyor`** (already running). Two copies on the same filters would process every packet twice and
break connections, so this is prevented. Stop the running one with `tlk-dpi stop`.

**Sites open, but some are broken.** Some servers react badly to splitting. Use `liste.txt` to touch only the domains
that are really blocked, or turn QUIC blocking off with `space` and try again.

**Paket (packets) goes up but Bolme (split) stays 0.** Traffic is captured but not changed. If you have a list and
`Atlanan` (skipped) goes up, the domain does not match the list.

## Build from source

```bash
git clone https://github.com/Talkdedsec/tlk-dpi
cd tlk-dpi
cargo test
cargo build --release
```

Needs Rust with the MSVC toolchain. `build.rs` copies the files in `windivert/` to `target/release` and stops the build
if the DLL's architecture does not match the target.

## Privacy

- No account, no telemetry, no update check.
- **Methods 1, 3, 4 and 5 (including the default, Standard) send your IPv4 DNS queries to Yandex DNS (`77.88.8.8:1253`).**
  The queries are not encrypted; Yandex and the networks in between can see which domains you look up. To use another
  server, change `dns_server` and `dns_port` in [`config.json`](#settings), or pick a method without DNS (2, 6, 7).
- Settings are in `%APPDATA%\tlk-dpi\config.json`, the service log in `C:\ProgramData\tlk-dpi\service.log`.

## Security

See [SECURITY.md](SECURITY.md).

## License

tlk-dpi is licensed under [MIT](LICENSE).

The bundled WinDivert 2.2.0 is a separate project: Copyright (C) [basil00](https://github.com/basil00/WinDivert), LGPLv3 or
GPLv2. The full text is in [windivert/LICENSE](windivert/LICENSE). Licences of the Rust libraries are in
[THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt).

The fake packet and TTL methods are not new; the well-known tool in this area is
[GoodbyeDPI](https://github.com/ValdikSS/GoodbyeDPI). tlk-dpi is written independently of it, in Rust.
