//! Wi-Fi: the goggles as an access point, or as a client of another network.
//!
//! What the pilot changes is only used after "Apply Settings". Until then this
//! text glows red. Leaving the page drops the changes.

use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{c_char, CStr, CString};
use std::net::{Ipv4Addr, UdpSocket};
use std::os::fd::AsRawFd;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering::Relaxed};
use std::sync::Mutex;

use super::app::{self, save_setting, set_setting, setting};
use super::menu::{Page, StartUp};
use super::widgets::{self, Choice, Rows, Slider};
use super::{keyboard, look};
use crate::ffi::{self, g_setting};
use crate::language::tr;
use crate::lvgl::{Grid, Object, Timer, LAST};
use crate::settings;
use crate::shared::Shared;
use crate::util::random_bytes;

pub static PAGE: Page = Page {
    enter,
    leave,
    turn,
    click,
    right_button,
    start_up: Some(StartUp { order: 100, run: start }),
    ..Page::new("WiFi Module", &ROWS, create)
};
static ROWS: Rows = Rows::new(0);

static GRID: Grid = if look::IS_SMALL {
    Grid { columns: &[106, 106, 106, 120, 106, 106, LAST], rows: &[40, 40, 40, 40, 40, 40, 40, 26, LAST] }
} else {
    Grid { columns: &[160, 160, 160, 180, 160, 160, LAST], rows: &[60, 60, 60, 60, 60, 60, 60, 60, 40, LAST] }
};
const NOTE_ROW: usize = 7;

/// What a row is about.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Item {
    Part,
    Enable,
    Mode,
    Ssid,
    Password,
    Dhcp,
    Address,
    Netmask,
    Gateway,
    Dns,
    Channel,
    RootPassword,
    Ssh,
    Apply,
    Back,
}
use Item::*;

const BASIC: usize = 0;
const ADVANCED: usize = 1;
/// The page has three parts, as it needs more rows than there is room for.
const PARTS: [&[Item]; 3] = [
    &[Part, Enable, Mode, Ssid, Password, Apply, Back],
    &[Part, Dhcp, Address, Netmask, Gateway, Dns, Channel, Apply],
    &[Part, RootPassword, Ssh, Apply],
];
const ADDRESSES: [Item; 4] = [Address, Netmask, Gateway, Dns];

static PART: Choice = Choice::new();
static ENABLE: Choice = Choice::new();
static MODE: Choice = Choice::new();
static DHCP: Choice = Choice::new();
static CHANNEL: Slider = Slider::new();
static SSH: Choice = Choice::new();

/// The dial changes the channel.
static IS_CHANGING_CHANNEL: AtomicBool = AtomicBool::new(false);
/// What the keyboard is for.
static TYPING: Shared<Item> = Shared::new(Part);

/// A name, what it is, and what is wrong with it.
#[derive(Clone, Copy)]
struct Field {
    item: Item,
    name: Object,
    value: Object,
    /// Not for each.
    problem: Object,
}

#[derive(Clone, Copy)]
struct Labels {
    /// Those of `ADDRESSES`, and then the other ones.
    fields: [Field; 7],
    apply: [Object; PARTS.len()],
    back: Object,
    notes: [Object; 2],
}

static LABELS: Shared<Labels> = Shared::new(Labels {
    fields: [Field { item: Part, name: Object::NONE, value: Object::NONE, problem: Object::NONE }; 7],
    apply: [Object::NONE; PARTS.len()],
    back: Object::NONE,
    notes: [Object::NONE; 2],
});

fn field(item: Item) -> Field {
    let fields = LABELS.get().fields;
    fields.into_iter().find(|field| field.item == item).unwrap_or(fields[0])
}

fn part() -> usize {
    PART.selected() as _
}

/// `WIFI_MODE_*`, as the pilot has selected it.
fn mode() -> usize {
    MODE.selected() as _
}

fn is_client() -> bool {
    mode() == ffi::WIFI_MODE_STA as usize
}

/// As the options "On" and "Off".
fn is_on(choice: &Choice) -> bool {
    choice.selected() == 0
}

fn turn_on(choice: &Choice, on: bool) {
    choice.select((!on).into());
}

// ------------------------------------------------------------------- the texts

/// A text, for one of the modes if they differ.
type Slot = (Item, usize);

/// What the pilot has typed, and not left behind yet.
static TYPED: Mutex<BTreeMap<Slot, CString>> = Mutex::new(BTreeMap::new());
/// What differs from the settings.
static CHANGED: Mutex<BTreeSet<Item>> = Mutex::new(BTreeSet::new());

fn slot(item: Item) -> Slot {
    (item, if matches!(item, Ssid | Password) { mode() } else { 0 })
}

/// Where the settings have it, how much room is there, and how it is called in the
/// file.
fn place((item, mode): Slot) -> (*mut c_char, usize, &'static CStr) {
    fn array<const N: usize>(text: *mut [c_char; N], key: &'static CStr) -> (*mut c_char, usize, &'static CStr) {
        (text.cast(), N, key)
    }
    let is_host = mode == ffi::WIFI_MODE_AP as usize;
    // SAFETY: only pointers to the parts of it.
    unsafe {
        let wifi = &raw mut g_setting.wifi;
        match item {
            Ssid => array(&raw mut (*wifi).ssid[mode], if is_host { c"ap_ssid" } else { c"sta_ssid" }),
            Password => array(&raw mut (*wifi).passwd[mode], if is_host { c"ap_passwd" } else { c"sta_passwd" }),
            Netmask => array(&raw mut (*wifi).netmask, c"netmask"),
            Gateway => array(&raw mut (*wifi).gateway, c"gateway"),
            Dns => array(&raw mut (*wifi).dns, c"dns"),
            RootPassword => array(&raw mut (*wifi).root_pw, c"root_pw"),
            _ => array(&raw mut (*wifi).ip_addr, c"ip_addr"),
        }
    }
}

/// As the settings have it.
fn saved(slot: Slot) -> CString {
    // SAFETY: it always ends with a zero. Only this page changes it.
    unsafe { CStr::from_ptr(place(slot).0) }.to_owned()
}

fn text(slot: Slot) -> CString {
    TYPED.lock().unwrap().get(&slot).cloned().unwrap_or_else(|| saved(slot))
}

/// Use what was typed from now on.
fn use_text(slot: Slot) {
    let text = text(slot);
    let (place, size, _) = place(slot);
    // SAFETY: `typed` has made sure that it fits.
    unsafe {
        debug_assert!(text.as_bytes_with_nul().len() <= size);
        std::ptr::copy_nonoverlapping(text.as_ptr(), place, text.as_bytes_with_nul().len());
    }
}

fn save_text(slot: Slot) {
    settings::save_text(c"wifi", place(slot).2, &saved(slot));
}

/// What is on the keyboard, as far as it fits. Nothing: leave it as it was.
fn typed(slot: Slot) -> Option<CString> {
    let mut text = keyboard::text().into_bytes();
    text.truncate(place(slot).1 - 1);
    CString::new(text).ok().filter(|text| !text.is_empty())
}

// --------------------------------------------------------------- how it looks

fn create(menu: Object) -> Object {
    let (page, section) = widgets::page(menu, tr("WiFi Module"));
    let content = widgets::content(section, &GRID, &ROWS);
    let on_off = [tr("On"), tr("Off")];
    let field = |item, name, row, has_problem| Field {
        item,
        name: widgets::label(content, name, 1, row, 1),
        value: widgets::label(content, "", 2, row, 2),
        problem: if has_problem { widgets::label(content, "", 4, row, 2) } else { Object::NONE },
    };
    let password = |name, item, row| {
        let field = field(item, name, row, true);
        field.value.allow_colors(false); // It may contain #.
        field
    };
    let apply = |row| widgets::label(content, tr("Apply Settings"), 1, row, 3);

    PART.create(content, tr("Page"), &[tr("Basic"), tr("Advanced"), tr("System")], 0);

    ENABLE.create(content, tr("Enable"), &on_off, 1);
    MODE.create(content, tr("Mode"), &[tr("Host"), tr("Client")], 2);
    let ssid = field(Ssid, "SSID", 3, false);
    let wifi_password = password(tr("Password"), Password, 4);
    let basic_apply = apply(5);
    let back = widgets::label(content, &format!("< {}", tr("Back")), 1, 6, 3);
    let basic_note = widgets::note(content, "", NOTE_ROW);

    DHCP.create(content, "DHCP", &on_off, 1);
    let address = field(Address, tr("Address"), 2, true);
    let netmask = field(Netmask, tr("Netmask"), 3, true);
    let gateway = field(Gateway, tr("Gateway"), 4, true);
    let dns = field(Dns, "DNS", 5, true);
    CHANNEL.create(content, tr("RF Channel"), ffi::WIFI_RF_CHANNELS as i32 - 1, 0, 6);
    let advanced_apply = apply(7);

    let root_password = password(tr("Root PW"), RootPassword, 1);
    SSH.create(content, "SSH", &on_off, 2);
    let system_apply = apply(3);
    let system_note = widgets::note(content, &password_rules(), NOTE_ROW);

    LABELS.set(Labels {
        fields: [address, netmask, gateway, dns, ssid, wifi_password, root_password],
        apply: [basic_apply, advanced_apply, system_apply],
        back,
        notes: [basic_note, system_note],
    });
    show_settings();
    show_part(BASIC);
    page
}

fn show_part(part: usize) {
    PART.select(part as _);
    let items = PARTS[part];
    ROWS.set_count(items.len());
    for row in 0..ffi::MAX_PANELS as usize {
        ROWS.allow(row, true);
    }
    for (item, choice) in [(Enable, &ENABLE), (Mode, &MODE), (Dhcp, &DHCP), (Ssh, &SSH)] {
        choice.show(items.contains(&item));
    }
    CHANNEL.show(items.contains(&Channel));
    let labels = LABELS.get();
    for Field { item, name, value, problem } in labels.fields {
        for label in [name, value, problem] {
            label.show(items.contains(&item));
        }
    }
    for (i, apply) in labels.apply.into_iter().enumerate() {
        apply.show(i == part);
    }
    labels.back.show(part == BASIC);
    let [basic, system] = labels.notes;
    basic.show(part == BASIC);
    system.show(items.contains(&RootPassword));
    match part {
        BASIC => basic.set_text(&live_stream_help()),
        ADVANCED => allow_addresses(),
        _ => {}
    }
}

/// Only what the mode needs.
fn allow_addresses() {
    let is_fixed = !is_client() || !is_on(&DHCP);
    let allow = |item, allowed| {
        if let Some(row) = PARTS[ADVANCED].iter().position(|other| *other == item) {
            ROWS.allow(row, allowed);
        }
    };
    DHCP.enable(is_client());
    allow(Dhcp, is_client());
    for (item, allowed) in [(Netmask, is_fixed), (Gateway, is_fixed), (Dns, is_client() && is_fixed)] {
        let Field { name, value, .. } = field(item);
        name.enable(allowed);
        value.enable(allowed);
        allow(item, allowed);
    }
    CHANNEL.enable(!is_client());
    allow(Channel, !is_client());
}

fn password_rules() -> String {
    let [title, least, most] = [tr("Password Requirements"), tr("Minimum 8 characters"), tr("maximum 64 characters")];
    format!("{title}:\n    {least},{most}.\n")
}

fn live_stream_help() -> String {
    let address = match own_address() {
        Some(address) => address.to_string(),
        None if is_client() && is_on(&DHCP) => "x.x.x.x".into(),
        None => text((Address, 0)).to_string_lossy().into_owned(),
    };
    format!(
        "{}{}:\n    1. {}.\n    2. {}:\n        rtsp://{address}:8554/hdzero\n",
        password_rules(),
        tr("Live stream"),
        tr("Connect to the WiFi network identified above"),
        tr("Use VLC Player to open a Network Stream"),
    )
}

/// The one that is in use now.
fn own_address() -> Option<Ipv4Addr> {
    const SIOCGIFADDR: u32 = if cfg!(target_os = "linux") { 0x8915 } else { 0xc020_6921 };
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    // `struct ifreq`: 16 bytes for the name, and then a `sockaddr_in`.
    let mut request = [0u8; 40];
    request[..5].copy_from_slice(b"wlan0");
    // SAFETY: at least as long as the struct is anywhere.
    let answer = unsafe { libc::ioctl(socket.as_raw_fd(), SIOCGIFADDR as _, request.as_mut_ptr()) };
    let [.., a, b, c, d] = *request.first_chunk::<24>()?;
    (answer == 0).then_some(Ipv4Addr::new(a, b, c, d))
}

/// A color that the labels understand.
fn colored(color: &str, text: &str) -> String {
    format!("#{color} {text}#")
}

/// Other devices need the password of the goggles, so show it. That of somebody
/// else's network stays hidden.
fn show_password() {
    let password = text(slot(Password));
    let Field { value, problem, .. } = field(Password);
    if is_client() {
        value.set_text(&"*".repeat(password.as_bytes().len()));
    } else {
        value.set_text(&password);
    }
    let shared = CStr::from_bytes_with_nul(ffi::WIFI_SHARED_PASSWD).unwrap_or_default();
    let is_shared = !is_client() && password.as_c_str() == shared;
    let warning = if is_shared { colored("FFFF00", "Not unique, please change") } else { String::new() };
    problem.set_text(&warning);
}

/// Drop what was typed and selected.
fn show_settings() {
    TYPED.lock().unwrap().clear();
    turn_on(&ENABLE, setting!(wifi.enable));
    MODE.select(setting!(wifi.mode) as _);
    turn_on(&DHCP, setting!(wifi.dhcp));
    turn_on(&SSH, setting!(wifi.ssh));
    let channel = i32::from(setting!(wifi.rf_channel));
    CHANNEL.set(channel - 1);
    CHANNEL.set_text(&channel.to_string());
    for Field { item, value, problem, .. } in LABELS.get().fields {
        value.set_text(&text(slot(item)));
        problem.set_text("");
    }
    show_password();
}

// ------------------------------------------------------------------- changing

/// How far "Apply Settings" is.
#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Waiting,
    /// The next click confirms it, and the dial cancels it.
    Asking,
    /// The text needs a moment to be drawn.
    Confirmed,
}
static STAGE: Shared<Stage> = Shared::new(Stage::Waiting);

fn set_apply_text(text: &str) {
    for label in LABELS.get().apply {
        label.set_text(text);
    }
}

fn reset_apply() {
    set_apply_text(tr("Apply Settings"));
    STAGE.set(Stage::Waiting);
}

fn has_changes() -> bool {
    !CHANGED.lock().unwrap().is_empty()
}

fn set_changed(item: Item, is_changed: bool) {
    let mut changed = CHANGED.lock().unwrap();
    if is_changed {
        changed.insert(item);
    } else {
        changed.remove(&item);
    }
}

/// Glow if there is something to apply.
fn show_changes() {
    static IS_GLOWING: AtomicBool = AtomicBool::new(false);
    if !has_changes() {
        reset_apply();
    } else if !IS_GLOWING.swap(true, Relaxed) {
        Timer::new(50, glow);
    }
}

/// From dark to bright red and back.
fn glow() {
    static RED: AtomicU8 = AtomicU8::new(150);
    static IS_RISING: AtomicBool = AtomicBool::new(true);
    if !has_changes() || STAGE.get() != Stage::Waiting {
        return;
    }
    let mut red = RED.load(Relaxed);
    set_apply_text(&colored(&format!("{red:02x}0000"), tr("Apply Settings")));
    if red >= 250 {
        IS_RISING.store(false, Relaxed);
        red = 250;
    } else if red <= 150 {
        IS_RISING.store(true, Relaxed);
        red = 150;
    }
    RED.store(if IS_RISING.load(Relaxed) { red + 20 } else { red - 20 }, Relaxed);
}

fn click_apply() {
    let (color, text, next) = if STAGE.get() == Stage::Asking {
        Timer::once(1000, apply);
        ("FF0000", "Updating WiFi", Stage::Confirmed)
    } else {
        ("FFFF00", "Click to confirm or Scroll to cancel", Stage::Asking)
    };
    LABELS.get().apply[part()].set_text(&colored(color, &format!("{}...", tr(text))));
    STAGE.set(next);
}

fn apply() {
    use_settings();
    CHANGED.lock().unwrap().clear();
    reset_apply();
}

fn enter() {
    app::go_to(ffi::APP_STATE_WIFI);
    keyboard::set_text("");
    show_part(BASIC);
}

fn leave() {
    IS_CHANGING_CHANNEL.store(false, Relaxed);
    // If the pilot has just confirmed the changes, they are still needed.
    if STAGE.get() != Stage::Confirmed {
        show_settings();
        CHANGED.lock().unwrap().clear();
        reset_apply();
    }
    show_part(BASIC);
    keyboard::close();
}

fn turn(key: u8) {
    if STAGE.get() == Stage::Confirmed {
        return;
    }
    STAGE.set(Stage::Waiting);
    if !has_changes() {
        reset_apply();
    }
    if keyboard::is_open() {
        keyboard::turn(key);
    } else if IS_CHANGING_CHANNEL.load(Relaxed) {
        let step = if u32::from(key) == ffi::DIAL_KEY_DOWN { -1 } else { 1 };
        let value = (CHANNEL.value() + step).clamp(0, ffi::WIFI_RF_CHANNELS as i32 - 1);
        CHANNEL.set(value);
        CHANNEL.set_text(&(value + 1).to_string());
    }
}

fn click(row: usize) {
    if STAGE.get() == Stage::Confirmed {
        return;
    }
    let Some(&item) = PARTS[part()].get(row) else { return };
    match item {
        Part => show_part(PART.select_next() as _),
        Enable => {
            ENABLE.select_next();
            set_changed(item, is_on(&ENABLE) != setting!(wifi.enable));
        }
        Mode => {
            MODE.select_next();
            field(Ssid).value.set_text(&text(slot(Ssid)));
            show_password();
            set_changed(item, mode() != setting!(wifi.mode) as usize);
        }
        Dhcp => {
            DHCP.select_next();
            set_changed(item, is_on(&DHCP) != setting!(wifi.dhcp));
            show_part(ADVANCED);
        }
        Ssh => {
            SSH.select_next();
            set_changed(item, is_on(&SSH) != setting!(wifi.ssh));
        }
        Channel => {
            if IS_CHANGING_CHANNEL.fetch_xor(true, Relaxed) {
                set_changed(item, CHANNEL.value() + 1 != i32::from(setting!(wifi.rf_channel)));
            }
        }
        Apply => click_apply(),
        Back => app::leave_page(),
        Ssid | Password | Address | Netmask | Gateway | Dns | RootPassword => {
            if keyboard::is_open() {
                keyboard::press();
            } else {
                TYPING.set(item);
                keyboard::set_text(&text(slot(item)));
                keyboard::open();
            }
        }
    }
    // The dial is needed for something else.
    let is_busy = keyboard::is_open() || IS_CHANGING_CHANNEL.load(Relaxed);
    ROWS.set_count(if is_busy { 0 } else { PARTS[part()].len() });
    show_changes();
}

/// Closes the keyboard, or erases the text if it is held.
fn right_button(is_short: bool) {
    if !keyboard::is_open() {
        return;
    }
    if !is_short {
        keyboard::set_text("");
        return;
    }
    let item = TYPING.get();
    if let Some(text) = typed(slot(item)) {
        change_text(item, text);
    }
    ROWS.set_count(PARTS[part()].len());
    show_changes();
    keyboard::close();
}

fn change_text(item: Item, text: CString) {
    let slot = slot(item);
    let is_changed = text != saved(slot);
    let is_too_short = text.as_bytes().len() < ffi::WIFI_PASSWD_MIN as usize;
    let is_address = text.to_str().is_ok_and(|text| text.parse::<Ipv4Addr>().is_ok());
    TYPED.lock().unwrap().insert(slot, text.clone());
    let Field { value, problem, .. } = field(item);
    if item == Password {
        show_password();
    } else {
        value.set_text(&text);
    }
    if matches!(item, Password | RootPassword) {
        if is_too_short {
            problem.set_text(&colored("FF0000", tr("Invalid Too Short")));
            return;
        }
        if item == RootPassword {
            problem.set_text("");
        }
    } else if ADDRESSES.contains(&item) {
        problem.set_text(&if is_address { String::new() } else { colored("FF0000", tr("Invalid Format")) });
    }
    set_changed(item, is_changed);
}

// ------------------------------------------------------------- using the settings

/// The settings are used for the first time some time after the start.
static HAS_STARTED: AtomicBool = AtomicBool::new(false);

fn start(done: extern "C" fn()) {
    use_settings();
    HAS_STARTED.store(true, Relaxed);
    done();
}

/// In hexadecimal. Servers tell their clients apart by it when they give out
/// addresses.
const CLIENT_ID_LENGTH: usize = ffi::WIFI_CLIENTID_MAX as usize - 1;
/// Older versions made this one on every goggle, so two of them in one network got
/// the same address.
const SHARED_CLIENT_ID: &str = "067342ACC43FF5";

fn new_client_id() -> Option<String> {
    let mut bytes = [0; CLIENT_ID_LENGTH / 2];
    random_bytes(&mut bytes).ok()?;
    Some(bytes.iter().map(|byte| format!("{byte:02X}")).collect())
}

#[test]
fn each_goggle_has_its_own_client_id() {
    let (a, b) = (new_client_id().unwrap(), new_client_id().unwrap());
    assert!(a != b && a != SHARED_CLIENT_ID);
    assert!(a.len() == CLIENT_ID_LENGTH && a.bytes().all(|c| c.is_ascii_hexdigit()));
}

fn client_id() -> CString {
    // SAFETY: it always ends with a zero.
    unsafe { CStr::from_ptr((&raw const g_setting.wifi.clientid).cast()) }.to_owned()
}

fn use_settings() {
    set_setting!(wifi.enable = is_on(&ENABLE));
    set_setting!(wifi.mode = mode() as _);
    set_setting!(wifi.dhcp = is_on(&DHCP));
    set_setting!(wifi.ssh = is_on(&SSH));
    set_setting!(wifi.rf_channel = (CHANNEL.value() + 1) as _);
    // Those of the other mode are not used yet.
    for item in [Ssid, Password, Address, Netmask, Gateway, Dns, RootPassword] {
        use_text(slot(item));
    }
    let old_id = client_id();
    if old_id.is_empty() || old_id.as_bytes() == SHARED_CLIENT_ID.as_bytes() {
        let id = new_client_id().unwrap_or_else(|| SHARED_CLIENT_ID.into());
        // SAFETY: there is room for one more byte, which stays zero.
        unsafe {
            std::ptr::copy_nonoverlapping(
                id.as_ptr().cast::<c_char>(),
                (&raw mut g_setting.wifi.clientid).cast(),
                id.len(),
            );
        }
        settings::save_text(c"wifi", c"clientid", &client_id());
    }

    save_setting!(wifi.enable = setting!(wifi.enable));
    save_setting!(wifi.mode = setting!(wifi.mode));
    for mode in [ffi::WIFI_MODE_AP, ffi::WIFI_MODE_STA] {
        save_text((Ssid, mode as _));
        save_text((Password, mode as _));
    }
    save_setting!(wifi.dhcp = setting!(wifi.dhcp));
    for item in ADDRESSES {
        save_text((item, 0));
    }
    save_setting!(wifi.rf_channel = setting!(wifi.rf_channel));
    save_text((RootPassword, 0));
    save_setting!(wifi.ssh = setting!(wifi.ssh));

    let is_restart = HAS_STARTED.load(Relaxed);
    if is_restart {
        app::run_script(c"/mnt/app/script/wlan_stop.sh");
    }
    files::write(is_restart);
    if !setting!(wifi.enable) {
        return;
    }
    if app::state() == ffi::APP_STATE_MAINMENU {
        let video = if look::IS_SMALL { ffi::VR_720P60 } else { ffi::VR_1080P30 };
        // SAFETY: LVGL's mutex is held.
        unsafe { ffi::dvr_update_vi_conf(video) };
    }
    let is_host = setting!(wifi.mode) == ffi::WIFI_MODE_AP as u8;
    app::run_script(if is_host { files::START_HOST } else { files::START_CLIENT });
    if setting!(wifi.ssh) {
        app::execute("dropbear");
    }
}

/// The scripts that turn the Wi-Fi on, and what the programs in them read.
mod files {
    use super::*;
    use crate::c;
    use crate::util::{quote, write_text};

    pub const START_HOST: &CStr = c"/tmp/wlan_start_ap.sh";
    pub const START_CLIENT: &CStr = c"/tmp/wlan_start_sta.sh";
    const SET_ROOT_PASSWORD: &CStr = c"/tmp/root_pw_set.sh";
    const HOST: &CStr = c"/tmp/hostapd.conf";
    const DHCP_SERVER: &CStr = c"/tmp/udhcpd.conf";
    const CLIENT: &CStr = c"/tmp/wpa_supplicant.conf";
    const DNS: &CStr = c"/tmp/resolv.conf";

    const DRIVERS: &str = "#!/bin/sh
insmod /mnt/app/ko/xradio_mac.ko
insmod /mnt/app/ko/xradio_core.ko
insmod /mnt/app/ko/xradio_wlan.ko
";
    const LIVE_STREAM: &str = "/mnt/app/app/record/rtspLive > /tmp/rtspLive.log 2>&1 &\n";

    /// Texts can have any bytes. So this is `format!` for them, with `{}` for each.
    fn fill(form: &str, values: &[&[u8]]) -> Vec<u8> {
        let mut values = values.iter();
        let mut parts = form.split("{}");
        let mut text = parts.next().unwrap_or_default().as_bytes().to_vec();
        for part in parts {
            text.extend(values.next().copied().unwrap_or_default());
            text.extend(part.as_bytes());
        }
        text
    }

    fn write_script(path: &CStr, text: &[u8]) -> bool {
        let is_written = write_text(c::os(path), text);
        if is_written {
            app::execute(&format!("chmod +x {}", path.to_string_lossy()));
        }
        is_written
    }

    /// The old ones are for other settings.
    pub fn write(has_old_ones: bool) {
        if has_old_ones {
            for path in [START_HOST, START_CLIENT, HOST, DHCP_SERVER, CLIENT, DNS, SET_ROOT_PASSWORD] {
                let _ = std::fs::remove_file(c::os(path)); // It may be gone already.
            }
        }
        let get = |item| saved((item, 0)).into_bytes();
        let [address, netmask, gateway, dns] = ADDRESSES.map(get);
        let root_password = quote(&get(RootPassword));
        let [host, client] =
            [ffi::WIFI_MODE_AP, ffi::WIFI_MODE_STA].map(|mode| [Ssid, Password].map(|item| saved((item, mode as _))));
        let has_dhcp = setting!(wifi.dhcp);

        let form = "ifconfig wlan0 {} netmask {} up
hostapd /tmp/hostapd.conf&
udhcpd /tmp/udhcpd.conf&
route add default gw {}
";
        let network = fill(form, &[&quote(&address), &quote(&netmask), &quote(&gateway)]);
        write_script(START_HOST, &[DRIVERS.as_bytes(), &network, LIVE_STREAM.as_bytes()].concat());

        let form = "udhcpc -x hostname:{} -x 0x3d:{} -r {} -i wlan0 -b&\n";
        let ask = fill(form, &[&quote(host[0].as_bytes()), &quote(client_id().as_bytes()), &quote(&address)]);
        let fixed = fill("ifconfig wlan0 {}\nroute add default gw {}\n", &[&quote(&address), &quote(&gateway)]);
        let script = [
            DRIVERS.as_bytes(),
            b"ifconfig wlan0 up\n",
            if has_dhcp { &ask } else { b"" },
            b"mkdir /var/log\nwpa_supplicant -Dnl80211 -iwlan0 -c/tmp/wpa_supplicant.conf&\n",
            if has_dhcp { b"" } else { &fixed },
            LIVE_STREAM.as_bytes(),
        ];
        write_script(START_CLIENT, &script.concat());

        let form = "interface=wlan0
driver=nl80211
ssid={}
channel={}
hw_mode=g
ieee80211n=1
wmm_enabled=1
ignore_broadcast_ssid=0
auth_algs=1
wpa=3
wpa_passphrase={}
wpa_key_mgmt=WPA-PSK
wpa_pairwise=TKIP
rsn_pairwise=CCMP
";
        let channel = setting!(wifi.rf_channel).to_string();
        let text = fill(form, &[host[0].as_bytes(), channel.as_bytes(), host[1].as_bytes()]);
        write_text(c::os(HOST), &text);

        let form = "start\t{}.100
end\t{}.254
interface\twlan0
opt\tdns\t0.0.0.0
option\tsubnet\t{}
opt\trouter\t{}
opt\twins\t0.0.0.0
option\tdomain\tlocal
option\tlease\t864000
";
        let network = network_of(&address);
        write_text(c::os(DHCP_SERVER), &fill(form, &[network.as_bytes(), network.as_bytes(), &netmask, &gateway]));

        let form = "ctrl_interface=/var/log/wpa_supplicant\nupdate_config=1\nnetwork={\nssid=\"{}\"\npsk=\"{}\"\n}\n";
        write_text(c::os(CLIENT), &fill(form, &[client[0].as_bytes(), client[1].as_bytes()]));

        let needs_dns = setting!(wifi.mode) == ffi::WIFI_MODE_STA as u8 && !has_dhcp;
        if needs_dns && write_text(c::os(DNS), &fill("nameserver {}\noptions wlan0 trust-ad\n", &[&dns])) {
            app::execute("ln -snf /tmp/resolv.conf /etc/resolv.conf");
        }

        let form = "#!/bin/sh\nprintf '%s\\n' {} {} | passwd\n";
        if write_text(c::os(SET_ROOT_PASSWORD), &fill(form, &[&root_password, &root_password])) {
            let path = SET_ROOT_PASSWORD.to_string_lossy();
            app::execute(&format!("chmod +x {path}; {path}"));
        }
    }

    /// The first three numbers of an address. The page says so if it is not valid;
    /// this is the network of the default one then.
    fn network_of(address: &[u8]) -> String {
        let address = std::str::from_utf8(address).ok().and_then(|text| text.parse::<Ipv4Addr>().ok());
        let [a, b, c, _] = address.map_or([192, 168, 2, 0], |address| address.octets());
        format!("{a}.{b}.{c}")
    }

    #[test]
    fn values_in_forms() {
        assert_eq!(fill("a={}, b={}\n", &[b"{}", b"\xff"]), b"a={}, b=\xff\n");
        assert_eq!(network_of(b"10.20.30.40"), "10.20.30");
        assert_eq!(network_of(b"10.20.30"), "192.168.2");
    }
}

/// For the status bar.
pub fn state() -> String {
    let network = |mode| saved((Ssid, mode as _)).to_string_lossy().into_owned();
    let state = if !setting!(wifi.enable) {
        tr("Off").into()
    } else if !HAS_STARTED.load(Relaxed) {
        tr("Pending").into()
    } else if setting!(wifi.mode) == ffi::WIFI_MODE_AP as u8 {
        network(ffi::WIFI_MODE_AP)
    } else if own_address().is_some() {
        network(ffi::WIFI_MODE_STA)
    } else {
        tr("Searching").into()
    };
    format!("WiFi: {state}")
}
