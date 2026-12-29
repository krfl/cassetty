//! `.pls` and `.m3u` playlists. Radio Browser's resolved urls are nearly
//! always the stream itself, but a station can change its setup at any time.

/// Stream urls listed in a playlist, in order.
pub fn parse(text: &str) -> Vec<String> {
    let text = text.trim_start_matches('\u{feff}');
    let is_pls = text.lines().any(|l| l.trim().eq_ignore_ascii_case("[playlist]"));
    let mut urls = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let candidate = if is_pls {
            match line.split_once('=') {
                Some((k, v)) if k.trim().to_ascii_lowercase().starts_with("file") => v.trim(),
                _ => continue,
            }
        } else if line.starts_with('#') {
            continue;
        } else {
            line
        };
        if candidate.starts_with("http://") || candidate.starts_with("https://") {
            urls.push(candidate.to_string());
        }
    }
    urls
}

/// Content types and first bytes that mean "this is a playlist, not audio".
pub fn looks_like_playlist(content_type: &str, head: &[u8]) -> bool {
    let ct_says = matches!(
        content_type,
        "audio/x-scpls" | "audio/scpls" | "audio/x-mpegurl" | "audio/mpegurl" | "application/pls+xml"
    );
    let text = String::from_utf8_lossy(&head[..head.len().min(64)]).to_ascii_lowercase();
    let text = text.trim_start_matches('\u{feff}').trim_start();
    // #EXTM3U with #EXT-X- tags is HLS, which is handled elsewhere
    ct_says
        || text.starts_with("[playlist]")
        || (text.starts_with("#extm3u") && !text.contains("#ext-x-"))
        || text.starts_with("http")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_pls() {
        let pls = "[playlist]\nNumberOfEntries=2\nFile1=http://a.example:8000/live\nTitle1=A\nFile2=https://b.example/live\nVersion=2\n";
        assert_eq!(parse(pls), vec!["http://a.example:8000/live", "https://b.example/live"]);
    }

    #[test]
    fn parses_m3u() {
        let m3u = "#EXTM3U\n#EXTINF:-1,Radio\nhttp://a.example/stream\n\nhttps://b.example/x.aac\n";
        assert_eq!(parse(m3u), vec!["http://a.example/stream", "https://b.example/x.aac"]);
    }

    #[test]
    fn spots_playlists() {
        assert!(looks_like_playlist("audio/x-scpls", b""));
        assert!(looks_like_playlist("text/plain", b"[playlist]\nFile1=x"));
        assert!(!looks_like_playlist("audio/mpeg", &[0xFF, 0xFB, 0x90]));
        assert!(!looks_like_playlist(
            "application/vnd.apple.mpegurl",
            b"#EXTM3U\n#EXT-X-VERSION:3"
        ));
    }
}
