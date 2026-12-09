//! Shared panel components of the redesign : the
//! continuous list, the screen header, keycaps and chips, the action sheet,
//! the confirmation and the name editor. They draw what they are given and
//! hold no instrument state, so the later Patch, Perf and Sample roots build
//! on the same pieces.
use super::overlay::{ActionSheet, Confirm, NameEditor};
use super::*;

/// The list well between the header (with its path row) and the status bar.
pub(super) const LIST_TOP: i32 = 76;
pub(super) const LIST_BOTTOM: i32 = 424;
/// Rows are 40 pixels; the focused row grows and shows a second line.
pub(super) const ROW: i32 = 40;
const FOCUSED_ROW: i32 = 62;
/// Rows fully visible with one expanded row .
pub(super) const VISIBLE_ROWS: usize = 8;

/// Focus and view of a continuous list. Turning moves focus by row and
/// never selects; the view moves only when focus would leave it (3.5.1).
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub(super) struct ListCursor {
    pub focus: usize,
    /// First visible row.
    pub top: usize,
}
impl ListCursor {
    pub(super) fn turn(&mut self, delta: i32, len: usize) {
        let last = len.saturating_sub(1) as i32;
        self.focus = (self.focus as i32 + delta).clamp(0, last) as usize;
        self.reveal(len);
    }
    /// Scroll by the least amount that shows the focused row; never recenter.
    pub(super) fn reveal(&mut self, len: usize) {
        self.focus = self.focus.min(len.saturating_sub(1));
        if self.focus < self.top {
            self.top = self.focus;
        } else if self.focus >= self.top + VISIBLE_ROWS {
            self.top = self.focus + 1 - VISIBLE_ROWS;
        }
        self.top = self.top.min(len.saturating_sub(VISIBLE_ROWS));
    }
    /// The focused row's top edge on screen.
    pub(super) fn focus_y(&self) -> i32 {
        LIST_TOP + (self.focus as i32 - self.top as i32) * ROW
    }
}

pub(super) enum Glyph {
    Folder,
    Wave,
    Document,
    /// A slot or preset number in place of an icon.
    Number(usize),
}

/// One row as the list shows it.
pub(super) struct ListRow {
    pub glyph: Glyph,
    pub label: String,
    /// Right column: count, length, annotation.
    pub right: String,
    /// The focused row's second line.
    pub second: String,
    /// The loaded or working item carries a blue "Current".
    pub current: bool,
    /// Empty slots and inactive rows.
    pub dim: bool,
    /// The panel button that acts on the focused row.
    pub keycap: Option<&'static str>,
    /// A selectable row's check box (Files): Some(selected).
    pub check: Option<bool>,
    /// The press's action, shown at the focused row's end when it is not
    /// obvious ("Open" on a folder whose press opens it).
    pub press: Option<&'static str>,
}

/// Draw a continuous list; `row(i, focused)` describes the visible rows.
pub(super) fn draw_list(
    p: &mut Painter,
    cursor: ListCursor,
    len: usize,
    empty: Option<(&str, bool)>,
    mut row: impl FnMut(usize, bool) -> ListRow,
) {
    let bounds = Rect(0, LIST_TOP, 800, LIST_BOTTOM - LIST_TOP);
    p.clip(Some(bounds));
    if let Some((text, error)) = empty {
        p.fit_in(
            Face::Condensed,
            24,
            LIST_TOP + 10,
            20,
            750,
            text,
            if error { RED } else { INK2 },
        );
    }
    let mut y = LIST_TOP;
    for i in cursor.top..len {
        if y >= LIST_BOTTOM {
            break;
        }
        let focused = i == cursor.focus;
        let r = row(i, focused);
        let top = if focused { y + 2 } else { y };
        if focused {
            p.round_rect(Rect(8, top, 776, 58), 3, RAISED);
            super::rack::brackets(p, Rect(8, top, 776, 58), VALUE_FOCUS);
        }
        let text_y = top + 6;
        // A selected row is tinted and its box checked .
        let shift = match r.check {
            Some(selected) => {
                if selected {
                    let h = if focused { 58 } else { ROW - 4 };
                    p.round_rect(Rect(11, top + 1, 773, h - 2), 3, BLUE_WASH);
                }
                let color = if selected { BLUE } else { INK2 };
                p.outline(Rect(24, text_y + 3, 16, 16), 1, color);
                if selected {
                    p.stroke(
                        &[
                            (27., (text_y + 11) as f32),
                            (31., (text_y + 15) as f32),
                            (37., (text_y + 6) as f32),
                        ],
                        2,
                        BLUE,
                    );
                }
                26
            }
            None => 0,
        };
        let label_x = shift
            + match r.glyph {
                Glyph::Number(n) => {
                    p.text_in(
                        Face::Condensed,
                        24,
                        text_y + 4,
                        16,
                        &format!("{n:02}"),
                        INK2,
                    );
                    56
                }
                Glyph::Folder => {
                    folder_icon(p, 24 + shift, text_y + 8, INK2);
                    50
                }
                Glyph::Wave => {
                    wave_icon(p, 24 + shift, text_y + 7, INK2);
                    50
                }
                Glyph::Document => {
                    p.outline(Rect(26 + shift, text_y + 6, 12, 15), 1, INK2);
                    p.rect(Rect(29 + shift, text_y + 11, 6, 1), INK2);
                    p.rect(Rect(29 + shift, text_y + 15, 6, 1), INK2);
                    50
                }
            };
        // The right column: the keycap of the press, then the detail.
        let mut right = 772;
        if let (true, Some(key)) = (focused, r.keycap) {
            right = keycap(p, 772, top + 9, key, BLUE, RAISED) - 12;
        }
        if let (true, Some(press)) = (focused, r.press) {
            right = p.text_right(Face::Bold, right, text_y + 3, 16, press, BLUE) - 12;
        }
        if !r.right.is_empty() {
            right = p.text_right(Face::Condensed, right, text_y + 4, 16, &r.right, INK2) - 12;
        }
        let end = p.fit_in(
            if focused { Face::Bold } else { Face::Condensed },
            label_x,
            text_y,
            20,
            right - label_x - if r.current { 72 } else { 0 },
            &r.label,
            if focused {
                VALUE_FOCUS
            } else if r.dim {
                INK3
            } else {
                INK
            },
        );
        if r.current {
            p.text_in(Face::Condensed, end + 10, text_y + 4, 16, "Current", BLUE);
        }
        if focused {
            p.fit_in(Face::Condensed, label_x, top + 30, 16, 700, &r.second, INK2);
        }
        y += if focused { FOCUSED_ROW } else { ROW };
    }
    p.clip(None);
    // A scrollbar shows the visible share; there are no pages.
    if len > VISIBLE_ROWS {
        let track = LIST_BOTTOM - LIST_TOP;
        p.rect(Rect(790, LIST_TOP, 3, track), RULE);
        let thumb = (track * VISIBLE_ROWS as i32 / len as i32).max(24);
        let span = (len - VISIBLE_ROWS).max(1);
        let at = LIST_TOP + (track - thumb) * cursor.top.min(span) as i32 / span as i32;
        p.rect(Rect(790, at, 3, thumb), INK2);
    }
}

/// The screen header: verb in bold blue, the rest in ink, optional chips at
/// the right, then the rule at 44.
pub(super) fn draw_header(p: &mut Painter, verb: &str, rest: &str, chips: &[(&str, bool)]) {
    let end = p.text_in(Face::Bold, 16, 9, 20, verb, BLUE);
    let limit = if chips.is_empty() {
        784
    } else {
        784 - chips.len() as i32 * 70 - 16
    };
    p.fit_in(Face::Condensed, end + 8, 9, 20, limit - end - 8, rest, INK);
    let first = 784 - chips.len() as i32 * 70 + 6;
    for (i, (label, lit)) in chips.iter().enumerate() {
        chip(p, Rect(first + i as i32 * 70, 8, 64, 28), label, *lit);
    }
    p.rect(Rect(0, 44, 800, 1), RULE);
}

/// A panel keycap: the button's legend in a thin box ending at `right`, on
/// the background `bg`. Returns its left edge.
pub(super) fn keycap(
    p: &mut Painter,
    right: i32,
    top: i32,
    label: &str,
    color: Color,
    bg: Color,
) -> i32 {
    let width = p.width_in(Face::Condensed, label, 13).round() as i32 + 12;
    let r = Rect(right - width, top, width, 20);
    p.round_rect(r, 3, color);
    p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, bg);
    p.text_in(Face::Condensed, r.0 + 6, top + 1, 13, label, color);
    r.0
}

/// A type chip; the lit one mirrors the panel's lit button.
pub(super) fn chip(p: &mut Painter, r: Rect, label: &str, lit: bool) {
    if lit {
        p.round_rect(r, 3, BLUE);
        p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, BLUE_WASH);
    } else {
        p.round_rect(r, 3, OUTLINE);
        p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, BACKGROUND);
    }
    let width = p.width_in(Face::Condensed, label, 16).round() as i32;
    p.text_in(
        Face::Condensed,
        r.0 + (r.2 - width) / 2,
        r.1 + (r.3 - 20) / 2,
        16,
        label,
        if lit { BLUE } else { INK2 },
    );
}

/// A button of a sheet or confirmation; focus is a blue frame on blue wash.

/// One action of a sheet as drawn.
pub(super) struct SheetLine<'a> {
    pub label: &'a str,
    pub keycap: Option<&'a str>,
    pub destructive: bool,
}

/// The action sheet beside the focused row at `row_y` .
pub(super) fn draw_action_sheet(p: &mut Painter, s: &ActionSheet, row_y: i32) {
    let lines: Vec<SheetLine> = s
        .items
        .iter()
        .map(|i| SheetLine {
            label: &i.label,
            keycap: i.keycap,
            destructive: i.destructive,
        })
        .collect();
    draw_sheet(p, 452, &s.title, &lines, s.focus, row_y);
}

/// A sheet of at most six actions with its left edge at `x`, beside the row
/// at `row_y`: the title, the primary action first, a separator before the
/// destructive ones and the keycaps of panel buttons that also perform them.
pub(super) fn draw_sheet(
    p: &mut Painter,
    x: i32,
    title: &str,
    lines: &[SheetLine],
    focus: usize,
    row_y: i32,
) {
    let separator = lines.iter().position(|i| i.destructive);
    let height = 52 + lines.len() as i32 * 40 + if separator.is_some() { 8 } else { 0 };
    let top = (row_y - 24).clamp(52, (LIST_BOTTOM - 8 - height).max(52));
    let r = Rect(x, top, 332, height);
    p.round_rect(r, 4, OUTLINE);
    p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 3, RAISED);
    p.fit_in(Face::Condensed, x + 16, top + 8, 16, 300, title, INK2);
    let mut y = top + 38;
    for (i, item) in lines.iter().enumerate() {
        if Some(i) == separator {
            p.rect(Rect(x + 12, y + 2, 308, 1), OUTLINE);
            y += 8;
        }
        let focused = i == focus;
        if focused {
            p.round_rect(Rect(x + 6, y, 320, 36), 3, BLUE_WASH);
            super::rack::brackets(p, Rect(x + 6, y, 320, 36), VALUE_FOCUS);
        }
        p.fit_in(
            if focused { Face::Bold } else { Face::Condensed },
            x + 18,
            y + 6,
            20,
            if item.keycap.is_some() { 230 } else { 300 },
            item.label,
            if item.destructive {
                RED
            } else if focused {
                VALUE_FOCUS
            } else {
                INK
            },
        );
        if let Some(key) = item.keycap {
            keycap(
                p,
                x + 314,
                y + 8,
                key,
                BLUE,
                if focused { BLUE_WASH } else { RAISED },
            );
        }
        y += 40;
    }
}

/// A confirmation : what happens, what is lost, Cancel and the
/// verb. Beside a list row it takes the sheet's place; else it is centered.
pub(super) fn draw_confirm(p: &mut Painter, c: &Confirm, beside_row: bool) {
    let x = if beside_row { 190 } else { 190 };
    draw_question(p, x, &c.lines, &c.loss, &c.verb, c.keycap, c.on_verb);
}

/// The confirmation's box with its left edge at `x`; Cancel or the verb
/// (`on_verb`) is focused, and `keycap` names the panel button that confirms.
/// A full-screen notice for an operation that must not be interrupted, such
/// as installing an update: the screen stays on it until the GR-1 restarts.
pub(super) fn draw_notice(p: &mut Painter, title: &str, lines: &[&str]) {
    p.dim(Rect(0, 0, 800, 480), 0.15);
    let r = Rect(120, 120, 560, 240);
    p.round_rect(r, 8, BLUE);
    p.round_rect(Rect(123, 123, 554, 234), 6, PLATE);
    p.fit_in(Face::Bold, 152, 160, 28, 496, title, INK);
    for (i, line) in lines.iter().enumerate() {
        p.fit_in(
            if i == 0 { Face::Bold } else { Face::Regular },
            152,
            226 + i as i32 * 36,
            if i == 0 { 22 } else { 18 },
            496,
            line,
            if i == 0 { BLUE } else { INK2 },
        );
    }
}
pub(super) fn draw_question(
    p: &mut Painter,
    x: i32,
    lines: &[String],
    loss: &str,
    verb: &str,
    keycap: &str,
    on_verb: bool,
) {
    let x = if (0..=380).contains(&x) { x } else { 190 };
    p.dim(Rect(0, 0, 800, 480), 0.2);
    let r = Rect(x, 144, 420, 210);
    p.round_rect(r, 6, RED);
    p.round_rect(Rect(x + 2, 146, 416, 206), 5, PLATE);
    for (i, line) in lines.iter().take(3).enumerate() {
        p.fit_in(
            if i == 0 { Face::Bold } else { Face::Regular },
            x + 24,
            162 + i as i32 * 28,
            if i == 0 { 20 } else { 18 },
            372,
            line,
            INK,
        );
    }
    for (i, line) in wrap(p, loss, 372).iter().take(2).enumerate() {
        p.fit_in(
            Face::Condensed,
            x + 24,
            252 + i as i32 * 19,
            16,
            372,
            line,
            INK2,
        );
    }
    let cancel = Rect(x + 24, 300, 172, 34);
    let replace = Rect(x + 220, 300, 176, 34);
    key_button(p, cancel, "Cancel", "Esc", !on_verb, false);
    key_button(p, replace, verb, keycap, on_verb, true);
    super::rack::brackets(
        p,
        Rect(
            if on_verb { replace.0 } else { cancel.0 } - 4,
            296,
            if on_verb { replace.2 } else { cancel.2 } + 8,
            42,
        ),
        VALUE_FOCUS,
    );
}

/// The name editor : the name with its insert cursor, the
/// character strip around the focused item, and the finishing keys.
pub(super) fn draw_name_editor(p: &mut Painter, n: &NameEditor, strip: usize, save: &str) {
    use super::overlay::{strip_item, strip_len};
    p.text_in(Face::Bold, 16, 9, 20, &n.title, BLUE);
    p.rect(Rect(0, 44, 800, 1), RULE);
    p.text(24, 62, 20, "Name", INK);
    p.text_right(
        Face::Condensed,
        776,
        66,
        16,
        &format!("{} / {}", n.chars.len(), n.limit),
        INK2,
    );
    p.round_rect(Rect(24, 104, 752, 66), 4, DEEP);
    let before: String = n.chars[..n.cursor].iter().collect();
    let width = p.width_in(Face::Regular, &before, 34).round() as i32;
    let shift = (width - 700).max(0);
    p.clip(Some(Rect(28, 106, 744, 62)));
    p.text(
        44 - shift,
        114,
        34,
        &n.chars.iter().collect::<String>(),
        INK,
    );
    p.rect(Rect(44 - shift + width, 113, 3, 42), AMBER);
    p.clip(None);
    for (index, text) in super::overlay::STRIP_CONTROLS.iter().enumerate() {
        let r = Rect(32, 206 + index as i32 * 27, 136, 24);
        p.text(
            r.0 + 8,
            r.1,
            16,
            text,
            if strip == index { AMBER } else { INK2 },
        );
        if strip == index {
            super::rack::brackets(p, r, AMBER);
        }
    }
    let first = super::overlay::STRIP_CONTROLS.len();
    let count = strip_len() - first;
    let current = strip.max(first);
    for offset in -6_i32..=6 {
        let index = first + ((current - first) as i32 + offset).rem_euclid(count as i32) as usize;
        let angle = (-90. + 11.5 * offset as f32).to_radians();
        let (x, y) = (470. + 156. * angle.cos(), 384. + 156. * angle.sin());
        let text = match strip_item(index) {
            Err(ch) => ch.to_string(),
            _ => String::new(),
        };
        let selected = offset == 0 && strip >= first;
        let size = if selected {
            34
        } else if offset.abs() <= 3 {
            22
        } else {
            17
        };
        let w = p.width_in(Face::Regular, &text, size);
        p.text_in(
            if selected { Face::Bold } else { Face::Regular },
            (x - w / 2.) as i32,
            (y - size as f32 / 2.) as i32,
            size,
            &text,
            if selected {
                AMBER
            } else if offset.abs() <= 3 {
                INK
            } else {
                INK3
            },
        );
        if selected {
            super::rack::brackets(
                p,
                Rect(
                    (x - w / 2. - 9.) as i32,
                    (y - 22.) as i32,
                    w as i32 + 18,
                    48,
                ),
                AMBER,
            );
        }
    }
    let keys = name_editor_keys(save);
    let mut x = name_editor_keys_start(p, &keys);
    for (key, label) in keys {
        let w = super::rack::legend(p, x, 390, key);
        x = p.text_in(Face::Condensed, x + w + 6, 390, 16, label, INK2) + 18;
    }
}
/// An on-screen action: outlined, label centred, orange when focused.
/// Focus brackets are drawn by the page's focus owner.
pub(super) fn action_button(p: &mut Painter, r: Rect, label: &str, focused: bool) {
    action_button_state(p, r, label, focused, true);
}
/// As `action_button`; a disabled action keeps its outline with quiet text.
pub(super) fn action_button_state(
    p: &mut Painter,
    r: Rect,
    label: &str,
    focused: bool,
    enabled: bool,
) {
    p.round_rect(r, 3, CAP_EDGE);
    p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, CAP);
    let width = p.width_in(Face::Condensed, label, 16);
    p.text_in(
        Face::Condensed,
        r.0 + ((r.2 as f32 - width) / 2.).round() as i32,
        r.1 + (r.3 - 20) / 2,
        16,
        label,
        if focused {
            VALUE_FOCUS
        } else if enabled {
            INK2
        } else {
            INK3
        },
    );
}

/// A dialog or sheet action: outlined, label at the left, the panel key
/// that performs it as a keycap at the right. Focus makes the label orange;
/// the caller draws the brackets.
pub(super) fn key_button(
    p: &mut Painter,
    r: Rect,
    label: &str,
    key: &str,
    focused: bool,
    destructive: bool,
) {
    p.round_rect(r, 3, CAP_EDGE);
    p.round_rect(Rect(r.0 + 1, r.1 + 1, r.2 - 2, r.3 - 2), 2, CAP);
    p.text_in(
        Face::Condensed,
        r.0 + 12,
        r.1 + (r.3 - 20) / 2,
        16,
        label,
        if focused {
            VALUE_FOCUS
        } else if destructive {
            RED
        } else {
            INK
        },
    );
    if !key.is_empty() {
        let w = p.width_in(Face::Bold, key, 13).ceil() as i32 + 12;
        super::rack::legend(p, r.0 + r.2 - 8 - w, r.1 + (r.3 - 20) / 2, key);
    }
}

/// Physical-key hints, right-aligned to `right`: each key in a keycap, its
/// action after it. The one hint style for every page.
pub(super) fn key_hints(p: &mut Painter, right: i32, y: i32, keys: &[(&str, &str)]) {
    let width: i32 = keys
        .iter()
        .map(|(key, label)| {
            p.width_in(Face::Bold, key, 13).ceil() as i32
                + 18
                + p.width_in(Face::Condensed, label, 16).ceil() as i32
                + 18
        })
        .sum::<i32>()
        - 18;
    let mut x = right - width;
    for (key, label) in keys {
        let w = super::rack::legend(p, x, y, key);
        // Same baseline as the keycap's letters.
        x = p.text_in(Face::Condensed, x + w + 6, y - 2, 16, label, INK2) + 18;
    }
}
pub(super) fn name_editor_keys(save: &str) -> [(&str, &str); 3] {
    // Shift+Escape returns to Main from anywhere (device_ui's global exit);
    // the strip's Delete and USB Backspace delete.
    [("Save", save), ("Esc", "Cancel"), ("Shift Esc", "Main")]
}
/// The key row starts at x=370, or further left so that a long Save label
/// ("Save performance") keeps the whole row inside x=784.
fn name_editor_keys_start(p: &Painter, keys: &[(&str, &str)]) -> i32 {
    let width: f32 = keys
        .iter()
        .map(|(key, label)| {
            p.width_in(Face::Bold, key, 13).ceil()
                + 12.
                + 6.
                + p.width_in(Face::Condensed, label, 16)
        })
        .sum::<f32>()
        + 18. * (keys.len() as f32 - 1.);
    370.min(784 - width.ceil() as i32)
}

/// A menu root's header : the root's name, then its pages.
/// The current page is bold with a 3-pixel blue underline; with page-strip
/// focus it also stands on a blue background. Returns each page's box.
pub(super) fn draw_page_strip(
    p: &mut Painter,
    root: &str,
    pages: &[&str],
    current: usize,
    strip_focus: bool,
) -> Vec<Rect> {
    let x = header_root(p, root, false);
    let widths: Vec<i32> = pages
        .iter()
        .map(|name| p.width_in(Face::Condensed, name, TAB_SIZE).ceil() as i32)
        .collect();
    let gap = tab_gap(x, &widths);
    let mut x = x;
    let mut boxes = vec![];
    for (i, name) in pages.iter().enumerate() {
        boxes.push(Rect(x - gap / 2, 0, widths[i] + gap, 44));
        let state = if i == current {
            TabState::Current
        } else {
            TabState::Other
        };
        header_tab(
            p,
            x,
            TAB_SIZE,
            name,
            widths[i],
            state,
            strip_focus && i == current,
        );
        x += widths[i] + gap;
    }
    p.rect(Rect(0, 44, 800, 1), RULE);
    boxes
}

/// Header type size of root tabs; crowded roots may step down to fit.
pub(super) const TAB_SIZE: u16 = 16;
/// Leftmost tab position after the root title.
pub(super) const TAB_START: i32 = 22;

/// The gap between tabs starting at `x`: generous when they fit, never
/// below 12 pixels.
pub(super) fn tab_gap(x: i32, widths: &[i32]) -> i32 {
    let free = 784 - x - widths.iter().sum::<i32>();
    (free / widths.len().max(1) as i32).clamp(12, 24)
}

/// The root title at the left of every header (Patch, Perf, Sample,
/// Modules). Focus uses the same orange brackets as every control.
/// Returns where the first tab starts.
pub(super) fn header_root(p: &mut Painter, name: &str, focused: bool) -> i32 {
    let end = p.text_in(
        Face::Bold,
        16,
        10,
        20,
        name,
        if focused { VALUE_FOCUS } else { BLUE },
    );
    if focused {
        super::rack::brackets(p, Rect(9, 6, end - 2, 32), VALUE_FOCUS);
    }
    end + TAB_START
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TabState {
    /// The page on screen: ink, blue underline.
    Current,
    Other,
    /// Another page whose module is switched off: quieter text.
    Off,
}

/// One header tab. The current page is underlined; encoder focus on the
/// header is orange text in orange brackets, as everywhere else.
/// `width` spans the text and any page dots after it.
pub(super) fn header_tab(
    p: &mut Painter,
    x: i32,
    size: u16,
    name: &str,
    width: i32,
    state: TabState,
    focused: bool,
) {
    let color = if focused {
        VALUE_FOCUS
    } else if state == TabState::Other {
        INK2
    } else if state == TabState::Off {
        INK3
    } else {
        INK
    };
    p.text_in(Face::Condensed, x, 12, size, name, color);
    match state {
        TabState::Current => p.rect(Rect(x, 39, width, 3), BLUE),
        TabState::Other | TabState::Off => {}
    }
    if focused {
        super::rack::brackets(p, Rect(x - 6, 6, width + 12, 31), VALUE_FOCUS);
    }
}

/// How a field row is focused .
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum FieldState {
    Normal,
    /// Moving focus: a raised row with a blue bar.
    Focused,
    /// Grabbed: an amber row, the value between angle marks.
    Grabbed,
}

/// Signed offset: empty at zero, extending left/right from a fixed center.
pub(super) fn draw_bipolar(p: &mut Painter, rail: Rect, value: f32, color: Color) {
    draw_signed_fraction(p, rail, (value.clamp(-1., 1.) + 1.) / 2., 0.5, color);
}

pub(super) fn draw_signed_fraction(
    p: &mut Painter,
    rail: Rect,
    value: f32,
    zero: f32,
    color: Color,
) {
    let at_fraction = |v: f32| rail.0 + (v.clamp(0., 1.) * (rail.2 - 1) as f32).round() as i32;
    let center = at_fraction(zero);
    let at = at_fraction(value);
    p.rect(rail, OUTLINE);
    if at != center {
        p.rect(
            Rect(at.min(center), rail.1, (at - center).abs(), rail.3),
            color,
        );
    }
    p.rect(Rect(center - 1, rail.1 - 3, 2, rail.3 + 6), INK);
    p.rect(Rect(at - 1, rail.1 - 2, 3, rail.3 + 4), color);
    // End marks sit outside the rail, clear of the value text above it.
    let y = rail.1 + rail.3 / 2;
    p.rect(Rect(rail.0 - 8, y, 5, 1), INK2);
    p.rect(Rect(rail.0 + rail.2 + 3, y, 5, 1), INK2);
    p.rect(Rect(rail.0 + rail.2 + 5, y - 2, 1, 5), INK2);
}

/// A group's title above its fields.

/// The live strip's content : the focused part's
/// waveform downsampled by column extremes, its loop, spray, playhead and
/// grains, all as fractions of the sample.
pub(super) struct StripView {
    /// Per strip column, (min, max) in 0..1 with 0.5 as silence.
    pub columns: Vec<(f32, f32)>,
    pub loop_range: (f32, f32),
    pub spray: Vec<(f32, f32)>,
    pub scan: Option<f32>,
    pub grains: Vec<(f32, f32)>,
    /// The recording position while this buffer records.
    pub wiper: Option<f32>,
}

/// Columns of `width` pixels from a cached stencil, each spanning the
/// extremes of the stencil columns under it.
pub(super) fn strip_columns(stencil: &[(f32, f32)], width: usize) -> Vec<(f32, f32)> {
    let n = stencil.len();
    (0..width)
        .map(|j| {
            let (a, b) = (j * n / width, ((j + 1) * n / width).max(j * n / width + 1));
            stencil[a.min(n)..b.min(n)]
                .iter()
                .filter(|(lo, hi)| lo.is_finite() && hi.is_finite())
                .fold((f32::NAN, f32::NAN), |(lo, hi), (a, b)| {
                    (lo.min(a.min(*b)), hi.max(a.max(*b)))
                })
        })
        .collect()
}

pub(super) fn draw_strip(p: &mut Painter, r: Rect, s: &StripView) {
    p.clip(Some(r));
    let x_of = |fraction: f32| r.0 as f32 + fraction * (r.2 - 1) as f32;
    for (lo, hi) in &s.spray {
        let x = r.0 + (lo * r.2 as f32) as i32;
        p.rect(
            Rect(x, r.1, ((hi - lo) * r.2 as f32).ceil() as i32, r.3),
            SPRAY_BAND,
        );
    }
    let center = r.1 as f32 + r.3 as f32 / 2.;
    let half = r.3 as f32 * 0.46;
    let count = s.columns.len().max(1);
    for (i, (lo, hi)) in s.columns.iter().copied().enumerate() {
        if !lo.is_finite() || !hi.is_finite() {
            continue;
        }
        let fraction = (i as f32 + 0.5) / count as f32;
        let tone = if fraction < s.loop_range.0 || fraction > s.loop_range.1 {
            OUTSIDE_LOOP
        } else if s
            .spray
            .iter()
            .any(|(a, b)| fraction >= *a && fraction <= *b)
        {
            SPOTLIGHT
        } else {
            WAVEFORM
        };
        let top = (center - (hi - 0.5) * 2. * half).round() as i32;
        let bottom = (center - (lo - 0.5) * 2. * half).round() as i32;
        let x = r.0 + (i * r.2 as usize / count) as i32;
        p.rect(Rect(x, top.min(bottom), 1, (bottom - top).abs() + 1), tone);
    }
    if let Some(scan) = s.scan.filter(|v| v.is_finite()) {
        p.rect(
            Rect(x_of(scan.rem_euclid(1.)).round() as i32, r.1, 2, r.3),
            PLAYHEAD,
        );
    }
    for (gx, gy) in &s.grains {
        let x = x_of(gx.clamp(0., 1.)).round() as i32 - 1;
        let y = (center - (gy.clamp(0., 1.) - 0.5) * 2. * half).round() as i32 - 1;
        p.rect(Rect(x - 1, y - 1, 5, 5), BACKGROUND);
        p.rect(Rect(x, y, 3, 3), GRAIN);
    }
    if let Some(wiper) = s.wiper.filter(|v| v.is_finite()) {
        p.rect(
            Rect(x_of(wiper.clamp(0., 1.)).round() as i32, r.1, 2, r.3),
            RED,
        );
    }
    p.clip(None);
}

/// Words in lines of at most `width` pixels of 16-pixel condensed text.
pub(super) fn wrap(p: &Painter, text: &str, width: i32) -> Vec<String> {
    let mut lines: Vec<String> = vec![];
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line)
                if p.width_in(Face::Condensed, &format!("{line} {word}"), 16) <= width as f32 =>
            {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.into()),
        }
    }
    lines
}

fn folder_icon(p: &mut Painter, x: i32, y: i32, color: Color) {
    let (x, y) = (x as f32, y as f32);
    p.stroke(
        &[
            (x, y + 11.),
            (x, y),
            (x + 6., y),
            (x + 8., y + 2.),
            (x + 16., y + 2.),
            (x + 16., y + 11.),
            (x, y + 11.),
        ],
        1,
        color,
    );
}
fn wave_icon(p: &mut Painter, x: i32, y: i32, color: Color) {
    let ys = [3., 8.5, 0., 7., 1.5, 10., 3., 8.5, 0.];
    let points: Vec<(f32, f32)> = ys
        .iter()
        .enumerate()
        .map(|(i, dy)| (x as f32 + i as f32 * 2., y as f32 + dy))
        .collect();
    p.stroke(&points, 1, color);
}
