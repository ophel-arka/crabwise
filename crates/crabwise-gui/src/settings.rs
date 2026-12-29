//! Preferences shared by the diff and merge windows on the GPUI thread.
use crate::panes::Sizes;
use crate::recent;
use crate::theme::{ACCENTS, GapStyle};
use crabwise_gui::ViewMode;
use serde_json::{Value, json};
use std::{cell::Cell, fs, io, path::PathBuf};

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Settings {
    pub dark: bool,
    pub accent: usize,
    pub gaps: GapStyle,
    pub language: &'static str,
    pub font_size: u8,
    pub view: ViewMode,
    pub merge_connected: bool,
    pub result_connected: bool,
    pub link_result_scroll: bool,
    pub panes: Sizes,
    pub word_wrap: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dark: false,
            accent: 0,
            gaps: GapStyle::default(),
            language: "en",
            font_size: 15,
            view: ViewMode::default(),
            merge_connected: false,
            result_connected: false,
            link_result_scroll: false,
            panes: Sizes::default(),
            word_wrap: false,
        }
    }
}

thread_local! {
    pub(crate) static CURRENT: Cell<Settings> = Cell::new(Settings::default());
}

pub fn mode() -> ViewMode {
    CURRENT.get().view
}

pub fn set_mode(view: ViewMode) {
    CURRENT.set(Settings {
        view,
        ..CURRENT.get()
    });
}

pub fn merge_mode() -> ViewMode {
    if CURRENT.get().merge_connected {
        ViewMode::Connected
    } else {
        ViewMode::SideBySide
    }
}

pub fn set_merge_mode(mode: ViewMode) {
    CURRENT.set(Settings {
        merge_connected: mode == ViewMode::Connected,
        ..CURRENT.get()
    });
}

pub fn word_wrap() -> bool {
    CURRENT.get().word_wrap
}

pub fn result_connected() -> bool {
    CURRENT.get().result_connected
}

pub fn link_result_scroll() -> bool {
    CURRENT.get().link_result_scroll
}

pub fn toggle_result_view() {
    CURRENT.set(Settings {
        result_connected: !result_connected(),
        ..CURRENT.get()
    });
}

pub fn toggle_result_scroll() {
    CURRENT.set(Settings {
        link_result_scroll: !link_result_scroll(),
        ..CURRENT.get()
    });
}

pub fn toggle_wrap() {
    CURRENT.set(Settings {
        word_wrap: !word_wrap(),
        ..CURRENT.get()
    });
}

pub fn font_size() -> f32 {
    CURRENT.get().font_size.into()
}

pub fn row_height() -> f32 {
    font_size() + 9.
}

pub fn zoom(key: &str) -> bool {
    let mut prefs = CURRENT.get();
    prefs.font_size = match key {
        "=" | "+" | "add" => (prefs.font_size + 1).min(24),
        "-" | "subtract" => (prefs.font_size - 1).max(11),
        "0" => Settings::default().font_size,
        _ => return false,
    };
    CURRENT.set(prefs);
    true
}

impl Settings {
    fn parse(value: &Value) -> Self {
        let defaults = Self::default();
        let ratio = |v: &Value, fallback: f32| {
            v.as_f64()
                .filter(|x| (0.0..=1.0).contains(x))
                .map_or(fallback, |x| x as f32)
        };
        let mut panes = defaults.panes;
        panes.diff = ratio(&value["diff_split"], panes.diff);
        panes.sources = ratio(&value["merge_source_height"], panes.sources);
        let edges = &value["merge_splits"];
        let left = ratio(&edges[0], panes.merge[0]);
        let right = ratio(&edges[1], panes.merge[1]);
        if left < right {
            panes.merge = [left, right];
        }
        Self {
            panes,
            word_wrap: value["word_wrap"].as_bool().unwrap_or_default(),
            dark: value["dark"].as_bool().unwrap_or(defaults.dark),
            accent: ACCENTS
                .iter()
                .position(|a| value["accent"].as_str() == Some(a.0))
                .unwrap_or(defaults.accent),
            gaps: GapStyle::ALL
                .into_iter()
                .find(|style| value["gaps"].as_str() == Some(style.name()))
                .unwrap_or_default(),
            language: crate::i18n::language(value["language"].as_str().unwrap_or("en")).code,
            font_size: value["font_size"]
                .as_u64()
                .filter(|n| (11..=24).contains(n))
                .map_or(defaults.font_size, |n| n as u8),
            merge_connected: value["merge_view"].as_str() == Some("connected"),
            result_connected: value["merge_result_view"].as_str() == Some("connected"),
            link_result_scroll: value["merge_link_scroll"].as_bool().unwrap_or_default(),
            view: match value["diff_view"].as_str() {
                Some("unified") => ViewMode::Unified,
                Some("connected") => ViewMode::Connected,
                _ => ViewMode::SideBySide,
            },
        }
    }

    fn json(self) -> Value {
        json!({
            "diff_split": self.panes.diff,
            "merge_splits": self.panes.merge,
            "merge_source_height": self.panes.sources,
            "word_wrap": self.word_wrap,
            "dark": self.dark,
            "accent": ACCENTS[self.accent].0,
            "gaps": self.gaps.name(),
            "language": self.language,
            "font_size": self.font_size,
            "merge_view": if self.merge_connected { "connected" } else { "side_by_side" },
            "merge_result_view": if self.result_connected { "connected" } else { "editor" },
            "merge_link_scroll": self.link_result_scroll,
            "diff_view": match self.view {
                ViewMode::SideBySide => "side_by_side",
                ViewMode::Unified => "unified",
                ViewMode::Connected => "connected",
            },
        })
    }
}

fn config_path() -> Option<PathBuf> {
    crabwise_io::config_dir().map(|root| root.join("settings.json"))
}

fn read_object(path: &std::path::Path) -> io::Result<Option<Value>> {
    match fs::read(path) {
        Ok(bytes) => {
            let value: Value = serde_json::from_slice(&bytes)?;
            if !value.is_object() {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "expected settings object",
                ));
            }
            Ok(Some(value))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

pub struct Preferences {
    path: PathBuf,
    initial: Settings,
    migrate: bool,
}

impl Preferences {
    pub fn load() -> Option<Self> {
        Self::read(config_path()?)
            .map_err(|e| eprintln!("Could not load settings: {e}"))
            .ok()
    }

    fn read(path: PathBuf) -> io::Result<Self> {
        let data = read_object(&path)?;
        recent::load(data.as_ref().unwrap_or(&Value::Null));
        let (initial, migrate) = if let Some(value) = &data {
            (Settings::parse(value), false)
        } else if let Some(value) = read_object(&path.with_file_name("appearance.json"))? {
            (Settings::parse(&value), true)
        } else {
            (Settings::default(), false)
        };
        CURRENT.set(initial);
        Ok(Self {
            path,
            initial,
            migrate,
        })
    }

    // Merge deliberate changes with any preferences saved by another instance.
    // Atomic replacement leaves the old file intact if serialization fails.
    pub fn save(&self) -> io::Result<()> {
        let now = CURRENT.get();
        if self.initial == now && !self.migrate && !recent::changed() {
            return Ok(());
        }
        let mut data = read_object(&self.path)?.unwrap_or_else(|| json!({}));
        recent::save(&mut data);
        let initial = self.initial.json();
        if let Value::Object(fields) = now.json() {
            for (key, value) in fields {
                if initial[&key] != value || data.get(&key).is_none() {
                    data[key] = value;
                }
            }
        }
        let parent = self.path.parent().expect("settings path has a parent");
        fs::create_dir_all(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temp, &data)?;
        temp.persist(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clearing_recent_sessions_preserves_other_settings_across_restarts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let paths = ["left.txt", "base.txt", "right.txt"].map(|s| dir.path().join(s));
        fs::write(
            &path,
            json!({"recent_sessions":[paths],"language":"it","other":42}).to_string(),
        )
        .unwrap();
        let prefs = Preferences::read(path.clone()).unwrap();
        assert_eq!(recent::list(), [paths.to_vec()]);
        recent::clear();
        prefs.save().unwrap();
        let next = Preferences::read(path.clone()).unwrap();
        assert!(recent::list().is_empty());
        assert_eq!(next.initial.language, "it");
        assert_eq!(read_object(&path).unwrap().unwrap()["other"], 42);
    }

    #[test]
    fn merge_layout_is_independent_and_defaults_to_aligned_for_legacy_preferences() {
        let saved = CURRENT.get();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        fs::write(&path, r#"{"diff_view":"unified"}"#).unwrap();
        let prefs = Preferences::read(path.clone()).unwrap();
        assert_eq!(merge_mode(), ViewMode::SideBySide);
        assert!(!result_connected() && !link_result_scroll());
        set_merge_mode(ViewMode::Connected);
        toggle_result_scroll();
        prefs.save().unwrap();
        set_merge_mode(ViewMode::SideBySide);
        let prefs = Preferences::read(path.clone()).unwrap();
        assert_eq!(merge_mode(), ViewMode::Connected);
        assert!(!result_connected() && link_result_scroll());
        set_merge_mode(ViewMode::SideBySide);
        toggle_result_view();
        prefs.save().unwrap();
        Preferences::read(path).unwrap();
        assert_eq!(merge_mode(), ViewMode::SideBySide);
        assert!(result_connected() && link_result_scroll());
        assert_eq!(mode(), ViewMode::Unified);
        assert!(!Settings::parse(&json!({"merge_view":"unified"})).merge_connected);
        CURRENT.set(saved);
    }

    #[test]
    fn connected_round_trips_and_ctrl_u_cycles_through_all_views() {
        let old = CURRENT.get();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let prefs = Preferences::read(path.clone()).unwrap();
        assert_eq!(mode(), ViewMode::SideBySide);
        assert_eq!(mode().other(), ViewMode::Unified);
        set_mode(mode().other().other());
        assert_eq!(mode(), ViewMode::Connected);
        assert_eq!(mode().other(), ViewMode::SideBySide);
        prefs.save().unwrap();
        assert_eq!(
            read_object(&path).unwrap().unwrap()["diff_view"],
            "connected"
        );
        set_mode(ViewMode::SideBySide);
        Preferences::read(path).unwrap();
        assert_eq!(mode(), ViewMode::Connected);
        crate::i18n::select("it");
        crate::i18n::coverage::assert_translation("it", "controls-connected");
        CURRENT.set(old);
    }

    #[test]
    fn migrates_legacy_appearance_once_and_retains_all_preferences_on_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let old = dir.path().join("appearance.json");
        let legacy = r#"{"dark":true,"accent":"Blue","gaps":"Checks"}"#;
        fs::write(&old, legacy).unwrap();
        let prefs = Preferences::read(path.clone()).unwrap();
        let first = Settings {
            dark: true,
            accent: 1,
            gaps: GapStyle::Checks,
            ..Settings::default()
        };
        assert_eq!(CURRENT.get(), first);
        prefs.save().unwrap();
        assert_eq!(fs::read_to_string(&old).unwrap(), legacy);
        assert_eq!(read_object(&path).unwrap().unwrap(), first.json());
        let next = Preferences::read(path.clone()).unwrap();
        assert!(!next.migrate);
        crate::i18n::select("it");
        set_mode(ViewMode::Unified);
        assert!(zoom("+"));
        crate::theme::toggle();
        let panes = Sizes {
            diff: 0.35,
            merge: [0.24, 0.68],
            sources: 0.43,
        };
        CURRENT.set(Settings {
            panes,
            word_wrap: true,
            ..CURRENT.get()
        });
        next.save().unwrap();
        CURRENT.set(Settings::default());
        let restored = Preferences::read(path).unwrap().initial;
        assert_eq!(
            restored,
            Settings {
                dark: false,
                language: "it",
                view: ViewMode::Unified,
                font_size: 16,
                panes,
                word_wrap: true,
                ..first
            }
        );
        assert_eq!(crate::i18n::locale(), "it");
        crate::i18n::coverage::assert_translation("it", "controls-unified");
        CURRENT.set(Settings::default());
    }

    #[test]
    fn restart_preserves_an_added_locale_and_recovers_if_it_is_removed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.json");
        let p = Preferences::read(path.clone()).unwrap();
        crate::i18n::select("pl-PL");
        p.save().unwrap();
        assert_eq!(
            Preferences::read(path.clone()).unwrap().initial.language,
            "pl-PL"
        );
        fs::write(&path, r#"{"language":"xx-XX","font_size":18}"#).unwrap();
        let saved = Preferences::read(path).unwrap().initial;
        assert_eq!(saved.language, "en");
        assert_eq!(saved.font_size, 18);
    }

    #[test]
    fn partial_profiles_keep_valid_fields_and_limit_zoom() {
        for accent in 0..ACCENTS.len() {
            for gaps in GapStyle::ALL {
                let s = Settings {
                    accent,
                    gaps,
                    ..Settings::default()
                };
                assert_eq!(Settings::parse(&s.json()), s);
            }
        }
        let s = Settings::parse(
            &json!({"accent":"Rose","dark":true, "language":"IT","font_size":500,"diff_view":"future"}),
        );
        assert_eq!(
            s,
            Settings {
                accent: 4,
                dark: true,
                language: "it",
                ..Settings::default()
            }
        );
        let malformed = json!({
            "merge_splits": [0.75, 0.25],
            "merge_source_height": -0.5,
            "diff_split": "too wide",
            "word_wrap": "yes",
        });
        assert_eq!(Settings::parse(&malformed).panes, Sizes::default());
        for _ in 0..30 {
            zoom("add");
        }
        assert_eq!(font_size(), 24.);
        for _ in 0..30 {
            zoom("-");
        }
        assert_eq!(font_size(), 11.);
        zoom("0");
        assert_eq!(font_size(), 15.);
    }

    #[test]
    fn untouched_sessions_and_concurrent_changes_are_preserved() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub/settings.json");
        let prefs = Preferences::read(path.clone()).unwrap();
        prefs.save().unwrap();
        assert!(!path.exists());
        set_mode(ViewMode::Unified);
        prefs.save().unwrap();
        let other = Preferences::read(path.clone()).unwrap();
        fs::write(&path, r#"{"accent":"Rose","other":42}"#).unwrap();
        zoom("+");
        other.save().unwrap();
        let current = read_object(&path).unwrap().unwrap();
        assert_eq!(current["accent"], "Rose");
        assert_eq!(current["font_size"], 16);
        assert_eq!(current["other"], 42);
        fs::write(&path, "broken").unwrap();
        assert!(Preferences::read(path.clone()).is_err());
        assert!(other.save().is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "broken");
        CURRENT.set(Settings::default());
    }
}
