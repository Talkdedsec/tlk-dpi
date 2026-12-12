//! Arayüz dili. Metinler kullanıldıkları yerde Türkçe ve İngilizce yan yana durur.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lang {
    Tr,
    En,
}

impl Lang {
    /// Windows arayüzü Türkçe ise Türkçe, değilse İngilizce.
    pub fn detect() -> Self {
        const LANG_TURKISH: u16 = 0x1f;
        let id = unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() };
        if id & 0x3ff == LANG_TURKISH {
            Lang::Tr
        } else {
            Lang::En
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Lang::Tr => "Türkçe",
            Lang::En => "English",
        }
    }

    /// Hizmet komut satırındaki karşılığı.
    pub fn code(self) -> &'static str {
        match self {
            Lang::Tr => "tr",
            Lang::En => "en",
        }
    }

    pub fn from_code(code: &str) -> Option<Self> {
        [Lang::Tr, Lang::En].into_iter().find(|l| l.code() == code)
    }

    pub fn other(self) -> Self {
        match self {
            Lang::Tr => Lang::En,
            Lang::En => Lang::Tr,
        }
    }
}

pub fn set(lang: Lang) {
    state::set(lang == Lang::En);
}

pub fn current() -> Lang {
    if state::get() {
        Lang::En
    } else {
        Lang::Tr
    }
}

/// Seçili dildeki metin.
pub fn t(tr: &'static str, en: &'static str) -> &'static str {
    match current() {
        Lang::Tr => tr,
        Lang::En => en,
    }
}

/// İki dilli `format!`.
macro_rules! trf {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::Tr => format!($tr $(, $arg)*),
            $crate::lang::Lang::En => format!($en $(, $arg)*),
        }
    };
}

/// İki dilli `println!`.
macro_rules! outln {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::Tr => println!($tr $(, $arg)*),
            $crate::lang::Lang::En => println!($en $(, $arg)*),
        }
    };
}

/// İki dilli `eprintln!`.
macro_rules! errln {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        match $crate::lang::current() {
            $crate::lang::Lang::Tr => eprintln!($tr $(, $arg)*),
            $crate::lang::Lang::En => eprintln!($en $(, $arg)*),
        }
    };
}

#[cfg(not(test))]
mod state {
    use std::sync::atomic::{AtomicBool, Ordering};

    static ENGLISH: AtomicBool = AtomicBool::new(false);

    pub fn set(english: bool) {
        ENGLISH.store(english, Ordering::Relaxed);
    }

    pub fn get() -> bool {
        ENGLISH.load(Ordering::Relaxed)
    }
}

/// Testler paralel koşar; birinin seçtiği dil ötekini etkilememeli.
#[cfg(test)]
mod state {
    use std::cell::Cell;

    thread_local!(static ENGLISH: Cell<bool> = const { Cell::new(false) });

    pub fn set(english: bool) {
        ENGLISH.set(english);
    }

    pub fn get() -> bool {
        ENGLISH.get()
    }
}
