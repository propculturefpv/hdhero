//! What the pages are made of.
//!
//! A page has a frame with its title, and rows or tiles in it. The dial goes from
//! one to the next. `Rows` knows them all, and gives amber to the one that the dial
//! is on, so no page can give it to another.

use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::Relaxed};
use std::sync::Mutex;

use super::app;
use super::look::{self, px, Font};
use super::style::{self, Style};
use crate::ffi::{self, lv_color_t};
use crate::language::tr;
use crate::lvgl::{Object, Text, CHOSEN, DIAL, INDICATOR, KNOB, MAIN, OFF, SELECTABLE};
use crate::shared::Shared;

// ------------------------------------------------------------------- the frame

/// The parts of a page, in the order in which `page` makes them.
const TITLE: i32 = 0;
const HINT: i32 = 1;
const FACT: i32 = 2;
const FACT_NAME: i32 = 3;

/// An empty page with its title, and the part of it for the content. `name` is in
/// the language of the pilot.
pub fn page(menu: Object, name: &str) -> (Object, Object) {
    let page = menu.area();
    page.set_size(look::SCREEN.0, look::SCREEN.1);
    text(page, name, look::title(), look::WHITE).set_position(look::MARGIN, look::TITLE_Y);
    text(page, "", look::small(), look::LIGHT);
    let fact = text(page, "", look::list_bold(), look::WHITE);
    fact.align(ffi::LV_ALIGN_TOP_RIGHT as _, look::MARGIN + look::WIDTH - look::SCREEN.0, look::FACT_Y);
    text(page, "", look::row(), look::LIGHT);
    let content = page.area();
    content.set_position(look::MARGIN, look::CONTENT_Y);
    content.set_size(look::WIDTH, look::CONTENT_HEIGHT);
    (page, content)
}

/// Next to the title: how to go back, or what else to do. None: nothing works now.
pub fn set_hint(page: Object, hint: Option<&str>) {
    let label = page.child(HINT);
    label.say(hint.unwrap_or_default());
    let title = page.child(TITLE).text_width_in(look::title());
    label.set_position(look::MARGIN + title + px(36), look::HINT_Y);
}

/// At the right end of the title.
pub fn set_fact(page: Object, fact: &str) {
    page.child(FACT).say(fact);
}

/// In front of the fact.
pub fn set_fact_name(page: Object, name: &str) {
    let label = page.child(FACT_NAME);
    label.say(name);
    let right = look::MARGIN + look::WIDTH - look::SCREEN.0;
    let fact = page.child(FACT).text_width_in(look::list_bold());
    label.align(ffi::LV_ALIGN_TOP_RIGHT as _, right - fact - px(20), look::FACT_Y + px(7));
}

/// Which one it is, of how many.
pub fn place(index: usize, count: usize) -> String {
    format!("{} {} {count}", index + 1, tr("of"))
}

// -------------------------------------------------------------------- the texts

/// On black, or on something that the dial cannot be on.
pub fn text(parent: Object, text: impl Text, font: Font, color: lv_color_t) -> Object {
    let label = parent.label();
    label.set_text(text);
    label.set_font(font);
    label.set_text_color(color);
    label
}

/// On a row, a tile or a button. It is black while the dial is there.
pub fn card_text(card: Object, content: impl Text, font: Font, color: lv_color_t) -> Object {
    let label = text(card, content, font, color);
    label.add_style(&style::TEXT_DIAL, DIAL);
    label.add_style(&style::TEXT_OFF, OFF);
    label
}

/// Lines of text under the rows, as wide as the page. `space` tells how much they need.
pub fn note(content: Object, note: impl Text) -> Object {
    let label = text(content, note, look::small(), look::LIGHT);
    label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
    label.set_width(look::WIDTH);
    label.align(ffi::LV_ALIGN_BOTTOM_LEFT as _, 0, 0);
    label
}

pub fn space(note: Object) -> i32 {
    note.height_now() + px(20)
}

/// A row, a tile or a button. Black without `is_filled`.
pub fn card(parent: Object, (x, y): (i32, i32), (width, height): (i32, i32)) -> Object {
    let card = parent.area();
    card.set_position(x, y);
    card.set_size(width, height);
    card.add_flag(SELECTABLE);
    card.add_style(&style::CARD, MAIN);
    card.add_style(&style::CARD_DIAL, DIAL);
    card.add_style(&style::CARD_OFF, OFF);
    card
}

/// A star with five points. Black while the dial is on its card.
pub fn star(parent: Object, size: i32) -> Object {
    let star = parent.area();
    star.set_size(size, size);
    star.on_paint(|star, painter| {
        let radius = f64::from(star.width()) / 2.0;
        let corner = |tenth: usize, part: f64| {
            let (sin, cos) = (tenth as f64 * std::f64::consts::PI / 5.0).sin_cos();
            ((radius + sin * radius * part).round() as i32, (radius * 1.05 - cos * radius * part).round() as i32)
        };
        let color = if star.has_state(DIAL) { look::BLACK } else { look::WHITE };
        const INNER: f64 = 0.4;
        // Each point goes to the other side, so that there are no gaps in the middle.
        for tip in (0..10).step_by(2) {
            painter.shape(
                &[corner(tip, 1.0), corner(tip + 1, INNER), corner(tip + 5, INNER), corner(tip + 9, INNER)],
                color,
            );
        }
    });
    star
}

/// How far something is, for as long as it takes.
pub fn progress_bar(parent: Object, (width, height): (i32, i32)) -> Object {
    let bar = parent.bar();
    bar.remove_all_styles();
    bar.set_size(width, height);
    bar.add_style(&style::LINE, MAIN);
    bar.add_style(&style::FILLING, INDICATOR);
    bar
}

// --------------------------------------------------------------------- the rows

/// How large rows are. Texts never get smaller than this to fit.
#[derive(Clone, Copy)]
pub struct Size {
    height: i32,
    gap: i32,
    padding: i32,
    /// Between the start of the name and the value, at least.
    name: i32,
    /// Of each option.
    column: i32,
    line: i32,
    is_small: bool,
}

/// Eleven of them fill a page.
const NORMAL: Size = Size {
    height: px(66),
    gap: px(7),
    padding: px(28),
    name: px(520),
    column: px(240),
    line: px(640),
    is_small: false,
};
/// For pages with up to eight.
const LARGE: Size = Size { height: px(88), gap: px(12), ..NORMAL };
/// On a panel over the picture.
pub const SMALL: Size =
    Size { height: px(42), gap: px(3), padding: px(16), name: px(260), column: px(170), line: px(340), is_small: true };

impl Size {
    fn font(self) -> Font {
        if self.is_small {
            look::small()
        } else {
            look::row()
        }
    }

    fn bold(self) -> Font {
        if self.is_small {
            look::small_bold()
        } else {
            look::row_bold()
        }
    }

    pub const fn step(self) -> i32 {
        self.height + self.gap
    }
}

pub const MOST_ROWS: usize = 24;

/// Where the rows below each other are. Tiles have places of their own.
#[derive(Clone, Copy)]
struct List {
    first: usize,
    y: i32,
    width: i32,
    size: Size,
    /// How many fit, and the first of them that is shown.
    visible: usize,
    top: usize,
}

#[derive(Clone, Copy)]
enum Value {
    /// Only a name, or a name and something that the page writes.
    Text(Object),
    /// The same at the right end of the row.
    End(Object),
    Choice(&'static Choice),
    Slider(&'static Slider),
    Stepper(&'static Stepper),
}

struct Entry {
    row: usize,
    name: Object,
    value: Value,
    /// It has its place already.
    is_on_tile: bool,
}

/// Names, and what they are set to.
pub type Summary = Vec<(String, String)>;

/// All that the dial can be on, and what it is on. The last one goes back.
pub struct Rows {
    cards: Shared<[Object; MOST_ROWS]>,
    /// Which card each row is, for pages that do not always show all of them.
    order: Shared<[u8; MOST_ROWS]>,
    current: AtomicI32,
    count: AtomicI32,
    is_marked: AtomicBool,
    /// The dial cannot leave the row now.
    is_frozen: AtomicBool,
    list: Shared<List>,
    entries: Mutex<Vec<Entry>>,
}

impl Rows {
    pub const fn new(count: i32) -> Self {
        let list = List { first: 0, y: 0, width: look::WIDTH, size: NORMAL, visible: MOST_ROWS, top: 0 };
        let mut order = [0; MOST_ROWS];
        let mut i = 0;
        while i < MOST_ROWS {
            order[i] = i as u8;
            i += 1;
        }
        Self {
            cards: Shared::new([Object::NONE; MOST_ROWS]),
            order: Shared::new(order),
            current: AtomicI32::new(0),
            count: AtomicI32::new(count),
            is_marked: AtomicBool::new(false),
            is_frozen: AtomicBool::new(false),
            list: Shared::new(list),
            entries: Mutex::new(Vec::new()),
        }
    }

    /// As many rows as this, from the top of the page. Large ones if they fit and
    /// leave this much for something else.
    pub fn create(&self, content: Object, count: usize, rest: i32) {
        self.create_below(content, 0, 0, count, rest);
    }

    /// More of them than are there at once. `arrange` tells which.
    pub fn create_some(&self, content: Object, count: usize, most: usize, rest: i32) {
        let list = List { visible: most, ..Self::list_for(0, 0, most, rest) };
        self.create_sized(content, list, count);
    }

    fn list_for(first: usize, y: i32, count: usize, rest: i32) -> List {
        let room = look::CONTENT_HEIGHT - y - rest;
        let fits = |size: Size| ((room + size.gap) / size.step()) as usize;
        let size = if count <= fits(LARGE) { LARGE } else { NORMAL };
        List { first, y, width: look::WIDTH, size, visible: fits(size), top: 0 }
    }

    /// Rows after tiles that `add` has made, from this height on.
    pub fn create_below(&self, content: Object, first: usize, y: i32, count: usize, rest: i32) {
        self.create_sized(content, Self::list_for(first, y, count, rest), count);
    }

    /// On a panel over the picture.
    pub fn create_small(&self, panel: Object, count: usize, y: i32, width: i32) {
        self.create_sized(panel, List { first: 0, y, width, size: SMALL, visible: count, top: 0 }, count);
    }

    /// The list of pages: black, large, and bold where the dial is.
    pub fn create_names<'a>(&self, content: Object, width: i32, names: impl Iterator<Item = &'a str>) {
        let size = Size { height: px(84), gap: px(5), padding: px(32), ..NORMAL };
        let names: Vec<_> = names.collect();
        self.set_count(names.len());
        let list = List { first: 0, y: 0, width, size, visible: 9, top: 0 };
        self.create_sized(content, list, names.len());
        for (row, name) in names.into_iter().enumerate() {
            let card = self.cards.get()[row];
            card.set_background_opacity_of(0, MAIN);
            card.set_background_opacity_of(255, DIAL);
            let label = card_text(card, name, look::list(), look::WHITE);
            label.add_style(&style::NAME_DIAL, DIAL);
            label.align(ffi::LV_ALIGN_LEFT_MID as _, size.padding, 0);
        }
    }

    fn create_sized(&self, parent: Object, list: List, count: usize) {
        for row in 0..count {
            let y = list.y + row as i32 * list.size.step();
            self.add(list.first + row, card(parent, (0, y), (list.width, list.size.height)));
        }
        self.list.set(list);
        self.scroll();
    }

    /// A tile or a button that the page has made.
    pub fn add(&self, row: usize, card: Object) {
        self.cards.update(|cards| cards[row] = card);
    }

    /// Where the space under the rows starts.
    pub fn end(&self) -> i32 {
        let List { first, y, size, visible, .. } = self.list.get();
        y + (self.cards.get()[first..].iter().filter(|card| card.exists()).count().min(visible)) as i32 * size.step()
    }

    /// Show only these cards, in this order.
    pub fn arrange(&self, cards: &[usize]) {
        for card in self.cards.get() {
            card.show(false);
        }
        self.order.update(|order| {
            for (row, card) in order.iter_mut().zip(cards) {
                *row = *card as u8;
            }
        });
        self.set_count(cards.len());
        self.list.update(|list| list.top = 0);
        self.scroll();
    }

    pub fn card(&self, row: usize) -> Object {
        self.cards.get()[usize::from(self.order.get()[row])]
    }

    /// Put the rows of the list where they belong, and hide those that do not fit.
    fn scroll(&self) {
        let List { first, y, size, visible, top, .. } = self.list.get();
        for row in first..self.count().max(first) {
            let place = (row - first).checked_sub(top).filter(|&place| place < visible);
            let card = self.card(row);
            card.show(place.is_some());
            if let Some(place) = place {
                card.set_y(y + place as i32 * size.step());
            }
        }
    }

    /// Whether not all of them can be seen at once.
    pub fn is_long(&self) -> bool {
        let list = self.list.get();
        self.count() > list.first + list.visible
    }

    /// The dial is on this one, or on none.
    pub fn mark(&self, row: Option<usize>) {
        let marked = row.map(|row| self.card(row));
        for card in self.cards.get() {
            card.set_state_of_all(DIAL, card.exists() && marked == Some(card));
        }
        self.is_marked.store(row.is_some(), Relaxed);
        let mut list = self.list.get();
        if let Some(row) = row.and_then(|row| row.checked_sub(list.first)).filter(|_| self.is_long()) {
            let top = list.top.clamp((row + 1).saturating_sub(list.visible), row);
            if top != list.top {
                list.top = top;
                self.list.set(list);
                self.scroll();
            }
        }
    }

    /// The dial goes through the options of the current row.
    pub fn is_stepping(&self) -> bool {
        let card = usize::from(self.order.get()[self.current()]);
        let entries = self.entries.lock().unwrap();
        entries.iter().any(|entry| entry.row == card && matches!(entry.value, Value::Stepper(value) if value.is_open()))
    }

    pub fn freeze(&self, frozen: bool) {
        self.is_frozen.store(frozen, Relaxed);
    }

    pub fn is_marked(&self) -> bool {
        self.is_marked.load(Relaxed)
    }

    pub fn mark_current(&self) {
        self.mark(Some(self.current()));
    }

    /// The next one that can be selected.
    pub fn turn(&self, key: u8) {
        if self.is_frozen.load(Relaxed) {
            return;
        }
        let count = self.count();
        let step = match u32::from(key) {
            ffi::DIAL_KEY_UP => 1,
            ffi::DIAL_KEY_DOWN => count - 1,
            _ => return,
        };
        let next = (1..=count).map(|steps| (self.current() + steps * step) % count).find(|&row| self.can_select(row));
        if let Some(next) = next {
            self.set_current(next);
        }
    }

    pub fn current(&self) -> usize {
        self.current.load(Relaxed) as _
    }

    pub fn set_current(&self, row: usize) {
        self.current.store(row as _, Relaxed);
    }

    pub fn count(&self) -> usize {
        self.count.load(Relaxed) as _
    }

    pub fn set_count(&self, count: usize) {
        self.count.store(count as _, Relaxed);
    }

    pub fn can_select(&self, row: usize) -> bool {
        self.card(row).has_flag(SELECTABLE)
    }

    /// Whether the dial stops there.
    pub fn allow(&self, row: usize, allowed: bool) {
        if allowed {
            self.card(row).add_flag(SELECTABLE);
        } else {
            self.card(row).clear_flag(SELECTABLE);
        }
    }

    /// Whether it can be used now. If not, it is dim, and the dial does not stop there.
    pub fn enable(&self, row: usize, enabled: bool) {
        self.allow(row, enabled);
        self.card(row).set_state_of_all(OFF, !enabled);
    }

    /// A row with only a text.
    pub fn text(&self, row: usize, text: impl Text) -> Object {
        let size = self.list.get().size;
        let label = card_text(self.cards.get()[row], text, size.font(), look::WHITE);
        label.align(ffi::LV_ALIGN_LEFT_MID as _, size.padding, 0);
        self.remember(row, label, Value::Text(Object::NONE));
        label
    }

    /// A row with a name and something about it, where others have their options.
    pub fn text_with_value(&self, row: usize, name: impl Text, value: impl Text) -> Object {
        self.text(row, name);
        let label = card_text(self.cards.get()[row], value, self.list.get().size.bold(), look::LIGHT);
        if let Some(entry) = self.entries.lock().unwrap().last_mut() {
            entry.value = Value::Text(label);
        }
        label
    }

    /// The same, with the value at the right end.
    pub fn text_at_end(&self, row: usize, name: impl Text, value: impl Text) -> Object {
        let label = self.text_with_value(row, name, value);
        label.align(ffi::LV_ALIGN_RIGHT_MID as _, -self.list.get().size.padding, 0);
        if let Some(entry) = self.entries.lock().unwrap().last_mut() {
            entry.value = Value::End(label);
        }
        label
    }

    /// The last one.
    pub fn back(&self, row: usize) {
        self.text(row, tr("Back"));
    }

    fn remember(&self, row: usize, name: Object, value: Value) {
        self.entries.lock().unwrap().push(Entry { row, name, value, is_on_tile: false });
    }

    /// Give each value its place, after all texts are there: as far to the left as
    /// the longest name lets them, and below each other.
    pub fn lay_out(&self) {
        let list = self.list.get();
        let size = list.size;
        let entries = self.entries.lock().unwrap();
        let has_value = |entry: &&Entry| match entry.value {
            Value::Text(label) => label.exists(),
            Value::End(_) | Value::Stepper(_) => false,
            _ => !entry.is_on_tile,
        };
        let longest =
            entries.iter().filter(has_value).map(|entry| entry.name.text_width_in(size.font())).max().unwrap_or(0);
        let x = size.padding + size.name.max(longest + px(36));
        for entry in entries.iter().filter(|entry| !entry.is_on_tile) {
            let room = list.width - x - size.padding;
            match entry.value {
                Value::Text(label) => label.align(ffi::LV_ALIGN_LEFT_MID as _, x, 0),
                Value::Choice(choice) => choice.lay_out(x, room, size),
                Value::Slider(slider) => slider.lay_out(x, room, size),
                Value::End(_) | Value::Stepper(_) => {}
            }
        }
    }

    /// The settings on the page, for its summary: those that can be used, with
    /// what they are set to.
    pub fn summary(&self) -> Summary {
        let entries = self.entries.lock().unwrap();
        let usable = entries.iter().filter(|entry| !self.cards.get()[entry.row].has_state(OFF));
        let all = usable.filter_map(|Entry { name, value, .. }| {
            let value = match value {
                Value::Text(label) | Value::End(label) if label.exists() => label.text(),
                Value::Text(_) | Value::End(_) => return None,
                Value::Choice(choice) => choice.text(),
                Value::Slider(slider) => slider.text(),
                Value::Stepper(stepper) => stepper.text(),
            };
            Some((name.text(), value)).filter(|(_, value)| !value.is_empty())
        });
        all.take(5).collect()
    }
}

// ----------------------------------------------------------- what a row can have

const MOST_OPTIONS: usize = 6;

/// A setting with a few options next to each other. The chosen one is underlined.
pub struct Choice {
    options: Shared<[Object; MOST_OPTIONS]>,
    count: AtomicI32,
    current: AtomicI32,
}

impl Choice {
    pub const fn new() -> Self {
        Self {
            options: Shared::new([Object::NONE; MOST_OPTIONS]),
            count: AtomicI32::new(0),
            current: AtomicI32::new(0),
        }
    }

    /// The first option is chosen.
    pub fn create(&'static self, rows: &'static Rows, name: impl Text, options: &[impl Text + Copy], row: usize) {
        let size = rows.list.get().size;
        rows.text(row, name);
        let card = rows.cards.get()[row];
        let mut all = [Object::NONE; MOST_OPTIONS];
        for (place, option) in all.iter_mut().zip(options) {
            *place = option_text(
                card,
                *option,
                size.font(),
                if size.is_small { &style::CHOSEN_SMALL } else { &style::CHOSEN },
            );
        }
        self.options.set(all);
        self.count.store(options.len() as _, Relaxed);
        if let Some(entry) = rows.entries.lock().unwrap().last_mut() {
            entry.value = Value::Choice(self);
        }
        self.select(0);
    }

    /// On a tile, with the name over the options.
    #[cfg(not(feature = "goggle"))]
    pub fn create_on_tile(&'static self, rows: &'static Rows, name: &str, options: &[&str], row: usize) {
        self.create(rows, name, options, row);
        let (padding, gap) = (px(28), px(33));
        if let Some(entry) = rows.entries.lock().unwrap().last_mut() {
            entry.is_on_tile = true;
            entry.name.set_font(look::small());
            entry.name.set_text_color(look::LIGHT);
            entry.name.align(ffi::LV_ALIGN_TOP_LEFT as _, padding, px(14));
        }
        let mut x = padding;
        for (_, option) in self.all() {
            option.align(ffi::LV_ALIGN_TOP_LEFT as _, x, px(53));
            x += option.text_width_in(look::row_bold()) + gap;
        }
    }

    fn all(&self) -> impl Iterator<Item = (i32, Object)> {
        (0..self.count.load(Relaxed)).zip(self.options.get())
    }

    /// In the columns that all rows have. If a language is too long for them, in
    /// wider ones or just next to each other.
    fn lay_out(&self, x: i32, room: i32, size: Size) {
        let gap = px(if size.is_small { 20 } else { 28 });
        let widths: Vec<_> = self.all().map(|(_, option)| option.text_width_in(size.bold())).collect();
        let count = widths.len() as i32;
        let widest = widths.iter().copied().max().unwrap_or(0) + gap;
        let equal = [size.column, room / count.max(1)]
            .into_iter()
            .find(|&column| widest <= column && column * (count - 1) + widths.last().copied().unwrap_or(0) <= room);
        let total: i32 = widths.iter().sum();
        let gap = gap.min((room - total) / (count - 1).max(1));
        let mut next = x;
        for ((i, option), width) in self.all().zip(widths) {
            // The padding under the text and the line are not part of the height that
            // centers it.
            let down = px(4);
            option.align(ffi::LV_ALIGN_LEFT_MID as _, equal.map_or(next, |column| x + i * column), down);
            next += width + gap;
        }
    }

    /// Nothing changes if there is no such option.
    pub fn select(&self, chosen: i32) {
        for (i, option) in self.all() {
            option.set_state(CHOSEN, i == chosen);
            if i == chosen {
                self.current.store(chosen, Relaxed);
            }
        }
    }

    pub fn selected(&self) -> i32 {
        self.current.load(Relaxed)
    }

    /// The next option, and after the last one the first. Returns which it is.
    pub fn select_next(&self) -> i32 {
        let next = self.selected() + 1;
        self.select(if next < self.count.load(Relaxed) { next } else { 0 });
        self.selected()
    }

    pub fn text(&self) -> String {
        self.options.get()[self.selected() as usize].text()
    }
}

/// One of several options. It is centered with the line under it, so all of them
/// have that line, and only the chosen one shows it.
pub fn option_text(card: Object, text: impl Text, font: Font, chosen: &'static Style) -> Object {
    let label = card_text(card, text, font, look::LIGHT);
    label.set_padding_bottom(px(8));
    label.add_style(chosen, CHOSEN);
    label.add_style(&style::CHOSEN_DIAL, CHOSEN | DIAL);
    label.add_style(&style::CHOSEN_OFF, CHOSEN | OFF);
    label
}

/// What the dial changes now.
fn in_brackets(text: &str, is_active: bool) -> String {
    if is_active {
        format!("<  {text}  >")
    } else {
        text.to_owned()
    }
}

/// A number that the dial changes: a line, and the value after it.
pub struct Slider {
    slider: Shared<Object>,
    value: Shared<Object>,
    is_active: AtomicBool,
    /// Without the brackets.
    text: Mutex<String>,
}

impl Slider {
    pub const fn new() -> Self {
        Self {
            slider: Shared::new(Object::NONE),
            value: Shared::new(Object::NONE),
            is_active: AtomicBool::new(false),
            text: Mutex::new(String::new()),
        }
    }

    /// For values from 0 to `most`.
    pub fn create(&'static self, rows: &'static Rows, name: impl Text, most: i32, value: i32, row: usize) {
        rows.text(row, name);
        let card = rows.cards.get()[row];
        let slider = card.slider();
        slider.remove_all_styles();
        for (style, part) in [
            (&style::LINE, MAIN),
            (&style::LINE_DIAL, MAIN | DIAL),
            (&style::LINE_OFF, MAIN | OFF),
            (&style::FILLING, INDICATOR),
            (&style::FILLING_DIAL, INDICATOR | DIAL),
            (&style::FILLING_OFF, INDICATOR | OFF),
            (&style::KNOB, KNOB),
            (&style::KNOB_DIAL, KNOB | DIAL),
            (&style::KNOB_OFF, KNOB | OFF),
        ] {
            slider.add_style(style, part);
        }
        slider.set_slider_range(0, most);
        self.slider.set(slider);
        self.value.set(card_text(card, "", rows.list.get().size.bold(), look::WHITE));
        if let Some(entry) = rows.entries.lock().unwrap().last_mut() {
            entry.value = Value::Slider(self);
        }
        self.set(value);
    }

    fn lay_out(&self, x: i32, room: i32, size: Size) {
        let line = size.line.min(room - px(if size.is_small { 130 } else { 260 }));
        self.slider.get().set_size(line, px(8));
        self.slider.get().align(ffi::LV_ALIGN_LEFT_MID as _, x, 0);
        self.value.get().align(ffi::LV_ALIGN_LEFT_MID as _, x + line + px(if size.is_small { 24 } else { 40 }), 0);
    }

    /// Both the line and the number.
    pub fn set(&self, value: i32) {
        self.slider.get().set_slider_value(value);
        self.set_text(&value.to_string());
    }

    /// Something else than the number.
    pub fn set_text(&self, text: &str) {
        text.clone_into(&mut self.text.lock().unwrap());
        self.show_text();
    }

    fn show_text(&self) {
        self.value.get().say(&in_brackets(&self.text.lock().unwrap(), self.is_active.load(Relaxed)));
    }

    pub fn text(&self) -> String {
        self.text.lock().unwrap().clone()
    }

    pub fn value(&self) -> i32 {
        self.slider.get().slider_value()
    }

    pub fn set_range(&self, least: i32, most: i32) {
        self.slider.get().set_slider_range(least, most);
    }

    /// Whether the dial changes it now.
    pub fn set_active(&self, active: bool) {
        self.is_active.store(active, Relaxed);
        self.show_text();
    }
}

/// One of many options, of which only the chosen one can be seen. The dial goes
/// through them after a press.
pub struct Stepper {
    value: Shared<Object>,
    options: Mutex<Vec<String>>,
    selected: AtomicI32,
    /// What was selected before.
    before: Shared<Option<i32>>,
}

impl Stepper {
    pub const fn new() -> Self {
        Self {
            value: Shared::new(Object::NONE),
            options: Mutex::new(Vec::new()),
            selected: AtomicI32::new(0),
            before: Shared::new(None),
        }
    }

    /// With its value at the right end of a row.
    pub fn create(&'static self, rows: &'static Rows, name: impl Text, row: usize) {
        rows.text(row, name);
        let size = rows.list.get().size;
        let value = card_text(rows.cards.get()[row], "", size.bold(), look::LIGHT);
        value.align(ffi::LV_ALIGN_RIGHT_MID as _, -size.padding, 0);
        self.value.set(value);
        if let Some(entry) = rows.entries.lock().unwrap().last_mut() {
            entry.value = Value::Stepper(self);
        }
    }

    /// The text of it. Another option replaces it.
    pub fn label(&self) -> Object {
        self.value.get()
    }

    /// The same one stays selected, or the last one if there is no such any more.
    pub fn set_options(&self, options: Vec<String>) {
        *self.options.lock().unwrap() = options;
        self.select(self.selected());
    }

    /// The last one if there is no such.
    pub fn select(&self, option: usize) {
        let last = self.options.lock().unwrap().len().saturating_sub(1);
        self.selected.store(option.min(last) as _, Relaxed);
        self.show();
    }

    pub fn selected(&self) -> usize {
        self.selected.load(Relaxed) as _
    }

    pub fn text(&self) -> String {
        self.options.lock().unwrap().get(self.selected()).cloned().unwrap_or_default()
    }

    fn show(&self) {
        self.value.get().say(&in_brackets(&self.text(), self.is_open()));
    }

    pub fn is_open(&self) -> bool {
        self.before.get().is_some()
    }

    pub fn open(&self) {
        self.before.set(Some(self.selected() as _));
        self.show();
    }

    /// The dial goes through the options, and stops at both ends.
    pub fn turn(&self, key: u8) {
        self.select((self.selected() as i32 - app::step(key)).max(0) as _);
    }

    /// Returns whether another one is selected than before.
    pub fn accept(&self) -> bool {
        let before = self.before.get();
        self.before.set(None);
        self.show();
        before.is_some_and(|before| before as usize != self.selected())
    }

    /// Back to what was selected before.
    pub fn cancel(&self) {
        if let Some(before) = self.before.get() {
            self.before.set(None);
            self.select(before as _);
        }
    }
}
