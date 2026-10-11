//! Tek örnek kilidi ve örnekler arası durdurma sinyali.
//!
//! İki kopya birden çalışırsa aynı filtrelere ikinci bir WinDivert handle'ı
//! açılır ve her paket iki kez işlenir — bölünmüş segmentler yeniden
//! bölünür, sahte paketler iki kez gider. Adlandırılmış bir mutex bunu
//! engelliyor.
//!
//! İsimler `Global\` ad alanında: hizmet 0. oturumda, etkileşimli uygulama
//! kullanıcı oturumunda çalışır ve birbirlerini ancak burada görebilirler.
//! Bu ad alanı yönetici hakkı ister, uygulama zaten onu zorunlu tutuyor.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows_sys::Win32::System::Threading::{
    CreateEventW, CreateMutexW, OpenEventW, OpenMutexW, SetEvent, WaitForSingleObject, INFINITE,
};

/// Denenecek ad alanları, sırayla.
///
/// `Global\` oturumlar arası görünürlük sağlar ve hizmet ile etkileşimli
/// uygulamanın birbirini görmesi için gerekli; ancak yönetici hakkı ister.
/// Reddedilirse `Local\`a düşüyoruz: oturumlar arası tespit kaybedilir ama
/// aynı oturumda iki kopya açılması yine engellenir. Düşüş olmadan o
/// durumda hiç koruma kalmıyordu.
const NAMESPACES: [&str; 2] = [r"Global\", r"Local\"];

const MUTEX_SUFFIX: &str = "tlk-dpi-instance";
const STOP_EVENT_SUFFIX: &str = "tlk-dpi-stop";

const SYNCHRONIZE: u32 = 0x0010_0000;
const EVENT_MODIFY_STATE: u32 = 0x0002;
const WAIT_OBJECT_0: u32 = 0;

fn wide(s: &str) -> Vec<u16> {
    OsStr::new(s)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Handle'lar thread'ler arası taşınabilir; Windows nesne handle'ları
/// sürece aittir, thread'e değil.
struct OwnedHandle(HANDLE);
unsafe impl Send for OwnedHandle {}

impl OwnedHandle {
    /// Alanı doğrudan okumak yerine bunu kullan: 2021 edition closure'ları
    /// alanları ayrı ayrı yakalar ve çıplak handle `Send` değildir, oysa
    /// sarmalayıcının tamamı öyle.
    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

/// Tutulduğu sürece bu süreç tek örnek sayılır. Alan hiç okunmaz;
/// anlamlı olan taşıdığı handle'ın ömrüdür, serbest bırakma Drop ile olur.
pub struct Lock(#[allow(dead_code)] OwnedHandle);

pub enum Acquired {
    /// Kilit bizde
    Held(Lock),
    /// Başka bir örnek çalışıyor
    AlreadyRunning,
    /// Kilit kurulamadı. Koruma yok ama kullanıcı engellenmiyor:
    /// bir mutex hatası yüzünden aracı çalıştırmamak doğru olmaz.
    Unavailable,
}

/// Tek örnek kilidini al.
pub fn acquire() -> Acquired {
    // Mutex *oluşturma* hakkı olmadığımız bir ad alanındaki nesneyi bile
    // açabiliriz. Bu ön kontrol olmadan, `Global\`ı oluşturamayan bir
    // süreç `Local\`a düşüp yönetici bir örnek çalışırken kendini tek
    // sanardı.
    if is_running() {
        return Acquired::AlreadyRunning;
    }

    for ns in NAMESPACES {
        let name = wide(&format!("{}{}", ns, MUTEX_SUFFIX));
        let handle = unsafe { CreateMutexW(ptr::null(), 1, name.as_ptr()) };

        if handle.is_null() {
            // Bu ad alanı reddedildi, sonrakini dene
            continue;
        }

        if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            // Mutex vardı, sahibi biz değiliz
            unsafe { CloseHandle(handle) };
            return Acquired::AlreadyRunning;
        }

        return Acquired::Held(Lock(OwnedHandle(handle)));
    }

    Acquired::Unavailable
}

/// Çalışan bir örnek var mı? Her iki ad alanına da bakar.
pub fn is_running() -> bool {
    NAMESPACES.iter().any(|ns| {
        let name = wide(&format!("{}{}", ns, MUTEX_SUFFIX));
        let handle = unsafe { OpenMutexW(SYNCHRONIZE, 0, name.as_ptr()) };
        if handle.is_null() {
            return false;
        }
        unsafe { CloseHandle(handle) };
        true
    })
}

/// Durdurma sinyalini bekleyen bir thread başlat.
///
/// Thread sinyal gelene kadar bloke olur; süreç bittiğinde Windows onu
/// temizler, bu yüzden join edilmesi gerekmiyor.
pub fn listen_for_stop<F>(on_stop: F)
where
    F: FnOnce() + Send + 'static,
{
    let mut created = None;
    for ns in NAMESPACES {
        let name = wide(&format!("{}{}", ns, STOP_EVENT_SUFFIX));
        // Otomatik sıfırlanan, başlangıçta sıfır olan olay
        let handle = unsafe { CreateEventW(ptr::null(), 0, 0, name.as_ptr()) };
        if !handle.is_null() {
            created = Some(handle);
            break;
        }
    }

    let owned = match created {
        Some(h) => OwnedHandle(h),
        None => return,
    };
    std::thread::spawn(move || {
        if unsafe { WaitForSingleObject(owned.raw(), INFINITE) } == WAIT_OBJECT_0 {
            on_stop();
        }
    });
}

/// Çalışan örneğe durma sinyali gönder. Dinleyen yoksa false döner.
pub fn send_stop() -> bool {
    NAMESPACES.iter().any(|ns| {
        let name = wide(&format!("{}{}", ns, STOP_EVENT_SUFFIX));
        let handle = unsafe { OpenEventW(EVENT_MODIFY_STATE, 0, name.as_ptr()) };
        if handle.is_null() {
            return false;
        }
        let ok = unsafe { SetEvent(handle) };
        unsafe { CloseHandle(handle) };
        ok != 0
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genis_karakter_donusumu_sonlandirilir() {
        let w = wide("ab");
        assert_eq!(w, vec![b'a' as u16, b'b' as u16, 0]);
        assert_eq!(wide(""), vec![0]);
    }

    #[test]
    fn ad_alanlari_sirali_ve_ayri() {
        assert_eq!(NAMESPACES[0], r"Global\", "once oturumlar arasi denenmeli");
        assert_eq!(NAMESPACES[1], r"Local\");
        assert_ne!(MUTEX_SUFFIX, STOP_EVENT_SUFFIX);
    }

    /// Kilit ve sinyal aynı global nesneleri paylaştığı için tek testte
    /// sıralı sınanıyor; ayrı testler paralel koşup birbirini bozardı.
    ///
    #[test]
    fn kilit_ve_durdurma_sinyali() {
        use std::sync::mpsc;
        use std::time::Duration;

        let lock = match acquire() {
            Acquired::Held(lock) => lock,
            // Her iki ad alani da reddedildi ya da gercekten baska bir
            // ornek calisiyor; ikisinde de sinanacak bir sey yok
            Acquired::Unavailable | Acquired::AlreadyRunning => return,
        };

        assert!(is_running(), "kilit alinmisken calisiyor gorunmeli");
        assert!(
            matches!(acquire(), Acquired::AlreadyRunning),
            "ikinci ornek engellenmeli"
        );

        // Dinleyen yokken sinyal basarisiz olmali
        assert!(!send_stop(), "dinleyen yokken sinyal gitmemeli");

        let (tx, rx) = mpsc::channel();
        listen_for_stop(move || {
            let _ = tx.send(());
        });

        assert!(send_stop(), "dinleyen varken sinyal gitmeli");
        assert!(
            rx.recv_timeout(Duration::from_secs(5)).is_ok(),
            "sinyal callback'i tetiklemeli"
        );

        drop(lock);
        assert!(!is_running(), "kilit birakilinca calismiyor gorunmeli");
    }
}
