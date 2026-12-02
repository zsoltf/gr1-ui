mod retained;
mod stroke_bundle;
use crate::appearance::Theme;
use fontdue::{Font, FontSettings, Metrics};
use retained::{points_bounds, Op};
use std::rc::Rc;
use std::{collections::HashMap, path::Path};

/// Retained geometry for a sample stencil. Colour and clipping stay live.
#[derive(Debug, PartialEq, Eq)]
pub struct ColumnPicture {
    bounds: Rect,
    spans: Vec<(i32, i32, i32)>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ColumnTint {
    pub start: i32,
    pub end: i32,
    pub color: Color,
}
#[derive(Clone, Debug, PartialEq)]
struct TintedColumns {
    picture: Rc<ColumnPicture>,
    color: Color,
    tints: [ColumnTint; 4],
}
impl ColumnPicture {
    pub fn new(bounds: Rect, samples: &[(f32, f32)], scale: f32) -> Rc<Self> {
        let middle = bounds.1 as f32 + bounds.3 as f32 / 2.;
        let half = bounds.3 as f32 * scale;
        let spans = samples
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(n, (lo, hi))| {
                if !lo.is_finite() || !hi.is_finite() {
                    return None;
                }
                let top = (middle - (hi - 0.5) * 2. * half).round() as i32;
                let bottom = (middle - (lo - 0.5) * 2. * half).round() as i32;
                Some((
                    bounds.0 + n as i32 * bounds.2 / samples.len() as i32,
                    top.min(bottom),
                    top.max(bottom),
                ))
            })
            .collect();
        Rc::new(Self { bounds, spans })
    }
}

/// One colour role with a value per skin, in `Theme::index` order: Light,
/// Dark, then the five skins. Derived colours (`fade`, `lift`) are computed
/// per skin, toward that skin's own background.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Color([[u8; 3]; Theme::PALETTES]);
impl Color {
    /// Classic Light and Dark values, then Matrix, Panel, Slate, Synthwave
    /// and Blueprint as 0xRRGGBB.
    pub const fn new(light: [u8; 3], dark: [u8; 3], skins: [u32; 5]) -> Self {
        let mut v = [light, dark, [0; 3], [0; 3], [0; 3], [0; 3], [0; 3]];
        let mut k = 0;
        while k < 5 {
            let c = skins[k];
            v[k + 2] = [(c >> 16) as u8, (c >> 8) as u8, c as u8];
            k += 1;
        }
        Self(v)
    }
    /// One fixed value in every skin.
    pub(crate) const fn fixed(rgb: [u8; 3]) -> Self {
        Self([rgb; Theme::PALETTES])
    }
    /// This colour as it looks in `theme`, in every skin: a preview swatch.
    pub fn as_in(self, theme: Theme) -> Self {
        Self([self.0[theme.index()]; Theme::PALETTES])
    }
    /// One value for every skin (tests and fixed drawing references).
    #[cfg(test)]
    pub const fn pair(light: [u8; 3], dark: [u8; 3]) -> Self {
        let mut v = [dark; Theme::PALETTES];
        v[0] = light;
        Self(v)
    }
    /// A dimmer version of the colour, toward the skin's background, so a
    /// dimmed accent never turns into a near-black mark on a light screen.
    pub fn mix(self, factor: f32) -> Self {
        self.fade(factor)
    }
    /// Toward each skin's page background: a dim colour reads as unlit.
    pub fn fade(self, factor: f32) -> Self {
        let f = factor.clamp(0., 1.);
        Self(std::array::from_fn(|t| {
            let (c, bg) = (self.0[t], BACKGROUND.0[t]);
            std::array::from_fn(|k| (bg[k] as f32 + (c[k] as f32 - bg[k] as f32) * f).round() as u8)
        }))
    }
    /// Toward white, for highlights on a coloured surface.
    pub fn lift(self, factor: f32) -> Self {
        let f = factor.clamp(0., 1.);
        Self(
            self.0
                .map(|c| c.map(|c| (c as f32 + (255. - c as f32) * f).round() as u8)),
        )
    }
    pub fn rgb(self, theme: Theme, brightness: u8) -> [u8; 3] {
        let rgb = self.0[theme.index()];
        // This scales UI pixels; it does not control the HDMI panel backlight.
        rgb.map(|channel| (u16::from(channel) * u16::from(brightness) / 100) as u8)
    }
}

/// A colour resolved for the current skin: what a retained command stores.
/// A skin or brightness change redraws everything, so a command never needs
/// the other skins' values, and commands stay as compact as before skins.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Ink([u8; 3]);
impl Ink {
    pub(crate) fn color(self) -> Color {
        Color::fixed(self.0)
    }
}

// Shared White/Dark roles, refining the redesign's control-text contrast.
// No screen owns its own palette: dialogs, focus, plots and lists change together.
/// Screen. Dark is true black: the backlight is the floor.
pub const BACKGROUND: Color = Color::new(
    [233, 234, 230],
    [0, 0, 0],
    [0x000000, 0xdcdcd6, 0x16191d, 0x0d0221, 0x0f3d7a],
);
/// Plot wells and cells.
pub const WELL: Color = Color::new(
    [220, 223, 219],
    [12, 18, 23],
    [0x010c04, 0xcfcfc8, 0x121519, 0x0a0119, 0x0c3368],
);
/// Focused rows and sheets.
pub const RAISED: Color = Color::new(
    [250, 250, 248],
    [23, 34, 43],
    [0x04220c, 0xf4f4f0, 0x262b31, 0x24104a, 0x1a5296],
);
/// Separators.
pub const RULE: Color = Color::new(
    [198, 203, 200],
    [30, 42, 51],
    [0x06301a, 0x9a9a95, 0x2a2f36, 0x2a1250, 0x3c74b8],
);
/// Brackets, outlines and empty bar tracks.
pub const OUTLINE: Color = Color::new(
    [167, 175, 172],
    [46, 62, 74],
    [0x0f6a2c, 0x2b2b2b, 0x3a414a, 0x4b1d86, 0x9cc6f2],
);
/// Primary text.
pub const INK: Color = Color::new(
    [17, 21, 24],
    [250, 252, 254],
    [0x66ff8f, 0x111111, 0xe6e9ec, 0xfdf0ff, 0xf2f8ff],
);
/// Labels and secondary text.
pub const INK2: Color = Color::new(
    [74, 86, 94],
    [198, 210, 220],
    [0x2fcf5c, 0x333333, 0xb4bcc5, 0xd6b8f0, 0xcfe2f7],
);
/// Dimmed, inactive and empty.
pub const INK3: Color = Color::new(
    [104, 114, 120],
    [132, 148, 160],
    [0x1d8a3c, 0x5e5e59, 0x7c8590, 0x9a79c2, 0x8fb4dc],
);
/// Inactive or bypassed module glyphs on Main.
pub const MODULE_OFF: Color = Color::new(
    [170, 178, 182],
    [72, 86, 98],
    [0x145c29, 0xa8a8a2, 0x4a525c, 0x4b3470, 0x4d7fb8],
);
/// Quiet control names; values and focused controls keep their own contrast.
pub const CONTROL_LABEL: Color = Color::new(
    [94, 104, 110],
    [110, 126, 138],
    [0x1f9a44, 0x2b2b2b, 0x8a939d, 0xa682d4, 0xb5d2f0],
);
/// Hardware slider captions sit below the control's own name and value.
pub const CONTROL_LEGEND: Color = Color::new(
    [107, 118, 125],
    [81, 99, 112],
    [0x156e31, 0x5e5e59, 0x616a74, 0x7a5aa6, 0x86acd6],
);
/// Focus, current page, structure strokes, On.
pub const BLUE: Color = Color::new(
    [15, 104, 176],
    [74, 163, 227],
    [0x00ff41, 0x1f5fbf, 0x7aa2f7, 0x2de2e6, 0xffffff],
);
/// Focus and selection backgrounds.
pub const BLUE_WASH: Color = Color::new(
    [207, 227, 244],
    [14, 42, 64],
    [0x053d16, 0xc9d8ee, 0x263352, 0x10305a, 0x2a62a6],
);
/// Focused, edited and temporary control values; source colors stay separate.
pub const VALUE_FOCUS: Color = Color::new(
    [166, 75, 0],
    [255, 163, 67],
    [0xe6ffe9, 0xa83c00, 0xf5b971, 0xff2a6d, 0xffd84a],
);
/// Changing now: grabbed value, touched control, unsaved.
pub const AMBER: Color = Color::new(
    [154, 88, 0],
    [240, 168, 69],
    [0xb8ffcc, 0x935000, 0xf0b46a, 0xff6c11, 0xffd84a],
);
/// Grabbed row.
pub const AMBER_WASH: Color = Color::new(
    [245, 225, 194],
    [58, 40, 16],
    [0x0a3a18, 0xf3dcc0, 0x3a2e1e, 0x3d1430, 0x3a4f5a],
);
/// Recording, clipping, data-losing actions, errors.
pub const RED: Color = Color::new(
    [179, 50, 42],
    [242, 100, 90],
    [0xff5544, 0xc4261d, 0xf7768e, 0xff3355, 0xffb0a6],
);
/// Background of the Record button while recording and of a latched Clip
/// mark (Dark from wireframe 12; White toward the background).
pub const RED_WASH: Color = Color::new(
    [245, 218, 214],
    [58, 21, 18],
    [0x2a0a06, 0xf2cfc9, 0x3b1f26, 0x3d0a1e, 0x5a2f50],
);
/// Waveform columns.
pub const WAVEFORM: Color = Color::new(
    [163, 182, 196],
    [43, 66, 82],
    [0x0b4d20, 0x8aa7bd, 0x3b4a63, 0x3a1d7a, 0x5f93cf],
);
/// Columns inside the spray range.
pub const SPOTLIGHT: Color = Color::new(
    [47, 106, 146],
    [76, 120, 148],
    [0x1fa349, 0x1f5fbf, 0x7aa2f7, 0x2de2e6, 0xffffff],
);
/// Columns outside the loop.
pub const OUTSIDE_LOOP: Color = Color::new(
    [210, 216, 219],
    [20, 29, 36],
    [0x031a0a, 0xcacac4, 0x191c21, 0x10032a, 0x0d376f],
);
/// Grain squares.
pub const GRAIN: Color = Color::new(
    [11, 47, 74],
    [232, 244, 251],
    [0xd8ffe0, 0x0b2a4a, 0xeef1ff, 0xfff3a0, 0xffffff],
);
/// Scan center.
pub const PLAYHEAD: Color = Color::new(
    [15, 94, 156],
    [155, 211, 247],
    [0x9dffb5, 0xe0520f, 0xc0caf5, 0xf9c80e, 0xffd84a],
);
/// Faint band behind the spray range .
pub const SPRAY_BAND: Color = Color::new(
    [220, 230, 236],
    [6, 18, 26],
    [0x021a0a, 0xd4dde6, 0x1a1f2a, 0x1a0640, 0x134a8a],
);
/// Fill below envelope and window curves .
pub const CURVE_FILL: Color = Color::new(
    [211, 227, 239],
    [11, 28, 41],
    [0x04260f, 0xcfd9e4, 0x222a3a, 0x2a0a55, 0x1a5296],
);
/// Main's configured envelope/window, distinct from live modulation blue.
pub const MAIN_CURVE: Color = Color::new(
    [74, 86, 94],
    [127, 151, 170],
    [0x2fcf5c, 0x333333, 0x8a93a8, 0xff6ec7, 0xe6f1ff],
);
pub const MAIN_CURVE_FILL: Color = Color::new(
    [211, 227, 239],
    [12, 22, 29],
    [0x031c0b, 0xd6dde4, 0x1c2230, 0x24063f, 0x164c8c],
);
pub const MAIN_WAVEFORM: Color = Color::new(
    [150, 172, 188],
    [54, 88, 112],
    [0x0e6a2c, 0x7f9db3, 0x4d5f80, 0x5a2aa8, 0x6a9ed8],
);
pub const MAIN_WAVEFORM_DIM: Color = Color::new(
    [196, 206, 212],
    [26, 41, 52],
    [0x06301a, 0xbcc6cd, 0x2a3242, 0x2a1158, 0x2f64a6],
);
/// Main grain dots by the grain's real window level: low, middle, high.
/// Focused part first; unfocused parts use the quieter pair.
pub const GRAIN_LO: Color = Color::new(
    [128, 160, 184],
    [62, 104, 134],
    [0x1a8a3f, 0x6f8fa8, 0x5a6f99, 0xc04cfd, 0xa8cdf5],
);
pub const GRAIN_MID: Color = Color::new(
    [52, 104, 146],
    [138, 196, 234],
    [0x7dffa0, 0x1f5fbf, 0xa9bdf5, 0xffd319, 0xffffff],
);
pub const GRAIN_DIM_LO: Color = Color::new(
    [170, 184, 194],
    [52, 70, 84],
    [0x0d4a20, 0xb0bcc5, 0x343d50, 0x3d1a6e, 0x3a70b0],
);
pub const GRAIN_DIM_HI: Color = Color::new(
    [96, 116, 130],
    [128, 150, 166],
    [0x2a9a50, 0x7c8e9c, 0x6a7690, 0x8a4cc0, 0x86b0de],
);
/// Part lane edges: unfocused hairline; the focused lane uses BLUE.
pub const LANE_EDGE: Color = Color::new(
    [198, 203, 200],
    [24, 34, 42],
    [0x062a12, 0xb5b5af, 0x23272d, 0x1e0a40, 0x2a5f9f],
);
pub const MAIN_OUTSIDE_LOOP: Color = Color::new(
    [210, 216, 219],
    [24, 38, 47],
    [0x04200d, 0xcacac4, 0x1a1d22, 0x12042c, 0x0e3a74],
);
pub const MAIN_SPRAY_BAND: Color = Color::new(
    [220, 230, 236],
    [11, 26, 36],
    [0x042010, 0xd4dde6, 0x1b2029, 0x1c0845, 0x144b8b],
);
pub const MAIN_SPRAY_BAND_DIM: Color = Color::new(
    [226, 232, 235],
    [8, 19, 26],
    [0x03160a, 0xdadfe3, 0x181c23, 0x150536, 0x11427e],
);
/// Unfocused part rows (Dark from the wireframe; White 35% toward background).
pub const WAVEFORM_DIM: Color = Color::new(
    [188, 200, 208],
    [28, 43, 54],
    [0x06301a, 0xbcc6cd, 0x2a3242, 0x2a1158, 0x2f64a6],
);
/// Spray range in unfocused part rows (as above).
pub const SPOTLIGHT_DIM: Color = Color::new(
    [150, 177, 195],
    [44, 69, 86],
    [0x0f6a30, 0x8fa9c4, 0x4d6290, 0x1a8a90, 0x9cc6f2],
);

/// Stable identities for the four host macros; numbers and shapes accompany color.
pub const MACRO_COLORS: [Color; 4] = [
    Color::new(
        [15, 104, 176],
        [110, 203, 252],
        [0x00ff41, 0x1a56b0, 0x7dcfff, 0x2de2e6, 0xffffff],
    ),
    Color::new(
        [125, 107, 0],
        [245, 210, 108],
        [0xc6ff3d, 0x7a5d00, 0xe0af68, 0xf9c80e, 0xffd84a],
    ),
    Color::new(
        [22, 112, 71],
        [126, 225, 179],
        [0x3dffd0, 0x15703f, 0x9ece6a, 0xff6c11, 0x8affc1],
    ),
    Color::new(
        [112, 72, 164],
        [199, 166, 250],
        [0xe8ffe8, 0x7340a8, 0xbb9af7, 0xc04cfd, 0xffb0e0],
    ),
];

// Shared rack furniture and source identities (approved rack specification).
pub const TIDES: Color = Color::new(
    [168, 50, 106],
    [249, 163, 199],
    [0x7dff3d, 0xa8285e, 0xff7ab6, 0xff6ec7, 0xff9ecf],
);
pub const MARBLES: Color = Color::new(
    [79, 112, 0],
    [190, 227, 95],
    [0x3dffb0, 0x4a7000, 0xb9e769, 0x9dff00, 0xc8ff7a],
);
pub const RINGS_INK: Color = Color::new(
    [17, 21, 24],
    [232, 242, 248],
    [0xb8ffc8, 0x111111, 0xe6e9ec, 0xfdf0ff, 0xf2f8ff],
);
pub const PLATE: Color = Color::new(
    [250, 250, 248],
    [6, 9, 12],
    [0x000000, 0xe6e6e0, 0x1d2126, 0x140430, 0x124585],
);
pub const PLATE_EDGE: Color = Color::new(
    [198, 203, 200],
    [26, 36, 44],
    [0x0a3a18, 0x3a3a3a, 0x1d2126, 0x2e0f5c, 0x7fb2ea],
);
pub const SCREW: Color = Color::new(
    [140, 150, 156],
    [58, 74, 86],
    [0x0f5a26, 0x8a8a85, 0x1d2126, 0x3d1a6e, 0x7fb2ea],
);
pub const TAB: Color = Color::new(
    [220, 223, 219],
    [13, 20, 24],
    [0x021408, 0xd0d0ca, 0x191c21, 0x160535, 0x0e3a74],
);
pub const DEEP: Color = Color::new(
    [220, 223, 219],
    [6, 11, 15],
    [0x010c05, 0xc9c9c3, 0x121519, 0x0a0119, 0x0b3163],
);
pub const TRACK: Color = Color::new(
    [167, 175, 172],
    [37, 50, 60],
    [0x083818, 0x9a9a95, 0x2f353d, 0x331066, 0x3c74b8],
);
pub const KNOB_BASE: Color = Color::new(
    [140, 150, 156],
    [82, 103, 122],
    [0x1fb04a, 0x1f5fbf, 0x7aa2f7, 0x2de2e6, 0xffffff],
);
pub const CAP: Color = Color::new(
    [250, 250, 248],
    [10, 16, 20],
    [0x000000, 0xf7f7f3, 0x23282e, 0x140430, 0x124585],
);
pub const CAP_EDGE: Color = Color::new(
    [167, 175, 172],
    [34, 48, 58],
    [0x0d5022, 0x3a3a3a, 0x2f353d, 0x4b1d86, 0x9cc6f2],
);
/// Fixed stereo audio links, separate from coloured modulation sources.
pub const AUDIO_CABLE: Color = Color::new(
    [140, 150, 156],
    [96, 116, 134],
    [0x2fcf5c, 0xe0520f, 0x8a93a8, 0xff6ec7, 0xffd84a],
);
pub const JACK: Color = Color::new(
    [140, 150, 156],
    [86, 104, 122],
    [0x1d8a3c, 0x2a2a2a, 0x6a7380, 0x9a79c2, 0xcfe2f7],
);
pub const GROOVE: Color = Color::new(
    [167, 175, 172],
    [26, 37, 46],
    [0x062a12, 0xb5b5af, 0x262b31, 0x24104a, 0x1a5296],
);

// The earlier role names, mapped one to one onto the tokens so menus, dialogs
// and browsers keep their behavior under the new palette.
pub const BG: Color = BACKGROUND;
pub const PANEL: Color = RAISED;
pub const LINE: Color = OUTLINE;
pub const MUTED: Color = INK2;
pub const ACTIVE: Color = BLUE;
pub const SELECTED: Color = BLUE_WASH;
pub const PRIMARY: Color = BLUE_WASH;
pub const ON_PRIMARY: Color = BLUE;
pub const EDGE: Color = INK3;
pub const NAV: Color = WELL;
pub const NOTICE: Color = AMBER_WASH;
pub const DANGER: Color = RED;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect(pub i32, pub i32, pub i32, pub i32);
impl Rect {
    pub fn intersection(self, other: Self) -> Self {
        let x = self.0.max(other.0);
        let y = self.1.max(other.1);
        Self(
            x,
            y,
            (self.0 + self.2)
                .min(other.0 + other.2)
                .saturating_sub(x)
                .max(0),
            (self.1 + self.3)
                .min(other.1 + other.3)
                .saturating_sub(y)
                .max(0),
        )
    }
    pub fn contains(self, x: i32, y: i32) -> bool {
        x >= self.0 && y >= self.1 && x < self.0 + self.2 && y < self.1 + self.3
    }
}
/// The type scale's two widths and two weights .
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Face {
    Regular,
    Bold,
    Condensed,
}
impl Face {
    fn index(self) -> usize {
        match self {
            Face::Regular => 0,
            Face::Bold => 1,
            Face::Condensed => 2,
        }
    }
}
/// The lettering a skin draws its three faces with. Classic Dark and Light,
/// Synthwave and Blueprint keep DejaVu; the others use bundled open-licence
/// faces compiled into the program, parsed only when their skin is shown.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Typeface {
    DejaVu,
    /// JetBrains Mono for Matrix.
    Mono,
    /// Barlow for Panel's module lettering.
    Grotesk,
    /// Inter for Slate.
    Sans,
}
impl Typeface {
    pub fn of(theme: Theme) -> Self {
        match theme {
            Theme::Matrix | Theme::SlateMono => Typeface::Mono,
            Theme::Panel | Theme::PanelDark => Typeface::Grotesk,
            Theme::Slate => Typeface::Sans,
            _ => Typeface::DejaVu,
        }
    }
    /// Pixel size per point of the layout's DejaVu-based type scale, so each
    /// face keeps DejaVu's cap height or, where it runs wider, its widths.
    fn scale(self, face: Face) -> f32 {
        match (self, face) {
            (Typeface::DejaVu, _) => 1.,
            (Typeface::Mono, Face::Condensed) => 0.84,
            (Typeface::Mono, _) => 0.92,
            (Typeface::Grotesk, _) => 1.04,
            (Typeface::Sans, Face::Condensed) => 0.95,
            (Typeface::Sans, _) => 1.,
        }
    }
    /// Regular, bold and condensed font files; DejaVu comes from the host.
    fn embedded(self) -> Option<[&'static [u8]; 3]> {
        match self {
            Typeface::DejaVu => None,
            Typeface::Mono => Some([
                include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
                include_bytes!("../fonts/JetBrainsMono-Bold.ttf"),
                include_bytes!("../fonts/JetBrainsMono-Regular.ttf"),
            ]),
            Typeface::Grotesk => Some([
                include_bytes!("../fonts/Barlow-Medium.ttf"),
                include_bytes!("../fonts/Barlow-SemiBold.ttf"),
                include_bytes!("../fonts/BarlowCondensed-Medium.ttf"),
            ]),
            Typeface::Sans => Some([
                include_bytes!("../fonts/Inter-Regular.ttf"),
                include_bytes!("../fonts/Inter-SemiBold.ttf"),
                include_bytes!("../fonts/Inter-Regular.ttf"),
            ]),
        }
    }
}
// Fixed cable geometry only. Colour, background and clip remain live at replay.
// The mask cache retains at most12MiB of coverage/alpha data and384 keys.
// Both widths of all56 cables must fit during ordinary focus changes.
#[derive(Debug)]
pub(super) struct StrokeMask {
    bounds: Rect,
    opaque: Vec<u32>,
    edges: Vec<(u32, f32)>,
    alpha: Vec<Rect>,
}
impl StrokeMask {
    fn coverage(&mut self, index: u32, a: f32) {
        if a == 1. {
            self.opaque.push(index);
        } else if a > 0. {
            self.edges.push((index, a));
        }
    }
    fn bytes(&self) -> usize {
        self.opaque.capacity() * std::mem::size_of::<u32>()
            + self.edges.capacity() * std::mem::size_of::<(u32, f32)>()
            + self.alpha.capacity() * std::mem::size_of::<Rect>()
    }
}
impl PartialEq for StrokeMask {
    fn eq(&self, other: &Self) -> bool {
        // Rebuilt masks conservatively dirty the region after cache eviction.
        std::ptr::eq(self, other)
    }
}
impl Eq for StrokeMask {}
// Exact ordered AA coverage, retained independently of the pixels underneath.
// Each named component replaces its previous version. At most32 components,
// 196608 covered pixels plus8192 alpha rectangles are retained in total.
struct AaPixel {
    index: u32,
    inverse: f32,
    add: [f32; 3],
    last_input: u32,
    last_output: u32,
}
#[derive(Default)]
struct AaLayer {
    #[cfg(test)]
    evaluated: usize,
    pixels: Vec<AaPixel>,
    alpha: Vec<Rect>,
}
#[derive(Clone, Copy, PartialEq)]
enum ScenePass {
    All,
    Furniture,
    Live,
}
struct PixelPatch {
    version: String,
    underlay: Vec<u8>,
    pixels: Vec<(u32, u32, u32)>,
}
struct ResidentPicture {
    revision: u64,
    version: String,
    backdrop: Vec<u8>,
}
pub struct Painter {
    retained: retained::Retained,
    pub pixels: Vec<u8>,
    pub theme: Theme,
    pub brightness: u8,
    /// The encoder is changing the focused value: its focus brackets close
    /// into a frame until Select keeps or Escape restores the value.
    pub editing: bool,
    /// A dialog or sheet is open above the screen being drawn: that screen
    /// shows no focus marks, so only the dialog's selection is marked.
    pub hide_focus: bool,
    /// What the skin changes beyond colour (layouts, wires, plates, dials);
    /// part of every scene key.
    pub interface: crate::appearance::Interface,
    // Transient replay proof for the current dirty region, never cached input.
    clip_opaque: bool,
    #[cfg(test)]
    skipped_alpha_regions: usize,
    #[cfg(test)]
    pub(crate) reference_aa: bool,
    #[cfg(test)]
    pub(crate) bypass_aa_cache: bool,
    #[cfg(test)]
    diagnostic_geometry_only: bool,
    #[cfg(test)]
    diagnostic_count_coverages: bool,
    #[cfg(test)]
    pub(crate) profile: Option<std::rc::Rc<tests::Profile>>,
    scene_pass: ScenePass,
    scene_counter: u64,
    scene_revisions: HashMap<String, u64>,
    active_scene: Option<(String, Rect, u64)>,
    resident_pictures: HashMap<String, ResidentPicture>,
    dynamic_scope: bool,
    pixel_patches: HashMap<String, PixelPatch>,
    stroke_distances: Vec<f32>,
    stroke_touched: Vec<u32>,
    aa_layers: HashMap<String, (String, AaLayer)>,
    aa_recording: Option<AaLayer>,
    stroke_masks: HashMap<Vec<u32>, Rc<StrokeMask>>,
    stroke_bundles: Vec<stroke_bundle::Version>,
    shape_masks: HashMap<Vec<u32>, Rc<StrokeMask>>,
    #[cfg(test)]
    stroke_mask_resets: usize,
    clip: Rect,
    fonts: Rc<[Font; 3]>,
    typeface: Typeface,
    typefaces: HashMap<Typeface, Rc<[Font; 3]>>,
    layers: HashMap<String, Vec<u8>>,
    layer_versions: HashMap<String, String>,
    glyphs: HashMap<(Face, char, u16), (Metrics, Vec<u8>)>,
    /// Layout audit: when set, every text draw is logged with its face,
    /// size and box. Desktop preview only; never set on the device.
    pub audit: Option<Vec<TextBox>>,
}

/// One drawn text run as the layout audit sees it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct TextBox {
    /// "text", "knob" (size = radius, x/y = centre) or "fill" (opaque area).
    pub kind: &'static str,
    pub face: &'static str,
    pub size: u16,
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub text: String,
    pub clip: [i32; 4],
}
impl Painter {
    fn ink(&self, color: Color) -> Ink {
        Ink(color.0[self.theme.index()])
    }
    /// Show a skin: its colours, and its lettering when that differs.
    /// Parsed letterings stay for the session, so turning through
    /// Appearance parses each at most once.
    pub fn set_theme(&mut self, theme: Theme) {
        self.theme = theme;
        let wanted = Typeface::of(theme);
        if wanted == self.typeface {
            return;
        }
        if !self.typefaces.contains_key(&wanted) {
            let Some(fonts) = Self::parse(wanted) else {
                return;
            };
            self.typefaces.insert(wanted, Rc::new(fonts));
        }
        self.fonts = self.typefaces[&wanted].clone();
        self.typeface = wanted;
        self.glyphs.clear();
    }
    fn parse(typeface: Typeface) -> Option<[Font; 3]> {
        let [regular, bold, condensed] = typeface.embedded()?;
        let font = |bytes: &[u8]| Font::from_bytes(bytes, FontSettings::default()).ok();
        Some([font(regular)?, font(bold)?, font(condensed)?])
    }
    /// The pixel size a layout size draws at in the shown lettering.
    fn px(&self, face: Face, size: u16) -> f32 {
        size as f32 * self.typeface.scale(face)
    }
    pub fn new() -> Result<Self, String> {
        let paths = [
            std::env::var("GR1_UI_FONT").unwrap_or_default(),
            "/System/Library/Fonts/Supplemental/Arial.ttf".into(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".into(),
            "/usr/share/fonts/TTF/DejaVuSans.ttf".into(),
        ];
        let (path, bytes) = paths
            .iter()
            .find_map(|p| std::fs::read(p).ok().map(|bytes| (p.clone(), bytes)))
            .ok_or("Set GR1_UI_FONT to a TrueType font path")?;
        let regular = Font::from_bytes(bytes, FontSettings::default()).map_err(str::to_string)?;
        // The device package keeps every face beside the regular one; a source
        // checkout keeps the two added DejaVu faces in ui/fonts.
        let directories = [
            Path::new(&path).parent().map(Path::to_path_buf),
            Some(Path::new(env!("CARGO_MANIFEST_DIR")).join("fonts")),
        ];
        let face = |name: &str| {
            let found = directories
                .iter()
                .flatten()
                .find_map(|dir| std::fs::read(dir.join(name)).ok())
                .and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok());
            found.unwrap_or_else(|| {
                eprintln!("GR-1 Phoenix: {name} not found; drawing it with the regular face");
                regular.clone()
            })
        };
        // Skin exploration may name other faces; the default is DejaVu.
        let chosen = |var: &str, name: &str| {
            std::env::var(var)
                .ok()
                .and_then(|path| std::fs::read(path).ok())
                .and_then(|bytes| Font::from_bytes(bytes, FontSettings::default()).ok())
                .unwrap_or_else(|| face(name))
        };
        let bold = chosen("GR1_UI_FONT_BOLD", "DejaVuSans-Bold.ttf");
        let condensed = chosen("GR1_UI_FONT_CONDENSED", "DejaVuSansCondensed.ttf");
        let dejavu = Rc::new([regular, bold, condensed]);
        Ok(Self {
            retained: retained::Retained::default(),
            pixels: vec![0; 800 * 480 * 4],
            theme: Theme::default(),
            brightness: 100,
            editing: false,
            hide_focus: false,
            interface: Default::default(),
            clip_opaque: false,
            #[cfg(test)]
            skipped_alpha_regions: 0,
            #[cfg(test)]
            reference_aa: false,
            #[cfg(test)]
            bypass_aa_cache: false,
            #[cfg(test)]
            diagnostic_geometry_only: false,
            #[cfg(test)]
            diagnostic_count_coverages: false,
            #[cfg(test)]
            profile: None,
            scene_pass: ScenePass::All,
            scene_counter: 0,
            scene_revisions: HashMap::new(),
            active_scene: None,
            resident_pictures: HashMap::new(),
            dynamic_scope: false,
            pixel_patches: HashMap::new(),
            stroke_distances: vec![f32::INFINITY; 800 * 480],
            stroke_touched: Vec::new(),
            aa_layers: HashMap::new(),
            aa_recording: None,
            stroke_masks: HashMap::new(),
            stroke_bundles: Vec::new(),
            shape_masks: HashMap::new(),
            #[cfg(test)]
            stroke_mask_resets: 0,
            clip: Rect(0, 0, 800, 480),
            fonts: dejavu.clone(),
            typeface: Typeface::DejaVu,
            typefaces: HashMap::from([(Typeface::DejaVu, dejavu)]),
            layers: HashMap::new(),
            layer_versions: HashMap::new(),
            glyphs: HashMap::new(),
            audit: None,
        })
    }
    fn paint_enabled(&self) -> bool {
        self.scene_pass == ScenePass::All
            || (self.scene_pass == ScenePass::Live) == self.dynamic_scope
    }
    pub fn live(&mut self, draw: impl FnOnce(&mut Self)) {
        if self.scene_pass == ScenePass::Furniture {
            return;
        }
        let old = self.dynamic_scope;
        self.dynamic_scope = true;
        draw(self);
        self.dynamic_scope = old;
    }
    pub fn furniture(&mut self, draw: impl FnOnce(&mut Self)) {
        if self.scene_pass == ScenePass::Live {
            return;
        }
        let old = self.dynamic_scope;
        self.dynamic_scope = false;
        draw(self);
        self.dynamic_scope = old;
    }
    pub fn scene(
        &mut self,
        slot: &str,
        version: &str,
        r: Rect,
        mut draw: impl FnMut(&mut Self, bool),
    ) {
        if self.recording() {
            self.rect(r, BACKGROUND);
            draw(self, false);
            return;
        }
        #[cfg(test)]
        if self.bypass_aa_cache || self.reference_aa {
            self.rect(r, BACKGROUND);
            draw(self, false);
            return;
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 23);
        let key = format!(
            "scene:{:?}:{}:{:?}:{slot}:{version}",
            self.theme, self.brightness, self.interface
        );
        let scene_slot = format!("scene:{slot}");
        if self.layer_versions.get(&scene_slot) != Some(&key) {
            if let Some(old) = self.layer_versions.insert(scene_slot.clone(), key.clone()) {
                self.layers.remove(&old);
            }
        }
        if !self.layers.contains_key(&key) {
            self.rect(r, BACKGROUND);
            self.scene_pass = ScenePass::Furniture;
            draw(self, true);
            self.layers.insert(key.clone(), self.save(r));
            self.scene_counter = self.scene_counter.wrapping_add(1);
            self.scene_revisions
                .insert(scene_slot.clone(), self.scene_counter);
        }
        self.scene_pass = ScenePass::All;
        if let Some(pixels) = self.layers.remove(&key) {
            self.restore(r, &pixels);
            self.layers.insert(key.clone(), pixels);
        }
        self.scene_pass = ScenePass::Live;
        self.active_scene = Some((key, r, self.scene_revisions[&scene_slot]));
        draw(self, false);
        self.active_scene = None;
        self.scene_pass = ScenePass::All;
    }
    /// Sparse exact output over a validated underlying image. Unchanged holes
    /// are not replayed, so a nearby live marker cannot be frozen by this cache.
    pub fn pixel_patch(
        &mut self,
        slot: &str,
        version: &str,
        r: Rect,
        draw: impl FnOnce(&mut Self),
    ) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.bypass_aa_cache || self.reference_aa {
            draw(self);
            return;
        }
        #[cfg(test)]
        let validation = tests::measure(self, 17);
        let r = r.intersection(self.clip).intersection(Rect(0, 0, 800, 480));
        let version = format!(
            "{:?}:{}:{:?}:{r:?}:{version}",
            self.theme, self.brightness, self.clip
        );
        if let Some(patch) = self.pixel_patches.remove(slot) {
            if patch.version == version
                && (0..r.3).all(|y| {
                    let row = ((r.1 + y) as usize * 800 + r.0 as usize) * 4;
                    let local = y as usize * r.2 as usize * 4;
                    self.pixels[row..row + r.2 as usize * 4]
                        == patch.underlay[local..local + r.2 as usize * 4]
                })
            {
                #[cfg(test)]
                drop(validation);
                #[cfg(test)]
                let _replay = tests::measure(self, 18);
                for (i, _, output) in &patch.pixels {
                    self.pixels[*i as usize..*i as usize + 4]
                        .copy_from_slice(&output.to_ne_bytes());
                }
                self.pixel_patches.insert(slot.into(), patch);
                return;
            }
        }
        #[cfg(test)]
        drop(validation);
        let before = self.save(r);
        draw(self);
        let mut pixels = Vec::new();
        for y in 0..r.3 {
            for x in 0..r.2 {
                let local = (y as usize * r.2 as usize + x as usize) * 4;
                let i = ((r.1 + y) as usize * 800 + (r.0 + x) as usize) * 4;
                let input = u32::from_ne_bytes(before[local..local + 4].try_into().unwrap());
                let output = u32::from_ne_bytes(self.pixels[i..i + 4].try_into().unwrap());
                if input != output {
                    if pixels.len() == 65536 {
                        return;
                    }
                    pixels.push((i as u32, input, output));
                }
            }
        }
        if pixels.len() <= 65536 {
            let capacity = self
                .pixel_patches
                .values()
                .map(|p| p.pixels.capacity())
                .sum::<usize>();
            let underlay = self
                .pixel_patches
                .values()
                .map(|p| p.underlay.capacity())
                .sum::<usize>();
            if self.pixel_patches.len() >= 32
                || capacity + pixels.capacity() > 196608
                || underlay + before.capacity() > 2 * 1024 * 1024
            {
                self.pixel_patches.clear();
            }
            self.pixel_patches.insert(
                slot.into(),
                PixelPatch {
                    version,
                    underlay: before,
                    pixels,
                },
            );
        }
    }
    /// A configured diagram becomes part of its page's existing furniture.
    /// A changed diagram patches only its own rectangle, never the whole page.
    pub fn resident_picture(
        &mut self,
        slot: &str,
        version: &str,
        r: Rect,
        draw: impl FnOnce(&mut Self),
    ) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.bypass_aa_cache || self.reference_aa {
            draw(self);
            return;
        }
        let Some((scene, body, revision)) = self.active_scene.clone() else {
            self.picture(slot, version, r, draw);
            return;
        };
        let r = r.intersection(body).intersection(Rect(0, 0, 800, 480));
        let version = format!("{:?}:{}:{r:?}:{version}", self.theme, self.brightness);
        let old = self.resident_pictures.remove(slot);
        if let Some(part) = old.as_ref() {
            if part.revision == revision && part.version == version {
                self.resident_pictures.insert(slot.into(), old.unwrap());
                return;
            }
        }
        let backdrop = if let Some(part) =
            old.filter(|p| p.revision == revision && p.backdrop.len() == (r.2 * r.3 * 4) as usize)
        {
            self.restore(r, &part.backdrop);
            part.backdrop
        } else {
            self.save(r)
        };
        draw(self);
        if let Some(mut furniture) = self.layers.remove(&scene) {
            for y in r.1..r.1 + r.3 {
                let source = (y as usize * 800 + r.0 as usize) * 4;
                let target =
                    ((y - body.1) as usize * body.2 as usize + (r.0 - body.0) as usize) * 4;
                furniture[target..target + r.2 as usize * 4]
                    .copy_from_slice(&self.pixels[source..source + r.2 as usize * 4]);
            }
            self.layers.insert(scene, furniture);
        }
        if self.resident_pictures.len() >= 8 {
            self.resident_pictures.clear();
        }
        self.resident_pictures.insert(
            slot.into(),
            ResidentPicture {
                revision,
                version,
                backdrop,
            },
        );
    }
    pub fn picture(&mut self, slot: &str, version: &str, r: Rect, draw: impl FnOnce(&mut Self)) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.bypass_aa_cache || self.reference_aa {
            draw(self);
            return;
        }
        self.layer_version(slot, version, r, draw);
    }
    fn font(&self, face: Face) -> &Font {
        &self.fonts[face.index()]
    }
    /// Log a non-text element for the layout audit.
    pub fn audit_item(&mut self, kind: &'static str, r: Rect, size: u16, label: &str) {
        let clip = [self.clip.0, self.clip.1, self.clip.2, self.clip.3];
        if let Some(audit) = &mut self.audit {
            audit.push(TextBox {
                kind,
                face: "",
                size,
                x: r.0,
                y: r.1,
                width: r.2,
                text: label.to_string(),
                clip: [clip[0], clip[1], clip[2], clip[3].max(r.3)],
            });
        }
    }
    pub fn rect(&mut self, r: Rect, color: Color) {
        if self.audit.is_some() && r.2 * r.3 >= 3000 {
            self.audit_item("fill", r, r.3.clamp(0, 480) as u16, "");
        }
        if self.recording() && self.record(r, Op::Rect(r, self.ink(color))) {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        let color = color.rgb(self.theme, self.brightness);
        let rgba = [color[0], color[1], color[2], 255];
        let r = r.intersection(self.clip);
        let start = r.0.clamp(0, 800) as usize * 4;
        let end = (r.0 + r.2).clamp(0, 800) as usize * 4;
        for y in r.1.max(0)..(r.1 + r.3).min(480) {
            let row = y as usize * 800 * 4;
            #[cfg(all(target_arch = "arm", target_os = "linux"))]
            {
                fill_rect_row_neon(&mut self.pixels[row + start..row + end], rgba);
                continue;
            }
            #[cfg(not(all(target_arch = "arm", target_os = "linux")))]
            for pixel in self.pixels[row + start..row + end].chunks_exact_mut(4) {
                pixel.copy_from_slice(&rgba);
            }
        }
    }
    /// Keep ordered overlapping marks in one retained command per live row.
    pub fn rect_batch(&mut self, rects: Vec<(Rect, Color)>) {
        if rects.is_empty() {
            return;
        }
        if self.recording() {
            let mut bounds = rects[0].0;
            for (r, _) in &rects[1..] {
                let x = bounds.0.min(r.0);
                let y = bounds.1.min(r.1);
                bounds = Rect(
                    x,
                    y,
                    (bounds.0 + bounds.2).max(r.0 + r.2) - x,
                    (bounds.1 + bounds.3).max(r.1 + r.3) - y,
                );
            }
            let rects = rects.into_iter().map(|(r, c)| (r, self.ink(c))).collect();
            self.record(bounds, Op::RectBatch(rects));
            return;
        }
        self.raster_rect_batch(&rects);
    }
    fn raster_rect_batch(&mut self, rects: &[(Rect, Color)]) {
        for (r, color) in rects {
            self.rect(*r, *color);
        }
    }
    pub fn columns(&mut self, picture: &Rc<ColumnPicture>, color: Color) {
        if self.recording()
            && self.record(
                picture.bounds,
                Op::Columns(picture.clone(), self.ink(color)),
            )
        {
            return;
        }
        self.raster_columns(picture, color, &[]);
    }
    pub fn tinted_columns(
        &mut self,
        picture: &Rc<ColumnPicture>,
        color: Color,
        tints: [ColumnTint; 4],
    ) {
        #[cfg(test)]
        if self.bypass_aa_cache {
            self.reference_tinted_columns(picture, color, tints);
            return;
        }
        if self.recording()
            && self.record(
                picture.bounds,
                Op::TintedColumns(Box::new(TintedColumns {
                    picture: picture.clone(),
                    color,
                    tints,
                })),
            )
        {
            return;
        }
        self.raster_columns(picture, color, &tints);
    }
    /// Independent pre-optimization rectangle composition for composed UI checks.
    #[cfg(test)]
    fn reference_tinted_columns(
        &mut self,
        picture: &ColumnPicture,
        color: Color,
        tints: [ColumnTint; 4],
    ) {
        let clip = self.clip.intersection(picture.bounds);
        for &(x, top, bottom) in &picture.spans {
            self.rect(Rect(x, top, 1, bottom - top + 1).intersection(clip), color);
        }
        for tint in tints {
            let range = Rect(
                tint.start,
                picture.bounds.1,
                (tint.end - tint.start).max(0),
                picture.bounds.3,
            )
            .intersection(clip);
            for &(x, top, bottom) in &picture.spans {
                self.rect(
                    Rect(x, top, 1, bottom - top + 1).intersection(range),
                    tint.color,
                );
            }
        }
    }
    fn raster_columns(&mut self, picture: &ColumnPicture, color: Color, tints: &[ColumnTint]) {
        if !self.paint_enabled() {
            return;
        }
        let clip = self
            .clip
            .intersection(picture.bounds)
            .intersection(Rect(0, 0, 800, 480));
        if clip.2 <= 0 || clip.3 <= 0 {
            return;
        }
        let start = picture.spans.partition_point(|(x, ..)| *x < clip.0);
        let end = picture
            .spans
            .partition_point(|(x, ..)| *x < clip.0 + clip.2);
        let rgba = |c: Color| {
            let [r, g, b] = c.rgb(self.theme, self.brightness);
            [r, g, b, 255]
        };
        let base = rgba(color);
        let mut palette = [base; 4];
        for (pixel, tint) in palette.iter_mut().zip(tints) {
            *pixel = rgba(tint.color);
        }
        for &(x, top, bottom) in &picture.spans[start..end] {
            let top = top.max(clip.1);
            let bottom = bottom.min(clip.1 + clip.3 - 1);
            if top > bottom {
                continue;
            }
            let pixel = tints
                .iter()
                .enumerate()
                .rev()
                .find(|(_, t)| x >= t.start && x < t.end)
                .map_or(base, |(n, _)| palette[n]);
            for y in top..=bottom {
                let offset = ((y * 800 + x) * 4) as usize;
                self.pixels[offset..offset + 4].copy_from_slice(&pixel);
            }
        }
    }
    pub fn round_rect(&mut self, r: Rect, radius: i32, color: Color) {
        if self.audit.is_some() && r.2 * r.3 >= 3000 {
            self.audit_item("fill", r, r.3.clamp(0, 480) as u16, "");
        }
        if self.recording() && self.record(r, Op::Round(r, radius, self.ink(color))) {
            return;
        }
        let radius = radius.min(r.2 / 2).min(r.3 / 2).max(0);
        for row in 0..r.3 {
            let dy = if row < radius {
                radius - row - 1
            } else if row >= r.3 - radius {
                row - (r.3 - radius)
            } else {
                0
            };
            let inset = if dy > 0 {
                radius - ((radius * radius - dy * dy) as f32).sqrt() as i32
            } else {
                0
            };
            self.rect(Rect(r.0 + inset, r.1 + row, r.2 - 2 * inset, 1), color);
        }
    }
    pub fn clear(&mut self) {
        self.clip = Rect(0, 0, 800, 480);
        self.rect(Rect(0, 0, 800, 480), BG);
    }
    pub fn clear_around(&mut self, body: Rect) {
        self.clip = Rect(0, 0, 800, 480);
        self.rect(Rect(0, 0, 800, body.1), BG);
        self.rect(Rect(0, body.1 + body.3, 800, 480 - body.1 - body.3), BG);
    }
    pub fn clip(&mut self, bounds: Option<Rect>) {
        self.clip = bounds.unwrap_or(Rect(0, 0, 800, 480));
    }
    pub fn line(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(&[(x0 as f32, y0 as f32), (x1 as f32, y1 as f32)], 2.),
                Op::Line(x0, y0, x1, y1, self.ink(color)),
            )
        {
            return;
        }
        if x0 == x1 {
            self.rect(Rect(x0, y0.min(y1), 1, (y1 - y0).abs() + 1), color);
            return;
        }
        if y0 == y1 {
            self.rect(Rect(x0.min(x1), y0, (x1 - x0).abs() + 1, 1), color);
            return;
        }
        let steps = (x1 - x0).abs().max((y1 - y0).abs()).max(1);
        for i in 0..=steps {
            self.rect(
                Rect(x0 + (x1 - x0) * i / steps, y0 + (y1 - y0) * i / steps, 1, 1),
                color,
            );
        }
    }
    pub fn border(&mut self, r: Rect, c: Color) {
        self.rect(Rect(r.0, r.1, r.2, 1), c);
        self.rect(Rect(r.0, r.1 + r.3 - 1, r.2, 1), c);
        self.rect(Rect(r.0, r.1, 1, r.3), c);
        self.rect(Rect(r.0 + r.2 - 1, r.1, 1, r.3), c);
    }
    /// Fill a convex shape given as one horizontal span per row.
    fn spans(&mut self, rows: impl Iterator<Item = (i32, f32, f32)>, color: Color) {
        for (y, x0, x1) in rows {
            let (a, b) = (x0.round() as i32, x1.round() as i32);
            if b > a {
                self.rect(Rect(a, y, b - a, 1), color);
            }
        }
    }
    pub fn disc(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(&[(cx, cy)], radius + 2.),
                Op::Disc(cx, cy, radius, self.ink(color)),
            )
        {
            return;
        }
        let top = (cy - radius).floor() as i32;
        let bottom = (cy + radius).ceil() as i32;
        self.spans(
            (top..bottom).filter_map(|y| {
                let dy = y as f32 + 0.5 - cy;
                let half = (radius * radius - dy * dy).max(0.).sqrt();
                (half > 0.).then_some((y, cx - half, cx + half))
            }),
            color,
        );
    }
    /// An upward triangle with its base on `base` (exclusive) and apex `height` above.
    pub fn triangle_up(&mut self, cx: f32, base: i32, width: f32, height: i32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(
                    &[
                        (cx - width / 2., (base - height) as f32),
                        (cx + width / 2., base as f32),
                    ],
                    2.,
                ),
                Op::Triangle(cx, base, width, height, self.ink(color)),
            )
        {
            return;
        }
        self.spans(
            (base - height..base).map(|y| {
                let half = width / 2. * (y - (base - height)) as f32 / height.max(1) as f32;
                (y, cx - half - 0.5, cx + half + 0.5)
            }),
            color,
        );
    }
    /// A polyline drawn with square pens of `width` pixels.
    pub fn stroke(&mut self, points: &[(f32, f32)], width: i32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(points, width as f32 + 2.),
                Op::Stroke(points.to_vec(), width, self.ink(color)),
            )
        {
            return;
        }
        let offset = (width - 1) / 2;
        for pair in points.windows(2) {
            let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
            let steps = (x1 - x0).abs().max((y1 - y0).abs()).ceil().max(1.) as i32;
            let (mut last_x, mut last_y) = (i32::MIN, i32::MIN);
            for i in 0..=steps {
                let t = i as f32 / steps as f32;
                let x = (x0 + (x1 - x0) * t).round() as i32;
                let y = (y0 + (y1 - y0) * t).round() as i32;
                if (x, y) != (last_x, last_y) {
                    self.rect(Rect(x - offset, y - offset, width, width), color);
                    (last_x, last_y) = (x, y);
                }
            }
        }
    }
    pub fn outline(&mut self, r: Rect, width: i32, color: Color) {
        self.rect(Rect(r.0, r.1, r.2, width), color);
        self.rect(Rect(r.0, r.1 + r.3 - width, r.2, width), color);
        self.rect(Rect(r.0, r.1, width, r.3), color);
        self.rect(Rect(r.0 + r.2 - width, r.1, width, r.3), color);
    }
    /// Text in a face; `y + size` is the baseline. Returns the end x.
    pub fn text_in(
        &mut self,
        face: Face,
        x: i32,
        y: i32,
        size: u16,
        text: &str,
        color: Color,
    ) -> i32 {
        if self.audit.is_some() && !text.trim().is_empty() {
            let width = self.width_in(face, text, size).round() as i32;
            let clip = [self.clip.0, self.clip.1, self.clip.2, self.clip.3];
            if let Some(audit) = &mut self.audit {
                audit.push(TextBox {
                    kind: "text",
                    face: match face {
                        Face::Regular => "regular",
                        Face::Bold => "bold",
                        Face::Condensed => "condensed",
                    },
                    size,
                    x,
                    y,
                    width,
                    text: text.to_string(),
                    clip,
                });
            }
        }
        if let Some(end) = self.record_text(face, x, y, size, text, color) {
            return end;
        }
        if !self.paint_enabled() {
            return x + self.width_in(face, text, size).round() as i32;
        }
        #[cfg(test)]
        if self.reference_aa {
            return tests::Reference(self).text_in(face, x, y, size, text, color);
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 4);
        let color = color.rgb(self.theme, self.brightness);
        let mut px = x as f32;
        let pixels = self.px(face, size);
        for ch in text.chars() {
            let font = &self.fonts[face.index()];
            let (m, bits) = self
                .glyphs
                .entry((face, ch, size))
                .or_insert_with(|| font.rasterize(ch, pixels));
            let top = y + size as i32 - m.height as i32 - m.ymin;
            let left = px.round() as i32 + m.xmin;
            for row in 0..m.height {
                for col in 0..m.width {
                    let xx = left + col as i32;
                    let yy = top + row as i32;
                    if !(0..800).contains(&xx)
                        || !(0..480).contains(&yy)
                        || !self.clip.contains(xx, yy)
                    {
                        continue;
                    }
                    let a = bits[row * m.width + col] as u32;
                    let i = (yy as usize * 800 + xx as usize) * 4;
                    if a == 0 {
                        continue;
                    }
                    if a == 255 {
                        self.pixels[i..i + 3].copy_from_slice(&color);
                        continue;
                    }
                    for (k, c) in color.iter().enumerate() {
                        self.pixels[i + k] =
                            ((self.pixels[i + k] as u32 * (255 - a) + *c as u32 * a) / 255) as u8;
                    }
                }
            }
            px += m.advance_width;
        }
        px.round() as i32
    }
    pub fn text(&mut self, x: i32, y: i32, size: u16, text: &str, color: Color) {
        self.text_in(Face::Regular, x, y, size, text, color);
    }
    pub fn text_centered(
        &mut self,
        face: Face,
        x: f32,
        y: f32,
        size: u16,
        text: &str,
        color: Color,
    ) {
        let mut pen = 0f32;
        let (mut left, mut right, mut top, mut bottom) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for ch in text.chars() {
            let m = self.font(face).metrics(ch, self.px(face, size));
            if m.width != 0 && m.height != 0 {
                left = left.min(pen.round() + m.xmin as f32);
                right = right.max(pen.round() + m.xmin as f32 + m.width as f32);
                let t = size as f32 - m.height as f32 - m.ymin as f32;
                top = top.min(t);
                bottom = bottom.max(t + m.height as f32);
            }
            pen += m.advance_width;
        }
        if left != f32::MAX {
            self.text_in(
                face,
                (x - (left + right) / 2.).round() as i32,
                (y - (top + bottom) / 2.).round() as i32,
                size,
                text,
                color,
            );
        }
    }
    /// Right-aligned text ending at `right`; returns its start x.
    pub fn text_right(
        &mut self,
        face: Face,
        right: i32,
        y: i32,
        size: u16,
        text: &str,
        color: Color,
    ) -> i32 {
        let x = right - self.width_in(face, text, size).round() as i32;
        self.text_in(face, x, y, size, text, color);
        x
    }
    /// Text shortened with an ellipsis to fit `width`; returns the end x.
    pub fn fit_in(
        &mut self,
        face: Face,
        x: i32,
        y: i32,
        size: u16,
        width: i32,
        text: &str,
        color: Color,
    ) -> i32 {
        let mut result = String::new();
        let mut total = 0.;
        let reserve = self
            .font(face)
            .metrics('.', self.px(face, size))
            .advance_width
            * 3.;
        for ch in text.chars() {
            let advance = self
                .font(face)
                .metrics(ch, self.px(face, size))
                .advance_width;
            if total + advance > width as f32 {
                while self.width_in(face, &result, size) + reserve > width as f32 {
                    if result.pop().is_none() {
                        break;
                    }
                }
                result.push_str("...");
                break;
            }
            total += advance;
            result.push(ch);
        }
        self.text_in(face, x, y, size, &result, color)
    }
    /// Text centred on `cx`, shortened with an ellipsis beyond `width`.
    #[allow(clippy::too_many_arguments)]
    pub fn fit_centered(
        &mut self,
        face: Face,
        cx: i32,
        y: i32,
        size: u16,
        width: i32,
        text: &str,
        color: Color,
    ) -> i32 {
        let w = self.width_in(face, text, size).ceil() as i32;
        if w <= width {
            self.text_in(face, cx - w / 2, y, size, text, color)
        } else {
            self.fit_in(face, cx - width / 2, y, size, width, text, color)
        }
    }
    pub fn fit(&mut self, x: i32, y: i32, size: u16, width: i32, text: &str, color: Color) {
        self.fit_in(Face::Regular, x, y, size, width, text, color);
    }
    pub fn width_in(&self, face: Face, text: &str, size: u16) -> f32 {
        #[cfg(test)]
        let _scope = tests::measure(self, 5);
        let font = self.font(face);
        let pixels = self.px(face, size);
        text.chars()
            .map(|ch| font.metrics(ch, pixels).advance_width)
            .sum()
    }
    pub fn wrap(&mut self, x: i32, y: i32, width: usize, text: &str, color: Color) {
        let mut line = String::new();
        let mut yy = y;
        for word in text.split_whitespace() {
            if line.len() + word.len() + 1 > width {
                self.text(x, yy, 14, &line, color);
                line.clear();
                yy += 21;
            }
            if !line.is_empty() {
                line.push(' ')
            }
            line.push_str(word);
        }
        self.text(x, yy, 14, &line, color);
    }
    /// The pixels of `r` (inside the screen), to put back later with `restore`.
    pub fn save(&self, r: Rect) -> Vec<u8> {
        #[cfg(test)]
        let _scope = tests::measure(self, 3);
        let r = r.intersection(Rect(0, 0, 800, 480));
        let mut out = Vec::with_capacity((r.2.max(0) * r.3.max(0) * 4) as usize);
        for y in r.1..r.1 + r.3 {
            let row = (y as usize * 800 + r.0 as usize) * 4;
            out.extend_from_slice(&self.pixels[row..row + r.2 as usize * 4]);
        }
        out
    }
    /// Put back pixels taken with `save` from the same rectangle.
    pub fn restore(&mut self, r: Rect, pixels: &[u8]) {
        let recorded = r.intersection(Rect(0, 0, 800, 480));
        if self.recording() && pixels.len() == (recorded.2.max(0) * recorded.3.max(0) * 4) as usize
        {
            self.record(recorded, Op::Bitmap(recorded, pixels.to_vec()));
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 3);
        let r = r.intersection(Rect(0, 0, 800, 480));
        let width = r.2.max(0) as usize * 4;
        if pixels.len() != width * r.3.max(0) as usize {
            return;
        }
        if r.0 == 0 && r.2 == 800 {
            let start = r.1 as usize * 800 * 4;
            self.pixels[start..start + pixels.len()].copy_from_slice(pixels);
            return;
        }
        for (i, y) in (r.1..r.1 + r.3).enumerate() {
            let row = (y as usize * 800 + r.0 as usize) * 4;
            self.pixels[row..row + width].copy_from_slice(&pixels[i * width..(i + 1) * width]);
        }
    }
    /// Cached static furniture. Keys include theme, brightness and geometry.
    pub fn layer(&mut self, key: &str, r: Rect, draw: impl FnOnce(&mut Self)) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        let key = format!("{:?}:{}:{}:{:?}", self.theme, self.brightness, key, r);
        if let Some(pixels) = self.layers.remove(&key) {
            self.restore(r, &pixels);
            self.layers.insert(key, pixels);
        } else {
            draw(self);
            if self.layers.len() >= 256 {
                self.layers.clear();
            }
            self.layers.insert(key, self.save(r));
        }
    }
    /// One replaceable cached layer for a signal picture's current settings.
    pub fn layer_version(
        &mut self,
        slot: &str,
        version: &str,
        r: Rect,
        draw: impl FnOnce(&mut Self),
    ) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        let key = format!("{:?}:{}:{}:{:?}", self.theme, self.brightness, version, r);
        if self.layer_versions.get(slot) != Some(&key) {
            if let Some(old) = self.layer_versions.insert(slot.into(), key.clone()) {
                self.layers.remove(&old);
            }
            draw(self);
            self.layers.insert(key, self.save(r));
        } else if let Some(pixels) = self.layers.remove(&key) {
            self.restore(r, &pixels);
            self.layers.insert(key, pixels);
        } else {
            draw(self);
            self.layers.insert(key, self.save(r));
        }
    }
    /// Retain only AA operations; the closure must contain AA primitives alone.
    /// Replaying the ordered blend operations preserves changing backgrounds.
    pub fn aa_layer(&mut self, slot: &str, version: &str, draw: impl FnOnce(&mut Self)) {
        if self.recording() {
            draw(self);
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.reference_aa || self.bypass_aa_cache {
            draw(self);
            return;
        }
        let version = format!(
            "{:?}:{}:{:?}:{version}",
            self.theme, self.brightness, self.clip
        );
        if let Some((old, mut layer)) = self.aa_layers.remove(slot) {
            if old == version {
                for r in &layer.alpha {
                    for y in r.1..r.1 + r.3 {
                        let start = (y as usize * 800 + r.0 as usize) * 4;
                        for pixel in
                            self.pixels[start..start + r.2 as usize * 4].chunks_exact_mut(4)
                        {
                            pixel[3] = 255;
                        }
                    }
                }
                for op in &mut layer.pixels {
                    let i = op.index as usize;
                    let input = u32::from_ne_bytes(self.pixels[i..i + 4].try_into().unwrap());
                    if input == op.last_input {
                        self.pixels[i..i + 4].copy_from_slice(&op.last_output.to_ne_bytes());
                        continue;
                    }
                    let pixel = &mut self.pixels[i..i + 4];
                    if op.inverse == 0. {
                        for k in 0..3 {
                            pixel[k] = op.add[k] as u8;
                        }
                    } else {
                        for k in 0..3 {
                            pixel[k] = (pixel[k] as f32 * op.inverse + op.add[k]).round() as u8;
                        }
                    }
                    op.last_input = input;
                    op.last_output = u32::from_ne_bytes(pixel.try_into().unwrap());
                }
                self.aa_layers.insert(slot.into(), (old, layer));
                return;
            }
        }
        debug_assert!(self.aa_recording.is_none());
        self.aa_recording = Some(AaLayer::default());
        draw(self);
        if let Some(layer) = self.aa_recording.take() {
            let pixels = self
                .aa_layers
                .values()
                .map(|(_, l)| l.pixels.capacity())
                .sum::<usize>();
            let alpha = self
                .aa_layers
                .values()
                .map(|(_, l)| l.alpha.capacity())
                .sum::<usize>();
            if self.aa_layers.len() >= 32
                || pixels + layer.pixels.capacity() > 196608
                || alpha + layer.alpha.capacity() > 8192
            {
                self.aa_layers.clear();
            }
            self.aa_layers.insert(slot.into(), (version, layer));
        }
    }
    #[cfg(test)]
    pub(crate) fn diagnose_aa_component(&mut self, draw: impl Fn(&mut Self)) {
        self.profile = None;
        self.layers.clear();
        self.layer_versions.clear();
        let start = tests::cpu_seconds();
        draw(self);
        let full = tests::cpu_seconds() - start;
        self.layers.clear();
        self.layer_versions.clear();
        self.diagnostic_geometry_only = true;
        let start = tests::cpu_seconds();
        draw(self);
        let geometry = tests::cpu_seconds() - start;
        self.diagnostic_geometry_only = false;
        self.layers.clear();
        self.layer_versions.clear();
        self.diagnostic_count_coverages = true;
        self.aa_layer("diagnostic-strings", "fixed", |p| draw(p));
        self.diagnostic_count_coverages = false;
        let layer = &self.aa_layers["diagnostic-strings"].1;
        let evaluated = layer.evaluated;
        let positive = layer.pixels.len();
        let partial = layer.pixels.iter().filter(|op| op.inverse != 0.).count();
        let bbox = layer
            .alpha
            .iter()
            .map(|r| (r.2 * r.3) as usize)
            .sum::<usize>();
        let mut replay = 0.;
        for background in [0, 97, 193] {
            self.pixels.fill(background);
            let start = tests::cpu_seconds();
            self.aa_layer("diagnostic-strings", "fixed", |_| {
                panic!("diagnostic must replay")
            });
            replay += tests::cpu_seconds() - start;
        }
        eprintln!("[painter-strings-diagnosis] full_component_cpu_ms={:.3} geometry_only_cpu_ms={:.3} recorded_coverage_replay_cpu_ms={:.3} stroke_projection_pixels={evaluated} positive_blends={positive} partial_blends={partial} bbox_alpha_writes={bbox}; separate diagnostic runs: geometry-only bypasses AA raster/blend, replay bypasses geometry/distance on three varying backdrops; ordinary strict timings unchanged",full*1000.,geometry*1000.,replay*1000./3.);
    }
    #[cfg(test)]
    pub(crate) fn aa_cache_report(&self) -> String {
        let bytes = self
            .aa_layers
            .values()
            .map(|(_, l)| {
                l.pixels.capacity() * std::mem::size_of::<AaPixel>()
                    + l.alpha.capacity() * std::mem::size_of::<Rect>()
            })
            .sum::<usize>();
        let patches = self
            .pixel_patches
            .values()
            .map(|p| p.pixels.capacity() * 12)
            .sum::<usize>();
        let underlay = self
            .pixel_patches
            .values()
            .map(|p| p.underlay.capacity())
            .sum::<usize>();
        let resident = self
            .resident_pictures
            .values()
            .map(|p| p.backdrop.capacity())
            .sum::<usize>();
        let resident_slots = self.resident_pictures.len();
        let scenes = self
            .layers
            .iter()
            .filter(|(k, _)| k.starts_with("scene:"))
            .map(|(_, p)| p.capacity())
            .sum::<usize>();
        format!(
            "slots={} allocated_bytes={bytes} bound_bytes={} patch_allocated_bytes={patches} patch_bound_bytes=2359296 patch_underlay_bytes={underlay} patch_underlay_bound_bytes=2097152 furniture_allocated_bytes={scenes} resident_slots={resident_slots} resident_backdrop_bytes={resident}",
            self.aa_layers.len(),
            196608 * std::mem::size_of::<AaPixel>() + 8192 * std::mem::size_of::<Rect>()
        )
    }
    fn aa_alpha_rect(&mut self, r: Rect) {
        if let Some(layer) = &mut self.aa_recording {
            if layer.alpha.len() < 8192 {
                layer.alpha.push(r);
            } else {
                self.aa_recording = None;
            }
        }
    }
    fn coverage<const RECORD: bool>(&mut self, x: i32, y: i32, a: f32, color: [u8; 3]) {
        if !(0..800).contains(&x) || !(0..480).contains(&y) || !self.clip.contains(x, y) {
            return;
        }
        let a = a.clamp(0., 1.);
        let i = (y as usize * 800 + x as usize) * 4;
        self.pixels[i + 3] = 255;
        if a == 0. {
            return;
        }
        let input = if RECORD {
            u32::from_ne_bytes(self.pixels[i..i + 4].try_into().unwrap())
        } else {
            0
        };
        if a == 1. {
            self.pixels[i..i + 3].copy_from_slice(&color);
        } else {
            for (k, c) in color.iter().enumerate() {
                self.pixels[i + k] =
                    (self.pixels[i + k] as f32 * (1. - a) + *c as f32 * a).round() as u8;
            }
        }
        if RECORD {
            if let Some(layer) = &mut self.aa_recording {
                if layer.pixels.len() < 65536 {
                    layer.pixels.push(AaPixel {
                        index: i as u32,
                        inverse: 1. - a,
                        add: color.map(|c| c as f32 * a),
                        last_input: input,
                        last_output: u32::from_ne_bytes(self.pixels[i..i + 4].try_into().unwrap()),
                    });
                } else {
                    self.aa_recording = None;
                }
            }
        }
    }
    /// Axis-aligned SVG dashes: one coverage pass, without tiny capsules.
    pub fn dashes_aa(&mut self, a: (f32, f32), end: f32, vertical: bool, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(&[a, if vertical { (a.0, end) } else { (end, a.1) }], 2.),
                Op::Dash(a, end, vertical, self.ink(color)),
            )
        {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.diagnostic_geometry_only {
            std::hint::black_box((a, end));
            return;
        }
        if self.aa_recording.is_some() {
            self.dash_pixels::<true>(a, end, vertical, color);
        } else {
            self.dash_pixels::<false>(a, end, vertical, color);
        }
    }
    fn dash_pixels<const RECORD: bool>(
        &mut self,
        a: (f32, f32),
        end: f32,
        vertical: bool,
        color: Color,
    ) {
        let rgb = color.rgb(self.theme, self.brightness);
        let (major, minor) = if vertical { (a.1, a.0) } else { (a.0, a.1) };
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        let (c0, c1, d0, d1) = if vertical {
            (clip.1, clip.1 + clip.3, clip.0, clip.0 + clip.2)
        } else {
            (clip.0, clip.0 + clip.2, clip.1, clip.1 + clip.3)
        };
        for cross in ((minor - 0.5).floor() as i32).max(d0)..((minor + 0.5).ceil() as i32).min(d1) {
            let v =
                ((cross as f32 + 1.).min(minor + 0.5) - (cross as f32).max(minor - 0.5)).max(0.);
            for along in (major.floor() as i32).max(c0)..(end.ceil() as i32).min(c1) {
                let start = major + ((along as f32 - major) / 5.).floor() * 5.;
                let u = ((along as f32 + 1.).min((start + 2.).min(end))
                    - (along as f32).max(start))
                .max(0.);
                if u == 0. {
                    continue;
                }
                let (x, y) = if vertical {
                    (cross, along)
                } else {
                    (along, cross)
                };
                if RECORD {
                    self.aa_alpha_rect(Rect(x, y, 1, 1));
                }
                self.coverage::<RECORD>(x, y, u * v, rgb);
            }
        }
    }
    pub fn disc_aa(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(&[(cx, cy)], radius + 2.),
                Op::DiscAa(cx, cy, radius, self.ink(color)),
            )
        {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.reference_aa {
            return tests::Reference(self).disc_aa(cx, cy, radius, color);
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 1);
        #[cfg(test)]
        if self.diagnostic_geometry_only {
            std::hint::black_box((cx, cy, radius, color));
            return;
        }
        if self.aa_recording.is_some() {
            #[cfg(test)]
            if self.diagnostic_count_coverages {
                self.disc_aa_pixels::<true, true, false>(cx, cy, radius, color, None);
                return;
            }
            self.disc_aa_pixels::<true, false, false>(cx, cy, radius, color, None);
        } else {
            self.disc_aa_pixels::<false, false, false>(cx, cy, radius, color, None);
        }
    }
    fn disc_aa_pixels<const RECORD: bool, const COUNT: bool, const MASK: bool>(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        color: Color,
        mut mask: Option<&mut StrokeMask>,
    ) {
        let rgb = color.rgb(self.theme, self.brightness);
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        let x0 = ((cx - radius - 1.).floor() as i32).max(clip.0);
        let x1 = ((cx + radius + 1.).ceil() as i32).min(clip.0 + clip.2 - 1);
        let y0 = ((cy - radius - 1.).floor() as i32).max(clip.1);
        let y1 = ((cy + radius + 1.).ceil() as i32).min(clip.1 + clip.3 - 1);
        if x0 <= x1 && y0 <= y1 {
            let r = Rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1);
            if RECORD {
                self.aa_alpha_rect(r);
            }
            if MASK {
                mask.as_mut().unwrap().alpha.push(r);
            }
        }
        #[cfg(test)]
        if COUNT {
            if let Some(layer) = &mut self.aa_recording {
                layer.evaluated += ((x1 - x0 + 1).max(0) * (y1 - y0 + 1).max(0)) as usize;
            }
        }
        // Conservative squared bounds leave the AA transition unchanged.
        let outer = ((radius + 0.5) * (radius + 0.5)).next_up();
        let inner = if radius >= 0.5 {
            ((radius - 0.5) * (radius - 0.5)).next_down()
        } else {
            -1.
        };
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d2 = (x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2);
                let a = if d2 > outer {
                    0.
                } else if d2 < inner {
                    1.
                } else {
                    radius + 0.5 - d2.sqrt()
                };
                if MASK {
                    let a = a.clamp(0., 1.);
                    if a > 0. {
                        mask.as_mut().unwrap().coverage((y * 800 + x) as u32, a);
                    }
                } else {
                    self.coverage::<RECORD>(x, y, a, rgb);
                }
            }
        }
    }
    pub(crate) fn stroke_mask_memory(&self) -> (usize, usize) {
        (
            self.stroke_masks.len(),
            self.stroke_masks.values().map(|m| m.bytes()).sum(),
        )
    }
    #[cfg(test)]
    pub(crate) fn stroke_mask_usage(&self) -> (usize, usize, usize) {
        let (count, bytes) = self.stroke_mask_memory();
        (count, bytes, self.stroke_mask_resets)
    }
    /// Retain a fixed cable's colour-independent coverage, never App state.
    pub fn cached_stroke_aa(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        if !self.recording() {
            self.stroke_aa(points, width, color);
            return;
        }
        let mask = self.prepare_stroke_mask(points, width);
        self.record(mask.bounds, Op::CoveredStroke(mask, self.ink(color)));
    }
    /// Populate geometry only; no pixels, retained commands or colour state.
    pub(crate) fn prepare_stroke_aa(&mut self, points: &[(f32, f32)], width: f32) {
        self.prepare_stroke_mask(points, width);
    }
    fn prepare_stroke_mask(&mut self, points: &[(f32, f32)], width: f32) -> Rc<StrokeMask> {
        let key: Vec<u32> = std::iter::once(width.to_bits())
            .chain(points.iter().flat_map(|(x, y)| [x.to_bits(), y.to_bits()]))
            .collect();
        if let Some(mask) = self.stroke_masks.get(&key) {
            mask.clone()
        } else {
            let mut mask = StrokeMask {
                bounds: points_bounds(points, width / 2. + 2.),
                opaque: vec![],
                edges: vec![],
                alpha: vec![],
            };
            let clip = self.clip;
            self.clip = Rect(0, 0, 800, 480);
            self.stroke_aa_raster::<false, false, true, true>(points, width, INK, Some(&mut mask));
            self.clip = clip;
            mask.opaque.sort_unstable();
            mask.edges.sort_unstable_by_key(|p| p.0);
            // Alpha is a constant write. Sweep segment-box boundaries to
            // retain their exact union without repainting overlaps per segment.
            let boxes = std::mem::take(&mut mask.alpha);
            let mut edges: Vec<_> = boxes.iter().flat_map(|r| [r.1, r.1 + r.3]).collect();
            edges.sort_unstable();
            edges.dedup();
            let mut spans = Vec::with_capacity(boxes.len());
            for ys in edges.windows(2) {
                spans.clear();
                spans.extend(
                    boxes
                        .iter()
                        .filter(|r| r.1 <= ys[0] && r.1 + r.3 >= ys[1])
                        .map(|r| (r.0, r.0 + r.2)),
                );
                spans.sort_unstable();
                let mut merged: Option<(i32, i32)> = None;
                for &(left, right) in &spans {
                    if let Some((x, end)) = merged {
                        if left <= end {
                            merged = Some((x, end.max(right)));
                        } else {
                            mask.alpha.push(Rect(x, ys[0], end - x, ys[1] - ys[0]));
                            merged = Some((left, right));
                        }
                    } else {
                        merged = Some((left, right));
                    }
                }
                if let Some((x, end)) = merged {
                    mask.alpha.push(Rect(x, ys[0], end - x, ys[1] - ys[0]));
                }
            }
            let bytes = StrokeMask::bytes;
            let used: usize = self.stroke_masks.values().map(|m| bytes(m)).sum();
            if used + bytes(&mask) > 12 * 1024 * 1024 || self.stroke_masks.len() >= 384 {
                #[cfg(test)]
                {
                    self.stroke_mask_resets += 1;
                }
                #[cfg(test)]
                if self.profile.is_some() {
                    eprintln!(
                        "[mask-cache-eviction] keys={} used={} next={}",
                        self.stroke_masks.len(),
                        used,
                        bytes(&mask)
                    );
                }
                self.stroke_masks.clear();
            }
            let mask = Rc::new(mask);
            self.stroke_masks.insert(key, mask.clone());
            mask
        }
    }
    fn covered_stroke(&mut self, mask: &StrokeMask, color: Color) {
        #[cfg(test)]
        let _profile = tests::measure(self, 0);
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        if self.clip_opaque {
            #[cfg(test)]
            {
                self.skipped_alpha_regions += 1;
            }
        } else {
            for r in &mask.alpha {
                let r = r.intersection(clip);
                for y in r.1..r.1 + r.3 {
                    let start = (y as usize * 800 + r.0 as usize) * 4;
                    let end = start + r.2 as usize * 4;
                    for pixel in self.pixels[start..end].chunks_exact_mut(4) {
                        pixel[3] = 255;
                    }
                }
            }
        }
        let rgb = color.rgb(self.theme, self.brightness);
        let foreground = rgb.map(f32::from);
        // Each mask pixel is unique: the stroke raster unions its segments,
        // and disc/arc row intervals do not overlap. Opaque writes can run
        // separately without changing a fractional sample's underlay.
        let start = mask.opaque.partition_point(|i| *i < (clip.1 * 800) as u32);
        for &index in &mask.opaque[start..] {
            let y = (index / 800) as i32;
            if y >= clip.1 + clip.3 {
                break;
            }
            let x = (index % 800) as i32;
            if x >= clip.0 && x < clip.0 + clip.2 {
                let i = index as usize * 4;
                self.pixels[i..i + 3].copy_from_slice(&rgb);
            }
        }
        let start = mask
            .edges
            .partition_point(|(i, _)| *i < (clip.1 * 800) as u32);
        for &(index, a) in &mask.edges[start..] {
            let y = (index / 800) as i32;
            if y >= clip.1 + clip.3 {
                break;
            }
            let x = (index % 800) as i32;
            if x < clip.0 || x >= clip.0 + clip.2 {
                continue;
            }
            let i = index as usize * 4;
            for (channel, colour) in self.pixels[i..i + 3].iter_mut().zip(foreground) {
                *channel = (*channel as f32 * (1. - a) + colour * a).round() as u8;
            }
        }
    }
    pub fn stroke_aa(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
        if self.recording()
            && self.record(
                points_bounds(points, width / 2. + 2.),
                Op::StrokeAa(points.to_vec(), width, self.ink(color)),
            )
        {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.reference_aa {
            return tests::Reference(self).stroke_aa(points, width, color);
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 0);
        #[cfg(test)]
        if self.diagnostic_geometry_only {
            std::hint::black_box((points, width, color));
            return;
        }
        if self.aa_recording.is_some() {
            #[cfg(test)]
            if self.diagnostic_count_coverages {
                self.stroke_aa_pixels::<true, true>(points, width, color);
                return;
            }
            self.stroke_aa_pixels::<true, false>(points, width, color);
        } else {
            self.stroke_aa_pixels::<false, false>(points, width, color);
        }
    }
    fn stroke_aa_pixels<const RECORD: bool, const COUNT: bool>(
        &mut self,
        points: &[(f32, f32)],
        width: f32,
        color: Color,
    ) {
        if points.len() == 2 {
            self.stroke_aa_raster::<RECORD, COUNT, false, false>(points, width, color, None);
        } else {
            self.stroke_aa_raster::<RECORD, COUNT, true, false>(points, width, color, None);
        }
    }
    fn stroke_aa_raster<
        const RECORD: bool,
        const COUNT: bool,
        const UNION: bool,
        const MASK: bool,
    >(
        &mut self,
        points: &[(f32, f32)],
        width: f32,
        color: Color,
        mut mask: Option<&mut StrokeMask>,
    ) {
        let rgb = color.rgb(self.theme, self.brightness);
        let r = width * 0.5;
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        let outer = ((r + 0.5) * (r + 0.5)).next_up();
        let inner = if r >= 0.5 {
            ((r - 0.5) * (r - 0.5)).next_down()
        } else {
            -1.
        };
        for pair in points.windows(2) {
            let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
            let (dx, dy) = (bx - ax, by - ay);
            let len = dx * dx + dy * dy;
            let x0 = ((ax.min(bx) - r - 1.).floor() as i32).max(clip.0);
            let x1 = ((ax.max(bx) + r + 1.).ceil() as i32).min(clip.0 + clip.2 - 1);
            let y0 = ((ay.min(by) - r - 1.).floor() as i32).max(clip.1);
            let y1 = ((ay.max(by) + r + 1.).ceil() as i32).min(clip.1 + clip.3 - 1);
            if x0 > x1 || y0 > y1 {
                continue;
            }
            if MASK {
                mask.as_mut()
                    .unwrap()
                    .alpha
                    .push(Rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1));
            }
            if RECORD {
                self.aa_alpha_rect(Rect(x0, y0, x1 - x0 + 1, y1 - y0 + 1));
            }
            // Limit expensive distance work to a conservative capsule row.
            // The original zero-coverage alpha writes remain outside this band.
            let reach = r + 0.5;
            let band = if dy != 0. {
                Some((dx / dy, reach * len.sqrt() / dy.abs()))
            } else {
                None
            };
            for y in y0..=y1 {
                let py = y as f32 + 0.5 - ay;
                let (left, right) = if let Some((slope, spread)) = band {
                    let center = ax + py * slope;
                    let margin = (center.abs() + spread.abs() + ax.abs() + 1.) * f32::EPSILON * 16.;
                    (
                        ((center - spread - 0.5 - margin).ceil() as i32).max(x0),
                        ((center + spread - 0.5 + margin).floor() as i32).min(x1),
                    )
                } else if py.abs() > reach + f32::EPSILON * 16. {
                    (x1 + 1, x0 - 1)
                } else {
                    (x0, x1)
                };
                let left = left.clamp(x0, x1 + 1);
                let right = right.clamp(x0 - 1, x1);
                if !MASK && !self.clip_opaque {
                    for x in x0..left {
                        self.pixels[(y as usize * 800 + x as usize) * 4 + 3] = 255;
                    }
                    for x in (right + 1).max(left)..=x1 {
                        self.pixels[(y as usize * 800 + x as usize) * 4 + 3] = 255;
                    }
                }
                #[cfg(test)]
                if COUNT {
                    if let Some(layer) = &mut self.aa_recording {
                        layer.evaluated += (right - left + 1).max(0) as usize;
                    }
                }
                for x in left..=right {
                    let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                    let dot = px * dx + py * dy;
                    let t = if len <= 0. || dot <= 0. {
                        0.
                    } else if dot >= len {
                        1.
                    } else {
                        // A capsule cannot cover pixels outside its infinite
                        // diagonal band. The margin is conservative; covered
                        // pixels still use the original projection and sqrt.
                        let cross = px * dy - py * dx;
                        if cross * cross > outer * len * 1.0001 {
                            if !MASK {
                                self.pixels[(y as usize * 800 + x as usize) * 4 + 3] = 255;
                            }
                            continue;
                        }
                        dot / len
                    };
                    let d2 = (px - t * dx).powi(2) + (py - t * dy).powi(2);
                    let index = y as usize * 800 + x as usize;
                    if !MASK {
                        self.pixels[index * 4 + 3] = 255;
                    }
                    if d2 <= outer {
                        if UNION {
                            if self.stroke_distances[index].is_infinite() {
                                self.stroke_touched.push(index as u32);
                            }
                            self.stroke_distances[index] = self.stroke_distances[index].min(d2);
                        } else {
                            let a = if d2 < inner { 1. } else { r + 0.5 - d2.sqrt() };
                            self.coverage::<RECORD>(x, y, a, rgb);
                        }
                    }
                }
            }
        }
        // A stroke is one covered shape. Segment overlap changes distance,
        // never the number of opacity applications at a dense vertex.
        if UNION {
            for n in 0..self.stroke_touched.len() {
                let index = self.stroke_touched[n] as usize;
                let d2 = self.stroke_distances[index];
                self.stroke_distances[index] = f32::INFINITY;
                let a = if d2 < inner { 1. } else { r + 0.5 - d2.sqrt() };
                if MASK {
                    if a > 0. {
                        mask.as_mut()
                            .unwrap()
                            .coverage(index as u32, a.clamp(0., 1.));
                    }
                } else {
                    self.coverage::<RECORD>((index % 800) as i32, (index / 800) as i32, a, rgb);
                }
            }
            self.stroke_touched.clear();
        }
    }
    pub fn arc(
        &mut self,
        cx: f32,
        cy: f32,
        r: f32,
        start: f32,
        end: f32,
        width: f32,
        color: Color,
    ) {
        if self.recording()
            && self.record(
                points_bounds(&[(cx, cy)], r + width / 2. + 2.),
                Op::Arc(cx, cy, r, start, end, width, self.ink(color)),
            )
        {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        if self.reference_aa {
            return tests::Reference(self).arc(cx, cy, r, start, end, width, color);
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 0);
        #[cfg(test)]
        if self.diagnostic_geometry_only {
            std::hint::black_box((cx, cy, r, start, end, width, color));
            return;
        }
        if self.aa_recording.is_some() {
            self.arc_pixels::<true, false>(cx, cy, r, start, end, width, color, None);
        } else {
            self.arc_pixels::<false, false>(cx, cy, r, start, end, width, color, None);
        }
    }
    fn arc_pixels<const RECORD: bool, const MASK: bool>(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        start: f32,
        end: f32,
        width: f32,
        color: Color,
        mut mask: Option<&mut StrokeMask>,
    ) {
        let rgb = color.rgb(self.theme, self.brightness);
        let half = width * 0.5;
        let reach = half + 0.5;
        let outer_radius = radius + reach;
        let inner_radius = (radius - reach).max(0.);
        let (start, end) = if end >= start {
            (start, end)
        } else {
            (end, start)
        };
        let full = end - start >= 360.;
        let a = start.to_radians();
        let b = end.to_radians();
        let (sx, sy) = (a.cos(), a.sin());
        let (ex, ey) = (b.cos(), b.sin());
        let clip = self.clip.intersection(Rect(0, 0, 800, 480));
        let x0 = ((cx - outer_radius - 1.).floor() as i32).max(clip.0);
        let x1 = ((cx + outer_radius + 1.).ceil() as i32).min(clip.0 + clip.2 - 1);
        let y0 = ((cy - outer_radius - 1.).floor() as i32).max(clip.1);
        let y1 = ((cy + outer_radius + 1.).ceil() as i32).min(clip.1 + clip.3 - 1);
        let margin = (radius.abs() + cx.abs() + cy.abs() + 1.) * f32::EPSILON * 16.;
        for y in y0..=y1 {
            let py = y as f32 + 0.5 - cy;
            let outside = (outer_radius * outer_radius - py * py).max(0.).sqrt() + margin;
            let inside = (inner_radius * inner_radius - py * py).max(0.).sqrt() - margin;
            let left = ((cx - outside - 0.5).ceil() as i32).max(x0);
            let right = ((cx + outside - 0.5).floor() as i32).min(x1);
            let split_left = ((cx - inside - 0.5).floor() as i32).min(right);
            let split_right = ((cx + inside - 0.5).ceil() as i32).max(left);
            for (lo, hi) in [(left, split_left), (split_right.max(split_left + 1), right)] {
                if lo > hi {
                    continue;
                }
                let r = Rect(lo, y, hi - lo + 1, 1);
                if RECORD {
                    self.aa_alpha_rect(r);
                }
                if MASK {
                    mask.as_mut().unwrap().alpha.push(r);
                }
                for x in lo..=hi {
                    let px = x as f32 + 0.5 - cx;
                    let c1 = sx * py - sy * px;
                    let c2 = px * ey - py * ex;
                    let in_angle = if end == start {
                        false
                    } else if end - start <= 180. {
                        c1 >= 0. && c2 >= 0.
                    } else {
                        c1 >= 0. || c2 >= 0.
                    };
                    let distance = if full || in_angle {
                        ((px * px + py * py).sqrt() - radius).abs()
                    } else {
                        let d1 = (px - radius * sx).powi(2) + (py - radius * sy).powi(2);
                        let d2 = (px - radius * ex).powi(2) + (py - radius * ey).powi(2);
                        d1.min(d2).sqrt()
                    };
                    if MASK {
                        let a = (reach - distance).clamp(0., 1.);
                        if a > 0. {
                            mask.as_mut().unwrap().coverage((y * 800 + x) as u32, a);
                        }
                    } else {
                        self.coverage::<RECORD>(x, y, reach - distance, rgb);
                    }
                }
            }
        }
    }
    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, color: Color) {
        self.arc(cx, cy, r, 0., 360., width, color);
    }
    pub fn bezier(&mut self, points: [(f32, f32); 4], width: f32, color: Color) {
        #[cfg(test)]
        if self.reference_aa {
            return tests::Reference(self).bezier(points, width, color);
        }
        let length = points
            .windows(2)
            .map(|p| ((p[1].0 - p[0].0).powi(2) + (p[1].1 - p[0].1).powi(2)).sqrt())
            .sum::<f32>();
        let n = (length / 3.).ceil().max(8.) as usize;
        let pts = (0..=n)
            .map(|i| {
                let t = i as f32 / n as f32;
                let u = 1. - t;
                (
                    u * u * u * points[0].0
                        + 3. * u * u * t * points[1].0
                        + 3. * u * t * t * points[2].0
                        + t * t * t * points[3].0,
                    u * u * u * points[0].1
                        + 3. * u * u * t * points[1].1
                        + 3. * u * t * t * points[2].1
                        + t * t * t * points[3].1,
                )
            })
            .collect::<Vec<_>>();
        self.stroke_aa(&pts, width, color);
    }
    pub fn dim(&mut self, r: Rect, factor: f32) {
        if self.recording() && self.record(r, Op::Dim(r, factor)) {
            return;
        }
        if !self.paint_enabled() {
            return;
        }
        #[cfg(test)]
        let _scope = tests::measure(self, 24);
        // Dim toward the skin's own page: black in Dark, paper in Light and
        // Panel, so dimmed and disabled areas keep the page's tone.
        let page = BACKGROUND.0[self.theme.index()];
        let luts: [[u8; 256]; 3] = std::array::from_fn(|k| {
            let bg = page[k] as f32;
            std::array::from_fn(|value| (bg + (value as f32 - bg) * factor) as u8)
        });
        let r = r.intersection(Rect(0, 0, 800, 480));
        let r = if self.retained.replaying {
            r.intersection(self.clip)
        } else {
            r
        };
        for y in r.1..r.1 + r.3 {
            for x in r.0..r.0 + r.2 {
                let i = (y as usize * 800 + x as usize) * 4;
                for k in 0..3 {
                    self.pixels[i + k] = luts[k][self.pixels[i + k] as usize];
                }
            }
        }
    }
    pub fn png(&self, path: &Path) -> Result<(), String> {
        let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
        let mut enc = png::Encoder::new(file, 800, 480);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        enc.write_header()
            .map_err(|e| e.to_string())?
            .write_image_data(&self.pixels)
            .map_err(|e| e.to_string())
    }
}

// The ARM package targets this instrument's Cortex-A53. Keep NEON confined to
// integer pixel stores; enabling it globally changes floating-point codegen.
#[cfg(all(target_arch = "arm", target_os = "linux"))]
fn fill_rect_row_neon(pixels: &mut [u8], rgba: [u8; 4]) {
    let blocks = pixels.len() / 16;
    if blocks != 0 {
        // SAFETY: the slice contains blocks * 16 writable bytes. The loop
        // stores exactly that prefix, supports unaligned pixel origins and
        // declares its sole vector-register/condition-code clobbers. It never
        // changes FP state or touches the remaining bytes.
        unsafe {
            core::arch::asm!(
                ".fpu neon",
                "vdup.32 q0, {rgba}",
                "2:",
                "vst1.8 {{d0, d1}}, [{ptr}]!",
                "subs {blocks}, {blocks}, #1",
                "bne 2b",
                ptr = inout(reg) pixels.as_mut_ptr() => _,
                blocks = inout(reg) blocks => _,
                rgba = in(reg) u32::from_ne_bytes(rgba),
                out("q0") _,
                options(nostack),
            );
        }
    }
    for pixel in pixels[blocks * 16..].chunks_exact_mut(4) {
        pixel.copy_from_slice(&rgba);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::ops::{Deref, DerefMut};
    #[test]
    fn solid_rect_fill_preserves_exact_clipped_rgba_at_copy_boundaries() {
        let mut p = Painter::new().unwrap();
        let color = Color::pair([21, 73, 127], [139, 191, 239]);
        for theme in [Theme::Dark, Theme::White] {
            p.theme = theme;
            p.brightness = 57;
            let rgb = color.rgb(theme, 57);
            for width in [0, 1, 3, 4, 5, 7, 8, 9, 15, 16, 17, 799] {
                for left in [-3, 13, 793] {
                    for retained in [false, true] {
                        p.begin_frame(false);
                        p.pixels.fill(49);
                        p.clip(Some(Rect(11, 17, 783, 5)));
                        p.begin_frame(retained);
                        p.rect(Rect(left, 15, width, 10), color);
                        p.finish_frame();
                        for y in 0..480 {
                            for x in 0..800 {
                                let expected = if (17..22).contains(&y)
                                    && (11..794).contains(&x)
                                    && x >= left
                                    && x < left + width
                                {
                                    [rgb[0], rgb[1], rgb[2], 255]
                                } else {
                                    [49; 4]
                                };
                                let i = (y * 800 + x) as usize * 4;
                                assert_eq!(p.pixels[i..i + 4], expected,
                                    "{theme:?} width{width} left{left} retained{retained} at{x},{y}");
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    #[ignore = "opt-in target CPU comparison; opens no audio or display"]
    fn solid_rect_cpu_fixture() {
        let mut p = Painter::new().unwrap();
        eprintln!(
            "[rect-kernel] {}",
            if cfg!(all(target_arch = "arm", target_os = "linux")) {
                "neon-integer"
            } else {
                "scalar"
            }
        );
        for (name, r, count) in [
            ("screen", Rect(0, 0, 800, 480), 400),
            ("plate", Rect(16, 50, 768, 368), 400),
            ("column", Rect(731, 50, 1, 368), 4000),
            ("highlight", Rect(24, 237, 48, 4), 4000),
        ] {
            let start = cpu_seconds();
            for i in 0..count {
                let shade = (i % 251) as u8;
                p.rect(r, Color::pair([shade, 73, 127], [139, shade, 239]));
                std::hint::black_box(&p.pixels);
            }
            eprintln!(
                "[rect-cpu] {name} count={count} cpu_ms={:.3}",
                (cpu_seconds() - start) * 1000.
            );
        }
    }
    #[test]
    fn cached_cable_coverage_preserves_clip_alpha_and_changing_colour() {
        for theme in [Theme::Dark, Theme::White] {
            let mut p = Painter::new().unwrap();
            let mut q = Painter::new().unwrap();
            p.theme = theme;
            q.theme = theme;
            let points = [(-12., 20.), (20.75, 6.), (60.25, 60.), (110.5, 34.)];
            for (frame, clip) in [
                Rect(0, 0, 800, 480),
                Rect(10, 15, 50, 29),
                Rect(0, 0, 800, 480),
            ]
            .into_iter()
            .enumerate()
            {
                p.pixels.fill(97);
                q.pixels.fill(97);
                p.begin_frame(true);
                p.clip(Some(clip));
                q.clip(Some(clip));
                let colour = if frame % 2 == 0 { BLUE } else { AMBER };
                let before = p.pixels.clone();
                p.cached_stroke_aa(&points, 4.4, colour);
                assert_eq!(p.pixels, before, "mask preparation paints no pixels");
                p.finish_frame();
                q.stroke_aa(&points, 4.4, colour);
                let changed = p
                    .pixels
                    .iter()
                    .zip(&q.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(changed, 0, "{theme:?} frame{frame}");
            }
        }
    }
    pub(crate) struct Profile {
        counts: [std::cell::Cell<usize>; 43],
        seconds: [std::cell::Cell<f64>; 43],
    }
    impl Profile {
        pub(crate) fn calls(&self, kind: usize) -> usize {
            self.counts[kind].get()
        }
        pub(crate) fn new() -> std::rc::Rc<Self> {
            std::rc::Rc::new(Self {
                counts: std::array::from_fn(|_| std::cell::Cell::new(0)),
                seconds: std::array::from_fn(|_| std::cell::Cell::new(0.)),
            })
        }
        pub(crate) fn report(&self) -> String {
            [
                "stroke",
                "disc",
                "arc_geometry",
                "layer_copy",
                "glyphs",
                "layout",
                "hero_total",
                "strings_total",
                "knobs_total",
                "drift_total",
                "scatter_total",
                "cables_total",
                "frame_motion",
                "frame_context",
                "frame_clear",
                "frame_observe",
                "rack_total",
                "patch_validate",
                "patch_replay",
                "menu_footer",
                "strip_view_generation",
                "shared_macro_offsets",
                "rack_effective",
                "scene_total",
                "dim_cards",
                "bundle_prepare",
                "bundle_build",
                "bundle_paint",
                "bundle_opaque",
                "bundle_blend",
                "bundle_pack",
                "cable_cache_miss",
                "bundle_alpha_intervals",
                "bundle_last_opaque",
                "bundle_base_colors",
                "bundle_pack_fixed",
                "bundle_pack_alpha",
                "raw_root_strokes",
                "raw_control_strokes",
                "raw_string_strokes",
                "raw_scatter_strokes",
                "covered_strokes",
                "raw_other_strokes",
            ]
            .into_iter()
            .enumerate()
            .map(|(i, name)| {
                format!(
                    "{name}={:.3}ms/{}calls",
                    self.seconds[i].get() * 1000.,
                    self.counts[i].get()
                )
            })
            .collect::<Vec<_>>()
            .join(" ")
        }
    }
    pub(crate) struct Scope {
        profile: std::rc::Rc<Profile>,
        kind: usize,
        start: f64,
    }
    impl Drop for Scope {
        fn drop(&mut self) {
            let p = &self.profile;
            p.counts[self.kind].set(p.counts[self.kind].get() + 1);
            p.seconds[self.kind].set(p.seconds[self.kind].get() + cpu_seconds() - self.start);
        }
    }
    pub(crate) fn measure(p: &Painter, kind: usize) -> Option<Scope> {
        measure_profile(&p.profile, kind)
    }
    pub(crate) fn measure_profile(
        profile: &Option<std::rc::Rc<Profile>>,
        kind: usize,
    ) -> Option<Scope> {
        profile.as_ref().map(|profile| Scope {
            profile: profile.clone(),
            kind,
            start: cpu_seconds(),
        })
    }

    // Immutable baseline algorithm from bbb981a, kept only in this test.
    // It shares production pixels/fonts/tokens; no App, Engine, SDL or audio.
    pub(super) struct Reference<'a>(pub(super) &'a mut Painter);
    impl Deref for Reference<'_> {
        type Target = Painter;
        fn deref(&self) -> &Painter {
            &self.0
        }
    }
    impl DerefMut for Reference<'_> {
        fn deref_mut(&mut self) -> &mut Painter {
            &mut self.0
        }
    }
    impl Reference<'_> {
        pub fn text_in(
            &mut self,
            face: Face,
            x: i32,
            y: i32,
            size: u16,
            text: &str,
            color: Color,
        ) -> i32 {
            let p = &mut *self.0;
            #[cfg(test)]
            let _scope = tests::measure(p, 4);
            let color = color.rgb(p.theme, p.brightness);
            let mut px = x as f32;
            let pixels = p.px(face, size);
            for ch in text.chars() {
                let font = &p.fonts[face.index()];
                let (m, bits) = p
                    .glyphs
                    .entry((face, ch, size))
                    .or_insert_with(|| font.rasterize(ch, pixels));
                let top = y + size as i32 - m.height as i32 - m.ymin;
                for row in 0..m.height {
                    for col in 0..m.width {
                        let xx = px.round() as i32 + m.xmin + col as i32;
                        let yy = top + row as i32;
                        if !(0..800).contains(&xx)
                            || !(0..480).contains(&yy)
                            || !p.clip.contains(xx, yy)
                        {
                            continue;
                        }
                        let a = bits[row * m.width + col] as u32;
                        let i = (yy as usize * 800 + xx as usize) * 4;
                        for (k, c) in color.iter().enumerate() {
                            p.pixels[i + k] =
                                ((p.pixels[i + k] as u32 * (255 - a) + *c as u32 * a) / 255) as u8;
                        }
                    }
                }
                px += m.advance_width;
            }
            px.round() as i32
        }
        fn coverage(&mut self, x: i32, y: i32, a: f32, color: [u8; 3]) {
            if !(0..800).contains(&x) || !(0..480).contains(&y) || !self.clip.contains(x, y) {
                return;
            }
            let a = a.clamp(0., 1.);
            let i = (y as usize * 800 + x as usize) * 4;
            for (k, c) in color.iter().enumerate() {
                self.pixels[i + k] =
                    (self.pixels[i + k] as f32 * (1. - a) + *c as f32 * a).round() as u8;
            }
            self.pixels[i + 3] = 255;
        }
        pub fn disc_aa(&mut self, cx: f32, cy: f32, radius: f32, color: Color) {
            #[cfg(test)]
            let _scope = tests::measure(self, 1);
            let rgb = color.rgb(self.theme, self.brightness);
            for y in (cy - radius - 1.).floor() as i32..=(cy + radius + 1.).ceil() as i32 {
                for x in (cx - radius - 1.).floor() as i32..=(cx + radius + 1.).ceil() as i32 {
                    let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                    self.coverage(x, y, radius + 0.5 - d, rgb);
                }
            }
        }
        pub fn stroke_aa(&mut self, points: &[(f32, f32)], width: f32, color: Color) {
            #[cfg(test)]
            let _scope = tests::measure(self, 0);
            let rgb = color.rgb(self.theme, self.brightness);
            let r = width * 0.5;
            for pair in points.windows(2) {
                let ((ax, ay), (bx, by)) = (pair[0], pair[1]);
                let (dx, dy) = (bx - ax, by - ay);
                let len = dx * dx + dy * dy;
                for y in (ay.min(by) - r - 1.).floor() as i32..=(ay.max(by) + r + 1.).ceil() as i32
                {
                    for x in
                        (ax.min(bx) - r - 1.).floor() as i32..=(ax.max(bx) + r + 1.).ceil() as i32
                    {
                        let (px, py) = (x as f32 + 0.5 - ax, y as f32 + 0.5 - ay);
                        let t = if len > 0. {
                            ((px * dx + py * dy) / len).clamp(0., 1.)
                        } else {
                            0.
                        };
                        let dist = ((px - t * dx).powi(2) + (py - t * dy).powi(2)).sqrt();
                        self.coverage(x, y, r + 0.5 - dist, rgb);
                    }
                }
            }
        }
        pub fn arc(
            &mut self,
            cx: f32,
            cy: f32,
            r: f32,
            start: f32,
            end: f32,
            width: f32,
            color: Color,
        ) {
            #[cfg(test)]
            let geometry = tests::measure(self, 2);
            let n = (((end - start).abs().to_radians() * r / 2.).ceil() as usize).max(1);
            let pts = (0..=n)
                .map(|i| {
                    let a = (start + (end - start) * i as f32 / n as f32).to_radians();
                    (cx + r * a.cos(), cy + r * a.sin())
                })
                .collect::<Vec<_>>();
            #[cfg(test)]
            drop(geometry);
            self.stroke_aa(&pts, width, color);
        }
        pub fn circle(&mut self, cx: f32, cy: f32, r: f32, width: f32, color: Color) {
            self.arc(cx, cy, r, 0., 360., width, color);
        }
        pub fn bezier(&mut self, points: [(f32, f32); 4], width: f32, color: Color) {
            let length = points
                .windows(2)
                .map(|p| ((p[1].0 - p[0].0).powi(2) + (p[1].1 - p[0].1).powi(2)).sqrt())
                .sum::<f32>();
            let n = (length / 3.).ceil().max(8.) as usize;
            let pts = (0..=n)
                .map(|i| {
                    let t = i as f32 / n as f32;
                    let u = 1. - t;
                    (
                        u * u * u * points[0].0
                            + 3. * u * u * t * points[1].0
                            + 3. * u * t * t * points[2].0
                            + t * t * t * points[3].0,
                        u * u * u * points[0].1
                            + 3. * u * u * t * points[1].1
                            + 3. * u * t * t * points[2].1
                            + t * t * t * points[3].1,
                    )
                })
                .collect::<Vec<_>>();
            self.stroke_aa(&pts, width, color);
        }
    }
    macro_rules! fixture {
        ($p:ident,$kind:expr) => {{
            let p = &mut $p;
            p.clear();
            p.rect(Rect(16, 50, 768, 368), PLATE);
            if $kind == "rack" || $kind == "edges" {
                for k in 1..=10 {
                    let r = 12. + 59. * (k as f32 - 1.) / 9.;
                    let strength = (0.85f32).powi(k);
                    let pts = (0..=220)
                        .map(|i| {
                            let a = std::f32::consts::TAU * i as f32 / 220.;
                            let rr = r + 2. * ((k as f32 + 1.) * a + 1.7 * k as f32).cos();
                            (536. + rr * a.cos(), 177. + rr * a.sin())
                        })
                        .collect::<Vec<_>>();
                    p.stroke_aa(&pts, 1. + strength, RINGS_INK.mix(0.12 + 0.82 * strength));
                    for j in 1..=2 {
                        p.circle(
                            536.,
                            177.,
                            r + 2.4 * j as f32,
                            0.7,
                            RINGS_INK.mix(0.1 * strength / j as f32),
                        );
                    }
                }
                for s in 0..3 {
                    p.bezier(
                        [
                            (44. + 40. * s as f32, 372.),
                            (58., 424.),
                            (460., 424.),
                            (471. + 86. * s as f32, 332.),
                        ],
                        6.,
                        BACKGROUND,
                    );
                    p.bezier(
                        [
                            (44. + 40. * s as f32, 372.),
                            (58., 424.),
                            (460., 424.),
                            (471. + 86. * s as f32, 332.),
                        ],
                        3.,
                        TIDES,
                    );
                }
            }
            if $kind == "resonate" || $kind == "edges" {
                for k in 0..23 {
                    let x = 36. + 32. * k as f32;
                    let pts = (0..=96)
                        .map(|n| {
                            let u = n as f32 / 96.;
                            let mode = ((k + 1) as f32 * std::f32::consts::PI * u).sin();
                            let swing = 4.5 * mode.abs();
                            p.stroke_aa(
                                &[(x - swing, 102. + 62. * u), (x + swing, 102. + 62. * u)],
                                1.,
                                RINGS_INK.mix(0.04),
                            );
                            (x + 2. * mode, 102. + 62. * u)
                        })
                        .collect::<Vec<_>>();
                    p.stroke_aa(&pts, 1.6, RINGS_INK.mix(0.35));
                }
            }
            for n in 0..17 {
                let x = 40. + 43. * n as f32;
                let r = if n % 3 == 0 { 36. } else { 13. };
                p.arc(x, 310., r, 135., 405., 2., TRACK);
                p.arc(x, 310., r, 135., 260., 3.2, KNOB_BASE);
                p.disc_aa(x, 310., r - 6.5, CAP);
                p.circle(x, 310., r - 6.5, 1., CAP_EDGE);
                p.stroke_aa(&[(x, 310. - r + 5.5), (x, 310. - r + 1.)], 2.4, INK);
            }
            if $kind == "edges" {
                for n in 0..24 {
                    let x = -3.25 + 35.123 * n as f32;
                    let y = 4.67 + 17.3 * n as f32;
                    let r = 0.13 + 0.91 * n as f32;
                    p.clip(Some(Rect(13, 8, 762, 450)));
                    p.disc_aa(x, y, r, BLUE);
                    p.stroke_aa(
                        &[
                            (x, y),
                            (x + 0.1, y + 0.03),
                            (x + 28.4, y + 41.2),
                            (x + 28.4, y + 41.2),
                        ],
                        0.11 + 0.24 * n as f32,
                        INK2,
                    );
                }
                p.clip(None);
            }
        }};
    }

    fn proper_aa_contract(a: &mut Painter, b: &mut Painter) {
        a.reference_aa = false;
        b.reference_aa = false;
        a.bypass_aa_cache = true;
        b.bypass_aa_cache = true;
        for p in [&mut *a, &mut *b] {
            p.theme = Theme::Dark;
            p.brightness = 100;
            p.clear();
        }
        let ink = Color::pair([200; 3], [200; 3]);
        for (points, width) in [
            ([(20.25, 30.75), (70.5, 48.25)], 1.),
            ([(20.5, 20.5), (20.5, 20.5)], 3.2),
            ([(-8.25, 5.75), (70.5, 91.25)], 4.2),
            ([(8.25, 18.75), (90.5, 18.75)], 0.7),
            ([(2000., 3000.), (2010., 3010.)], 3.),
        ] {
            for clip in [Rect(0, 0, 800, 480), Rect(12, 17, 36, 40)] {
                a.pixels.fill(37);
                b.pixels.fill(37);
                a.clip = clip;
                b.clip = clip;
                a.stroke_aa_raster::<false, false, true, false>(&points, width, ink, None);
                b.stroke_aa(&points, width, ink);
                let differences = a
                    .pixels
                    .iter()
                    .zip(&b.pixels)
                    .filter(|(a, b)| a != b)
                    .count();
                assert_eq!(
                    differences, 0,
                    "direct2-point capsule preserves proper-AA bytes"
                );
            }
        }
        a.clip = Rect(0, 0, 800, 480);
        b.clip = a.clip;
        a.clear();
        b.clear();

        a.stroke_aa(&[(20.5, 20.5), (40.5, 20.5)], 4., ink);
        let rgb = |p: &Painter, x: usize, y: usize| p.pixels[(y * 800 + x) * 4];
        assert_eq!(rgb(a, 18, 20), 100, "round endpoint half coverage");
        assert_eq!(rgb(a, 30, 20), 200, "opaque stroke centre");
        assert_eq!(rgb(a, 17, 20), 0, "outside round endpoint");
        a.clear();
        b.clear();
        a.stroke_aa(&[(20.5, 20.5), (40.5, 20.5), (40.5, 40.5)], 4., ink);
        let mut dense = (0..=20)
            .map(|n| (20.5 + n as f32, 20.5))
            .collect::<Vec<_>>();
        dense.extend((1..=20).map(|n| (40.5, 20.5 + n as f32)));
        b.stroke_aa(&dense, 4., ink);
        assert_eq!(
            a.pixels, b.pixels,
            "join coverage is independent of vertex density"
        );
        a.clear();
        b.clear();
        a.arc(20.5, 20.5, 10., 0., 360., 2., ink);
        assert_eq!(rgb(a, 30, 20), 200, "annulus centreline");
        assert_eq!(rgb(a, 31, 20), 100, "annulus half coverage");
        assert_eq!(rgb(a, 20, 20), 0, "annulus leaves centre untouched");
        a.clear();
        a.arc(20.5, 20.5, 10., 0., 0., 4., ink);
        b.disc_aa(30.5, 20.5, 2., ink);
        assert_eq!(a.pixels, b.pixels, "zero-length arc has a round endpoint");
        a.pixels.fill(37);
        a.clip = Rect(10, 10, 20, 20);
        a.stroke_aa(&[(-50., -50.), (100., 100.)], 6., ink);
        a.arc(20., 20., 16., -30., 220., 3., ink);
        for y in 0..480 {
            for x in 0..800 {
                if !a.clip.contains(x, y) {
                    let i = (y as usize * 800 + x as usize) * 4;
                    assert_eq!(&a.pixels[i..i + 4], &[37; 4], "AA clip boundary");
                }
            }
        }
        a.clip = Rect(0, 0, 800, 480);
        a.clear();
        a.dashes_aa((20., 20.5), 30., false, ink);
        assert_eq!(rgb(a, 20, 20), 200);
        assert_eq!(rgb(a, 22, 20), 0);
        assert_eq!(rgb(a, 25, 20), 200);
        for factor in [0.35, 0.45, 1.] {
            for value in 0..256usize {
                let i = value * 4;
                a.pixels[i..i + 4].copy_from_slice(&[value as u8; 4]);
            }
            a.dim(Rect(0, 0, 256, 1), factor);
            for value in 0..256usize {
                let i = value * 4;
                assert_eq!(
                    a.pixels[i],
                    (value as f32 * factor) as u8,
                    "dim retains original truncation"
                );
                assert_eq!(a.pixels[i + 3], value as u8, "dim retains alpha");
            }
        }
        assert_eq!((255f32 * 0.45) as u8, 114);
        assert_eq!((5f32 * 0.45) as u8, 2);
        // Unchanged disc and glyph algorithms retain exact baseline pixels.
        a.clear();
        b.clear();
        {
            let mut old = Reference(a);
            old.disc_aa(32.25, 42.75, 12.3, BLUE);
            old.text_in(Face::Regular, 60, 30, 17, "Resonate", INK);
        }
        b.disc_aa(32.25, 42.75, 12.3, BLUE);
        b.text_in(Face::Regular, 60, 30, 17, "Resonate", INK);
        assert_eq!(
            a.pixels, b.pixels,
            "unchanged disc/glyph raster stays exact"
        );
        for background in [37u8, 97, 37] {
            for p in [&mut *a, &mut *b] {
                for pixel in p.pixels.chunks_exact_mut(4) {
                    pixel.copy_from_slice(&[background, background, background, 255]);
                }
            }
            a.disc_aa(30., 30., 8., Color::pair([37; 3], [37; 3]));
            b.bypass_aa_cache = false;
            b.pixel_patch("unchanged-input-proof", "same", Rect(16, 16, 32, 32), |p| {
                p.disc_aa(30., 30., 8., Color::pair([37; 3], [37; 3]))
            });
            assert_eq!(
                a.pixels, b.pixels,
                "pixel cache validates unchanged-output input pixels"
            );
        }
        eprintln!("[painter-aa-contract] round endpoints, uniform annulus, vertex-density-independent join, clip and unchanged primitives pass");
    }
    pub(crate) fn cpu_seconds() -> f64 {
        let mut time = libc::timespec {
            tv_sec: 0,
            tv_nsec: 0,
        };
        assert_eq!(
            unsafe { libc::clock_gettime(libc::CLOCK_PROCESS_CPUTIME_ID, &mut time) },
            0
        );
        time.tv_sec as f64 + time.tv_nsec as f64 * 1e-9
    }
    #[test]
    fn bounded_rack_rendering_contract_and_budget() {
        let mut old = Painter::new().unwrap();
        let mut reference = Reference(&mut old);
        let mut candidate = Painter::new().unwrap();
        for theme in [Theme::Dark, Theme::White] {
            for brightness in [50, 100] {
                reference.theme = theme;
                candidate.theme = theme;
                reference.brightness = brightness;
                candidate.brightness = brightness;
                for kind in ["rack", "resonate"] {
                    fixture!(reference, kind);
                    fixture!(candidate, kind);
                    let differences = reference
                        .pixels
                        .iter()
                        .zip(&candidate.pixels)
                        .filter(|(a, b)| a != b)
                        .count();
                    eprintln!("[painter-raster-change] theme={theme:?} brightness={brightness} geometry={kind} rgba_differences={differences}; complete-stroke AA replaces repeated capsule opacity");
                    let start = cpu_seconds();
                    for _ in 0..1 {
                        fixture!(reference, kind);
                        std::hint::black_box(&reference.pixels);
                    }
                    let old_ms = (cpu_seconds() - start) * 1000.;
                    let start = cpu_seconds();
                    for _ in 0..1 {
                        fixture!(candidate, kind);
                        std::hint::black_box(&candidate.pixels);
                    }
                    let new_ms = (cpu_seconds() - start) * 1000.;
                    eprintln!("[painter-fixture] theme={theme:?} brightness={brightness} geometry={kind} rgba_differences={differences} legacy_aa_current_geometry_cpu_ms={old_ms:.3} candidate_cpu_ms={new_ms:.3} speedup={:.2}; fixed schematic geometry, not display FPS",old_ms/new_ms);
                }
            }
        }
        // Reuse the same retained operations over different RGB and zero-alpha
        // backdrops, then replace the geometry and clip. Reference bypasses it.
        reference.0.reference_aa = false;
        reference.0.bypass_aa_cache = true;
        for frame in 0..4 {
            for p in [&mut *reference.0, &mut candidate] {
                p.pixels.fill(if frame % 2 == 0 { 0 } else { 97 });
                p.clip = if frame == 3 {
                    Rect(15, 12, 31, 27)
                } else {
                    Rect(0, 0, 800, 480)
                };
                let end = if frame < 2 { 73.25 } else { 81.5 };
                p.aa_layer("transparent-proof", &format!("{end}"), |p| {
                    p.stroke_aa(&[(8.25, 4.5), (end, 51.25)], 3.2, BLUE);
                    p.disc_aa(24.5, 22.75, 8.3, AMBER);
                });
            }
            assert_eq!(
                reference.pixels, candidate.pixels,
                "retained coverage frame{frame}"
            );
        }
        reference.0.clip = Rect(0, 0, 800, 480);
        candidate.clip = Rect(0, 0, 800, 480);
        crate::app::benchmark_rack_pages(&mut reference.0, &mut candidate);
        let mut old_edges = reference;
        let mut new_edges = candidate;
        fixture!(old_edges, "edges");
        fixture!(new_edges, "edges");
        let differences = old_edges
            .pixels
            .iter()
            .zip(&new_edges.pixels)
            .filter(|(a, b)| a != b)
            .count();
        eprintln!("[painter-raster-change] clipped_geometry_rgba_differences={differences}");
        proper_aa_contract(&mut old_edges.0, &mut new_edges);
        let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
        assert_eq!(
            unsafe { libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()) },
            0
        );
        let usage = unsafe { usage.assume_init() };
        eprintln!("[painter-fixture-memory] process_peak_rss_native={} native_unit={} (whole test process including comparison and native-format fixtures)",
            usage.ru_maxrss, if cfg!(target_os = "macos") { "bytes" } else { "KiB" });
    }
    #[test]
    fn each_skin_letters_with_its_typeface_and_classic_skins_keep_dejavu() {
        let mut p = Painter::new().unwrap();
        let classic = p.width_in(Face::Condensed, "Structure", 13);
        for theme in Theme::CHOICES {
            p.set_theme(theme);
            assert_eq!(p.typeface, Typeface::of(theme), "{theme:?} lettering");
            for face in [Face::Regular, Face::Bold, Face::Condensed] {
                assert!(
                    p.width_in(face, "Grains 0.12 Hz", 16) > 40.,
                    "{theme:?} {face:?}"
                );
            }
        }
        p.set_theme(Theme::Matrix);
        let mono = p.width_in(Face::Regular, "iiii", 16);
        assert_eq!(
            mono,
            p.width_in(Face::Regular, "MMMM", 16),
            "Matrix is monospaced"
        );
        p.set_theme(Theme::Dark);
        assert_eq!(p.width_in(Face::Condensed, "Structure", 13), classic);
        assert_eq!(p.typefaces.len(), 4, "each lettering parsed once");
    }
}
