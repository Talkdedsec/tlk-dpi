use crate::lang::t;
use std::ffi::{c_void, CString};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use libloading::Library;

pub type WinDivertHandle = *mut c_void;

/// Thread'ler arası güvenli handle sarmalayıcı.
/// WinDivert API'si thread-safe olduğu belgelenmiştir.
#[derive(Clone, Copy)]
pub struct SafeHandle(pub WinDivertHandle);
unsafe impl Send for SafeHandle {}
unsafe impl Sync for SafeHandle {}

const INVALID_HANDLE: WinDivertHandle = -1isize as WinDivertHandle;

/// Windows ERROR_NO_DATA — shutdown sonrası recv bu kodla döner.
const ERROR_NO_DATA: i32 = 232;

/// WFP FWP_E_IN_USE (0x8032000A): nesne başka nesneler tarafından başvurulduğu
/// için silinemez/değiştirilemez. Çalışan bir anti-cheat sürücüsü (EasyAntiCheat,
/// Vanguard vb.) ya da önceki oturumdan takılı kalan WinDivert/WFP durumu yüzünden döner.
pub const FWP_E_IN_USE: i32 = 0x8032_000Au32 as i32;

/// WFP FWP_E_ALREADY_EXISTS (0x80320009): önceki WinDivert alt katmanları temizlenmemiş.
pub const FWP_E_ALREADY_EXISTS: i32 = 0x8032_0009u32 as i32;

const ERROR_SERVICE_DISABLED: i32 = 1058;
const ERROR_DRIVER_FAILED_PRIOR_UNLOAD: i32 = 654;

/// WinDivert WFP filtre kaydını engelleyebilen bilinen çekirdek anti-cheat sürücüleri.
const KNOWN_ANTICHEAT_DRIVERS: &[&str] = &[
    "EasyAntiCheat_EOSSys",
    "EasyAntiCheat",
    "vgk",
    "BEDaisy",
    "FACEIT",
    "FACEITSys",
    "xhunter1",
    "HoYoKProtect",
    "mhyprot2",
    "ACE-BASE",
    "Randgrid",
    "Navagio",
];

/// recv başarısızlığının nedeni. Shutdown beklenen bir sonlanmadır,
/// Failed ise gerçek bir hatadır.
pub enum RecvError {
    Shutdown,
    Failed(String),
}

type FnOpen = unsafe extern "C" fn(*const i8, i32, i16, u64) -> WinDivertHandle;
type FnRecv =
    unsafe extern "C" fn(WinDivertHandle, *mut u8, u32, *mut u32, *mut WinDivertAddress) -> i32;
type FnSend =
    unsafe extern "C" fn(WinDivertHandle, *const u8, u32, *mut u32, *const WinDivertAddress) -> i32;
type FnClose = unsafe extern "C" fn(WinDivertHandle) -> i32;
type FnShutdown = unsafe extern "C" fn(WinDivertHandle, i32) -> i32;
type FnCalcChecksums = unsafe extern "C" fn(*mut u8, u32, *mut WinDivertAddress, u64) -> i32;
type FnCompileFilter =
    unsafe extern "C" fn(*const i8, i32, *mut u8, u32, *mut *const i8, *mut u32) -> i32;

/// WINDIVERT_SHUTDOWN_BOTH — hem recv hem send tarafını kapatır.
/// Bekleyen WinDivertRecv çağrıları ERROR_NO_DATA ile hemen döner.
const SHUTDOWN_BOTH: i32 = 3;

pub struct WinDivertLib {
    _lib: Arc<Library>,
    fn_open: FnOpen,
    fn_recv: FnRecv,
    fn_send: FnSend,
    fn_close: FnClose,
    fn_shutdown: FnShutdown,
    fn_calc_checksums: FnCalcChecksums,
    fn_compile_filter: FnCompileFilter,
}

// Function pointers are Send+Sync. Arc<Library> is Send.
// WinDivertLib is used from multiple threads via clone.
unsafe impl Send for WinDivertLib {}
unsafe impl Sync for WinDivertLib {}

impl Clone for WinDivertLib {
    fn clone(&self) -> Self {
        Self {
            _lib: Arc::clone(&self._lib),
            fn_open: self.fn_open,
            fn_recv: self.fn_recv,
            fn_send: self.fn_send,
            fn_close: self.fn_close,
            fn_shutdown: self.fn_shutdown,
            fn_calc_checksums: self.fn_calc_checksums,
            fn_compile_filter: self.fn_compile_filter,
        }
    }
}

impl WinDivertLib {
    pub fn load() -> Result<Self, String> {
        Self::load_from(&find_dll()?)
    }

    pub(super) fn load_from(dll_path: &Path) -> Result<Self, String> {
        check_arch(dll_path)?;

        let lib = unsafe { Library::new(dll_path) }.map_err(|e| {
            trf!(
                "WinDivert.dll yüklenemedi ({}): {}",
                "WinDivert.dll could not be loaded ({}): {}",
                dll_path.display(),
                e
            )
        })?;

        unsafe {
            let fn_open: FnOpen = *lib.get::<FnOpen>(b"WinDivertOpen\0").map_err(|e| {
                trf!(
                    "WinDivertOpen bulunamadı: {}",
                    "WinDivertOpen not found: {}",
                    e
                )
            })?;
            let fn_recv: FnRecv = *lib.get::<FnRecv>(b"WinDivertRecv\0").map_err(|e| {
                trf!(
                    "WinDivertRecv bulunamadı: {}",
                    "WinDivertRecv not found: {}",
                    e
                )
            })?;
            let fn_send: FnSend = *lib.get::<FnSend>(b"WinDivertSend\0").map_err(|e| {
                trf!(
                    "WinDivertSend bulunamadı: {}",
                    "WinDivertSend not found: {}",
                    e
                )
            })?;
            let fn_close: FnClose = *lib.get::<FnClose>(b"WinDivertClose\0").map_err(|e| {
                trf!(
                    "WinDivertClose bulunamadı: {}",
                    "WinDivertClose not found: {}",
                    e
                )
            })?;
            let fn_shutdown: FnShutdown =
                *lib.get::<FnShutdown>(b"WinDivertShutdown\0").map_err(|e| {
                    trf!(
                        "WinDivertShutdown bulunamadı: {}",
                        "WinDivertShutdown not found: {}",
                        e
                    )
                })?;
            let fn_calc_checksums: FnCalcChecksums = *lib
                .get::<FnCalcChecksums>(b"WinDivertHelperCalcChecksums\0")
                .map_err(|e| {
                    trf!(
                        "WinDivertHelperCalcChecksums bulunamadı: {}",
                        "WinDivertHelperCalcChecksums not found: {}",
                        e
                    )
                })?;
            let fn_compile_filter: FnCompileFilter = *lib
                .get::<FnCompileFilter>(b"WinDivertHelperCompileFilter\0")
                .map_err(|e| {
                    trf!(
                        "WinDivertHelperCompileFilter bulunamadı: {}",
                        "WinDivertHelperCompileFilter not found: {}",
                        e
                    )
                })?;

            Ok(Self {
                _lib: Arc::new(lib),
                fn_open,
                fn_recv,
                fn_send,
                fn_close,
                fn_shutdown,
                fn_calc_checksums,
                fn_compile_filter,
            })
        }
    }

    fn open_raw(
        &self,
        filter: &str,
        layer: i32,
        priority: i16,
        flags: u64,
    ) -> Result<WinDivertHandle, Result<std::io::Error, String>> {
        let c_filter = CString::new(filter).map_err(|_| {
            Err(t(
                "Filtre null byte içeriyor",
                "The filter contains a null byte",
            )
            .to_string())
        })?;
        let handle = unsafe { (self.fn_open)(c_filter.as_ptr(), layer, priority, flags) };
        if handle == INVALID_HANDLE {
            Err(Ok(std::io::Error::last_os_error()))
        } else {
            Ok(handle)
        }
    }

    pub fn open_layer(
        &self,
        filter: &str,
        layer: i32,
        priority: i16,
        flags: u64,
        allow_recovery: bool,
    ) -> Result<WinDivertHandle, String> {
        open_layer_with(
            allow_recovery,
            || {
                self.open_raw(filter, layer, priority, flags).map_err(|e| {
                    e.map(|io_err| (io_err.raw_os_error().unwrap_or(0), io_err.to_string()))
                })
            },
            active_anticheat_drivers,
            cleanup_stale_driver,
            stop_driver,
        )
    }

    pub fn recv(
        &self,
        handle: WinDivertHandle,
        buf: &mut [u8],
        addr: &mut WinDivertAddress,
    ) -> Result<usize, RecvError> {
        let mut recv_len: u32 = 0;
        let ok = unsafe {
            (self.fn_recv)(
                handle,
                buf.as_mut_ptr(),
                buf.len() as u32,
                &mut recv_len,
                addr as *mut WinDivertAddress,
            )
        };
        if ok != 0 {
            return Ok(recv_len as usize);
        }

        let err = std::io::Error::last_os_error();
        if err.raw_os_error() == Some(ERROR_NO_DATA) {
            Err(RecvError::Shutdown)
        } else {
            Err(RecvError::Failed(err.to_string()))
        }
    }

    pub fn send(
        &self,
        handle: WinDivertHandle,
        buf: &[u8],
        addr: &WinDivertAddress,
    ) -> Result<usize, String> {
        let mut send_len: u32 = 0;
        let ok = unsafe {
            (self.fn_send)(
                handle,
                buf.as_ptr(),
                buf.len() as u32,
                &mut send_len,
                addr as *const WinDivertAddress,
            )
        };
        if ok != 0 {
            Ok(send_len as usize)
        } else {
            Err(trf!(
                "WinDivertSend başarısız: {}",
                "WinDivertSend failed: {}",
                std::io::Error::last_os_error()
            ))
        }
    }

    pub fn close(&self, handle: WinDivertHandle) {
        unsafe {
            (self.fn_close)(handle);
        }
    }

    /// Handle'ı kapatmadan bekleyen recv çağrılarını serbest bırakır.
    /// Ctrl+C sırasında recv'de bloke olan döngüleri uyandırmanın tek
    /// güvenli yolu bu; handle'ı doğrudan close etmek yarış durumu yaratır.
    pub fn shutdown(&self, handle: WinDivertHandle) {
        unsafe {
            (self.fn_shutdown)(handle, SHUTDOWN_BOTH);
        }
    }

    /// Filtre sözdizimini sürücüyü açmadan doğrula.
    ///
    /// WinDivertOpen yönetici hakkı gerektirdiği için filtre hatası ile
    /// yetki hatası birbirine karışır; bu çağrı ayrıcalık istemez.
    pub fn compile_filter(&self, filter: &str, layer: i32) -> Result<(), String> {
        let c_filter = CString::new(filter).map_err(|_| {
            t(
                "Filtre null byte içeriyor",
                "The filter contains a null byte",
            )
            .to_string()
        })?;

        let mut err_ptr: *const i8 = std::ptr::null();
        let mut err_pos: u32 = 0;

        let ok = unsafe {
            (self.fn_compile_filter)(
                c_filter.as_ptr(),
                layer,
                std::ptr::null_mut(),
                0,
                &mut err_ptr,
                &mut err_pos,
            )
        };

        if ok != 0 {
            return Ok(());
        }

        let reason = if err_ptr.is_null() {
            t("bilinmeyen sözdizimi hatası", "unknown syntax error").to_string()
        } else {
            unsafe { std::ffi::CStr::from_ptr(err_ptr) }
                .to_string_lossy()
                .into_owned()
        };
        Err(trf!(
            "filtre geçersiz ({}. karakter): {}",
            "invalid filter (character {}): {}",
            err_pos,
            reason
        ))
    }

    pub fn calc_checksums(&self, buf: &mut [u8], addr: &mut WinDivertAddress) {
        unsafe {
            (self.fn_calc_checksums)(
                buf.as_mut_ptr(),
                buf.len() as u32,
                addr as *mut WinDivertAddress,
                0,
            );
        }
    }
}

// WinDivert 2.2 address structure (80 bytes)
// Layout:
//   [0..8]   i64  Timestamp
//   [8..12]  u32  Flags (Layer:8, Event:8, Sniffed:1, Outbound:1, Loopback:1,
//                        Impostor:1, IPv6:1, IPChecksum:1, TCPChecksum:1,
//                        UDPChecksum:1, Reserved1:8)
//   [12..16] u32  Reserved2
//   [16..80] union (Network: IfIdx u32 + SubIfIdx u32, + 56 bytes padding)
#[repr(C)]
#[derive(Clone, Copy)]
pub struct WinDivertAddress {
    pub data: [u8; 80],
}

impl WinDivertAddress {
    pub fn new() -> Self {
        Self { data: [0u8; 80] }
    }

    fn read_u32(&self, offset: usize) -> u32 {
        u32::from_le_bytes([
            self.data[offset],
            self.data[offset + 1],
            self.data[offset + 2],
            self.data[offset + 3],
        ])
    }

    fn write_u32(&mut self, offset: usize, val: u32) {
        let bytes = val.to_le_bytes();
        self.data[offset..offset + 4].copy_from_slice(&bytes);
    }

    pub fn outbound(&self) -> bool {
        (self.read_u32(8) >> 17) & 1 == 1
    }

    #[allow(dead_code)]
    pub fn set_outbound(&mut self, val: bool) {
        let mut flags = self.read_u32(8);
        if val {
            flags |= 1 << 17;
        } else {
            flags &= !(1 << 17);
        }
        self.write_u32(8, flags);
    }

    #[allow(dead_code)]
    pub fn set_impostor(&mut self, val: bool) {
        let mut flags = self.read_u32(8);
        if val {
            flags |= 1 << 19;
        } else {
            flags &= !(1 << 19);
        }
        self.write_u32(8, flags);
    }
}

fn is_recoverable_code(code: i32) -> bool {
    matches!(
        code,
        FWP_E_IN_USE
            | FWP_E_ALREADY_EXISTS
            | ERROR_SERVICE_DISABLED
            | ERROR_DRIVER_FAILED_PRIOR_UNLOAD
    )
}

fn is_wfp_conflict_code(code: i32) -> bool {
    matches!(code, FWP_E_IN_USE | FWP_E_ALREADY_EXISTS)
}

/// Katman açma + takılı sürücü kurtarma karar mantığı.
///
/// `allow_recovery` yalnızca henüz açık başka bir WinDivert handle'ı yokken
/// `true` geçilir; açık handle varken sürücüyü durdurmak kendi bağlantımızı keser.
fn open_layer_with<FOpen, FAc, FCleanup, FStop>(
    allow_recovery: bool,
    mut try_open: FOpen,
    mut get_anticheat: FAc,
    mut cleanup: FCleanup,
    mut stop: FStop,
) -> Result<WinDivertHandle, String>
where
    FOpen: FnMut() -> Result<WinDivertHandle, Result<(i32, String), String>>,
    FAc: FnMut() -> Vec<String>,
    FCleanup: FnMut(),
    FStop: FnMut(),
{
    let (code, raw_msg) = match try_open() {
        Ok(handle) => return Ok(handle),
        Err(Err(msg)) => return Err(msg),
        Err(Ok(err)) => err,
    };

    let check_ac = is_wfp_conflict_code(code) || (allow_recovery && is_recoverable_code(code));
    let anticheat = if check_ac {
        get_anticheat()
    } else {
        Vec::new()
    };

    if !anticheat.is_empty() {
        if allow_recovery {
            stop();
        }
        return Err(format_open_error(code, &raw_msg, &anticheat));
    }

    if allow_recovery && is_recoverable_code(code) {
        cleanup();
        return match try_open() {
            Ok(handle) => Ok(handle),
            Err(Err(msg)) => {
                stop();
                Err(msg)
            }
            Err(Ok((retry_code, retry_msg))) => {
                stop();
                let retry_ac = if is_wfp_conflict_code(retry_code) {
                    get_anticheat()
                } else {
                    Vec::new()
                };
                Err(format_open_error(retry_code, &retry_msg, &retry_ac))
            }
        };
    }

    if allow_recovery {
        stop();
    }

    Err(format_open_error(code, &raw_msg, &anticheat))
}

/// WinDivertOpen hatalarını okunur bir açıklamaya çevir.
///
/// Çıplak "os error 577" ya da "-2144206838" kullanıcıya hiçbir şey anlatmıyor;
/// bu kodların her biri farklı ve çözülebilir bir duruma işaret ediyor.
fn format_open_error(code: i32, raw_msg: &str, anticheat: &[String]) -> String {
    if code == FWP_E_IN_USE {
        if !anticheat.is_empty() {
            return trf!(
                "WinDivertOpen başarısız (kod {} / FWP_E_IN_USE): Anti-cheat sürücüsü aktif ({}) \u{2014} oyun/anti-cheat açıkken WinDivert filtresi kaydedilemez. Oyunu kapatıp tekrar deneyin.", "WinDivertOpen failed (code {} / FWP_E_IN_USE): An anti-cheat driver is active ({}) \u{2014} the WinDivert filter cannot be registered while the game/anti-cheat is open. Close the game and try again.",
                code,
                anticheat.join(", ")
            );
        }
        return trf!(
            "WinDivertOpen başarısız (kod {} / FWP_E_IN_USE): WFP filtresi başka bir araç (anti-cheat, GoodbyeDPI, Zapret vb.) ya da takılı kalmış önceki oturum tarafından engelleniyor. Çakışan aracı kapatın; devam ederse bilgisayarı yeniden başlatın.", "WinDivertOpen failed (code {} / FWP_E_IN_USE): The WFP filter is blocked by another tool (anti-cheat, GoodbyeDPI, Zapret, etc.) or by a stuck earlier session. Close the other tool; if it goes on, restart the computer.",
            code
        );
    }

    if code == FWP_E_ALREADY_EXISTS {
        if !anticheat.is_empty() {
            return trf!(
                "WinDivertOpen başarısız (kod {} / FWP_E_ALREADY_EXISTS): Anti-cheat sürücüsü aktif ({}) ve önceki WinDivert WFP alt katmanları temizlenmemiş. Oyunu kapatıp tekrar deneyin; devam ederse bilgisayarı yeniden başlatın.", "WinDivertOpen failed (code {} / FWP_E_ALREADY_EXISTS): An anti-cheat driver is active ({}) and old WinDivert WFP sublayers were not cleaned up. Close the game and try again; if it goes on, restart the computer.",
                code,
                anticheat.join(", ")
            );
        }
        return trf!(
            "WinDivertOpen başarısız (kod {} / FWP_E_ALREADY_EXISTS): Önceki WinDivert WFP alt katmanları temizlenmemiş. Bilgisayarı yeniden başlatın.", "WinDivertOpen failed (code {} / FWP_E_ALREADY_EXISTS): Old WinDivert WFP sublayers were not cleaned up. Restart the computer.",
            code
        );
    }

    let hint = match code {
        5 => t("Yönetici hakları gerekli.", "Administrator rights are needed."),
        2 => t("WinDivert64.sys bulunamadı \u{2014} exe ile aynı klasörde olmalı.", "WinDivert64.sys not found \u{2014} it must be in the same folder as the exe."),
        87 => t("Geçersiz filtre ya da uyumsuz WinDivert sürümü.", "Invalid filter or incompatible WinDivert version."),
        577 => {
            t("Sürücü imzası reddedildi. Secure Boot veya sürücü imza zorlaması engelliyor olabilir.", "The driver signature was rejected. Secure Boot or driver signature enforcement may be blocking it.")
        }
        1275 => t("Sürücü bir ilke tarafından engellendi (örneğin bir güvenlik yazılımı).", "The driver was blocked by a policy (security software, for example)."),
        1058 => t("WinDivert hizmeti devre dışı bırakılmış.", "The WinDivert service is disabled."),
        1060 => t("WinDivert hizmeti kayıtlı değil.", "The WinDivert service is not registered."),
        1072 => t("Önceki WinDivert hizmeti silinme aşamasında. Bilgisayarı yeniden başlatın.", "The previous WinDivert service is being deleted. Restart the computer."),
        1753 | 1725 => t("WinDivert sürücüsü yanıt vermiyor. Bilgisayarı yeniden başlatın.", "The WinDivert driver does not answer. Restart the computer."),
        654 => t("Eski bir WinDivert sürümü yüklü kalmış. Bilgisayarı yeniden başlatın.", "An old WinDivert version is still loaded. Restart the computer."),
        _ => "",
    };

    let mut msg = if hint.is_empty() {
        trf!(
            "WinDivertOpen başarısız (kod {}): {}",
            "WinDivertOpen failed (code {}): {}",
            code,
            raw_msg
        )
    } else {
        trf!(
            "WinDivertOpen başarısız (kod {}): {}",
            "WinDivertOpen failed (code {}): {}",
            code,
            hint
        )
    };

    if !anticheat.is_empty() {
        msg.push_str(&trf!(
            " (Aktif anti-cheat sürücüsü: {} \u{2014} oyunu kapatıp tekrar deneyin.)",
            " (Active anti-cheat driver: {} \u{2014} close the game and try again.)",
            anticheat.join(", ")
        ));
    }

    msg
}

/// Sistemde şu an çalışan bilinen çekirdek anti-cheat sürücülerini döndür.
pub fn active_anticheat_drivers() -> Vec<String> {
    let Ok(output) = Command::new("sc")
        .args(["query", "type=", "driver"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let active = parse_active_drivers(&text);
    find_anticheat_in(&active)
}

fn parse_active_drivers(sc_output: &str) -> Vec<String> {
    sc_output
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            trimmed
                .strip_prefix("SERVICE_NAME:")
                .map(|name| name.trim().to_string())
                .filter(|name| !name.is_empty())
        })
        .collect()
}

fn find_anticheat_in(active_drivers: &[String]) -> Vec<String> {
    let mut found = Vec::new();
    for driver in active_drivers {
        let matches = KNOWN_ANTICHEAT_DRIVERS
            .iter()
            .any(|known| driver.eq_ignore_ascii_case(known));
        if matches
            && !found
                .iter()
                .any(|d: &String| d.eq_ignore_ascii_case(driver))
        {
            found.push(driver.clone());
        }
    }
    found
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServiceState {
    Absent,
    Stopped,
    ActiveOrPending,
}

fn parse_service_state(sc_output: &str) -> ServiceState {
    for line in sc_output.lines() {
        if !line.contains("STATE") {
            continue;
        }
        if line.contains("STOPPED") {
            return ServiceState::Stopped;
        }
        if line.contains("RUNNING") || line.contains("PENDING") {
            return ServiceState::ActiveOrPending;
        }
    }
    ServiceState::Absent
}

pub fn query_service_state(service_name: &str) -> ServiceState {
    match Command::new("sc").args(["query", service_name]).output() {
        Ok(o) if o.status.success() => parse_service_state(&String::from_utf8_lossy(&o.stdout)),
        _ => ServiceState::Absent,
    }
}

/// WinDivert çekirdek sürücüsünü temizce durdur.
///
/// Handle'lar kapatıldıktan sonra sürücü bellekte kalmaya devam eder;
/// durdurmak hem sonraki başlatmada takılı WFP durumunu önler hem de
/// sonradan açılan anti-cheat korumalı oyunlarla çakışmayı engeller.
pub fn stop_driver() {
    let _ = Command::new("sc").args(["stop", "WinDivert"]).output();
}

/// Takılı kalmış önceki WinDivert sürücü kaydını temizle ve SCM'den
/// tamamen boşalmasını (`STOP_PENDING` dahil) bekle.
pub fn cleanup_stale_driver() {
    let _ = Command::new("sc").args(["stop", "WinDivert"]).output();
    let _ = Command::new("sc").args(["delete", "WinDivert"]).output();

    for _ in 0..15 {
        match query_service_state("WinDivert") {
            ServiceState::Absent => break,
            ServiceState::Stopped => {
                // Durdurma bittiyse silme kaydini bir kez daha tetikle
                let _ = Command::new("sc").args(["delete", "WinDivert"]).output();
                if query_service_state("WinDivert") == ServiceState::Absent {
                    break;
                }
            }
            ServiceState::ActiveOrPending => {}
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Kullanılacak WinDivert.dll yolunu döndür (tanılama için).
pub fn dll_path() -> Result<PathBuf, String> {
    find_dll()
}

const DLL_NAME: &str = "WinDivert.dll";
const SYS_NAME: &str = "WinDivert64.sys";

/// Exe'ye gömülü kopyalar: dosyalar silinmişse indirme gerektirmeden onarılır.
const BUNDLED: [(&str, &[u8]); 2] = [
    (DLL_NAME, include_bytes!("../../windivert/WinDivert.dll")),
    (SYS_NAME, include_bytes!("../../windivert/WinDivert64.sys")),
];

/// Motorun ihtiyaç duyduğu iki dosya yerinde ve sağlam mı?
pub fn check_files() -> Result<(), String> {
    check_files_at(&find_dll()?)
}

fn check_files_at(dll: &Path) -> Result<(), String> {
    check_arch(dll)?;
    // DLL sürücüyü kendi klasöründe arar
    let sys = dll.with_file_name(SYS_NAME);
    let data = std::fs::read(&sys).map_err(|e| {
        trf!(
            "{} okunamadı: {}",
            "{} could not be read: {}",
            sys.display(),
            e
        )
    })?;
    if pe_machine(&data) != Some(MACHINE_X64) {
        return Err(trf!(
            "{} geçerli bir sürücü değil.",
            "{} is not a valid driver.",
            sys.display()
        ));
    }
    Ok(())
}

/// Eksik ya da bozuk WinDivert dosyalarını exe'nin yanına yeniden yaz.
pub fn restore_files() -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| {
        trf!(
            "Exe yolu alınamadı: {}",
            "Could not get the exe path: {}",
            e
        )
    })?;
    restore_files_to(exe.parent().unwrap_or(Path::new(".")))
}

fn restore_files_to(dir: &Path) -> Result<(), String> {
    for (name, data) in BUNDLED {
        let path = dir.join(name);
        // Sağlam dosyaya dokunma: yüklü sürücünün dosyası kilitli olabilir
        if std::fs::read(&path).is_ok_and(|current| current == data) {
            continue;
        }
        std::fs::write(&path, data).map_err(|e| {
            trf!(
                "{} yazılamadı: {}",
                "{} could not be written: {}",
                path.display(),
                e
            )
        })?;
    }
    Ok(())
}

const MACHINE_X86: u16 = 0x014c;
const MACHINE_X64: u16 = 0x8664;
const MACHINE_ARM64: u16 = 0xaa64;

/// Bu programın derlendiği mimarinin PE makine kodu.
const SELF_MACHINE: u16 = if cfg!(target_arch = "x86_64") {
    MACHINE_X64
} else if cfg!(target_arch = "x86") {
    MACHINE_X86
} else {
    MACHINE_ARM64
};

/// DLL'in mimarisi süreçle uyuşuyor mu?
///
/// WinDivert paketinde x86 ve x64 DLL'lerinin adı aynıdır; yanlış olanı
/// kopyalamak kolaydır ve belirtisi yalnızca "LoadLibraryExW failed"
/// olduğu için nedeni anlaşılmaz. Yüklemeden önce açıkça söylüyoruz.
fn check_arch(path: &std::path::Path) -> Result<(), String> {
    let data = std::fs::read(path).map_err(|e| {
        trf!(
            "{} okunamadı: {}",
            "{} could not be read: {}",
            path.display(),
            e
        )
    })?;

    let machine = pe_machine(&data).ok_or_else(|| {
        trf!(
            "{} geçerli bir DLL değil.",
            "{} is not a valid DLL.",
            path.display()
        )
    })?;

    if machine == SELF_MACHINE {
        return Ok(());
    }

    Err(trf!(
        "WinDivert.dll mimarisi uyuşmuyor: DLL {}, program {}.\n  {}\n  WinDivert paketinin {} klasöründeki WinDivert.dll dosyasını kullanın.", "WinDivert.dll has the wrong architecture: DLL {}, program {}.\n  {}\n  Use WinDivert.dll from the {} folder of the WinDivert package.",
        machine_name(machine),
        machine_name(SELF_MACHINE),
        path.display(),
        if SELF_MACHINE == MACHINE_X64 {
            t("x64 (veya x86_64)", "x64 (or x86_64)")
        } else {
            "x86"
        }
    ))
}

fn machine_name(machine: u16) -> &'static str {
    match machine {
        MACHINE_X86 => "32-bit (x86)",
        MACHINE_X64 => "64-bit (x64)",
        MACHINE_ARM64 => "64-bit (arm64)",
        _ => t("bilinmeyen", "unknown"),
    }
}

/// PE başlığındaki Machine alanını oku.
fn pe_machine(data: &[u8]) -> Option<u16> {
    if data.len() < 0x40 || &data[..2] != b"MZ" {
        return None;
    }
    let pe = u32::from_le_bytes(data[0x3c..0x40].try_into().ok()?) as usize;
    if data.len() < pe + 6 || data.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    Some(u16::from_le_bytes([data[pe + 4], data[pe + 5]]))
}

/// Yalnızca exe'nin klasörüne bakılır: program yönetici haklarıyla çalışır,
/// çalışma dizinindeki yabancı bir DLL yüklenmemeli.
fn find_dll() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| {
        trf!(
            "Exe yolu alınamadı: {}",
            "Could not get the exe path: {}",
            e
        )
    })?;
    find_dll_in(exe.parent().unwrap_or(Path::new(".")))
}

fn find_dll_in(dir: &Path) -> Result<PathBuf, String> {
    let path = dir.join(DLL_NAME);
    if path.exists() {
        return Ok(path);
    }
    Err(t(
        "WinDivert.dll bulunamadı. Dosyanın exe ile aynı klasörde olduğundan emin olun.",
        "WinDivert.dll not found. Make sure it is in the same folder as the exe.",
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pe_makine_alani_okunur() {
        // Kendi exe'miz her zaman bu programin mimarisinde
        let exe = std::env::current_exe().unwrap();
        let data = std::fs::read(&exe).unwrap();
        assert_eq!(pe_machine(&data), Some(SELF_MACHINE));
        assert!(check_arch(&exe).is_ok());
    }

    #[test]
    fn pe_olmayan_dosya_reddedilir() {
        assert_eq!(pe_machine(b"bu bir PE degil"), None);
        let mut fake = vec![0u8; 0x80];
        fake[0] = b'M';
        fake[1] = b'Z';
        // PE ofseti dosya disina isaret ediyor
        fake[0x3c..0x40].copy_from_slice(&0x7000u32.to_le_bytes());
        assert_eq!(pe_machine(&fake), None);
    }

    #[test]
    fn dll_calisma_dizininden_yuklenmez() {
        // Testler depo kokunde kosar: eski arama windivert/WinDivert.dll'i bulurdu
        assert!(Path::new("windivert").join(DLL_NAME).exists());
        let empty = std::env::temp_dir().join(format!("tlk-dpi-bos-{}", std::process::id()));
        assert!(find_dll_in(&empty).is_err());
        assert!(find_dll_in(Path::new("windivert")).is_ok());
    }

    #[test]
    fn eksik_ve_bozuk_dosyalar_onarilir() {
        let dir = std::env::temp_dir().join(format!("tlk-dpi-dosya-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dll = dir.join(DLL_NAME);
        let sys = dir.join(SYS_NAME);

        assert!(check_files_at(&dll).is_err(), "iki dosya da yok");
        restore_files_to(&dir).unwrap();
        assert_eq!(check_files_at(&dll), Ok(()));

        std::fs::remove_file(&sys).unwrap();
        assert!(check_files_at(&dll).unwrap_err().contains(SYS_NAME));
        restore_files_to(&dir).unwrap();
        assert_eq!(check_files_at(&dll), Ok(()));

        std::fs::write(&dll, b"yarim").unwrap();
        assert!(check_files_at(&dll).is_err());
        restore_files_to(&dir).unwrap();
        assert_eq!(check_files_at(&dll), Ok(()));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mimari_uyusmazligi_aciklanir() {
        let other = if SELF_MACHINE == MACHINE_X64 {
            MACHINE_X86
        } else {
            MACHINE_X64
        };
        assert_ne!(machine_name(other), machine_name(SELF_MACHINE));
    }

    #[test]
    fn fwp_in_use_anti_cheat_ile_aciklanir() {
        assert_eq!(FWP_E_IN_USE, -2144206838);
        let msg = format_open_error(
            FWP_E_IN_USE,
            "os error -2144206838",
            &["EasyAntiCheat_EOSSys".to_string()],
        );
        assert!(msg.contains("FWP_E_IN_USE"));
        assert!(msg.contains("EasyAntiCheat_EOSSys"));
        assert!(msg.contains("Oyunu kapatıp"));
    }

    #[test]
    fn fwp_in_use_anti_cheat_yokken_genel_aciklama_verir() {
        let msg = format_open_error(FWP_E_IN_USE, "os error -2144206838", &[]);
        assert!(msg.contains("FWP_E_IN_USE"));
        assert!(msg.contains("WFP filtresi"));
        assert!(!msg.contains("EasyAntiCheat_EOSSys"));
    }

    #[test]
    fn fwp_already_exists_hata_ve_anti_cheat_aciklanir() {
        assert_eq!(FWP_E_ALREADY_EXISTS, -2144206839);
        let plain = format_open_error(FWP_E_ALREADY_EXISTS, "os error -2144206839", &[]);
        assert!(plain.contains("FWP_E_ALREADY_EXISTS"));
        assert!(plain.contains("alt katmanları"));

        let with_ac = format_open_error(
            FWP_E_ALREADY_EXISTS,
            "os error -2144206839",
            &["EasyAntiCheat_EOSSys".to_string()],
        );
        assert!(with_ac.contains("FWP_E_ALREADY_EXISTS"));
        assert!(with_ac.contains("EasyAntiCheat_EOSSys"));
    }

    #[test]
    fn kurtarma_kodlarinda_tek_seferlik_yeniden_deneme_yapilir() {
        let fake_handle = 0x1234usize as WinDivertHandle;
        for code in [
            FWP_E_IN_USE,
            FWP_E_ALREADY_EXISTS,
            ERROR_SERVICE_DISABLED,
            ERROR_DRIVER_FAILED_PRIOR_UNLOAD,
        ] {
            let mut opens = 0usize;
            let mut cleanups = 0usize;
            let mut stops = 0usize;

            let res = open_layer_with(
                true,
                || {
                    opens += 1;
                    if opens == 1 {
                        Err(Ok((code, format!("os error {}", code))))
                    } else {
                        Ok(fake_handle)
                    }
                },
                Vec::new,
                || cleanups += 1,
                || stops += 1,
            );

            assert_eq!(res, Ok(fake_handle), "kod {} icin retry basarmali", code);
            assert_eq!(opens, 2, "kod {} icin tek yeniden deneme", code);
            assert_eq!(cleanups, 1, "kod {} icin tek cleanup", code);
            assert_eq!(stops, 0, "basarili retry sonrasi surucu durdurulmamali");
        }
    }

    #[test]
    fn anti_cheat_aktifken_kurtarma_yapilmaz_ve_surucu_durdurulur() {
        for code in [
            FWP_E_IN_USE,
            FWP_E_ALREADY_EXISTS,
            ERROR_SERVICE_DISABLED,
            ERROR_DRIVER_FAILED_PRIOR_UNLOAD,
        ] {
            let mut opens = 0usize;
            let mut cleanups = 0usize;
            let mut stops = 0usize;

            let err = open_layer_with(
                true,
                || {
                    opens += 1;
                    Err(Ok((code, format!("os error {}", code))))
                },
                || vec!["EasyAntiCheat_EOSSys".to_string()],
                || cleanups += 1,
                || stops += 1,
            )
            .unwrap_err();

            assert_eq!(
                opens, 1,
                "anti-cheat varken retry yapilmamali (kod {})",
                code
            );
            assert_eq!(
                cleanups, 0,
                "anti-cheat varken cleanup yapilmamali (kod {})",
                code
            );
            assert_eq!(
                stops, 1,
                "ilk acilis hatasinda surucu durdurulmali (kod {})",
                code
            );
            assert!(
                err.contains("EasyAntiCheat_EOSSys"),
                "surucu adi yazmali: {}",
                err
            );
        }
    }

    #[test]
    fn acik_handle_varken_kurtarma_ve_durdurma_yapilmaz() {
        let mut opens = 0usize;
        let mut cleanups = 0usize;
        let mut stops = 0usize;

        let err = open_layer_with(
            false,
            || {
                opens += 1;
                Err(Ok((FWP_E_IN_USE, "os error -2144206838".to_string())))
            },
            Vec::new,
            || cleanups += 1,
            || stops += 1,
        )
        .unwrap_err();

        assert_eq!(opens, 1);
        assert_eq!(cleanups, 0, "acik handle varken cleanup yapilmamali");
        assert_eq!(stops, 0, "acik handle varken surucu durdurulmamali");
        assert!(err.contains("FWP_E_IN_USE"));
    }

    #[test]
    fn başarısız_ilk_acilis_ve_retry_sonrasi_surucu_durdurulur() {
        let mut opens = 0usize;
        let mut cleanups = 0usize;
        let mut stops = 0usize;

        let err = open_layer_with(
            true,
            || {
                opens += 1;
                Err(Ok((
                    FWP_E_ALREADY_EXISTS,
                    "os error -2144206839".to_string(),
                )))
            },
            Vec::new,
            || cleanups += 1,
            || stops += 1,
        )
        .unwrap_err();

        assert_eq!(opens, 2);
        assert_eq!(cleanups, 1);
        assert_eq!(stops, 1, "retry de başarısızsa surucu durdurulmali");
        assert!(err.contains("FWP_E_ALREADY_EXISTS"));

        // Kurtarilamaz hata kodunda cleanup yapilmadan surucu durdurulur
        let mut non_rec_cleanups = 0usize;
        let mut non_rec_stops = 0usize;
        let _ = open_layer_with(
            true,
            || Err(Ok((87, "os error 87".to_string()))),
            Vec::new,
            || non_rec_cleanups += 1,
            || non_rec_stops += 1,
        );
        assert_eq!(non_rec_cleanups, 0);
        assert_eq!(non_rec_stops, 1);
    }

    #[test]
    fn sc_cikti_ayristirma_anti_cheat_ve_stop_pending_durumunu_tanir() {
        let sample = "\r\n\
SERVICE_NAME: WinDivert\r\n\
DISPLAY_NAME: WinDivert\r\n\
        TYPE               : 1  KERNEL_DRIVER\r\n\
        STATE              : 4  RUNNING\r\n\
\r\n\
SERVICE_NAME: EasyAntiCheat_EOSSys\r\n\
DISPLAY_NAME: EasyAntiCheat_EOSSys\r\n\
        TYPE               : 1  KERNEL_DRIVER\r\n\
        STATE              : 4  RUNNING\r\n";

        let active = parse_active_drivers(sample);
        assert_eq!(active, vec!["WinDivert", "EasyAntiCheat_EOSSys"]);
        assert_eq!(find_anticheat_in(&active), vec!["EasyAntiCheat_EOSSys"]);
        assert_eq!(parse_service_state(sample), ServiceState::ActiveOrPending);
        assert_eq!(
            parse_service_state("        STATE              : 3  STOP_PENDING"),
            ServiceState::ActiveOrPending
        );
        assert_eq!(
            parse_service_state("        STATE              : 1  STOPPED"),
            ServiceState::Stopped
        );
        assert_eq!(parse_service_state(""), ServiceState::Absent);
    }
}
