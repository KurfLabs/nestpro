//! TL283–285. Re-encode the validated XML events, assigning labels and
//! text streams afresh. Keep the two source length conventions separate.
use super::super::{FIRST_LABEL_TOKEN, OWN_STREAM_ABOVE, PACKED_MARK};
use super::{LIMIT, Result};
use std::collections::HashMap;

const LARGE: &str = "Packed document is too large for a storage check.";
const RECORD: &str = "Unsupported document structure in the storage check.";

// Both integer encodings start with a length prefix. The flagged
// representation reserves the next bit in every length class.
fn put(out: &mut Vec<u8>, v: usize, flag: Option<bool>) -> Result<()> {
    let bits = usize::from(flag.is_some());
    let (width, top, prefix) = if v < 1 << (7 - bits) {
        (1, 7, 0)
    } else if v < 1 << (14 - bits) {
        (2, 14, 0x8000)
    } else if v < 1 << (30 - bits) {
        (4, 30, 0xc000_0000)
    } else {
        return Err(LARGE.into());
    };
    let word = prefix | (v as u32) | (u32::from(flag == Some(true)) << (top - 1));
    out.extend_from_slice(&word.to_be_bytes()[4 - width..]);
    Ok(())
}
fn value(out: &mut Vec<u8>, data: &[u8]) -> Result<()> {
    put(out, data.len(), None)?;
    out.extend_from_slice(data);
    Ok(())
}
fn zlib(out: &mut Vec<u8>, src: &[u8]) {
    out.extend_from_slice(&[0x78, 0xda]);
    out.extend(zlib_bitexact_rs::deflate_raw(src));
    // Adler-32. Reduce before either accumulator can overflow.
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in src.chunks(5552) {
        for &byte in chunk {
            a += u32::from(byte);
            b += a;
        }
        a %= 65521;
        b %= 65521;
    }
    out.extend_from_slice(&((b << 16) | a).to_be_bytes());
}

struct Label {
    name: Vec<u8>,
    attr: bool,
    column: Option<usize>,
}
struct Open {
    label: usize,
    children: bool,
}

pub(in crate::engine::bpf) struct Packed {
    cam: bool,
    maps: [HashMap<Vec<u8>, usize>; 2],
    labels: Vec<Label>,
    stack: Vec<Open>,
    tokens: Vec<u8>,
    columns: Vec<Vec<u8>>,
    source_len: usize,
    pub(super) last_empty: bool,
    total: usize,
}

impl Packed {
    pub(super) fn new(cam: bool) -> Self {
        Self {
            cam,
            labels: [false, true].map(|attr| Label { name: b"#".to_vec(), attr, column: None }).into(),
            columns: vec![Vec::new()],
            maps: Default::default(),
            stack: Vec::new(),
            tokens: Vec::new(),
            source_len: 0,
            last_empty: false,
            total: 0,
        }
    }

    pub(in crate::engine::bpf) fn layout(&mut self, c: u32, b: u32, size: u32, last: bool) -> Result<()> {
        match (c, b, size) {
            (1, 1, _) => Ok(()),
            (2, 1, 0) if self.cam && last => {
                self.last_empty = true;
                Ok(())
            }
            _ => Err(RECORD.into()),
        }
    }

    pub(in crate::engine::bpf) fn open(&mut self, name: &[u8], attr: bool) -> Result<()> {
        if self.stack.len() >= 256 || self.source_len > LIMIT || self.tokens.len() > LIMIT || name.len() > 1024 {
            return Err(LARGE.into());
        }
        let map = &mut self.maps[usize::from(attr)];
        let index = if let Some(&id) = map.get(name) {
            id
        } else {
            let id = self.labels.len();
            if id >= 4096 {
                return Err(LARGE.into());
            }
            map.insert(name.to_vec(), id);
            self.labels.push(Label { name: name.to_vec(), attr, column: None });
            id
        };
        put(&mut self.tokens, index + FIRST_LABEL_TOKEN as usize, Some(false))?;
        if attr {
            self.source_len += name.len() + 4;
        } else {
            if let Some(p) = self.stack.last_mut() {
                p.children = true;
            }
            if self.cam {
                // Two tag names, paired delimiters, CRLF and a two-byte
                // allowance for either the value or the child lines.
                self.source_len += 2 * name.len() + 9;
            } else {
                let depth = self.stack.len();
                self.source_len += 2 * name.len() + 7 + 2 * depth;
                if matches!(name, b"AngIn" | b"AngOut") {
                    self.source_len += 1;
                }
                let second = self.stack.last().is_some_and(|v| self.labels[v.label].name == b"Trim2");
                if name == b"CommonCut" || (name == b"Values" && second) {
                    self.source_len -= 1;
                }
            }
        }
        self.stack.push(Open { label: index, children: false });
        Ok(())
    }

    pub(in crate::engine::bpf) fn text(&mut self, bytes: &[u8], markup: bool) -> Result<()> {
        self.total = self.total.checked_add(bytes.len()).filter(|&n| n <= LIMIT).ok_or(LARGE)?;
        self.source_len += bytes.len();
        if markup {
            if !self.cam {
                self.source_len += 1;
            }
            put(&mut self.tokens, 4, Some(false))?;
            value(&mut self.columns[0], bytes)
        } else {
            let index = self.stack.last().ok_or(RECORD)?.label;
            let column = *self.labels[index].column.get_or_insert_with(|| {
                self.columns.push(Vec::new());
                self.columns.len() - 1
            });
            put(&mut self.tokens, column, Some(true))?;
            value(&mut self.columns[column], bytes)
        }
    }

    pub(in crate::engine::bpf) fn end(&mut self) -> Result<()> {
        let e = self.stack.pop().ok_or(RECORD)?;
        if !self.cam && !e.children && !self.labels[e.label].attr {
            // A single inline value replaces one line break and its
            // indentation, and gains two spaces.
            self.source_len += 1;
            self.source_len -= self.stack.len();
        }
        put(&mut self.tokens, 0, Some(false))
    }

    pub(super) fn finish(mut self) -> Result<(Vec<u8>, usize, usize)> {
        if self.cam {
            self.source_len = self.source_len.checked_sub(2).ok_or(RECORD)?;
        }
        if self.last_empty {
            self.columns.push(Vec::new());
        }
        let total = self.tokens.len() + self.columns.iter().map(Vec::len).sum::<usize>();
        if !self.stack.is_empty() || self.source_len == 0 || self.source_len > LIMIT || total > LIMIT {
            return Err(LARGE.into());
        }
        let mut first = Vec::new();
        put(&mut first, PACKED_MARK as usize, Some(true))?;
        for v in [2, 0, 0, total, self.columns.len(), 0, 3, self.tokens.len(), 0, self.columns[0].len()] {
            put(&mut first, v, None)?;
        }
        for (i, col) in self.columns.iter().enumerate().skip(1) {
            let tag = if self.last_empty && i + 1 == self.columns.len() { 2 } else { 1 };
            for v in [tag, 1, col.len()] {
                put(&mut first, v, None)?;
            }
        }
        put(&mut first, self.labels.len(), None)?;
        for label in self.labels {
            put(&mut first, label.name.len(), Some(label.attr))?;
            first.extend_from_slice(&label.name);
        }
        put(&mut first, 0, None)?;
        let mut separate = Vec::new();
        for part in std::iter::once(&self.tokens).chain(&self.columns) {
            if part.len() > OWN_STREAM_ABOVE {
                separate.push(part);
            } else {
                first.extend_from_slice(part);
            }
        }
        let mut bytes = Vec::new();
        zlib(&mut bytes, &first);
        for part in &separate {
            zlib(&mut bytes, part);
        }
        Ok((bytes, self.source_len, 1 + separate.len()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::bpf::{Ints, parse_packed, unpack_xml};
    #[test]
    fn both_integer_kinds_change_width_and_refuse_overflow() {
        for flag in [None, Some(false), Some(true)] {
            let bits = usize::from(flag.is_some());
            for top in [7, 14, 30] {
                let boundary = 1usize << (top - bits);
                for v in [0, boundary - 1, boundary, boundary + 1, usize::MAX] {
                    let mut out = vec![];
                    let written = put(&mut out, v, flag);
                    if v >= 1usize << (30 - bits) {
                        assert!(written.is_err() && out.is_empty());
                        continue;
                    }
                    written.unwrap();
                    let width = if v < 1usize << (7 - bits) {
                        1
                    } else if v < 1usize << (14 - bits) {
                        2
                    } else {
                        4
                    };
                    assert_eq!(out.len(), width);
                    let mut read = Ints::new(&out);
                    match flag {
                        None => assert_eq!(read.uint().unwrap(), v as u32),
                        Some(b) => assert_eq!(read.flagged().unwrap(), (b, v as u32)),
                    }
                    assert!(read.done());
                }
            }
        }
    }
    #[test]
    fn cam_attributes_and_optional_empty_group_are_lossless() {
        let mut b = Packed::new(true);
        b.layout(2, 1, 0, true).unwrap();
        b.open(b"A", false).unwrap();
        b.open(b"n", true).unwrap();
        b.text(b"i", false).unwrap();
        b.end().unwrap();
        b.text(b"abc", false).unwrap();
        b.end().unwrap();
        let (bytes, original, streams) = b.finish().unwrap();
        assert_eq!((original, streams), (br#"<A n="i"> abc </A>"#.len(), 1));
        let mut next = Packed::new(true);
        assert_eq!(parse_packed(&bytes, Some(&mut next)).unwrap(), b"<A n=\"i\">abc</A>\r\n");
        assert!(next.last_empty);
        assert_eq!(next.finish().unwrap(), (bytes, original, streams));
        for (cam, kind, mode, n, last) in [
            (false, 2, 1, 0, true),
            (true, 2, 1, 0, false),
            (true, 2, 1, 1, true),
            (true, 3, 1, 0, true),
            (true, 1, 2, 1, true),
        ] {
            assert!(Packed::new(cam).layout(kind, mode, n, last).is_err());
        }
    }
    #[test]
    fn length_prefix_counts_in_the_split_and_checksums_span_many_chunks() {
        for size in [1997, 1998, 1999, 2000, 5552, 65536] {
            let name = "LongName".repeat(11);
            let text = "y".repeat(size);
            let mut b = Packed::new(true);
            b.open(name.as_bytes(), false).unwrap();
            b.text(text.as_bytes(), false).unwrap();
            b.end().unwrap();
            let (mut bytes, _, n) = b.finish().unwrap();
            assert_eq!(n, if size > 1998 { 2 } else { 1 });
            assert_eq!(unpack_xml(&bytes).unwrap(), format!("<{name}>{text}</{name}>\r\n").as_bytes());
            *bytes.last_mut().unwrap() ^= 1;
            assert!(unpack_xml(&bytes).is_err());
        }
    }
}
