//! Borrow the decoder parameter sets shared by RTSP and WebRTC senders.

/// Child boxes of a sample entry whose own fields take `skip` bytes after
/// its 8-byte header: the contents of the first box named `name`.
pub fn child_box<'a>(entry: &'a [u8], skip: usize, name: &[u8; 4]) -> Option<&'a [u8]> {
    let mut rest = entry.get(8 + skip..)?;
    loop {
        let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        if size < 8 {
            return None;
        }
        let body = rest.get(8..size)?;
        if rest.get(4..8)? == name {
            return Some(body);
        }
        rest = &rest[size..];
    }
}

fn read_sets<'a>(data: &mut &'a [u8], count: u16, out: &mut Vec<&'a [u8]>) -> Option<()> {
    for _ in 0..count {
        let len = usize::from(u16::from_be_bytes(data.get(..2)?.try_into().ok()?));
        out.push(data.get(2..2 + len)?);
        *data = &data[2 + len..];
    }
    Some(())
}

/// SPS and PPS from an AVC visual sample entry.
pub fn avc(entry: &[u8]) -> Option<Vec<&[u8]>> {
    let config = child_box(entry, 78, b"avcC")?;
    let mut data = config.get(6..)?;
    let mut sets = Vec::new();
    read_sets(&mut data, u16::from(config[5] & 31), &mut sets)?;
    let (&count, mut data) = data.split_first()?;
    read_sets(&mut data, u16::from(count), &mut sets)?;
    Some(sets)
}

/// VPS, SPS and PPS from an hvcC record, sorted by NAL type. The caller
/// decides which profile, level and set combinations its transport permits.
pub fn hevc(config: &[u8]) -> Option<Vec<&[u8]>> {
    let mut data = config.get(23..)?;
    let mut sets = Vec::new();
    for _ in 0..config[22] {
        let count = u16::from_be_bytes(data.get(1..3)?.try_into().ok()?);
        data = &data[3..];
        read_sets(&mut data, count, &mut sets)?;
    }
    sets.retain(|s| {
        s.first()
            .is_some_and(|b| (32..=34).contains(&((b >> 1) & 63)))
    });
    sets.sort_by_key(|s| (s[0] >> 1) & 63);
    Some(sets)
}
