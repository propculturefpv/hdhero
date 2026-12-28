//! What the pages are made of.
//!
//! A page is a grid with one row for each setting. Column 0 is empty, and the
//! texts start in column 1.

use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

use super::look::{self, Font};
use super::style;
use crate::ffi;
use crate::language::tr;
use crate::lvgl::{rgb, Cells, Grid, Object, Text, CENTER, DISABLED, END, INDICATOR, KNOB, LAST, PRESSED, SELECTABLE};
use crate::lvgl::{MAIN, START, STRETCH};
use crate::shared::Shared;

/// Of a grey background that was there for older versions of the menu.
const INVISIBLE: u8 = 0;

extern "C" {
    static img_arrow1: ffi::lv_img_dsc_t;
}

/// The bars that show which row the dial is on, and which row that is. The C
/// side knows it as `panel_arr_t`.
#[repr(C)]
pub struct Rows {
    bars: Shared<[Object; ffi::MAX_PANELS as usize]>,
    current: AtomicI32,
    count: AtomicI32,
}

impl Rows {
    /// With this many rows that the dial can go to. The last of them goes back.
    pub const fn new(count: i32) -> Self {
        Self {
            bars: Shared::new([Object::NONE; ffi::MAX_PANELS as usize]),
            current: AtomicI32::new(0),
            count: AtomicI32::new(count),
        }
    }

    /// Before the texts, as the bars are behind them.
    pub fn create(&self, parent: Object) {
        self.bars.set(std::array::from_fn(|row| {
            let bar = parent.panel();
            bar.never_scroll();
            bar.show(false);
            bar.add_flag(SELECTABLE);
            bar.add_style(&style::SELECTED, MAIN);
            bar.place((STRETCH, STRETCH), Cells(0, 6), Cells(row as _, 1));
            bar
        }));
    }

    /// Show the bar of this row only, or none at all.
    pub fn mark(&self, row: Option<usize>) {
        let bars = self.bars.get();
        for bar in bars {
            bar.show(false);
        }
        if let Some(bar) = row.and_then(|row| bars.get(row)) {
            bar.show(true);
            // For the pages that are longer than the display.
            bar.scroll_all_to_view();
        }
    }

    /// Each gets what the other has.
    pub fn exchange(&self, other: &Self) {
        let bars = self.bars.get();
        self.bars.set(other.bars.get());
        other.bars.set(bars);
        for (mine, others) in [(&self.current, &other.current), (&self.count, &other.count)] {
            others.store(mine.swap(others.load(Relaxed), Relaxed), Relaxed);
        }
    }

    /// The one that the dial is on.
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

    /// Whether the dial stops at this row.
    pub fn allow(&self, row: usize, allowed: bool) {
        if allowed {
            self.bar(row).add_flag(SELECTABLE);
        } else {
            self.bar(row).clear_flag(SELECTABLE);
        }
    }

    pub fn bar(&self, row: usize) -> Object {
        self.bars.get()[row]
    }
}

pub fn label(parent: Object, text: impl Text, column: u32, row: u32, columns: u32) -> Object {
    let label = plain_label(parent, text, look::text_font());
    label.set_padding_top(look::TEXT_PADDING);
    let (width, height) = look::label(columns as _);
    label.set_size(width, height);
    label.allow_colors(true);
    text_colors(label);
    label.place((START, CENTER), Cells(column, columns), Cells(row, 1));
    label
}

/// A smaller text that does not turn grey.
pub fn info(parent: Object, text: impl Text, column: u32, row: u32, columns: u32) -> Object {
    let label = plain_label(parent, text, look::info_font());
    label.set_padding_top(look::TEXT_PADDING);
    let (width, height) = look::info(columns as _);
    label.set_size(width, height);
    label.allow_colors(true);
    label.place((START, CENTER), Cells(column, columns), Cells(row, 1));
    label
}

/// For the pages that need more rows than usual.
pub fn compact_label(parent: Object, text: impl Text, cells: (Cells, u32), height: i32, font: Font) -> Object {
    let (columns, row) = cells;
    let label = plain_label(parent, text, font);
    label.set_padding_top((height - i32::from(font.line_height)) >> 1);
    label.set_size(look::compact_label_width(columns.1 as _), height);
    label.allow_colors(true);
    label.set_text_color_of(look::TEXT_DISABLED, DISABLED);
    label.place((START, CENTER), columns, Cells(row, 1));
    label
}

/// Without a size and a place. It scrolls if it is too long.
fn plain_label(parent: Object, text: impl Text, font: Font) -> Object {
    let label = parent.label();
    label.set_text(text);
    label.set_font(font);
    label.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    label.set_long_mode(ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);
    label
}

fn text_colors(object: Object) {
    object.set_text_color(look::TEXT);
    object.set_text_color_of(look::TEXT_DISABLED, DISABLED);
}

/// An empty page with its title, and the part of it for the content.
pub fn page(menu: Object, name: &str) -> (Object, Object) {
    let (width, height) = look::PAGE;
    let page = menu.menu_page(None);
    page.never_scroll();
    page.set_size(width, height);
    page.add_style(&style::PAGE, MAIN);

    let section = page.menu_section();
    section.add_style(&style::SECTION, MAIN);
    section.set_size(width, height);
    title(section, tr(&format!("{name}:")));
    (page, section)
}

/// The grid of a page, with the bars that mark its rows.
pub fn content(section: Object, grid: &'static Grid, rows: &Rows) -> Object {
    let content = section.panel();
    content.set_size(look::PAGE.0, look::PAGE.1);
    content.set_position(0, 0);
    content.never_scroll();
    content.add_style(&style::CONTENT, MAIN);
    content.set_grid(grid);
    rows.create(content);
    content
}

/// What a page without a grid has to say.
pub fn description(section: Object, text: impl Text) {
    let label = section.menu_entry().label();
    label.set_text(text);
    label.set_font(look::text_font());
    label.set_text_color(look::TEXT);
    label.set_padding_top(look::TEXT_PADDING);
    label.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
}

/// The last row of a page that can be selected.
pub fn back(content: Object, row: usize) -> Object {
    label(content, &format!("< {}", tr("Back")), 1, row as _, 1)
}

/// A small text under the rows.
pub fn note(content: Object, text: impl Text, row: usize) -> Object {
    let note = content.label();
    note.set_text(text);
    note.set_font(look::note_font());
    note.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    note.set_text_color(look::TEXT);
    note.set_padding_top(look::TEXT_PADDING);
    note.set_long_mode(ffi::LV_LABEL_LONG_WRAP);
    note.place((START, START), Cells(1, 4), Cells(row as _, 2));
    note
}

/// The first line of a page, above the grid.
pub fn title(section: Object, text: &str) -> Object {
    let entry = section.menu_entry();
    let label = entry.label();
    label.set_text(text);
    label.set_font(look::text_font());
    label.set_text_color(look::TEXT);
    label.set_long_mode(ffi::LV_LABEL_LONG_SCROLL_CIRCULAR);
    entry
}

/// In the middle of the screen, over the menu.
pub fn message_box(title: impl Text, text: impl Text) -> Object {
    let message = Object::screen().message_box(title, text);
    message.set_width(look::MESSAGE_BOX_WIDTH);
    message.center(0, 0);
    message.set_background(look::DARK_PANEL);
    message.message_title().set_text_color(crate::lvgl::rgb(0, 0xff, 0));
    message.message_text().set_text_color(look::TEXT);
    message.set_border(3, look::ACCENT);
    message
}

/// A text that looks like the options of `Choice`.
pub fn button(parent: Object, text: impl Text, column: u32, row: u32) {
    let button = parent.button();
    let label = button.label();
    label.set_text(text);
    label.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    button_look(button, look::text_font());
    button.set_background_of(look::TEXT_DISABLED, DISABLED);
    button.set_padding_top(0);
    let (width, height) = look::BUTTON_SIZE;
    button.set_size(width, height);
    button.place((START, CENTER), Cells(column, 1), Cells(row, 1));
}

/// Only the text can be seen.
fn button_look(button: Object, font: Font) {
    button.set_font(font);
    button.align_text(ffi::LV_TEXT_ALIGN_LEFT);
    button.set_background(look::DARK_PANEL);
    button.set_background_opacity(INVISIBLE);
    button.set_shadow_width(0);
}

/// How a dropdown differs from another.
pub struct Dropdown {
    pub columns: Cells,
    pub row: u32,
    pub size: (i32, i32),
    pub padding_top: i32,
    /// `START`, `CENTER` ...
    pub align: u32,
    pub font: Font,
}

/// One option on each line.
pub fn dropdown(parent: Object, options: impl Text, look: &Dropdown) -> Object {
    let dropdown = parent.dropdown();
    dropdown.set_options(options);
    dropdown.set_font(look.font);
    dropdown.set_shadow_width(0);
    dropdown.set_padding_top(look.padding_top);
    dropdown.set_size(look.size.0, look.size.1);
    dropdown.set_text_color_of(look::TEXT_DISABLED, DISABLED);
    if look::IS_SMALL {
        dropdown.set_background(look::DROPDOWN);
        dropdown.set_border_color(look::DROPDOWN);
    }
    dropdown.place((look.align, CENTER), look.columns, Cells(look.row, 1));
    dropdown
}

/// Let the pilot choose one of the options.
pub fn open(dropdown: Object) {
    dropdown.open();
    let list = dropdown.option_list();
    list.add_style(&style::DROPDOWN, MAIN);
    let selected = ffi::LV_PART_SELECTED | ffi::LV_STATE_CHECKED;
    list.set_text_color_of(rgb(0, 0, 0), selected);
    if look::IS_SMALL {
        list.set_background_of(look::TEXT, selected);
        list.set_background_of(rgb(0, 0, 0), ffi::LV_PART_SCROLLBAR);
    }
}

/// A number that the dial changes: name, line and value. The C side knows it as
/// `slider_group_t`.
#[repr(C)]
pub struct Slider {
    slider: Shared<Object>,
    name: Shared<Object>,
    value: Shared<Object>,
}

impl Slider {
    pub const fn new() -> Self {
        Self { slider: Shared::new(Object::NONE), name: Shared::new(Object::NONE), value: Shared::new(Object::NONE) }
    }

    /// For values from 0 to `most`.
    pub fn create(&self, parent: Object, name: impl Text, most: i32, value: i32, row: u32) {
        let font = look::text_font();
        let title = plain_label(parent, name, font);
        title.set_padding_top(look::TEXT_PADDING);
        let (width, height) = look::label(1);
        title.set_size(width, height);
        title.place((START, CENTER), Cells(1, 2), Cells(row, 1));
        text_colors(title);

        let slider = Self::line(parent, |slider| slider.add_style(&style::SLIDER_KNOB, KNOB));
        slider.set_size(look::SLIDER_LINE.0, look::SLIDER_LINE.1);
        slider.set_slider_range(0, most);
        slider.set_slider_value(value);
        slider.place((STRETCH, CENTER), Cells(3, 2), Cells(row, 1));

        let number = plain_label(parent, &value.to_string(), font);
        number.align_text(ffi::LV_TEXT_ALIGN_CENTER);
        number.set_padding_top(look::TEXT_PADDING);
        number.set_size(look::SLIDER_VALUE.0, look::SLIDER_VALUE.1);
        number.place((START, CENTER), Cells(5, 1), Cells(row, 1));
        text_colors(number);
        self.slider.set(slider);
        self.name.set(title);
        self.value.set(number);
    }

    pub fn create_compact(&self, parent: Object, name: impl Text, most: i32, value: i32, row: u32, font: Font) {
        let padding = i32::from(font.line_height) >> 1;
        let title = plain_label(parent, name, font);
        title.set_padding_top(padding);
        title.set_size(look::COMPACT_SLIDER_NAME.0, look::COMPACT_SLIDER_NAME.1);
        title.place((START, CENTER), Cells(1, 1), Cells(row, 1));
        title.set_text_color_of(look::TEXT_DISABLED, DISABLED);

        let slider = Self::line(parent, |slider| {
            slider.set_background_opacity_of(255, KNOB);
            slider.set_padding_of(10, 2, KNOB);
        });
        slider.set_size(0, 2);
        slider.set_slider_range(0, most);
        slider.set_slider_value(value);
        slider.place((STRETCH, CENTER), Cells(2, 2), Cells(row, 1));

        let number = plain_label(parent, &value.to_string(), font);
        number.set_padding_top(padding);
        number.set_size(look::COMPACT_SLIDER_VALUE.0, look::COMPACT_SLIDER_VALUE.1);
        number.place((START, CENTER), Cells(4, 1), Cells(row, 1));
        number.set_text_color_of(look::TEXT_DISABLED, DISABLED);
        self.slider.set(slider);
        self.name.set(title);
        self.value.set(number);
    }

    fn line(parent: Object, make_knob: impl FnOnce(Object)) -> Object {
        let slider = parent.slider();
        slider.remove_all_styles();
        slider.add_style(&style::SLIDER, MAIN);
        slider.set_background_of(look::TEXT_DISABLED, MAIN | DISABLED);
        slider.add_style(&style::SLIDER_FILLING, INDICATOR);
        slider.set_background_of(look::TEXT_DISABLED, INDICATOR | DISABLED);
        slider.add_style(&style::SLIDER_PRESSED, INDICATOR | PRESSED);
        make_knob(slider);
        slider.set_background_of(look::TEXT_DISABLED, KNOB | DISABLED);
        slider.add_style(&style::SLIDER_PRESSED, KNOB | PRESSED);
        slider
    }

    /// With a longer line, for the pages with narrow columns.
    pub fn move_to_column(&self, column: u32, row: u32) {
        let rows = Cells(row, 1);
        self.name.get().place((START, CENTER), Cells(column, 1), rows);
        self.slider.get().place((STRETCH, CENTER), Cells(column + 1, 3), rows);
        self.value.get().place((START, CENTER), Cells(column + 4, 1), rows);
    }

    /// Both the line and the number.
    pub fn set(&self, value: i32) {
        self.slider.get().set_slider_value(value);
        self.set_text(&value.to_string());
    }

    /// Something else than the number.
    pub fn set_text(&self, text: impl Text) {
        self.value.get().set_text(text);
    }

    pub fn value(&self) -> i32 {
        self.slider.get().slider_value()
    }

    pub fn set_range(&self, least: i32, most: i32) {
        self.slider.get().set_slider_range(least, most);
    }

    /// Whether the dial changes it now.
    pub fn set_active(&self, active: bool) {
        if active {
            self.slider.get().add_style(&style::SLIDER_ACTIVE, MAIN);
        } else {
            self.slider.get().remove_style(&style::SLIDER_ACTIVE, MAIN);
        }
    }

    fn parts(&self) -> [Object; 3] {
        [self.slider.get(), self.name.get(), self.value.get()]
    }

    pub fn show(&self, visible: bool) {
        for part in self.parts() {
            part.show(visible);
        }
    }

    pub fn enable(&self, enabled: bool) {
        for part in self.parts() {
            part.enable(enabled);
        }
    }
}

/// One of a few options, with an arrow in front of it.
#[derive(Clone, Copy)]
#[repr(C)]
struct ChoiceOption {
    container: Object,
    arrow: Object,
    button: Object,
    label: Object,
}

const MOST_OPTIONS: usize = 6;

/// A setting with a few options next to each other. The C side knows it as
/// `btn_group_t`.
#[repr(C)]
pub struct Choice {
    options: Shared<[ChoiceOption; MOST_OPTIONS]>,
    count: AtomicI32,
    current: AtomicI32,
    name: Shared<Object>,
}

/// Room for the arrow, and the text.
static OPTION: Grid = Grid { columns: &[40, 150, LAST], rows: &[60, LAST] };

impl ChoiceOption {
    const NONE: Self = Self { container: Object::NONE, arrow: Object::NONE, button: Object::NONE, label: Object::NONE };

    fn new(parent: Object, text: impl Text, column: u32, row: u32) -> Self {
        let option = Self::start(parent, look::OPTION, column, row, |_| ());
        option.label.set_text(text);
        button_look(option.button, look::text_font());
        option.button.set_padding_top(look::TEXT_PADDING);
        let (width, height) = look::OPTION_TEXT;
        option.finish(width, height);
        option.label.set_text_color(look::TEXT);
        if look::IS_SMALL {
            option.arrow.move_y(-10);
            option.button.move_y(-10);
        }
        option
    }

    fn compact(parent: Object, text: impl Text, cell: (u32, u32), look: &CompactChoice) -> Self {
        let size = (look::COMPACT_OPTION_WIDTH, look.height);
        let option = Self::start(parent, size, cell.0, cell.1, |arrow| {
            arrow.set_image_zoom((look.arrow_percent * 256 / 100) as _);
            arrow.set_padding_top(0);
            arrow.set_padding_bottom(look.height >> 1);
        });
        option.label.set_text(text);
        button_look(option.button, look.font);
        option.button.set_padding_top(0);
        option.button.set_padding_bottom(0);
        option.finish(look::COMPACT_OPTION_TEXT_WIDTH, look.height);
        option
    }

    fn start(parent: Object, size: (i32, i32), column: u32, row: u32, change_arrow: impl FnOnce(Object)) -> Self {
        let container = parent.panel();
        container.set_size(size.0, size.1);
        container.set_position(0, 0);
        container.never_scroll();
        container.add_style(&style::CONTENT, MAIN);
        container.set_background_opacity(INVISIBLE);
        container.set_grid(&OPTION);
        container.place((START, CENTER), Cells(column, 1), Cells(row, 1));

        let arrow = container.image();
        // SAFETY: never written to.
        arrow.set_image(unsafe { &img_arrow1 });
        change_arrow(arrow);
        arrow.show(false);
        arrow.place((END, CENTER), Cells(0, 1), Cells(0, 1));

        let button = container.button();
        Self { container, arrow, button, label: button.label() }
    }

    fn finish(&self, width: i32, height: i32) {
        self.label.align_text(ffi::LV_TEXT_ALIGN_LEFT);
        self.label.set_text_color_of(look::TEXT_DISABLED, DISABLED);
        self.button.set_size(width, height);
        self.button.place((START, CENTER), Cells(1, 1), Cells(0, 1));
        self.container.set_column_gap(0);
    }
}

/// For the pages that need more rows than usual.
pub struct CompactChoice {
    pub height: i32,
    /// Of the full size of the arrow.
    pub arrow_percent: i32,
    pub font: Font,
}

impl Choice {
    pub const fn new() -> Self {
        Self {
            options: Shared::new([ChoiceOption::NONE; MOST_OPTIONS]),
            count: AtomicI32::new(0),
            current: AtomicI32::new(0),
            name: Shared::new(Object::NONE),
        }
    }

    /// With up to four options, all in one row. The first one is selected.
    pub fn create(&self, parent: Object, name: impl Text, options: &[impl Text + Copy], row: u32) {
        self.add_name(parent, name, row);
        let options = options.iter().zip(2..).map(|(text, column)| ChoiceOption::new(parent, *text, column, row));
        self.set_options(options);
    }

    /// With up to six options, three of them in a row.
    pub fn create_in_two_rows(&self, parent: Object, name: impl Text, options: &[impl Text + Copy], row: u32) {
        self.add_name(parent, name, row);
        // Unlike in `create`, `show` and `enable` leave the name as it is.
        self.name.set(Object::NONE);
        let options = options.iter().zip(0..);
        self.set_options(options.map(|(text, i)| ChoiceOption::new(parent, *text, 2 + i % 3, row + i / 3)));
    }

    /// With up to three options.
    pub fn create_compact(
        &self,
        parent: Object,
        name: impl Text,
        options: &[impl Text + Copy],
        row: u32,
        look: &CompactChoice,
    ) {
        let label = plain_label(parent, name, look.font);
        label.set_padding_top(10);
        label.set_size(look::COMPACT_BUTTON_WIDTH, look.height);
        label.place((START, CENTER), Cells(1, 1), Cells(row, 1));
        let options = options.iter().zip(2..);
        self.set_options(options.map(|(text, column)| ChoiceOption::compact(parent, *text, (column, row), look)));
    }

    fn add_name(&self, parent: Object, name: impl Text, row: u32) {
        let label = plain_label(parent, name, look::text_font());
        label.set_padding_top(look::TEXT_PADDING);
        let (width, height) = look::label(1);
        label.set_size(width, height);
        label.place((START, CENTER), Cells(1, 2), Cells(row, 1));
        text_colors(label);
        self.name.set(label);
    }

    fn set_options(&self, options: impl Iterator<Item = ChoiceOption>) {
        let mut all = [ChoiceOption::NONE; MOST_OPTIONS];
        let mut count = 0;
        for (place, option) in all.iter_mut().zip(options) {
            *place = option;
            count += 1;
        }
        self.options.set(all);
        self.count.store(count, Relaxed);
        self.select(0);
    }

    /// Not next to the name but from this column on, all in one row.
    pub fn move_to_column(&self, column: u32, row: u32) {
        for (i, option) in self.all() {
            option.container.place((START, CENTER), Cells(column + i as u32, 1), Cells(row, 1));
        }
    }

    /// Some room after a long name.
    pub fn move_right(&self, distance: i32) {
        for (_, option) in self.all() {
            option.container.move_x(distance);
        }
    }

    fn all(&self) -> impl Iterator<Item = (i32, ChoiceOption)> {
        (0..self.count.load(Relaxed)).zip(self.options.get())
    }

    /// Nothing is marked if there is no such option.
    pub fn select(&self, option: i32) {
        for (i, ChoiceOption { arrow, .. }) in self.all() {
            arrow.show(i == option);
            if i == option {
                self.current.store(option, Relaxed);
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

    pub fn show(&self, visible: bool) {
        for (i, ChoiceOption { arrow, label, .. }) in self.all() {
            label.show(visible);
            if i == self.selected() {
                arrow.show(visible);
            }
        }
        self.name.get().show(visible);
    }

    pub fn enable(&self, enabled: bool) {
        for (i, ChoiceOption { arrow, label, .. }) in self.all() {
            label.enable(enabled);
            if i == self.selected() {
                arrow.show(enabled);
            }
        }
        self.name.get().enable(enabled);
    }
}
