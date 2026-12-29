//! Stations: the starter picks we ship, and the Radio Browser directory.

mod picks;
pub mod radio_browser;

use serde::{Deserialize, Serialize};

pub use picks::starter_picks;

// defaults let an older state file load after a field is added
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Station {
    /// Radio Browser's stationuuid, empty when we don't know it.
    pub uuid: String,
    pub name: String,
    pub url: String,
    pub homepage: String,
    pub favicon: bool,
    pub tags: Vec<String>,
    pub country_code: String,
    pub country: String,
    /// City or state, when the directory knows it.
    pub place: String,
    pub language: String,
    pub codec: String,
    pub bitrate: u32,
    pub votes: u32,
    /// Plays in the last day, Radio Browser's clickcount.
    pub clicks: u32,
    pub last_check_ok: bool,
    pub hls: bool,
    /// One line about the station; only the starter picks have one.
    pub note: Option<String>,
    /// Whether the stream sends ICY titles, when we've checked.
    pub sends_titles: Option<bool>,
}

impl Station {
    /// SomaFM's terms forbid third-party apps, so we keep their streams out of results.
    pub fn is_somafm(&self) -> bool {
        let host = |u: &str| {
            u.split("://")
                .nth(1)
                .unwrap_or(u)
                .split(['/', ':', '?'])
                .next()
                .unwrap_or("")
                .to_ascii_lowercase()
        };
        [&self.url, &self.homepage].iter().any(|u| {
            let h = host(u);
            h == "somafm.com" || h.ends_with(".somafm.com")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_url(url: &str) -> Station {
        Station {
            url: url.into(),
            ..starter_picks()[0].clone()
        }
    }

    #[test]
    fn spots_somafm() {
        let mut s = with_url("https://ice2.somafm.com/groovesalad-128-mp3");
        assert!(s.is_somafm());
        s = with_url("https://stream.radioparadise.com/aac-320");
        assert!(!s.is_somafm());
        s.homepage = "https://somafm.com/groovesalad/".into();
        assert!(s.is_somafm());
        s.homepage = "https://notsomafm.com".into();
        assert!(!s.is_somafm());
    }

    #[test]
    fn picks_are_sane() {
        let picks = starter_picks();
        assert_eq!(picks.len(), 14);
        assert!(picks.iter().all(|p| p.url.starts_with("https://") && !p.is_somafm()));
    }
}
