//! Just enough MPEG-TS to get the audio out of an HLS segment.
//!
//! Every HLS radio stream seen while researching carried AAC in TS or in
//! packed ADTS, so this finds the first audio stream in the PMT and returns
//! its elementary stream bytes: ADTS frames for AAC, MPEG audio frames for MP3.

const PACKET: usize = 188;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AudioKind {
    Adts,
    Mpeg,
}

/// Pull the audio elementary stream out of a TS segment.
pub fn demux_audio(data: &[u8]) -> Option<(AudioKind, Vec<u8>)> {
    let start = data.iter().position(|&b| b == 0x47)?;
    let packets = data[start..].as_chunks::<PACKET>().0.iter().filter(|p| p[0] == 0x47);
    let mut pmt_pid = None;
    let mut audio: Option<(u16, AudioKind)> = None;
    let mut out = Vec::with_capacity(data.len());
    for p in packets {
        let pusi = p[1] & 0x40 != 0;
        let pid = u16::from(p[1] & 0x1F) << 8 | u16::from(p[2]);
        let afc = (p[3] >> 4) & 0x03;
        let mut off = 4;
        if afc == 2 || afc == 0 {
            continue; // adaptation field only, or reserved
        }
        if afc == 3 {
            off += 1 + p[4] as usize;
        }
        if off >= PACKET {
            continue;
        }
        let payload = &p[off..];
        if pid == 0 && pusi {
            pmt_pid = parse_pat(payload);
        } else if Some(pid) == pmt_pid && pusi && audio.is_none() {
            audio = parse_pmt(payload);
        } else if let Some((apid, _)) = audio
            && pid == apid
        {
            if pusi {
                if let Some(es) = strip_pes_header(payload) {
                    out.extend_from_slice(es);
                }
            } else {
                out.extend_from_slice(payload);
            }
        }
    }
    audio.map(|(_, kind)| (kind, out))
}

/// Section payloads start with a pointer field saying where the table begins.
fn section(payload: &[u8]) -> Option<&[u8]> {
    let ptr = *payload.first()? as usize;
    payload.get(1 + ptr..)
}

fn parse_pat(payload: &[u8]) -> Option<u16> {
    let t = section(payload)?;
    if t.first() != Some(&0x00) || t.len() < 12 {
        return None;
    }
    let len = (usize::from(t[1] & 0x0F) << 8) | usize::from(t[2]);
    let end = (3 + len).saturating_sub(4).min(t.len());
    let mut i = 8;
    while i + 4 <= end {
        let program = u16::from(t[i]) << 8 | u16::from(t[i + 1]);
        let pid = u16::from(t[i + 2] & 0x1F) << 8 | u16::from(t[i + 3]);
        if program != 0 {
            return Some(pid);
        }
        i += 4;
    }
    None
}

fn parse_pmt(payload: &[u8]) -> Option<(u16, AudioKind)> {
    let t = section(payload)?;
    if t.first() != Some(&0x02) || t.len() < 16 {
        return None;
    }
    let len = (usize::from(t[1] & 0x0F) << 8) | usize::from(t[2]);
    let end = (3 + len).saturating_sub(4).min(t.len());
    let info_len = (usize::from(t[10] & 0x0F) << 8) | usize::from(t[11]);
    let mut i = 12 + info_len;
    while i + 5 <= end {
        let stream_type = t[i];
        let pid = u16::from(t[i + 1] & 0x1F) << 8 | u16::from(t[i + 2]);
        let es_len = (usize::from(t[i + 3] & 0x0F) << 8) | usize::from(t[i + 4]);
        match stream_type {
            0x0F => return Some((pid, AudioKind::Adts)),
            0x03 | 0x04 => return Some((pid, AudioKind::Mpeg)),
            _ => {}
        }
        i += 5 + es_len;
    }
    None
}

fn strip_pes_header(payload: &[u8]) -> Option<&[u8]> {
    if payload.len() < 9 || payload[..3] != [0, 0, 1] {
        return None;
    }
    let header_len = payload[8] as usize;
    payload.get(9 + header_len..)
}

/// Packed audio segments may start with an ID3 tag carrying timestamps.
pub fn skip_id3(data: &[u8]) -> &[u8] {
    if data.len() >= 10 && data.starts_with(b"ID3") {
        let size = data[6..10]
            .iter()
            .fold(0usize, |acc, &b| (acc << 7) | (b & 0x7F) as usize);
        let footer = if data[5] & 0x10 != 0 { 10 } else { 0 };
        return data.get(10 + size + footer..).unwrap_or(&[]);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![
            0x47,
            (if pusi { 0x40 } else { 0 }) | ((pid >> 8) as u8 & 0x1F),
            pid as u8,
            0x10,
        ];
        p.extend_from_slice(payload);
        p.resize(PACKET, 0xFF);
        p
    }

    #[test]
    fn pulls_aac_out_of_ts() {
        // PAT: program 1 -> PMT pid 0x1000
        let pat = [
            0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xF0, 0x00, 0, 0, 0, 0,
        ];
        // PMT: one ADTS stream on pid 0x0101
        let pmt = [
            0x00, 0x02, 0xB0, 0x12, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00, 0x0F, 0xE1, 0x01, 0xF0, 0x00,
            0, 0, 0, 0,
        ];
        let mut pes = vec![0, 0, 1, 0xC0, 0, 0, 0x80, 0x80, 5, 1, 2, 3, 4, 5];
        pes.extend_from_slice(&[0xFF, 0xF1, 0xAA]);
        let mut seg = Vec::new();
        seg.extend(packet(0, true, &pat));
        seg.extend(packet(0x1000, true, &pmt));
        seg.extend(packet(0x0101, true, &pes));
        seg.extend(packet(0x0101, false, &[0xBB, 0xCC]));
        let (kind, es) = demux_audio(&seg).unwrap();
        assert_eq!(kind, AudioKind::Adts);
        assert_eq!(&es[..3], &[0xFF, 0xF1, 0xAA]);
        assert_eq!(&es[es.len() - (PACKET - 4)..][..2], &[0xBB, 0xCC]);
    }

    #[test]
    fn skips_id3() {
        let mut d = b"ID3\x04\x00\x00\x00\x00\x00\x02xx".to_vec();
        d.extend_from_slice(&[0xFF, 0xF1]);
        assert_eq!(skip_id3(&d), &[0xFF, 0xF1]);
    }
}
