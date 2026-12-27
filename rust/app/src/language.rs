//! Translations of the texts in the menu.

use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CStr, CString};
use std::sync::OnceLock;

use crate::ffi::{self, lang_e};
use crate::log::{error, info};

/// The file with the translations, and the file on the card that selects the
/// language. In the order of `lang_e`.
const LANGUAGES: [(&str, &str); ffi::LANG_END as usize] = [
    ("en_us", "ENG.TXT"), // The texts are English already, so there is no such file.
    ("zh_hans", "CHN.TXT"),
    ("ru_ru", "RUS.TXT"),
    ("es_es", "SPA.TXT"),
    ("ja_jp", "JPN.TXT"),
    ("de_de", "GER.TXT"),
];

type Translations = HashMap<CString, CString>;

static TRANSLATIONS: OnceLock<[Translations; LANGUAGES.len()]> = OnceLock::new();

/// # Safety
/// For `ini_browse` only, with `Translations` as the user data.
unsafe extern "C" fn add(_: *const c_char, english: *const c_char, text: *const c_char, all: *mut c_void) -> c_int {
    // SAFETY: promised by the caller.
    unsafe {
        let english = CStr::from_ptr(english).into();
        (*all.cast::<Translations>()).entry(english).or_insert_with(|| CStr::from_ptr(text).into());
    }
    1
}

fn read(path: &str) -> Translations {
    let mut all = Translations::new();
    let Ok(file) = CString::new(path) else { return all };
    // SAFETY: a C string, and the type that the callback expects.
    if unsafe { ffi::ini_browse(Some(add), (&raw mut all).cast(), file.as_ptr()) } == 0 {
        error!("no translations in {path}");
    }
    all
}

#[no_mangle]
extern "C" fn language_init() {
    let folder = CStr::from_bytes_until_nul(ffi::LANG_FOLDER).unwrap_or_default().to_string_lossy();
    TRANSLATIONS.get_or_init(|| {
        std::array::from_fn(|language| match language {
            0 => Translations::new(),
            _ => read(&format!("{folder}/{}.ini", LANGUAGES[language].0)),
        })
    });
}

/// The text itself if there is no translation.
///
/// # Safety
/// `text` must be a C string.
#[no_mangle]
unsafe extern "C" fn translate_string(text: *const c_char, language: lang_e) -> *const c_char {
    let all = TRANSLATIONS.get().and_then(|all| all.get(language as usize));
    // SAFETY: promised by the caller.
    all.and_then(|all| all.get(unsafe { CStr::from_ptr(text) })).map_or(text, |found| found.as_ptr())
}

/// The language that a file on the card asks for, such as `GER.TXT`.
pub fn on_card() -> Option<u16> {
    let found = LANGUAGES.iter().position(|(_, name)| {
        [name.to_string(), name.to_lowercase()]
            .iter()
            .any(|name| std::path::Path::new("/mnt/extsd").join(name).exists())
    })?;
    info!("{} found", LANGUAGES[found].1);
    Some(found as u16)
}
