//! ICY metadata: the "now playing" titles SHOUTcast and Icecast weave into
//! the audio bytes when the client asks for them with `Icy-MetaData: 1`.
//!
//! Every `metaint` bytes of audio the server inserts one length byte (times
//! 16) followed by that many bytes of text like `StreamTitle='Artist - Song';`
//! padded with zeros. The decoder must never see those bytes.

use std::io::{self, Read};

/// Strips metadata blocks out of a stream and hands each title to `on_title`.
pub struct IcyReader<R, F> {
    inner: R,
    metaint: usize,
    until_meta: usize,
    on_title: F,
}

impl<R: Read, F: FnMut(String)> IcyReader<R, F> {
    pub fn new(inner: R, metaint: usize, on_title: F) -> Self {
        IcyReader {
            inner,
            metaint,
            until_meta: metaint,
            on_title,
        }
    }

    fn read_meta(&mut self) -> io::Result<()> {
        let mut len = [0u8; 1];
        self.inner.read_exact(&mut len)?;
        let len = len[0] as usize * 16;
        if len > 0 {
            let mut block = vec![0u8; len];
            self.inner.read_exact(&mut block)?;
            if let Some(title) = parse_stream_title(&block) {
                (self.on_title)(title);
            }
        }
        self.until_meta = self.metaint;
        Ok(())
    }
}

impl<R: Read, F: FnMut(String)> Read for IcyReader<R, F> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        if self.until_meta == 0 {
            self.read_meta()?;
        }
        let want = buf.len().min(self.until_meta);
        let n = self.inner.read(&mut buf[..want])?;
        self.until_meta -= n;
        Ok(n)
    }
}

/// Pull the StreamTitle value out of a metadata block.
///
/// Titles can contain apostrophes ("Sinéad O'Connor"), so the value doesn't
/// end at the first `'`. It ends at the first `';` that is followed by the
/// end of the block or by the next `key=` field.
pub fn parse_stream_title(block: &[u8]) -> Option<String> {
    let end = block.iter().position(|&b| b == 0).unwrap_or(block.len());
    let text = decode_text(&block[..end]);
    let start = text.find("StreamTitle='")? + "StreamTitle='".len();
    let rest = &text[start..];
    let stop = rest
        .match_indices("';")
        .map(|(i, _)| i)
        .find(|&i| starts_field_or_ends(&rest[i + 2..]))
        .or_else(|| rest.rfind('\''))
        .unwrap_or(rest.len());
    Some(rest[..stop].trim().to_string())
}

fn starts_field_or_ends(after: &str) -> bool {
    let after = after.trim_start();
    if after.is_empty() {
        return true;
    }
    let key_len = after
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'_')
        .count();
    key_len > 0 && after[key_len..].starts_with('=')
}

/// Metadata is UTF-8 on modern servers and Latin-1 on plenty of old ones.
fn decode_text(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(text: &str) -> Vec<u8> {
        let mut b = text.as_bytes().to_vec();
        let len = b.len().div_ceil(16) * 16;
        b.resize(len, 0);
        b
    }

    #[test]
    fn parses_titles() {
        assert_eq!(
            parse_stream_title(&block("StreamTitle='Khruangbin - Maria También';")).as_deref(),
            Some("Khruangbin - Maria También")
        );
        assert_eq!(
            parse_stream_title(&block(
                "StreamTitle='Sinéad O'Connor - Nothing Compares 2 U';StreamUrl='';"
            ))
            .as_deref(),
            Some("Sinéad O'Connor - Nothing Compares 2 U")
        );
        assert_eq!(parse_stream_title(&block("StreamTitle='';")).as_deref(), Some(""));
        // NTS sends a second field after the title
        assert_eq!(
            parse_stream_title(&block("StreamTitle='';json='{}';")).as_deref(),
            Some("")
        );
        assert_eq!(
            parse_stream_title(&block("StreamTitle='Floating Points - Last Bloom';json='{\"a\":1}';")).as_deref(),
            Some("Floating Points - Last Bloom")
        );
        assert_eq!(parse_stream_title(&block("StreamUrl='x';")), None);
    }

    #[test]
    fn decodes_latin1() {
        let mut b = b"StreamTitle='Bj".to_vec();
        b.push(0xF6); // ö in Latin-1
        b.extend_from_slice(b"rk - Joga';");
        assert_eq!(parse_stream_title(&b).as_deref(), Some("Björk - Joga"));
    }

    #[test]
    fn strips_metadata_from_audio() {
        let meta = block("StreamTitle='A - B';");
        let mut stream = Vec::new();
        stream.extend_from_slice(b"abcd");
        stream.push((meta.len() / 16) as u8);
        stream.extend_from_slice(&meta);
        stream.extend_from_slice(b"efgh");
        stream.push(0); // empty block
        stream.extend_from_slice(b"ij");

        let mut titles = Vec::new();
        let mut out = Vec::new();
        IcyReader::new(&stream[..], 4, |t| titles.push(t))
            .read_to_end(&mut out)
            .unwrap();
        assert_eq!(out, b"abcdefghij");
        assert_eq!(titles, vec!["A - B".to_string()]);
    }
}
