//! ProPresenter 7 (`.pro`) lyric extraction.
//!
//! `.pro` files are Protobuf-encoded `rv.data.Presentation` messages whose
//! slide text elements store RTF. We walk only the wire fields needed for
//! song metadata, group/arrangement order, and slide RTF, then run the RTF
//! through [`super::rtf::rtf_to_plain_text`].

use std::collections::HashMap;

use super::js_text::trim;
use super::rtf::rtf_to_plain_text;

/// Lyrics and metadata extracted from a ProPresenter 7 `.pro` file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProPresenterSong {
    pub title: String,
    pub artist: String,
    pub copyright: Option<String>,
    pub ccli_number: Option<String>,
    /// `[Label]`-marked lyrics with blank lines separating ProPresenter slides.
    pub text: String,
}

/// One Protobuf field's value as it is on the wire.
pub enum WireValue<'a> {
    Varint(u64),
    Bytes(&'a [u8]),
    Double(f64),
    Float(f32),
}

/// Walks the fields of one Protobuf message.
pub struct ProtoReader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> ProtoReader<'a> {
    pub fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }

    fn read_varint(&mut self) -> Result<u64, String> {
        let mut value = 0u64;
        let mut shift = 0u32;
        loop {
            let byte = *self
                .buf
                .get(self.pos)
                .ok_or_else(|| "That ProPresenter file is truncated.".to_owned())?;
            self.pos += 1;
            value |= u64::from(byte & 0x7f) << shift;
            if byte & 0x80 == 0 {
                return Ok(value);
            }
            shift += 7;
            if shift >= 64 {
                return Err("That file is not a valid ProPresenter presentation.".into());
            }
        }
    }

    /// The next field's number and value; `None` at the end.
    pub fn read(&mut self) -> Result<Option<(u32, WireValue<'a>)>, String> {
        if self.pos >= self.buf.len() {
            return Ok(None);
        }
        let tag = self.read_varint()?;
        let field = u32::try_from(tag >> 3)
            .map_err(|_| "That file is not a valid ProPresenter presentation.".to_owned())?;
        if field == 0 {
            return Err("That file is not a valid ProPresenter presentation.".into());
        }
        let value = match tag & 0x7 {
            0 => WireValue::Varint(self.read_varint()?),
            1 => WireValue::Double(f64::from_le_bytes(self.fixed()?)),
            2 => {
                let len = usize::try_from(self.read_varint()?)
                    .map_err(|_| "That ProPresenter file is truncated.".to_owned())?;
                let end = self
                    .pos
                    .checked_add(len)
                    .filter(|&e| e <= self.buf.len())
                    .ok_or_else(|| "That ProPresenter file is truncated.".to_owned())?;
                let slice = &self.buf[self.pos..end];
                self.pos = end;
                WireValue::Bytes(slice)
            }
            5 => WireValue::Float(f32::from_le_bytes(self.fixed()?)),
            _ => return Err("That file is not a valid ProPresenter presentation.".into()),
        };
        Ok(Some((field, value)))
    }

    fn fixed<const N: usize>(&mut self) -> Result<[u8; N], String> {
        let bytes = self.buf[self.pos..]
            .first_chunk::<N>()
            .ok_or_else(|| "That ProPresenter file is truncated.".to_owned())?;
        self.pos += N;
        Ok(*bytes)
    }
}

fn read_uuid(bytes: &[u8]) -> Result<String, String> {
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        if field == 1
            && let WireValue::Bytes(s) = val
        {
            return Ok(String::from_utf8_lossy(s).into_owned());
        }
    }
    Ok(String::new())
}

#[derive(Default)]
struct CueGroup {
    uuid: String,
    name: String,
    cue_ids: Vec<String>,
}

fn read_cue_group(bytes: &[u8]) -> Result<CueGroup, String> {
    let mut out = CueGroup::default();
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        match (field, val) {
            (1, WireValue::Bytes(group)) => {
                let mut gr = ProtoReader::new(group);
                while let Some((gf, gv)) = gr.read()? {
                    match (gf, gv) {
                        (1, WireValue::Bytes(u)) => out.uuid = read_uuid(u)?,
                        (2, WireValue::Bytes(n)) => {
                            out.name = trim(&String::from_utf8_lossy(n)).to_owned();
                        }
                        _ => {}
                    }
                }
            }
            (2, WireValue::Bytes(u)) => {
                let id = read_uuid(u)?;
                if !id.is_empty() {
                    out.cue_ids.push(id);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn read_text_rtf(bytes: &[u8]) -> Result<Option<String>, String> {
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        if field == 5
            && let WireValue::Bytes(rtf) = val
        {
            let plain = rtf_to_plain_text(&String::from_utf8_lossy(rtf));
            let trimmed = trim(&plain);
            if !trimmed.is_empty() {
                return Ok(Some(trimmed.to_owned()));
            }
        }
    }
    Ok(None)
}

fn read_slide_texts(bytes: &[u8], out: &mut Vec<String>) -> Result<(), String> {
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        // Slide.elements (1) -> Slide.Element.element (1) -> Graphics.Element.text (13)
        if field == 1
            && let WireValue::Bytes(slide_el) = val
        {
            let mut er = ProtoReader::new(slide_el);
            while let Some((ef, ev)) = er.read()? {
                if ef == 1
                    && let WireValue::Bytes(gfx_el) = ev
                {
                    let mut gr = ProtoReader::new(gfx_el);
                    while let Some((gf, gv)) = gr.read()? {
                        if gf == 13
                            && let WireValue::Bytes(text_msg) = gv
                            && let Some(text) = read_text_rtf(text_msg)?
                        {
                            out.push(text);
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn read_cue(bytes: &[u8]) -> Result<(String, Option<String>), String> {
    let mut uuid = String::new();
    let mut texts = Vec::new();
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        match (field, val) {
            (1, WireValue::Bytes(u)) => uuid = read_uuid(u)?,
            // Cue.actions (10) -> Action.slide (23) -> SlideType.presentation (2) -> base_slide (1)
            (10, WireValue::Bytes(action)) => {
                let mut ar = ProtoReader::new(action);
                while let Some((af, av)) = ar.read()? {
                    if af == 23
                        && let WireValue::Bytes(slide_type) = av
                    {
                        let mut sr = ProtoReader::new(slide_type);
                        while let Some((sf, sv)) = sr.read()? {
                            if sf == 2
                                && let WireValue::Bytes(pres_slide) = sv
                            {
                                let mut pr = ProtoReader::new(pres_slide);
                                while let Some((pf, pv)) = pr.read()? {
                                    if pf == 1
                                        && let WireValue::Bytes(base_slide) = pv
                                    {
                                        read_slide_texts(base_slide, &mut texts)?;
                                    }
                                }
                            }
                        }
                    }
                }
            }
            _ => {}
        }
    }
    let slide = (!texts.is_empty()).then(|| texts.join("\n"));
    Ok((uuid, slide))
}

#[derive(Default)]
struct Ccli {
    author: String,
    copyright_year: u64,
    song_title: String,
    publisher: String,
    song_number: u64,
}

fn read_ccli(bytes: &[u8]) -> Result<Ccli, String> {
    let mut out = Ccli::default();
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        match (field, val) {
            (1, WireValue::Bytes(s)) => out.author = trim(&String::from_utf8_lossy(s)).to_owned(),
            (5, WireValue::Varint(y)) => out.copyright_year = y,
            (3, WireValue::Bytes(s)) => {
                out.song_title = trim(&String::from_utf8_lossy(s)).to_owned();
            }
            (4, WireValue::Bytes(s)) => {
                out.publisher = trim(&String::from_utf8_lossy(s)).to_owned();
            }
            (6, WireValue::Varint(n)) => out.song_number = n,
            _ => {}
        }
    }
    Ok(out)
}

#[derive(Default)]
struct Arrangement {
    uuid: String,
    group_ids: Vec<String>,
}

fn read_arrangement(bytes: &[u8]) -> Result<Arrangement, String> {
    let mut out = Arrangement::default();
    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        match (field, val) {
            (1, WireValue::Bytes(u)) => out.uuid = read_uuid(u)?,
            (3, WireValue::Bytes(u)) => {
                let id = read_uuid(u)?;
                if !id.is_empty() {
                    out.group_ids.push(id);
                }
            }
            _ => {}
        }
    }
    Ok(out)
}

fn sanitize_label(raw: &str) -> String {
    let cleaned: String = raw
        .chars()
        .filter(|&c| c != '[' && c != ']' && c != '\r' && c != '\n')
        .collect();
    let trimmed = trim(&cleaned);
    // Keep within `section_edit::bracket_label`'s 40 UTF-16 code unit limit.
    let mut units = 0;
    let mut out = String::new();
    for ch in trimmed.chars() {
        let w = ch.len_utf16();
        if units + w > 40 {
            break;
        }
        out.push(ch);
        units += w;
    }
    trim(&out).to_owned()
}

/// Extracts lyrics and metadata from a ProPresenter 7 `.pro` binary.
pub fn parse_propresenter(bytes: &[u8]) -> Result<ProPresenterSong, String> {
    if bytes.is_empty() {
        return Err("That ProPresenter file is empty.".into());
    }

    let mut pres_name = String::new();
    let mut cue_groups = Vec::new();
    let mut cues_in_order: Vec<(String, String)> = Vec::new();
    let mut ccli = Ccli::default();
    let mut arrangements = Vec::new();
    let mut selected_arrangement = String::new();

    let mut r = ProtoReader::new(bytes);
    while let Some((field, val)) = r.read()? {
        match (field, val) {
            (3, WireValue::Bytes(s)) => pres_name = trim(&String::from_utf8_lossy(s)).to_owned(),
            (12, WireValue::Bytes(g)) => cue_groups.push(read_cue_group(g)?),
            (13, WireValue::Bytes(c)) => {
                let (uuid, slide) = read_cue(c)?;
                if let Some(text) = slide {
                    cues_in_order.push((uuid, text));
                }
            }
            (14, WireValue::Bytes(c)) => ccli = read_ccli(c)?,
            (11, WireValue::Bytes(a)) => arrangements.push(read_arrangement(a)?),
            (10, WireValue::Bytes(u)) => selected_arrangement = read_uuid(u)?,
            _ => {}
        }
    }

    let order = arrangements
        .into_iter()
        .find(|a| !selected_arrangement.is_empty() && a.uuid == selected_arrangement)
        .map(|a| a.group_ids)
        .unwrap_or_default();
    build_song(SongParts {
        name: pres_name,
        groups: cue_groups
            .into_iter()
            .map(|g| (g.uuid, g.name, g.cue_ids))
            .collect(),
        order,
        cues: cues_in_order,
        author: ccli.author,
        copyright_year: ccli.copyright_year,
        song_title: ccli.song_title,
        publisher: ccli.publisher,
        song_number: ccli.song_number,
    })
}

/// A presentation's lyrics before they are put in order, from either the
/// `.pro` file or ProPresenter 22's database.
#[derive(Clone, Debug, Default)]
pub struct SongParts {
    pub name: String,
    /// Each group's id, name and cue ids.
    pub groups: Vec<(String, String, Vec<String>)>,
    /// Group ids of the chosen arrangement; empty plays every group once.
    pub order: Vec<String>,
    /// Each cue's id and words, for cues that have words.
    pub cues: Vec<(String, String)>,
    pub author: String,
    pub copyright_year: u64,
    pub song_title: String,
    pub publisher: String,
    pub song_number: u64,
}

/// Puts the slides in the arrangement's order under their section names.
pub fn build_song(parts: SongParts) -> Result<ProPresenterSong, String> {
    let cues_by_id: HashMap<&str, &str> = parts
        .cues
        .iter()
        .filter(|(id, _)| !id.is_empty())
        .map(|(id, words)| (id.as_str(), words.as_str()))
        .collect();
    let arranged: Vec<_> = parts
        .order
        .iter()
        .filter_map(|id| parts.groups.iter().find(|g| g.0 == *id))
        .collect();
    let ordered_groups = if arranged.is_empty() {
        parts.groups.iter().collect()
    } else {
        arranged
    };

    let mut sections: Vec<String> = Vec::new();
    let mut unnamed_count = 0usize;
    for group in ordered_groups {
        let slides: Vec<&str> = group
            .2
            .iter()
            .filter_map(|id| cues_by_id.get(id.as_str()).copied())
            .collect();
        if slides.is_empty() {
            continue;
        }
        let label = sanitize_label(&group.1);
        let label = if label.is_empty() {
            unnamed_count += 1;
            format!("Verse {unnamed_count}")
        } else {
            label
        };
        sections.push(format!("[{label}]\n{}", slides.join("\n\n")));
    }

    if sections.is_empty() && !parts.cues.is_empty() {
        let slides: Vec<&str> = parts.cues.iter().map(|(_, t)| t.as_str()).collect();
        sections.push(format!("[Verse 1]\n{}", slides.join("\n\n")));
    }

    if sections.is_empty() {
        return Err("That ProPresenter file has no readable lyrics.".into());
    }

    let title = if !parts.song_title.is_empty() {
        parts.song_title
    } else {
        parts.name
    };
    let copyright = match (parts.copyright_year > 0, !parts.publisher.is_empty()) {
        (true, true) => Some(format!("© {} {}", parts.copyright_year, parts.publisher)),
        (true, false) => Some(format!("© {}", parts.copyright_year)),
        (false, true) => Some(parts.publisher),
        (false, false) => None,
    };
    let ccli_number = (parts.song_number > 0).then(|| parts.song_number.to_string());

    Ok(ProPresenterSong {
        title,
        artist: parts.author,
        copyright,
        ccli_number,
        text: sections.join("\n\n"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn varint(mut v: u64, out: &mut Vec<u8>) {
        loop {
            let mut b = (v & 0x7f) as u8;
            v >>= 7;
            if v != 0 {
                b |= 0x80;
            }
            out.push(b);
            if v == 0 {
                break;
            }
        }
    }

    fn field_bytes(field: u32, payload: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        varint(((field as u64) << 3) | 2, &mut out);
        varint(payload.len() as u64, &mut out);
        out.extend_from_slice(payload);
        out
    }

    fn field_varint(field: u32, v: u64) -> Vec<u8> {
        let mut out = Vec::new();
        varint((field as u64) << 3, &mut out);
        varint(v, &mut out);
        out
    }

    fn uuid_msg(id: &str) -> Vec<u8> {
        field_bytes(1, id.as_bytes())
    }

    fn cue_msg(id: &str, rtf_slides: &[&str]) -> Vec<u8> {
        let mut base_slide = Vec::new();
        for rtf in rtf_slides {
            let text = field_bytes(5, rtf.as_bytes());
            let gfx_el = field_bytes(13, &text);
            let slide_el = field_bytes(1, &gfx_el);
            base_slide.extend(field_bytes(1, &slide_el));
        }
        let pres_slide = field_bytes(1, &base_slide);
        let slide_type = field_bytes(2, &pres_slide);
        let action = field_bytes(23, &slide_type);
        let mut cue = field_bytes(1, &uuid_msg(id));
        cue.extend(field_bytes(10, &action));
        cue
    }

    fn cue_group_msg(id: &str, name: &str, cue_ids: &[&str]) -> Vec<u8> {
        let mut group = field_bytes(1, &uuid_msg(id));
        if !name.is_empty() {
            group.extend(field_bytes(2, name.as_bytes()));
        }
        let mut out = field_bytes(1, &group);
        for cid in cue_ids {
            out.extend(field_bytes(2, &uuid_msg(cid)));
        }
        out
    }

    #[test]
    fn orders_slides_by_cue_groups_and_decodes_rtf() {
        // Matches Alpha_Omega-1.pro: cues stored in reverse order, cue_group puts slide 1 first.
        let mut pres = Vec::new();
        pres.extend(field_bytes(3, b" Alpha Omega-1"));
        pres.extend(field_bytes(
            12,
            &cue_group_msg("g1", "", &["c-first", "c-second"]),
        ));
        pres.extend(field_bytes(
            13,
            &cue_msg(
                "c-second",
                &[r"{\rtf1\ansi\ansicpg1252 Iwo ni mo f\'92iyin fun o Baba}"],
            ),
        ));
        pres.extend(field_bytes(
            13,
            &cue_msg("c-first", &[r"{\rtf1\ansi Alpha Omega}"]),
        ));
        pres.extend(field_bytes(14, &field_bytes(3, b"Alpha Omega")));

        let song = parse_propresenter(&pres).expect("parsed");
        assert_eq!(song.title, "Alpha Omega");
        assert_eq!(song.artist, "");
        assert_eq!(song.copyright, None);
        assert_eq!(song.ccli_number, None);
        assert_eq!(
            song.text,
            "[Verse 1]\nAlpha Omega\n\nIwo ni mo f\u{2019}iyin fun o Baba"
        );
    }

    #[test]
    fn follows_selected_arrangement_and_ccli_metadata() {
        let mut pres = Vec::new();
        pres.extend(field_bytes(3, b"Fallback Name"));
        pres.extend(field_bytes(12, &cue_group_msg("g-v1", "Verse 1", &["c1"])));
        pres.extend(field_bytes(12, &cue_group_msg("g-ch", "Chorus", &["c2"])));
        pres.extend(field_bytes(13, &cue_msg("c1", &[r"{\rtf1\ansi Line one}"])));
        pres.extend(field_bytes(
            13,
            &cue_msg("c2", &[r"{\rtf1\ansi Chorus line}"]),
        ));

        let mut ccli = Vec::new();
        ccli.extend(field_bytes(1, b"Sinach"));
        ccli.extend(field_varint(5, 2015));
        ccli.extend(field_bytes(3, b"Way Maker"));
        ccli.extend(field_bytes(4, b"Integrity Music"));
        ccli.extend(field_varint(6, 7115744));
        pres.extend(field_bytes(14, &ccli));

        let mut arr = field_bytes(1, &uuid_msg("arr-1"));
        arr.extend(field_bytes(3, &uuid_msg("g-ch")));
        arr.extend(field_bytes(3, &uuid_msg("g-v1")));
        arr.extend(field_bytes(3, &uuid_msg("g-ch")));
        pres.extend(field_bytes(11, &arr));
        pres.extend(field_bytes(10, &uuid_msg("arr-1")));

        let song = parse_propresenter(&pres).expect("parsed");
        assert_eq!(song.title, "Way Maker");
        assert_eq!(song.artist, "Sinach");
        assert_eq!(song.copyright.as_deref(), Some("© 2015 Integrity Music"));
        assert_eq!(song.ccli_number.as_deref(), Some("7115744"));
        assert_eq!(
            song.text,
            "[Chorus]\nChorus line\n\n[Verse 1]\nLine one\n\n[Chorus]\nChorus line"
        );
    }

    #[test]
    fn rejects_empty_or_corrupt_files() {
        assert!(parse_propresenter(b"").is_err());
        assert!(parse_propresenter(&[0x00]).is_err());
        assert!(parse_propresenter(&[0x0a, 0xff, 0x01]).is_err());
        assert!(parse_propresenter(&field_bytes(3, b"No Slides")).is_err());
    }
}
