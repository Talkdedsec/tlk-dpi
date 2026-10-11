use std::ffi::{c_void, CString};
use std::path::PathBuf;
use std::sync::Arc;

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
type FnCalcChecksums =
    unsafe extern "C" fn(*mut u8, u32, *mut WinDivertAddress, u64) -> i32;
type FnCompileFilter = unsafe extern "C" fn(
    *const i8,
    i32,
    *mut u8,
    u32,
    *mut *const i8,
    *mut u32,
) -> i32;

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
        let dll_path = find_dll()?;
        check_arch(&dll_path)?;

        let lib = unsafe { Library::new(&dll_path) }
            .map_err(|e| format!("WinDivert.dll yuklenemedi ({}): {}", dll_path.display(), e))?;

        unsafe {
            let fn_open: FnOpen = *lib
                .get::<FnOpen>(b"WinDivertOpen\0")
                .map_err(|e| format!("WinDivertOpen bulunamadi: {}", e))?;
            let fn_recv: FnRecv = *lib
                .get::<FnRecv>(b"WinDivertRecv\0")
                .map_err(|e| format!("WinDivertRecv bulunamadi: {}", e))?;
            let fn_send: FnSend = *lib
                .get::<FnSend>(b"WinDivertSend\0")
                .map_err(|e| format!("WinDivertSend bulunamadi: {}", e))?;
            let fn_close: FnClose = *lib
                .get::<FnClose>(b"WinDivertClose\0")
                .map_err(|e| format!("WinDivertClose bulunamadi: {}", e))?;
            let fn_shutdown: FnShutdown = *lib
                .get::<FnShutdown>(b"WinDivertShutdown\0")
                .map_err(|e| format!("WinDivertShutdown bulunamadi: {}", e))?;
            let fn_calc_checksums: FnCalcChecksums = *lib
                .get::<FnCalcChecksums>(b"WinDivertHelperCalcChecksums\0")
                .map_err(|e| format!("WinDivertHelperCalcChecksums bulunamadi: {}", e))?;
            let fn_compile_filter: FnCompileFilter = *lib
                .get::<FnCompileFilter>(b"WinDivertHelperCompileFilter\0")
                .map_err(|e| format!("WinDivertHelperCompileFilter bulunamadi: {}", e))?;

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

    pub fn open(
        &self,
        filter: &str,
        layer: i32,
        priority: i16,
        flags: u64,
    ) -> Result<WinDivertHandle, String> {
        let c_filter =
            CString::new(filter).map_err(|_| "Filtre null byte iceriyor".to_string())?;
        let handle = unsafe { (self.fn_open)(c_filter.as_ptr(), layer, priority, flags) };
        if handle == INVALID_HANDLE {
            Err(open_error(std::io::Error::last_os_error()))
        } else {
            Ok(handle)
        }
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
            Err(format!(
                "WinDivertSend basarisiz: {}",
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
        let c_filter =
            CString::new(filter).map_err(|_| "Filtre null byte iceriyor".to_string())?;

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
            "bilinmeyen sozdizimi hatasi".to_string()
        } else {
            unsafe { std::ffi::CStr::from_ptr(err_ptr) }
                .to_string_lossy()
                .into_owned()
        };
        Err(format!("filtre gecersiz ({}. karakter): {}", err_pos, reason))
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

/// WinDivertOpen hatalarını okunur bir açıklamaya çevir.
///
/// Çıplak "os error 577" kullanıcıya hiçbir şey anlatmıyor; bu kodların
/// her biri farklı ve çözülebilir bir kuruluma işaret ediyor.
fn open_error(err: std::io::Error) -> String {
    let code = err.raw_os_error().unwrap_or(0);
    let hint = match code {
        5 => "Yonetici haklari gerekli.",
        2 => "WinDivert64.sys bulunamadi \u{2014} exe ile ayni klasorde olmali.",
        87 => "Gecersiz filtre ya da uyumsuz WinDivert surumu.",
        577 => {
            "Surucu imzasi reddedildi. Secure Boot veya surucu imza \
             zorlamasi engelliyor olabilir."
        }
        1275 => "Surucu bir ilke tarafindan engellendi (ornegin bir guvenlik yazilimi).",
        1058 => "WinDivert hizmeti devre disi birakilmis.",
        1060 => "WinDivert hizmeti kayitli degil.",
        1072 => "Onceki WinDivert hizmeti silinme asamasinda. Bilgisayari yeniden baslatin.",
        1753 | 1725 => "WinDivert surucusu yanit vermiyor. Bilgisayari yeniden baslatin.",
        654 => "Eski bir WinDivert surumu yuklu kalmis. Bilgisayari yeniden baslatin.",
        _ => "",
    };

    if hint.is_empty() {
        format!("WinDivertOpen basarisiz (kod {}): {}", code, err)
    } else {
        format!("WinDivertOpen basarisiz (kod {}): {}", code, hint)
    }
}

/// Kullanılacak WinDivert.dll yolunu döndür (tanılama için).
pub fn dll_path() -> Result<PathBuf, String> {
    find_dll()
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
    let data = std::fs::read(path)
        .map_err(|e| format!("{} okunamadi: {}", path.display(), e))?;

    let machine = pe_machine(&data)
        .ok_or_else(|| format!("{} gecerli bir DLL degil.", path.display()))?;

    if machine == SELF_MACHINE {
        return Ok(());
    }

    Err(format!(
        "WinDivert.dll mimarisi uyusmuyor: DLL {}, program {}.\n  \
         {}\n  \
         WinDivert paketinin {} klasorundeki WinDivert.dll dosyasini kullanin.",
        machine_name(machine),
        machine_name(SELF_MACHINE),
        path.display(),
        if SELF_MACHINE == MACHINE_X64 {
            "x64 (veya x86_64)"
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
        _ => "bilinmeyen",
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

fn find_dll() -> Result<PathBuf, String> {
    // 1. Exe dizininde ara
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let path = dir.join("WinDivert.dll");
            if path.exists() {
                return Ok(path);
            }
        }
    }
    // 2. Çalışma dizininde ara
    let cwd = PathBuf::from("WinDivert.dll");
    if cwd.exists() {
        return Ok(cwd);
    }
    // 3. windivert/ alt dizininde ara
    let sub = PathBuf::from("windivert").join("WinDivert.dll");
    if sub.exists() {
        return Ok(sub);
    }
    Err("WinDivert.dll bulunamadi. Dosyanin exe ile ayni dizinde oldugundan emin olun.".into())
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
    fn mimari_uyusmazligi_aciklanir() {
        let other = if SELF_MACHINE == MACHINE_X64 {
            MACHINE_X86
        } else {
            MACHINE_X64
        };
        assert_ne!(machine_name(other), machine_name(SELF_MACHINE));
    }
}
