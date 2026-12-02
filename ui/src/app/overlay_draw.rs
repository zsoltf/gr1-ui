//! Draws the panel interface from shared components.
use super::components::{self, Glyph, ListRow};
use super::overlay::*;
use super::rack::*;
use super::*;

impl App {
    /// Draw the file layers: the bottom screen, then overlays above it.
    pub(super) fn draw_overlay(&mut self, p: &mut Painter) {
        let mut layers = std::mem::take(&mut self.files_ui.layers);
        // The bottom full screen: a browser or the name editor; without
        // one, the page that opened the Save sheet stays below it.
        let full = layers
            .iter()
            .rposition(|l| matches!(l, Layer::Browser(_) | Layer::Name(_)));
        let underlay = full.is_none();
        // A Save sheet over that screen (Save pressed in a Load browser):
        // the screen and its status bar go under the sheet's dimming.
        let save_above =
            full.is_some_and(|b| layers[b + 1..].iter().any(|l| matches!(l, Layer::Save(_))));
        if underlay {
            // The Save sheet owns the screen: it shows the current notice
            // (an error, "Saving performance ..."), which the page below
            // would draw dimmed and partly covered by the sheet.
            let sheet_notice = matches!(layers.first(), Some(Layer::Save(_)))
                .then(|| std::mem::take(&mut self.toast));
            p.hide_focus = true;
            self.render_pass(p);
            p.hide_focus = false;
            if let Some(notice) = sheet_notice {
                if self.toast.is_empty() {
                    self.toast = notice;
                }
            }
        }
        let base = full.unwrap_or(0);
        // A sheet or confirmation above the browser takes the selection.
        p.hide_focus = full.is_some() && layers.len() > base + 1;
        match &layers[base] {
            Layer::Browser(b) => self.draw_browser(p, b),
            Layer::Save(s) => self.draw_save_sheet(p, s),
            Layer::Name(n) => {
                let save = match &n.purpose {
                    NamePurpose::Sheet | NamePurpose::Chain => n.title.clone(),
                    _ => "Apply".into(),
                };
                components::draw_name_editor(p, n, self.files_ui.strip, &save);
            }
            _ => {}
        }
        p.hide_focus = false;
        if save_above {
            // Drawn before the sheet, with the stack in place as usual and
            // the notice left to the sheet.
            self.files_ui.layers = layers;
            let notice = std::mem::take(&mut self.toast);
            self.menu_status_bar(p, false);
            if self.toast.is_empty() {
                self.toast = notice;
            }
            layers = std::mem::take(&mut self.files_ui.layers);
        }
        let row_y = match &layers[base] {
            Layer::Browser(b) => Some(b.list.focus_y()),
            _ => None,
        };
        let above = match full {
            Some(b) => b + 1,
            // The underlay's base Save sheet is drawn; Sheet or Confirm
            // bases are drawn here.
            None => usize::from(matches!(layers.first(), Some(Layer::Save(_)))),
        };
        for layer in &layers[above..] {
            match layer {
                Layer::Sheet(s) => components::draw_action_sheet(p, s, row_y.unwrap_or(150)),
                Layer::Confirm(c) => components::draw_confirm(p, c, row_y.is_some()),
                Layer::Save(s) => self.draw_save_sheet(p, s),
                _ => {}
            }
        }
        self.files_ui.layers = layers;
        if !underlay && !save_above {
            self.menu_status_bar(p, false);
        }
        // Overlay containers own their focus. Complete the layout after the
        // stack is restored so streaming panel events do not redraw it again.
        self.rendered_context = self.focus_context();
        self.navigation_dirty = false;
    }

    fn draw_browser(&mut self, p: &mut Painter, b: &Browser) {
        let slot = self.parts[self.part];
        let name = self.patches[slot].name.clone();
        let chips: Vec<(&str, bool)> = [DataKind::Sample, DataKind::Patch, DataKind::Perf]
            .iter()
            .map(|k| (k.chip(), *k == b.kind))
            .collect();
        match b.purpose {
            Purpose::Load => {
                let rest = match b.kind {
                    DataKind::Perf => "as the working performance".to_string(),
                    _ => format!("into {:02} {name}", slot + 1),
                };
                components::draw_header(p, &format!("Load {}", b.kind.word()), &rest, &chips);
            }
            Purpose::Folder => components::draw_header(p, "Save sample", "into a folder", &[]),
            Purpose::Slot => components::draw_header(p, "Save performance", "into a slot", &[]),
        }
        if b.kind == DataKind::Sample && b.purpose == Purpose::Load {
            self.draw_sample_browser(p, b);
            return;
        }
        // The path row: where the list is, and how long it is.
        let mut right = 776;
        if b.purpose == Purpose::Folder && matches!(b.place, Place::Folder(_)) {
            right = components::keycap(p, 776, 50, "Save", BLUE, BACKGROUND) - 10;
        }
        let count = match b.rows.len() {
            1 => "1 item".to_string(),
            n => format!("{n} items"),
        };
        let start = p.text_right(Face::Condensed, right, 50, 16, &count, INK3);
        let title = self.place_title(&b.place);
        p.fit_in(Face::Condensed, 24, 50, 16, start - 40, &title, INK2);
        let empty = match (&b.error, b.rows.is_empty(), b.purpose) {
            (Some(error), _, _) => Some((error.clone(), true)),
            (None, true, Purpose::Folder) => Some(("No folders here".to_string(), false)),
            (None, true, _) => Some((format!("No {}s in this folder", b.kind.word()), false)),
            _ => None,
        };
        components::draw_list(
            p,
            b.list,
            b.rows.len(),
            empty.as_ref().map(|(t, e)| (t.as_str(), *e)),
            |i, focused| {
                let row = &b.rows[i];
                ListRow {
                    glyph: match &row.role {
                        Role::Slot { index, .. } => Glyph::Number(index + 1),
                        Role::Folder | Role::Location(_) => Glyph::Folder,
                        Role::Item if b.kind == DataKind::Sample => Glyph::Wave,
                        Role::Item => Glyph::Document,
                    },
                    label: row.label.clone(),
                    right: self.row_detail(b, row),
                    second: if focused {
                        self.row_second_line(b, row)
                    } else {
                        String::new()
                    },
                    current: row.current,
                    dim: matches!(row.role, Role::Slot { empty: true, .. }),
                    keycap: match (&row.role, b.purpose) {
                        (Role::Item | Role::Slot { empty: false, .. }, Purpose::Load) => {
                            Some("Load")
                        }
                        (Role::Slot { .. }, Purpose::Slot) => Some("Save"),
                        _ => None,
                    },
                    check: None,
                    press: None,
                }
            },
        );
    }
    fn draw_sample_browser(&mut self, p: &mut Painter, b: &Browser) {
        p.fit_in(
            Face::Condensed,
            16,
            50,
            16,
            350,
            &self.place_title(&b.place),
            INK2,
        );
        p.text_right(
            Face::Condensed,
            470,
            50,
            16,
            &format!("{} items", b.rows.len()),
            INK2,
        );
        for (n, row) in b.rows.iter().enumerate().skip(b.list.top).take(8) {
            let y = 82 + (n - b.list.top) as i32 * 42;
            let r = Rect(16, y, 462, 40);
            let focused = n == b.list.focus;
            p.rect(
                r,
                if focused {
                    RAISED
                } else if n % 2 == 0 {
                    PLATE
                } else {
                    BACKGROUND
                },
            );
            if focused {
                brackets(p, r, VALUE_FOCUS);
            }
            if matches!(row.role, Role::Folder | Role::Location(_)) {
                p.outline(Rect(28, y + 12, 22, 17), 1, INK3);
                p.rect(Rect(28, y + 8, 10, 4), INK3);
            } else {
                p.stroke_aa(
                    &[
                        (28., (y + 20) as f32),
                        (33., (y + 12) as f32),
                        (39., (y + 28) as f32),
                        (44., (y + 16) as f32),
                        (50., (y + 20) as f32),
                    ],
                    1.5,
                    INK3,
                );
            }
            p.fit_in(
                Face::Condensed,
                62,
                y + 8,
                20,
                330,
                &row.label,
                if focused { VALUE_FOCUS } else { INK },
            );
            let detail = self.row_detail(b, row);
            p.text_right(Face::Condensed, 470, y + 11, 16, &detail, INK2);
        }
        let row = b.rows.get(b.list.focus);
        let title = row.map_or("Preview", |r| r.label.as_str());
        plate(p, Rect(490, 54, 294, 364), title, None);
        if let Some(row) = row.filter(|r| matches!(r.role, Role::Item)) {
            let key = b.row_path(row);
            let info = self.cached_info(&key, &row.label, b.real_files);
            if self
                .rack_ui
                .preview_wave
                .as_ref()
                .is_none_or(|(path, _)| *path != key)
            {
                let columns = if b.real_files {
                    read_preview_wave(&key, 262)
                } else {
                    Some(
                        (0..262)
                            .map(|n| {
                                let a = Self::sample_amplitude(&row.label, n as f32 / 262.);
                                (-a, a)
                            })
                            .collect(),
                    )
                };
                self.rack_ui.preview_wave = Some((key, columns));
            }
            p.round_rect(Rect(506, 100, 262, 116), 3, DEEP);
            if let Some((_, Some(columns))) = &self.rack_ui.preview_wave {
                for (n, (lo, hi)) in columns.iter().enumerate() {
                    p.rect(
                        Rect(
                            506 + n as i32,
                            (158. - hi * 54.) as i32,
                            1,
                            ((hi - lo) * 54.).max(1.) as i32,
                        ),
                        WAVEFORM,
                    );
                }
            }
            if let Some(info) = info {
                let channels = match info.channels {
                    1 => "Mono".into(),
                    2 => "Stereo".into(),
                    n => format!("{n}"),
                };
                for (n, (label, value)) in [
                    ("Length", format!("{:.2} s", info.seconds())),
                    ("Rate", format!("{:.1} kHz", info.rate as f32 / 1000.)),
                    ("Channels", channels),
                    ("Size", megabytes(info.bytes)),
                ]
                .into_iter()
                .enumerate()
                {
                    p.text(506, 228 + n as i32 * 28, 16, label, INK2);
                    p.text_right(Face::Bold, 768, 228 + n as i32 * 28, 16, &value, INK);
                }
            }
            if let Some(slot) = self.patches.iter().position(|p| p.sample == row.label) {
                p.text(506, 346, 16, &format!("Also in preset {}", slot + 1), BLUE);
            }
            legend(p, 510, 382, "Load");
            p.text(
                565,
                382,
                16,
                &format!("Load into {:02}", self.parts[self.part] + 1),
                INK2,
            );
        } else if let Some(error) = &b.error {
            p.fit_in(Face::Condensed, 506, 134, 16, 260, error, RED);
        } else {
            p.text(506, 134, 16, "Choose a sample", INK3);
        }
    }
    /// The right column of a row.
    fn row_detail(&mut self, b: &Browser, row: &Row) -> String {
        match (&row.role, b.kind) {
            (Role::Item, DataKind::Sample) => {
                let path = b.row_path(row);
                self.cached_info(&path, &row.key, b.real_files)
                    .map(|i| format!("{:.1} s", i.seconds()))
                    .unwrap_or_default()
            }
            (
                Role::Slot {
                    empty: false,
                    index,
                },
                _,
            ) if *index == self.performance_slot && !self.imported_working() => "Working".into(),
            _ => row.right.clone(),
        }
    }
    /// The focused row's second line: format, size and use; slot date.
    fn row_second_line(&mut self, b: &Browser, row: &Row) -> String {
        let path = b.row_path(row);
        match (&row.role, b.kind) {
            (Role::Item, DataKind::Sample) => {
                let mut parts = vec![];
                if let Some(info) = self.cached_info(&path, &row.key, b.real_files) {
                    parts.push(format!("{:.1} kHz", info.rate as f32 / 1000.));
                    parts.push(match info.channels {
                        1 => "Mono".into(),
                        2 => "Stereo".into(),
                        n => format!("{n} channels"),
                    });
                    parts.push(megabytes(info.bytes));
                } else {
                    parts.push(extension_label(&row.key));
                    if let Ok(meta) = std::fs::metadata(&path) {
                        parts.push(megabytes(meta.len()));
                    }
                }
                let users: Vec<String> = self
                    .patches
                    .iter()
                    .enumerate()
                    .filter(|(_, p)| p.sample == row.key)
                    .map(|(i, _)| format!("{:02}", i + 1))
                    .take(4)
                    .collect();
                if !users.is_empty() {
                    parts.push(format!("in preset {}", users.join(", ")));
                }
                parts.join("     ")
            }
            (Role::Slot { empty: true, .. }, _) => "Empty slot".into(),
            (Role::Slot { index, .. }, _) => match &self.device {
                Some(d) => d
                    .performance_paths
                    .get(*index)
                    .and_then(|p| std::fs::metadata(p.join("performance.grm")).ok())
                    .and_then(|m| m.modified().ok())
                    .map(|t| format!("Saved {}", local_time(t)))
                    .unwrap_or_default(),
                None => "Saved 3 Oct 21:40".into(),
            },
            (Role::Folder, _) => match row.right.as_str() {
                "1" => "1 item".into(),
                n => format!("{n} items"),
            },
            (Role::Location(_), _) => String::new(),
            (Role::Item, kind) => format!("{} {}", kind.chip(), extension_label(&row.key)),
        }
    }

    fn draw_save_sheet(&mut self, p: &mut Painter, s: &SaveSheet) {
        p.dim(Rect(0, 0, 800, 480), 0.2);
        // The notice the page below no longer draws, under the buttons; the
        // sheet grows down to hold it, never past y=470.
        let (size, step, notice) = if self.toast_visible() {
            sheet_notice_lines(p, &self.toast)
        } else {
            (16, 22, vec![])
        };
        let grow = if notice.is_empty() {
            0
        } else {
            notice.len() as i32 * step + 4
        };
        let r = Rect(150, 72, 500, 280 + grow);
        p.round_rect(r, 6, OUTLINE);
        p.round_rect(Rect(151, 73, 498, 278 + grow), 5, PLATE);
        for (n, line) in notice.iter().enumerate() {
            p.text_in(
                Face::Condensed,
                174,
                346 + n as i32 * step,
                size,
                line,
                if self.toast_error { RED } else { INK2 },
            );
        }
        p.text_in(
            Face::Bold,
            174,
            84,
            20,
            &format!("Save {}", s.kind.word()),
            INK,
        );
        p.text(174, 130, 16, "Type", INK2);
        for (n, k) in [DataKind::Sample, DataKind::Patch, DataKind::Perf]
            .into_iter()
            .enumerate()
        {
            let r = Rect(380 + n as i32 * 84, 128, 78, 30);
            p.round_rect(r, 3, if s.kind == k { BLUE_WASH } else { CAP });
            p.outline(r, 1, if s.kind == k { INK2 } else { OUTLINE });
            center(p, (r.0 + 39) as f32, 132., 16, k.chip(), INK2);
        }
        p.text(174, 176, 16, "Name", INK2);
        p.text_right(Face::Regular, 626, 176, 16, &format!("{} >", s.name), INK);
        let (into, note) = self.save_destination(s);
        p.text(174, 216, 16, "Into", INK2);
        p.fit_in(Face::Regular, 274, 216, 16, 352, &into, INK);
        p.fit_in(Face::Condensed, 174, 249, 16, 452, &note, INK2);
        components::key_button(
            p,
            Rect(180, 298, 202, 34),
            "Save",
            "Save",
            s.focus == SaveField::Save,
            false,
        );
        components::key_button(
            p,
            Rect(418, 298, 204, 34),
            "Cancel",
            "Esc",
            s.focus == SaveField::Cancel,
            false,
        );
        let focus = match s.focus {
            SaveField::Type => Rect(168, 122, 464, 40),
            SaveField::Name => Rect(168, 169, 464, 34),
            SaveField::Into => Rect(168, 209, 464, 34),
            SaveField::Save => Rect(176, 294, 210, 42),
            SaveField::Cancel => Rect(414, 294, 212, 42),
        };
        brackets(p, focus, VALUE_FOCUS);
    }
    /// The sheet's destination and the sentence saying what it replaces.
    fn save_destination(&self, s: &SaveSheet) -> (String, String) {
        match s.kind {
            DataKind::Patch => {
                let slot = self.parts[self.part];
                // An imported performance is in no user slot; saving a patch
                // waits for the performance to be saved to one.
                if self.imported_working() {
                    return (
                        format!("Preset {:02} of {}", slot + 1, self.performance),
                        "Save the performance to a user slot first.".into(),
                    );
                }
                (
                    format!(
                        "Preset {:02} of {:02} {}",
                        slot + 1,
                        self.performance_slot + 1,
                        self.performance
                    ),
                    format!("Replaces the saved preset {:02} on disk.", slot + 1),
                )
            }
            DataKind::Sample => {
                let file = match crate::device::storage::sample_file_name(s.name.trim()) {
                    Ok(file) => file,
                    Err(e) => return (self.place_title(&Place::Folder(s.folder.clone())), e),
                };
                let exists = s.names.contains(&file);
                (
                    self.place_title(&Place::Folder(s.folder.clone())),
                    if exists {
                        format!("Replaces {file} in this folder.")
                    } else {
                        format!("Writes {file}.")
                    },
                )
            }
            DataKind::Perf => match s.slot {
                None => (
                    "Choose a user slot".into(),
                    "This performance is not in a user slot.".into(),
                ),
                Some(slot) => {
                    let (name, empty) = self.slot_name(slot);
                    let working = slot == self.performance_slot
                        && !self.device.as_ref().is_some_and(|d| d.imported());
                    (
                        format!(
                            "Slot {:02} {}",
                            slot + 1,
                            if empty { "" } else { name.as_str() }
                        ),
                        if empty {
                            "Writes an empty slot.".into()
                        } else if working {
                            "Replaces this slot's saved presets.".into()
                        } else {
                            format!("Replaces {name}; its saved presets are overwritten.")
                        },
                    )
                }
            },
        }
    }
}

/// A Save sheet value ending at the sheet's right margin.

impl App {
    /// Sample headers are read once per listing, not every frame.
    fn cached_info(&mut self, path: &str, name: &str, real_files: bool) -> Option<SampleInfo> {
        *self
            .files_ui
            .info
            .entry(path.to_string())
            .or_insert_with(|| sample_info(real_files, path, name))
    }
}

fn megabytes(bytes: u64) -> String {
    if bytes >= 1_000_000 {
        format!("{:.1} MB", bytes as f64 / 1_000_000.)
    } else {
        format!("{} kB", bytes.div_ceil(1000))
    }
}
fn extension_label(name: &str) -> String {
    name.rsplit_once('.')
        .map(|(_, e)| e.to_ascii_uppercase())
        .unwrap_or_default()
}

/// What the browser shows for a sample: read from the WAV header only.
#[derive(Clone, Copy)]
pub(super) struct SampleInfo {
    pub rate: u32,
    pub channels: u16,
    pub frames: u64,
    pub bytes: u64,
}
impl SampleInfo {
    pub fn seconds(&self) -> f32 {
        self.frames as f32 / self.rate.max(1) as f32
    }
}
/// Header facts of a WAV file. Other formats show their type and size; the
/// native loader decides whether it can read them. The desktop demo has no
/// files and derives stand-in values from the name.
pub(super) fn sample_info(device: bool, path: &str, name: &str) -> Option<SampleInfo> {
    if !device {
        let seed = name
            .bytes()
            .fold(7u32, |s, b| s.wrapping_mul(31).wrapping_add(b as u32));
        let frames = 44_100 * (1 + (seed % 450) as u64) / 10;
        return Some(SampleInfo {
            rate: 44_100,
            channels: if seed % 3 == 0 { 2 } else { 1 },
            frames,
            bytes: frames * 2,
        });
    }
    use std::io::{Read, Seek, SeekFrom};
    let mut file = std::fs::File::open(path).ok()?;
    let bytes = file.metadata().ok()?.len();
    let mut head = [0; 12];
    file.read_exact(&mut head).ok()?;
    if &head[0..4] != b"RIFF" || &head[8..12] != b"WAVE" {
        return None;
    }
    let (mut rate, mut channels, mut block) = (0u32, 0u16, 0u16);
    for _ in 0..32 {
        let mut chunk = [0; 8];
        file.read_exact(&mut chunk).ok()?;
        let size = u32::from_le_bytes(chunk[4..8].try_into().ok()?) as u64;
        match &chunk[0..4] {
            b"fmt " => {
                let mut fmt = [0; 16];
                file.read_exact(&mut fmt).ok()?;
                channels = u16::from_le_bytes([fmt[2], fmt[3]]);
                rate = u32::from_le_bytes(fmt[4..8].try_into().ok()?);
                block = u16::from_le_bytes([fmt[12], fmt[13]]);
                file.seek(SeekFrom::Current(size as i64 - 16 + (size & 1) as i64))
                    .ok()?;
            }
            b"data" => {
                if rate == 0 || block == 0 {
                    return None;
                }
                return Some(SampleInfo {
                    rate,
                    channels,
                    frames: size / block as u64,
                    bytes,
                });
            }
            _ => {
                file.seek(SeekFrom::Current(size as i64 + (size & 1) as i64))
                    .ok()?;
            }
        }
    }
    None
}

/// "3 Oct 21:40" in the instrument's local time.
pub(super) fn local_time(time: std::time::SystemTime) -> String {
    let seconds = time
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as libc::time_t)
        .unwrap_or(0);
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&seconds, &mut tm) }.is_null() {
        return String::new();
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    format!(
        "{} {} {:02}:{:02}",
        tm.tm_mday,
        MONTHS[tm.tm_mon.clamp(0, 11) as usize],
        tm.tm_hour,
        tm.tm_min
    )
}

/// The Save sheet's notice as lines 452 wide: up to five at 16 px, then six
/// at 14 px (the sheet then ends by y=470). A longer one, such as an I/O
/// error naming a deep path, keeps its start and end, which say what failed
/// and why, and loses the middle.
fn sheet_notice_lines(p: &Painter, text: &str) -> (u16, i32, Vec<String>) {
    for (size, step, most) in [(16, 22, 5), (14, 19, 6)] {
        let lines = wrap_breaking(p, text, 452., size);
        if lines.len() <= most {
            return (size, step, lines);
        }
    }
    let chars: Vec<char> = text.chars().collect();
    let elided = |cut: usize| {
        let keep = chars.len().saturating_sub(cut);
        let head = keep * 2 / 5;
        let tail = keep - head;
        let mut out: String = chars[..head].iter().collect();
        out.push('…');
        out.extend(&chars[chars.len() - tail..]);
        out
    };
    let fits = |cut: usize| wrap_breaking(p, &elided(cut), 452., 14).len() <= 6;
    let (mut low, mut high) = (1, chars.len());
    while low < high {
        let mid = (low + high) / 2;
        if fits(mid) {
            high = mid;
        } else {
            low = mid + 1;
        }
    }
    while low < chars.len() && !fits(low) {
        low += 1;
    }
    (14, 19, wrap_breaking(p, &elided(low), 452., 14))
}
/// Word wrap in the condensed face; a word wider than a line (a path) breaks
/// after its last '/' that fits, else at the last character that fits.
fn wrap_breaking(p: &Painter, text: &str, width: f32, size: u16) -> Vec<String> {
    let fits = |s: &str| p.width_in(Face::Condensed, s, size) <= width;
    let mut lines: Vec<String> = vec![];
    for word in text.split_whitespace() {
        if let Some(line) = lines.last_mut() {
            let joined = format!("{line} {word}");
            if fits(&joined) {
                *line = joined;
                continue;
            }
        }
        let mut rest = word;
        while !fits(rest) {
            let mut end = 0;
            for (i, c) in rest.char_indices() {
                if !fits(&rest[..i + c.len_utf8()]) {
                    break;
                }
                end = i + c.len_utf8();
            }
            if end == 0 {
                end = rest.chars().next().map_or(rest.len(), char::len_utf8);
            }
            if let Some(slash) = rest[..end].rfind('/').filter(|s| *s > 0) {
                end = slash + 1;
            }
            lines.push(rest[..end].to_string());
            rest = &rest[end..];
        }
        if !rest.is_empty() {
            lines.push(rest.to_string());
        }
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::SystemTime};

    struct Scratch(std::path::PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }
    fn wav(path: &Path, rate: u32, channels: u16, seconds: u32) {
        let block = channels * 2;
        let data = rate * seconds * block as u32;
        let mut bytes = vec![];
        bytes.extend(b"RIFF");
        bytes.extend((36 + data).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16u32.to_le_bytes());
        bytes.extend(1u16.to_le_bytes());
        bytes.extend(channels.to_le_bytes());
        bytes.extend(rate.to_le_bytes());
        bytes.extend((rate * block as u32).to_le_bytes());
        bytes.extend(block.to_le_bytes());
        bytes.extend(16u16.to_le_bytes());
        bytes.extend(b"data");
        bytes.extend(data.to_le_bytes());
        bytes.resize((44 + data) as usize, 0);
        fs::write(path, bytes).unwrap();
    }
    /// The name editor's key row stays on screen for every Save label and
    /// Apply ("Shift Esc Delete" was cut after "Del" under "Save performance").
    #[test]
    fn the_name_editor_key_row_fits_every_label() {
        use super::super::panel_tests::Panel;
        for purpose in [
            Some(DataKind::Sample),
            Some(DataKind::Patch),
            Some(DataKind::Perf),
            None,
        ] {
            let mut p = Panel::new();
            match purpose {
                Some(kind) => {
                    p.app.open_save_sheet(kind);
                    p.app.open_name_editor(NamePurpose::Sheet);
                }
                None => p.app.open_name_editor(NamePurpose::Patch),
            }
            assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Name(_))));
            p.events(&[]);
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                let name = purpose.map_or("apply", |k| k.word());
                p.painter
                    .png(&std::path::PathBuf::from(dir).join(format!("name-keys-{name}.png")))
                    .unwrap();
            }
            // Right of x=786 along the key row: background only.
            let edge = p.painter.save(Rect(786, 386, 14, 28));
            let bg = p.painter.save(Rect(799, 386, 1, 1));
            assert!(
                edge.chunks(4).all(|c| c == &bg[..]),
                "{purpose:?}: the key row reaches the screen edge"
            );
            // The row is there: its last label's ink ends near x=784.
            let row = p.painter.save(Rect(700, 390, 86, 20));
            assert!(row.chunks(4).any(|c| c != &bg[..]), "{purpose:?}");
            // The last key says what Shift+Escape does there: Main.
            assert_eq!(components::name_editor_keys("")[2], ("Shift Esc", "Main"));
            p.app.shift = true;
            p.events(&[(14, 0)]);
            p.app.shift = false;
            assert!(!p.app.overlay_active(), "{purpose:?}: Shift+Escape stayed");
            assert_eq!(p.app.tab, 0, "{purpose:?}: Shift+Escape is not Main");
        }
    }
    /// A long I/O error (a deep USB path and a 255-character name) stays in
    /// the sheet, on screen, with what failed and why.
    #[test]
    fn a_long_save_error_keeps_its_start_and_cause_on_screen() {
        let painter = Painter::new().unwrap();
        let folder = "/media/usb0/Sessions/2026/November/Field recordings/Night walks/Takes";
        let name = "A".repeat(251);
        let cause = "No space left on device (os error 28)";
        let medium = format!("Save failed: Could not save {folder}/NIGHT_TRAIN_03.wav");
        let (size, _, lines) = sheet_notice_lines(&painter, &medium);
        assert_eq!(size, 16, "{lines:?}");
        assert_eq!(lines.concat().replace(' ', ""), medium.replace(' ', ""));
        let long =
            format!("Save failed: Cannot stage save at {folder}/{name}.wav.staging: {cause}");
        let (size, step, lines) = sheet_notice_lines(&painter, &long);
        assert!(lines.len() <= 6, "{lines:?}");
        for line in &lines {
            assert!(
                painter.width_in(Face::Condensed, line, size) <= 452.,
                "{line}"
            );
        }
        let shown = lines.join(" ");
        assert!(shown.starts_with("Save failed: Cannot stage save at /media/usb0/"));
        assert!(shown.ends_with(cause), "{shown}");
        assert!(352 + lines.len() as i32 * step + 4 <= 470, "sheet bottom");
        // Rendered: the sheet ends above y=470, the error is in it.
        let mut painter = painter;
        let mut app = App::new();
        app.open_save_sheet(DataKind::Sample);
        app.render(&mut painter);
        let bottom = painter.save(Rect(0, 470, 800, 10));
        app.error(&long);
        app.render(&mut painter);
        if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
            painter
                .png(&std::path::PathBuf::from(dir).join("save-sheet-long-error.png"))
                .unwrap();
        }
        assert!(
            painter.save(Rect(0, 470, 800, 10)) == bottom,
            "the sheet ran off"
        );
        let last = 346 + (lines.len() as i32 - 1) * step;
        let row = painter.save(Rect(174, last, 452, step));
        assert!(row
            .chunks(4)
            .any(|c| c[0] as i32 - (c[1].max(c[2]) as i32) > 50));
    }
    /// Save in a Load browser opens its sheet over the browser; the sheet,
    /// its name editor, destination and Replace confirmation are what show,
    /// and Escape returns to that browser.
    #[test]
    fn save_over_a_load_browser_shows_its_sheet_and_escape_returns() {
        use super::super::panel_tests::Panel;
        let capture = |p: &Panel, name: &str| {
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                p.painter
                    .png(&std::path::PathBuf::from(dir).join(name))
                    .unwrap();
            }
        };
        for kind in [DataKind::Sample, DataKind::Patch, DataKind::Perf] {
            let mut p = Panel::new();
            p.app.open_browser(kind);
            p.events(&[]);
            let place = match p.app.files_ui.layers.last() {
                Some(Layer::Browser(b)) => b.place.clone(),
                _ => panic!("{kind:?} browser"),
            };
            let browser = p.painter.pixels.clone();
            let theme = p.app.appearance.theme;
            let plate = PLATE.rgb(theme, p.app.appearance.brightness);
            // Inside the sheet's box, left of its fields.
            let in_sheet = |p: &Panel| p.painter.save(Rect(156, 300, 12, 40));
            p.events(&[(2, 1)]);
            assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Save(s)) if s.kind == kind));
            capture(&p, &format!("save-over-browser-{}.png", kind.word()));
            assert!(
                in_sheet(&p).chunks(4).all(|c| c[..3] == plate[..]),
                "{kind:?}: the Save sheet is not drawn"
            );
            // Its name editor is a full screen above it; Escape comes back.
            if let Some(Layer::Save(s)) = p.app.files_ui.layers.last_mut() {
                s.focus = SaveField::Name;
            }
            p.events(&[(7, 0)]);
            assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Name(_))));
            p.events(&[(14, 0)]);
            assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Save(_))));
            assert!(in_sheet(&p).chunks(4).all(|c| c[..3] == plate[..]));
            // A destination picker for Sample and Perf, and back.
            if kind != DataKind::Patch {
                if let Some(Layer::Save(s)) = p.app.files_ui.layers.last_mut() {
                    s.focus = SaveField::Into;
                }
                p.events(&[(7, 0)]);
                assert!(matches!(
                    p.app.files_ui.layers.last(),
                    Some(Layer::Browser(_))
                ));
                p.events(&[(14, 0)]);
                while matches!(p.app.files_ui.layers.last(), Some(Layer::Browser(b)) if b.purpose != Purpose::Load)
                {
                    p.events(&[(14, 0)]);
                }
                assert!(matches!(p.app.files_ui.layers.last(), Some(Layer::Save(_))));
            }
            // A confirmation above the sheet shows over it.
            let sheet = p.painter.pixels.clone();
            p.app.files_ui.layers.push(Layer::Confirm(Confirm {
                lines: vec!["Replace this".into()],
                loss: "It is overwritten.".into(),
                verb: "Replace".into(),
                keycap: "Save",
                on_verb: false,
                action: Verb::ReplaceSample,
            }));
            p.events(&[]);
            capture(
                &p,
                &format!("save-over-browser-{}-confirm.png", kind.word()),
            );
            assert!(p.painter.pixels != sheet, "the confirmation is not drawn");
            p.app.files_ui.layers.pop();
            // Escape leaves the sheet for the same browser, as it was.
            p.events(&[(14, 0)]);
            match p.app.files_ui.layers.last() {
                Some(Layer::Browser(b)) => {
                    assert_eq!((b.purpose, &b.place), (Purpose::Load, &place))
                }
                _ => panic!("{kind:?}: Escape left the browser"),
            }
            assert!(p.painter.pixels == browser, "{kind:?}: browser changed");
        }
    }
    /// A Save failure stays readable and alone: the Save sheet draws the
    /// notice under its buttons, whole, and the dimmed page below does not.
    #[test]
    fn the_save_sheet_shows_its_notice_and_the_page_below_does_not() {
        let message =
            "Save failed: Save this imported performance to a user slot before saving a patch";
        let mut painter = Painter::new().unwrap();
        let mut app = App::new();
        app.open_save_sheet(DataKind::Patch);
        app.render(&mut painter);
        // The page's notice rows beside the sheet (above them the envelope
        // display animates), and the sheet's notice rows.
        let page = Rect(650, 330, 150, 90);
        let below = Rect(151, 340, 498, 90);
        let (page_before, below_before) = (painter.save(page), painter.save(below));
        let reddish = |px: &[u8]| {
            px.chunks(4)
                .filter(|c| c[0] as i32 - (c[1].max(c[2]) as i32) > 50)
                .count()
        };
        let capture = |painter: &Painter, name: &str| {
            if let Some(dir) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                painter
                    .png(&std::path::PathBuf::from(dir).join(name))
                    .unwrap();
            }
        };
        app.error(message);
        app.render(&mut painter);
        capture(&painter, "save-sheet-error.png");
        assert!(
            painter.save(page) == page_before,
            "the page drew the notice"
        );
        assert_eq!(app.toast, message, "the notice itself is kept");
        let lines = components::wrap(&painter, message, 452);
        assert!(lines.len() >= 2, "{lines:?}");
        for n in 0..lines.len() as i32 {
            let row = painter.save(Rect(174, 346 + n * 22, 452, 18));
            assert!(reddish(&row) > 20, "line {n} of the error is missing");
        }
        // Progress is a notice too, not an error.
        app.notify("Saving performance 02");
        app.render(&mut painter);
        capture(&painter, "save-sheet-progress.png");
        assert!(
            painter.save(page) == page_before,
            "the page drew the progress"
        );
        let rows = painter.save(below);
        assert!(rows != below_before, "the sheet did not show the progress");
        assert_eq!(reddish(&rows), 0);
        // Without a notice the sheet is as it was.
        app.toast.clear();
        app.render(&mut painter);
        assert!(painter.save(below) == below_before);
    }
    /// An imported working performance (USB, Factory, an Internal backup)
    /// is in no user slot: the slot it was opened over is not "Working".
    #[test]
    fn an_imported_working_performance_claims_no_user_slot() {
        let mut app = App::new();
        app.performance_slot = 1;
        let row = Row {
            key: "1".into(),
            label: "Slot".into(),
            role: Role::Slot {
                index: 1,
                empty: false,
            },
            right: String::new(),
            current: false,
        };
        let picker = Browser {
            kind: DataKind::Perf,
            purpose: Purpose::Slot,
            place: Place::Slots,
            rows: vec![row.clone()],
            list: components::ListCursor::default(),
            details: None,
            error: None,
            real_files: false,
        };
        let patch_sheet = |app: &mut App| {
            app.open_save_sheet(DataKind::Patch);
            let destination = match app.files_ui.layers.last() {
                Some(Layer::Save(s)) => app.save_destination(s),
                _ => panic!("Save sheet"),
            };
            app.close_overlay();
            destination
        };
        let pinned_sheet = |app: &mut App| {
            app.perf.layers.clear();
            app.perf.slots.focus = 0;
            app.perf_slot_sheet();
            match app.perf.layers.last() {
                Some(super::super::perf_root::Layer::Sheet(s)) => s.title.clone(),
                _ => panic!("slot sheet"),
            }
        };
        assert_eq!(app.row_detail(&picker, &row), "Working");
        assert!(app.perf_working_caption().starts_with("Working: 02 "));
        assert!(patch_sheet(&mut app).0.contains(" of 02 "));
        app.test_imported = true;
        assert_eq!(app.row_detail(&picker, &row), "");
        assert_eq!(app.perf_working_caption(), "Working: imported");
        assert_eq!(pinned_sheet(&mut app), "Working: imported");
        let (into, note) = patch_sheet(&mut app);
        assert!(!into.contains(" 02 "), "{into}");
        assert_eq!(note, "Save the performance to a user slot first.");
    }
    #[test]
    fn real_wav_metadata_renders_from_each_browser_folder_while_layers_are_taken() {
        let root = std::env::temp_dir().join(format!(
            "gr1-metadata-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let _scratch = Scratch(root.clone());
        let mut app = App::new();
        let mut painter = Painter::new().unwrap();
        for (directory, rate, channels, seconds, detail) in [
            ("first", 44_100, 1, 2, "44.1 kHz     Mono"),
            ("second", 48_000, 2, 3, "48.0 kHz     Stereo"),
        ] {
            let folder = root.join(directory);
            fs::create_dir(&folder).unwrap();
            wav(&folder.join("SAME.wav"), rate, channels, seconds);
            let row = Row {
                key: "SAME.wav".into(),
                label: "SAME.wav".into(),
                role: Role::Item,
                right: String::new(),
                current: false,
            };
            let browser = Browser {
                kind: DataKind::Sample,
                purpose: Purpose::Load,
                place: Place::Folder(folder.to_string_lossy().into_owned()),
                rows: vec![row.clone()],
                list: components::ListCursor::default(),
                details: None,
                error: None,
                real_files: true,
            };
            // Rendering takes the layers out; row metadata must still use
            // this browser's directory, not CWD or a demo's name-derived data.
            app.files_ui.layers = vec![Layer::Browser(browser)];
            app.render(&mut painter);
            if let Some(captures) = std::env::var_os("GR1_UI_TEST_CAPTURE_DIR") {
                painter
                    .png(
                        &std::path::PathBuf::from(captures)
                            .join(format!("metadata-{directory}.png")),
                    )
                    .unwrap();
            }
            let browser = match app.files_ui.layers.pop().unwrap() {
                Layer::Browser(b) => b,
                _ => panic!(),
            };
            assert_eq!(
                app.row_detail(&browser, &row),
                format!("{:.1} s", seconds as f32)
            );
            assert!(app.row_second_line(&browser, &row).starts_with(detail));
            let full = folder.join("SAME.wav").to_string_lossy().into_owned();
            let info = app.files_ui.info.get(&full).unwrap().unwrap();
            assert_eq!(
                (info.rate, info.channels, info.frames),
                (rate, channels, rate as u64 * seconds as u64)
            );
            assert!(!app.files_ui.info.contains_key("SAME.wav"));
            let (wave_path, columns) = app.rack_ui.preview_wave.as_ref().unwrap();
            assert_eq!(wave_path, &full);
            assert!(
                columns
                    .as_ref()
                    .unwrap()
                    .iter()
                    .all(|pair| *pair == (0., 0.)),
                "the real silent WAV must remain a flat thumbnail, not a demo wave"
            );
            println!(
                "Rendered {}: {seconds:.1} s; {detail}; absolute cache key {full}",
                directory
            );
        }
        assert_eq!(
            app.files_ui.info.len(),
            2,
            "identical basenames keep distinct headers"
        );
    }
    #[test]
    fn sample_save_sheet_names_the_writers_actual_collision() {
        let app = App::new();
        for name in [
            "take.ogg",
            "take.flac",
            "take.aiff",
            "take.wave",
            "take.WAV",
        ] {
            let file = crate::device::storage::sample_file_name(name).unwrap();
            let sheet = SaveSheet {
                kind: DataKind::Sample,
                name: name.into(),
                folder: "/Internal".into(),
                names: vec![file.clone()],
                slot: None,
                focus: SaveField::Save,
            };
            assert_eq!(
                app.save_destination(&sheet).1,
                format!("Replaces {file} in this folder.")
            );
        }
    }
}

/// Read-only, silent WAV thumbnail. No engine load or output device.
/// At most 128 frames per column are decoded; long files are sampled evenly.
fn read_preview_wave(path: &str, width: usize) -> Option<Vec<(f32, f32)>> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = [0; 12];
    f.read_exact(&mut head).ok()?;
    if &head[..4] != b"RIFF" || &head[8..] != b"WAVE" {
        return None;
    }
    let (mut format, mut channels, mut block, mut bits) = (0_u16, 0_u16, 0_u16, 0_u16);
    let (mut data, mut bytes) = (0_u64, 0_u64);
    for _ in 0..64 {
        let mut chunk = [0; 8];
        f.read_exact(&mut chunk).ok()?;
        let size = u32::from_le_bytes(chunk[4..].try_into().ok()?) as u64;
        let start = f.stream_position().ok()?;
        if &chunk[..4] == b"fmt " {
            if size < 16 {
                return None;
            }
            let mut fmt = [0; 16];
            f.read_exact(&mut fmt).ok()?;
            format = u16::from_le_bytes(fmt[..2].try_into().ok()?);
            channels = u16::from_le_bytes(fmt[2..4].try_into().ok()?);
            block = u16::from_le_bytes(fmt[12..14].try_into().ok()?);
            bits = u16::from_le_bytes(fmt[14..].try_into().ok()?);
        }
        if &chunk[..4] == b"data" {
            data = start;
            bytes = size;
            break;
        }
        f.seek(SeekFrom::Start(start.checked_add(size + (size & 1))?))
            .ok()?;
    }
    let sample = usize::from(bits / 8);
    if data == 0
        || channels == 0
        || channels > 16
        || sample == 0
        || (block as usize) < sample * channels as usize
        || block > 256
        || !matches!((format, bits), (1, 8 | 16 | 24 | 32) | (3, 32))
    {
        return None;
    }
    let frames = bytes / block as u64;
    if frames == 0 {
        return None;
    }
    let mut columns = Vec::with_capacity(width);
    let mut buf = vec![0_u8; block as usize * 128];
    for x in 0..width {
        let start = x as u64 * frames / width as u64;
        let count = ((frames - start).min(128)) as usize;
        f.seek(SeekFrom::Start(data + start * block as u64)).ok()?;
        f.read_exact(&mut buf[..count * block as usize]).ok()?;
        let (mut lo, mut hi) = (0_f32, 0_f32);
        for frame in buf[..count * block as usize].chunks_exact(block as usize) {
            for ch in 0..channels as usize {
                let b = &frame[ch * sample..ch * sample + sample];
                let v = match (format, bits) {
                    (1, 8) => (b[0] as f32 - 128.) / 128.,
                    (1, 16) => i16::from_le_bytes(b.try_into().ok()?) as f32 / 32768.,
                    (1, 24) => {
                        ((b[0] as i32) | ((b[1] as i32) << 8) | ((b[2] as i32) << 16))
                            .wrapping_shl(8)
                            .wrapping_shr(8) as f32
                            / 8388608.
                    }
                    (1, 32) => i32::from_le_bytes(b.try_into().ok()?) as f32 / 2147483648.,
                    (3, 32) => f32::from_le_bytes(b.try_into().ok()?),
                    _ => return None,
                };
                if v.is_finite() {
                    lo = lo.min(v.clamp(-1., 1.));
                    hi = hi.max(v.clamp(-1., 1.));
                }
            }
        }
        columns.push((lo, hi));
    }
    Some(columns)
}
