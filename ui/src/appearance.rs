use std::path::{Path, PathBuf};

/// The UI skin. Light and Dark are the classic pair; the others restyle the
/// same layouts. `Color` keeps one value per palette in `index` order; Slate
/// Mono shares Slate's palette and letters in Matrix's monospace, and Panel
/// Dark draws Panel's lettering and modules on Slate's palette.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Theme {
    White,
    #[default]
    Dark,
    Matrix,
    Panel,
    Slate,
    Synthwave,
    Blueprint,
    SlateMono,
    PanelDark,
}

impl Theme {
    pub const COUNT: usize = 9;
    /// Distinct colour palettes; Slate Mono and Panel Dark reuse Slate's.
    pub const PALETTES: usize = 7;
    /// The order Appearance offers them in: dark pages first, then lighter
    /// ones, so turning never flashes between dark and light.
    pub const CHOICES: [Theme; Self::COUNT] = [
        Self::Dark,
        Self::Slate,
        Self::SlateMono,
        Self::PanelDark,
        Self::Matrix,
        Self::Synthwave,
        Self::Blueprint,
        Self::Panel,
        Self::White,
    ];

    /// The palette this skin draws with.
    pub const fn index(self) -> usize {
        match self {
            Self::SlateMono | Self::PanelDark => Self::Slate as usize,
            other => other as usize,
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        match value {
            "light" | "white" => Ok(Self::White),
            "dark" => Ok(Self::Dark),
            "matrix" => Ok(Self::Matrix),
            "panel" => Ok(Self::Panel),
            "slate" => Ok(Self::Slate),
            "slate-mono" => Ok(Self::SlateMono),
            "panel-dark" => Ok(Self::PanelDark),
            "synthwave" => Ok(Self::Synthwave),
            "blueprint" => Ok(Self::Blueprint),
            _ => Err(
                "Theme must be dark, light, slate, slate-mono, panel, panel-dark, matrix, synthwave or blueprint".into(),
            ),
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::White => "white",
            Self::Dark => "dark",
            Self::Matrix => "matrix",
            Self::Panel => "panel",
            Self::Slate => "slate",
            Self::SlateMono => "slate-mono",
            Self::PanelDark => "panel-dark",
            Self::Synthwave => "synthwave",
            Self::Blueprint => "blueprint",
        }
    }

    /// The name on the Appearance row.
    pub fn label(self) -> &'static str {
        match self {
            Self::White => "Light",
            Self::Dark => "Dark",
            Self::Matrix => "Matrix",
            Self::Panel => "Panel",
            Self::Slate => "Slate",
            Self::SlateMono => "Slate Mono",
            Self::PanelDark => "Panel Dark",
            Self::Synthwave => "Synthwave",
            Self::Blueprint => "Blueprint",
        }
    }
}

/// How the Rack overview shows Resonate's inputs: the jack row with cables,
/// or large dials with route chips. Each skin chooses (`Theme::interface`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RackLayout {
    #[default]
    Cables,
    Dials,
}
impl RackLayout {
    pub const CHOICES: [Self; 2] = [Self::Cables, Self::Dials];
    pub fn name(self) -> &'static str {
        match self {
            Self::Cables => "cables",
            Self::Dials => "dials",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Cables => "Cables",
            Self::Dials => "Dials",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Self::CHOICES.into_iter().find(|c| c.name() == value)
    }
}
/// How Rack cables look. Each skin chooses (`Theme::interface`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Wires {
    #[default]
    Classic,
    Patch,
    Taut,
    Schematic,
    Glow,
}
impl Wires {
    pub const CHOICES: [Self; 5] = [
        Self::Classic,
        Self::Patch,
        Self::Taut,
        Self::Schematic,
        Self::Glow,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Classic => "classic",
            Self::Patch => "patch",
            Self::Taut => "taut",
            Self::Schematic => "schematic",
            Self::Glow => "glow",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Classic => "Classic",
            Self::Patch => "Patch",
            Self::Taut => "Taut",
            Self::Schematic => "Schematic",
            Self::Glow => "Glow",
        }
    }
    pub fn parse(value: &str) -> Option<Self> {
        Self::CHOICES.into_iter().find(|c| c.name() == value)
    }
}

/// Module plates per skin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum PlateStyle {
    /// Rounded plate, edge and one screw.
    #[default]
    Classic,
    /// A hardware module: square corners, heavier edge, four screws.
    Module,
    /// Borderless, softly rounded, no screws.
    Soft,
    /// Technical drawing: square outline with corner ticks, no fill.
    Drawing,
    /// Rounded with a lit accent edge.
    Neon,
}
/// Dials per skin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum DialStyle {
    /// Track, value arc and a cap.
    #[default]
    Classic,
    /// A module knob: large pale cap with a pointer line.
    Cap,
    /// A thick value ring on a soft track, no cap.
    Ring,
    /// A tick scale, an outlined cap and a pointer.
    Ticks,
    /// A lit value arc with a halo.
    Glow,
}
/// The Main screen's arrangement per skin.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MainLayout {
    /// Waveform left, envelope/grain/LFO column right.
    #[default]
    Classic,
    /// Full-width waveform with cards below.
    Studio,
    /// Waveform over an instrument readout: a table of values and traces.
    Readout,
    /// Waveform in a screen bezel over module plates with real knobs.
    Module,
}
/// What a skin changes beyond colour.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Interface {
    pub rack: RackLayout,
    pub wires: Wires,
    pub plate: PlateStyle,
    pub dial: DialStyle,
    pub main: MainLayout,
}

impl Theme {
    /// The interface this skin draws: Dark and Light keep the classic one.
    /// Every skin keeps the classic Main; the alternate layouts proved
    /// confusing on the instrument. `GR1_UI_MAIN` previews them on the desktop.
    pub fn interface(self) -> Interface {
        use {DialStyle as D, MainLayout as M, PlateStyle as P, RackLayout as R, Wires as W};
        let (rack, wires, plate, dial, main) = match self {
            Self::White | Self::Dark => (R::Cables, W::Classic, P::Classic, D::Classic, M::Classic),
            Self::Slate | Self::SlateMono => (R::Dials, W::Taut, P::Soft, D::Ring, M::Classic),
            Self::Panel | Self::PanelDark => (R::Cables, W::Patch, P::Module, D::Cap, M::Classic),
            Self::Matrix => (R::Cables, W::Schematic, P::Drawing, D::Ticks, M::Classic),
            Self::Blueprint => (R::Cables, W::Schematic, P::Drawing, D::Ticks, M::Classic),
            Self::Synthwave => (R::Dials, W::Glow, P::Neon, D::Glow, M::Classic),
        };
        Interface {
            rack,
            wires,
            plate,
            dial,
            main,
        }
    }
}

pub struct Appearance {
    pub theme: Theme,
    pub brightness: u8,
    /// Desktop previews only (`GR1_UI_RACK`, `GR1_UI_WIRES`): try a Rack
    /// layout or cable look in any skin. Never saved; unset, the skin decides.
    pub rack: Option<RackLayout>,
    pub wires: Option<Wires>,
    pub main: Option<MainLayout>,
    path: Option<PathBuf>,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            brightness: 50,
            rack: None,
            wires: None,
            main: None,
            path: None,
        }
    }
}

impl Appearance {
    /// `device_file` is the appearance file of the instrument's data layout.
    pub fn load(device_file: Option<&Path>) -> Self {
        // UI preferences never enter an engine setting or a GRP/GRM file.
        let path = std::env::var_os("GR1_UI_SETTINGS")
            .map(PathBuf::from)
            .or_else(|| device_file.map(Path::to_path_buf))
            .or_else(|| {
                if cfg!(target_os = "macos") {
                    std::env::var_os("HOME").map(|home| {
                        PathBuf::from(home)
                            .join("Library/Application Support/GR-1 UI/appearance.json")
                    })
                } else {
                    std::env::var_os("XDG_CONFIG_HOME")
                        .map(PathBuf::from)
                        .or_else(|| {
                            std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config"))
                        })
                        .map(|root| root.join("gr1-ui/appearance.json"))
                }
            });
        let mut loaded = Self::load_path(path);
        // Desktop previews may try a layout without changing the saved one.
        loaded.rack = std::env::var("GR1_UI_RACK")
            .ok()
            .and_then(|v| RackLayout::parse(&v));
        loaded.wires = std::env::var("GR1_UI_WIRES")
            .ok()
            .and_then(|v| Wires::parse(&v));
        loaded.main = match std::env::var("GR1_UI_MAIN").as_deref() {
            Ok("studio") => Some(MainLayout::Studio),
            Ok("readout") => Some(MainLayout::Readout),
            Ok("module") => Some(MainLayout::Module),
            _ => None,
        };
        loaded
    }

    fn load_path(path: Option<PathBuf>) -> Self {
        let saved = path
            .as_ref()
            // Saved preferences are a few bytes; a huge file put here over
            // Samba could exhaust memory at every start, so it is ignored.
            .filter(|path| std::fs::metadata(path).is_ok_and(|m| m.len() <= 64 << 10))
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        let theme = saved
            .as_ref()
            .and_then(|value| Theme::parse(value.get("theme")?.as_str()?).ok())
            .unwrap_or_default();
        let brightness = saved
            .as_ref()
            .and_then(|value| value.get("brightness")?.as_u64())
            .map(|value| value.clamp(10, 100) as u8)
            .unwrap_or_else(|| Self::default().brightness);
        Self {
            theme,
            brightness,
            rack: None,
            wires: None,
            main: None,
            path,
        }
    }

    pub fn select(&mut self, theme: Theme) -> Result<(), String> {
        self.theme = theme;
        self.save()
    }

    pub fn dim(&mut self, brightness: u8) -> Result<(), String> {
        self.brightness = brightness.clamp(10, 100);
        self.save()
    }

    fn save(&self) -> Result<(), String> {
        // An appearance without a path belongs to an in-memory preview.
        let Some(path) = self.path.as_ref() else {
            return Ok(());
        };
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let temporary = path.with_extension("json.tmp");
        let contents = format!(
            "{{\"theme\":\"{}\",\"brightness\":{}}}\n",
            self.theme.name(),
            self.brightness
        );
        std::fs::write(&temporary, contents).map_err(|e| e.to_string())?;
        std::fs::rename(temporary, path).map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_start_is_dark_at_half_brightness_and_saved_choices_win() {
        let root = std::env::temp_dir().join(format!("gr1-appearance-{}", std::process::id()));
        std::fs::create_dir(&root).unwrap();
        let path = root.join("appearance.json");
        let first = Appearance::load_path(Some(path.clone()));
        assert_eq!(first.theme, Theme::Dark);
        assert_eq!(first.brightness, 50);
        assert!(!path.exists());

        std::fs::write(&path, br#"{"theme":"light","brightness":75}"#).unwrap();
        let saved = Appearance::load_path(Some(path.clone()));
        assert_eq!(saved.theme, Theme::White);
        assert_eq!(saved.brightness, 75);

        std::fs::write(&path, b"{}").unwrap();
        let empty = Appearance::load_path(Some(path));
        assert_eq!(empty.theme, Theme::Dark);
        assert_eq!(empty.brightness, 50);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn an_oversized_preferences_file_is_ignored_unread() {
        // Panic audit: a huge file put in place over Samba was read whole.
        let root = std::env::temp_dir().join(format!("gr1-appearance-big-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("appearance.json");
        let mut bytes = br#"{"theme":"light","brightness":75}"#.to_vec();
        bytes.resize(65 << 10, b' ');
        std::fs::write(&path, &bytes).unwrap();
        let loaded = Appearance::load_path(Some(path.clone()));
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.brightness, 50);
        bytes.truncate(64 << 10);
        std::fs::write(&path, &bytes).unwrap();
        assert_eq!(Appearance::load_path(Some(path)).theme, Theme::White);
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn classic_skins_keep_the_classic_interface_and_others_change_it() {
        for theme in [Theme::Dark, Theme::White] {
            assert_eq!(theme.interface(), Interface::default());
        }
        for theme in Theme::CHOICES {
            if !matches!(theme, Theme::Dark | Theme::White) {
                let i = theme.interface();
                assert!(
                    i.plate != PlateStyle::Classic && i.dial != DialStyle::Classic,
                    "{theme:?} changes plates and dials"
                );
            }
        }
    }
}
