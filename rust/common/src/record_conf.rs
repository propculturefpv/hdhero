//! Where the settings of the recorder and the live stream are.

use std::path::Path;

use crate::trace;

pub const OLD: &str = "/data/confs/record.conf";

/// Prefer the file next to the program, which the app writes before every
/// recording. The one in /data is an old copy and may say something else.
pub fn find() -> String {
    let folder =
        std::env::current_exe().ok().and_then(|exe| Some(exe.parent()?.to_str()?.to_owned())).unwrap_or_default();
    let ours = format!("{folder}/confs/record.conf");
    if Path::new(&ours).is_file() {
        ours
    } else if Path::new(OLD).is_file() {
        trace::write("rec", format_args!("config_select FALLBACK conf='{OLD}' appConf='{ours}'"));
        OLD.into()
    } else {
        format!("{folder}/record.conf")
    }
}
