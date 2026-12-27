//! Where the app and the SD card are. See `src/platform/paths.h`.

use std::ffi::{c_char, CStr, CString};
use std::sync::OnceLock;

struct Paths {
    app: CString,
    extsd: CString,
}

static PATHS: OnceLock<Paths> = OnceLock::new();

fn paths() -> &'static Paths {
    PATHS.get_or_init(|| Paths { app: root("app", c"/mnt/app"), extsd: root("extsd", c"/mnt/extsd") })
}

/// The goggles always use `default`. The emulator looks in the environment
/// first, then in the file that `HDZ_CONFIG` names.
fn root(name: &str, default: &CStr) -> CString {
    if !cfg!(feature = "emulator") {
        return default.into();
    }
    let environment = |name: String| std::env::var(name).ok().filter(|value| !value.is_empty());
    environment(format!("HDZ_{}_ROOT", name.to_uppercase()))
        .or_else(|| {
            hdhero_common::ini::Ini::load(environment("HDZ_CONFIG".into())?).get("paths", &format!("{name}_root"))
        })
        .and_then(|path| CString::new(path).ok())
        .unwrap_or_else(|| default.into())
}

pub fn extsd() -> &'static CStr {
    &paths().extsd
}

#[no_mangle]
extern "C" fn paths_init() {
    paths();
}

#[no_mangle]
extern "C" fn path_app() -> *const c_char {
    paths().app.as_ptr()
}

#[no_mangle]
extern "C" fn path_extsd() -> *const c_char {
    extsd().as_ptr()
}
