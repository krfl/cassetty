//! Deciding what a stream's ICY title really is.
//!
//! Plenty of stations send something that isn't a track: their own name, a
//! web address, a slogan that never changes. Those count as junk. The track
//! line says so and the ICY lamp goes amber, instead of pretending the
//! station's name is a song.

use std::time::Duration;

/// A title that hasn't changed in this long and has no "Artist - Title"
/// shape is probably a slogan.
pub const STALE_AFTER: Duration = Duration::from_secs(20 * 60);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Track {
    /// A real title. `artist` is set when it has the "Artist - Title" shape.
    Title { artist: Option<String>, title: String },
    /// The stream sends no titles, or only empty ones.
    None,
    /// The stream sends titles, but they aren't tracks. Holds the raw text.
    Junk(String),
}

/// Classify a raw StreamTitle.
///
/// `names` are the names the station goes by (directory name, icy-name),
/// `unchanged_for` is how long this exact title has been showing.
pub fn classify(raw: Option<&str>, names: &[&str], unchanged_for: Duration) -> Track {
    let Some(raw) = raw.map(str::trim).filter(|t| !t.is_empty() && *t != "-") else {
        return Track::None;
    };
    let split = split_artist(raw);
    let has_shape = split.0.is_some();
    let flat = normalise(raw);

    let is_name = names.iter().map(|n| normalise(n)).filter(|n| n.len() >= 3).any(|n| {
        // a short title inside a long name ("Music" on BBC Radio 6 Music) is a
        // real title; one that is most of the name is the station saying hello
        let mostly_name = flat.len() >= 6 && flat.len() * 2 >= n.len() && n.contains(&flat);
        flat == n || (!has_shape && (flat.contains(&n) || mostly_name))
    });
    if is_name || looks_like_url(raw) || (!has_shape && unchanged_for >= STALE_AFTER) {
        return Track::Junk(raw.to_string());
    }
    let (artist, title) = split;
    Track::Title { artist, title }
}

/// Split at the first " - " (or an en or em dash, which plenty of European
/// stations send) when both sides have something in them.
fn split_artist(raw: &str) -> (Option<String>, String) {
    let at = [" - ", " \u{2013} ", " \u{2014} "]
        .iter()
        .filter_map(|sep| raw.find(sep).map(|i| (i, sep.len())))
        .min();
    if let Some((i, len)) = at {
        let (a, t) = (raw[..i].trim(), raw[i + len..].trim());
        if !a.is_empty() && !t.is_empty() {
            return (Some(a.to_string()), t.to_string());
        }
    }
    (None, raw.to_string())
}

/// Lowercase letters and digits only, so "KEXP 90.3 FM" and "kexp903fm" match.
fn normalise(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Top-level domains stations actually use, besides the two-letter country ones.
const TLDS: &[&str] = &[
    "com", "net", "org", "info", "biz", "radio", "online", "live", "stream", "music", "media", "app", "club", "pro",
    "site", "xyz", "eu", "asia", "example",
];

fn looks_like_url(raw: &str) -> bool {
    let t = raw.trim().to_ascii_lowercase();
    if t.contains("://") || t.starts_with("www.") {
        return true;
    }
    // a bare domain like "radcap.ru" or "listen.example.fm/live"
    if t.contains(' ') {
        return false;
    }
    let host = t.split('/').next().unwrap_or("");
    if !host.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-') {
        return false;
    }
    let mut parts = host.rsplit('.');
    let tld = parts.next().unwrap_or("");
    let rest = parts.next().unwrap_or("");
    // a known top-level domain, so "St.Vincent" and "Dr.Dre" stay artists
    !rest.is_empty() && (TLDS.contains(&tld) || (tld.len() == 2 && tld.chars().all(|c| c.is_ascii_alphabetic())))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FRESH: Duration = Duration::from_secs(5);

    #[test]
    fn real_titles() {
        assert_eq!(
            classify(Some("Khruangbin - Maria También"), &["KEXP 90.3 FM"], FRESH),
            Track::Title {
                artist: Some("Khruangbin".into()),
                title: "Maria También".into()
            }
        );
        // a long-running title is still fine when it looks like a track
        assert!(matches!(
            classify(Some("Sun Ra - Lanquidity"), &["NTS 2"], STALE_AFTER * 2),
            Track::Title { .. }
        ));
        // no separator, still a title while it's fresh
        assert_eq!(
            classify(Some("Live from the Morning Show"), &["WFMU"], FRESH),
            Track::Title {
                artist: None,
                title: "Live from the Morning Show".into()
            }
        );
    }

    #[test]
    fn short_titles_inside_long_names_are_real() {
        assert!(matches!(
            classify(Some("Music"), &["BBC Radio 6 Music"], FRESH),
            Track::Title { .. }
        ));
        assert!(matches!(
            classify(Some("Jazz"), &["Jazz FM"], FRESH),
            Track::Title { .. }
        ));
        assert!(matches!(
            classify(Some("Radio Meuh"), &["Radio Meuh FM"], FRESH),
            Track::Junk(_)
        ));
    }

    #[test]
    fn dashes_split_artists() {
        assert_eq!(
            classify(Some("Stromae \u{2013} Alors on danse"), &["FIP"], STALE_AFTER * 2),
            Track::Title {
                artist: Some("Stromae".into()),
                title: "Alors on danse".into()
            }
        );
    }

    #[test]
    fn missing_titles() {
        assert_eq!(classify(None, &["FIP"], FRESH), Track::None);
        assert_eq!(classify(Some("  "), &["NTS 1"], FRESH), Track::None);
        assert_eq!(classify(Some("-"), &["X"], FRESH), Track::None);
    }

    #[test]
    fn junk_titles() {
        assert!(matches!(
            classify(Some("KEXP 90.3 FM"), &["KEXP 90.3 FM"], FRESH),
            Track::Junk(_)
        ));
        assert!(matches!(
            classify(Some("kexp903fm"), &["KEXP 90.3 FM"], FRESH),
            Track::Junk(_)
        ));
        assert!(matches!(
            classify(Some("nocturnedrone.example"), &["Nocturne Drone Radio"], FRESH),
            Track::Junk(_)
        ));
        assert!(matches!(
            classify(Some("https://example.fm"), &["Example"], FRESH),
            Track::Junk(_)
        ));
        assert!(matches!(
            classify(Some("The best of the 80s, 90s and today"), &["Hits"], STALE_AFTER),
            Track::Junk(_)
        ));
        // the station name inside a slogan
        assert!(matches!(
            classify(Some("Welcome to Radio Meuh"), &["Radio Meuh"], FRESH),
            Track::Junk(_)
        ));
    }

    #[test]
    fn domains_need_a_real_tld() {
        assert!(looks_like_url("radcap.ru"));
        assert!(looks_like_url("listen.example.fm/live"));
        assert!(!looks_like_url("Mr. Fingers"));
        assert!(!looks_like_url("A.R. Rahman"));
        assert!(!looks_like_url("St.Vincent"));
        assert!(!looks_like_url("Dr.Dre"));
        assert!(!looks_like_url("Mr.Scruff"));
        assert!(looks_like_url("nocturnedrone.example"));
        assert!(looks_like_url("kexp.org/live"));
    }
}
