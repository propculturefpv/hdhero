//! A question before something serious, or a message, in front of a page.
//!
//! The safe answer is selected first. The dial goes to the other one, a press
//! takes it, and holding the dial or the right button is the same as "Cancel".
//! While it is there, the menu sends it all input that the page would get.

use std::sync::Mutex;

use super::look::{self, px};
use super::widgets::{card, card_text, progress_bar, text};
use crate::ffi::{self, lv_color_t};
use crate::language::tr;
use crate::lvgl::{Object, DIAL};

/// A name, what it is, and its color.
pub type Fact = (String, String, lv_color_t);

pub struct Question {
    pub title: String,
    pub facts: Vec<Fact>,
    pub text: String,
    /// The serious answer, and what it does. None: only a message.
    pub yes: Option<(String, fn())>,
}

struct Open {
    /// Everything of it.
    shade: Object,
    /// The safe one first.
    buttons: Vec<Object>,
    selected: usize,
    run: Option<fn()>,
}
static OPEN: Mutex<Option<Open>> = Mutex::new(None);

const WIDTH: i32 = px(1200);
pub const PADDING: (i32, i32) = (px(64), px(56));
const INNER: i32 = WIDTH - 2 * PADDING.0;

/// Makes the page behind it dark, and gives the box for the rest.
pub fn front(root: Object) -> (Object, Object) {
    let shade = root.area();
    shade.set_position(0, look::CONTENT_Y);
    shade.set_size(look::SCREEN.0, look::SCREEN.1 - look::CONTENT_Y);
    shade.set_background(look::BLACK);
    shade.set_background_opacity(220);
    let front = shade.area();
    front.set_position(look::MARGIN + px(288), px(40));
    front.set_size(WIDTH, crate::lvgl::FIT);
    front.set_background(look::BLACK);
    front.set_background_opacity(255);
    front.set_border(px(5), look::WHITE);
    front.set_padding_bottom(PADDING.1);
    (shade, front)
}

/// A text as wide as the box, and where the next thing goes.
pub fn paragraph(front: Object, y: i32, what: &str, font: look::Font, color: lv_color_t) -> (Object, i32) {
    let label = text(front, what, font, color);
    label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
    label.set_width(INNER);
    label.set_position(PADDING.0, y);
    (label, y + label.height_now())
}

pub fn ask(root: Object, question: Question) {
    close();
    let (shade, front) = front(root);
    let (_, mut y) = paragraph(front, PADDING.1 - px(10), &question.title, look::heading(), look::WHITE);
    y += px(24);

    let names = question.facts.iter().map(|(name, ..)| crate::lvgl::text_width(name, look::row())).max().unwrap_or(0);
    let x = PADDING.0 + (names + px(36)).max(px(220));
    for (name, value, color) in &question.facts {
        text(front, name, look::row(), look::LIGHT).set_position(PADDING.0, y);
        let value = text(front, value, look::row_bold(), *color);
        value.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
        value.set_width(WIDTH - PADDING.0 - x);
        value.set_position(x, y);
        y += value.height_now() + px(14);
    }
    if !question.text.is_empty() {
        y = paragraph(front, y + px(10), &question.text, look::row(), look::WHITE).1;
    }
    y += px(36);

    let (yes, run) = question.yes.unzip();
    let names = match yes {
        Some(yes) => vec![tr("Cancel").to_owned(), yes],
        None => vec![tr("OK").to_owned()],
    };
    let buttons = add_buttons(front, y, &names);
    *OPEN.lock().unwrap() = Some(Open { shade, buttons, selected: 0, run });
}

/// One or two, next to each other. The first is selected.
pub fn add_buttons(front: Object, y: i32, names: &[String]) -> Vec<Object> {
    let gap = px(24);
    let width = (INNER - gap) / 2;
    let button = |(i, name): (usize, &String)| {
        let button = card(front, (PADDING.0 + i as i32 * (width + gap), y), (width, px(104)));
        button.set_background_of(look::BUTTON, 0);
        button.set_background_of(look::DIAL, DIAL);
        let text = card_text(button, name, look::list_bold(), look::WHITE);
        text.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
        text.set_width(width - px(24));
        text.align_text(ffi::LV_TEXT_ALIGN_CENTER);
        text.center(0, 0);
        button
    };
    let buttons: Vec<_> = names.iter().enumerate().map(button).collect();
    select(&buttons, 0);
    buttons
}

pub fn select(buttons: &[Object], selected: usize) {
    for (i, button) in buttons.iter().enumerate() {
        button.set_state_of_all(DIAL, i == selected);
    }
}

/// Something that stays there until the goggles are off.
pub fn tell(root: Object, title: &str, what: &str) {
    close();
    let (_, front) = front(root);
    let (_, y) = paragraph(front, PADDING.1 - px(10), title, look::heading(), look::WHITE);
    paragraph(front, y + px(24), what, look::row(), look::WHITE);
}

/// How many answers it has, 0 if there is none. Also for the tests, which answer it.
#[no_mangle]
pub extern "C" fn submenu_question() -> i32 {
    OPEN.lock().unwrap().as_ref().map_or(0, |open| open.buttons.len() as _)
}

pub fn is_open() -> bool {
    submenu_question() != 0
}

pub fn turn() {
    if let Some(open) = &mut *OPEN.lock().unwrap() {
        open.selected = (open.selected + 1) % open.buttons.len();
        select(&open.buttons, open.selected);
    }
}

/// Returns what to do now.
pub fn answer() -> Option<fn()> {
    let run = OPEN.lock().unwrap().as_ref().and_then(|open| open.run.filter(|_| open.selected == 1));
    close();
    run
}

/// Returns whether there was one.
pub fn close() -> bool {
    let open = OPEN.lock().unwrap().take();
    if let Some(open) = &open {
        open.shade.delete();
    }
    open.is_some()
}

/// While something serious goes on, which nobody can stop. `warning` is the largest
/// text of all.
#[derive(Clone, Copy)]
pub struct Progress {
    shade: Object,
    bar: Object,
    note: Object,
}

impl Progress {
    pub fn show(root: Object, title: &str, warning: &str) -> Self {
        let (shade, front) = front(root);
        let (_, y) = paragraph(front, PADDING.1 - px(10), title, look::list_bold(), look::WHITE);
        let (_, y) = paragraph(front, y + px(24), warning, look::title(), look::WHITE);
        let bar = progress_bar(front, (INNER, px(24)));
        bar.set_position(PADDING.0, y + px(36));
        let (note, _) = paragraph(front, y + px(84), " ", look::row(), look::LIGHT);
        Self { shade, bar, note }
    }

    pub fn set_percent(self, percent: i32) {
        self.bar.set_value(percent);
    }

    pub fn set_note(self, note: &str) {
        self.note.set_text(note);
    }

    pub fn close(self) {
        self.shade.delete();
    }
}
