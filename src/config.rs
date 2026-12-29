//! The config file the user edits, and the state file we keep for them.
//!
//! Config lives in `~/.config/cassetty/config.toml` (or under
//! `$XDG_CONFIG_HOME`). State, which is the last station and the volume,
//! lives in `~/.local/state/cassetty/state.json` (or `$XDG_STATE_HOME`).

use std::fs;
use std::io::Write;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::directory::Station;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum FinishSetting {
    /// Silver on a light terminal, black on a dark one.
    #[default]
    Auto,
    Black,
    Silver,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub finish: FinishSetting,
    /// Draw with ASCII only, for fonts and terminals that get the blocks
    /// and braille wrong.
    pub ascii: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub station: Option<Station>,
    /// Where the station sits in the starter picks, when it's one of them.
    pub pick: Option<usize>,
    pub volume_db: f32,
    /// How many times cassetty has started; the hint line shrinks after a few.
    pub launches: u32,
    /// The list n and p step through, so a search you played from carries
    /// on after a restart.
    pub list: Option<SavedList>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedList {
    pub label: String,
    pub stations: Vec<Station>,
    pub index: usize,
}

impl Default for State {
    fn default() -> Self {
        State {
            station: None,
            pick: None,
            volume_db: -18.0,
            launches: 0,
            list: None,
        }
    }
}

fn home() -> Option<PathBuf> {
    dirs::home_dir()
}

/// XDG locations on every unix, including macOS, so the files are where
/// terminal people expect them.
fn xdg(var: &str, fallback: &str) -> Option<PathBuf> {
    match std::env::var_os(var) {
        Some(v) if !v.is_empty() => Some(PathBuf::from(v)),
        _ => home().map(|h| h.join(fallback)),
    }
    .map(|p| p.join("cassetty"))
}

pub fn config_path() -> Option<PathBuf> {
    xdg("XDG_CONFIG_HOME", ".config").map(|d| d.join("config.toml"))
}

pub fn state_path() -> Option<PathBuf> {
    xdg("XDG_STATE_HOME", ".local/state").map(|d| d.join("state.json"))
}

pub fn load_config() -> Config {
    config_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| toml::from_str(&s).ok())
        .unwrap_or_default()
}

pub fn load_state() -> State {
    state_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

/// Write the state file atomically, so a crash never leaves half a file.
pub fn save_state(state: &State) -> std::io::Result<()> {
    let Some(path) = state_path() else { return Ok(()) };
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = fs::File::create(&tmp)?;
        f.write_all(serde_json::to_string_pretty(state)?.as_bytes())?;
        f.sync_all()?;
    }
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_config() {
        let c: Config = toml::from_str("finish = \"silver\"").unwrap();
        assert_eq!(c.finish, FinishSetting::Silver);
        let c: Config = toml::from_str("").unwrap();
        assert_eq!(c.finish, FinishSetting::Auto);
        assert!(!c.ascii);
        let c: Config = toml::from_str("ascii = true").unwrap();
        assert!(c.ascii);
        assert!(toml::from_str::<Config>("finish = \"gold\"").is_err());
    }

    #[test]
    fn state_round_trips() {
        let s = State {
            pick: Some(3),
            ..State::default()
        };
        let back: State = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.pick, Some(3));
        assert_eq!(back.volume_db, -18.0);
    }

    /// State files from before the display modes went still load, so the
    /// last station and volume survive the upgrade.
    #[test]
    fn reads_state_with_a_display_mode() {
        let s: State = serde_json::from_str(r#"{"pick": 2, "volume_db": -12.0, "display": "dark"}"#).unwrap();
        assert_eq!(s.pick, Some(2));
        assert_eq!(s.volume_db, -12.0);
    }
}
