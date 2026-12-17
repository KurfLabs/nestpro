//! Reading BLM's tube part file (`.bpf`, FEATURES TUB-14): the container the
//! maker's tube CAD/CAM keeps a part in, so the app can take the CAM data
//! (block `0.1.0.0`, the part as XML) and the other blocks out of it.
//!
//! The container is a little-endian block archive (TL20, TL22–TL25, TL27):
//! * a 54-byte file header: the `.bpf` mark (`E7 3E`), a copyright text, the
//!   number of block entries and the sizes of the tables that follow;
//! * chunks of block entries (each entry: the block's id `machine.code.sub.prog`,
//!   a flags byte whose bit 0 marks it live, and where the block starts), each
//!   chunk ending in a pointer to the next one (0 on the last);
//! * the blocks: a header (a check byte = XOR of the stored bytes, the kind,
//!   the level, the stored and original sizes), then the stored bytes.
//!
//! Block kinds: 0 stored as is (level 1 means scrambled; this reader refuses
//! those, the shop's files are never locked), 1 packed XML over zlib, 2 packed
//! XML over bzip2 (refused), 3 gzip.
//!
//! Packed XML keeps an XML document as separate streams: the tree's shape as
//! tokens, and the text grouped into containers by element or attribute name.
//! Whitespace between tags is not kept, so [`unpack_xml`] lays the text out
//! again: one element per line, indented one space a level, CRLF line ends,
//! `<name/>` for an empty element.
//!
//! The files are untrusted input: every size is checked against the file,
//! decoded data is capped at 256 MB, and a bad file is an `Err` that says
//! what is wrong, never a panic.

use miniz_oxide::inflate::core::{decompress, inflate_flags, DecompressorOxide};
use miniz_oxide::inflate::TINFLStatus;
use std::collections::HashSet;

/// The block that holds the CAM data (the part as XML).
pub const CAM_BLOCK: &str = "0.1.0.0";

/// The most any one block may decode to, and the most a packed-XML block's
/// streams and its XML text may come to.
pub const MAX_DECODED: usize = 256 << 20;

pub(super) mod repack;

pub(super) fn digest(data: &[u8]) -> String {
    <sha2::Sha256 as sha2::Digest>::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

const MARK: [u8; 2] = [0xE7, 0x3E];
const FILE_HEADER: usize = 0x36;
const ENTRY_BYTES: usize = 20;
const BLOCK_HEADER_BYTES: usize = 16;

/// One decoded block.
// Tests only: the app reads single blocks with `block`, whose size is
// capped; a whole-file read has no total cap.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// `machine.code.sub.prog`, e.g. `0.1.0.0`.
    pub id: String,
    /// 0 stored as is, 1 packed XML (zlib), 2 packed XML (bzip2), 3 gzip.
    pub kind: u16,
    /// Compression level for gzip; for kind 0, 1 means scrambled.
    pub level: u16,
    /// The decoded payload. A packed-XML block comes back as XML text.
    pub data: Vec<u8>,
}

/// One entry of the file's block list, live or erased, without decoding it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    /// False for an erased block (left in the file until it is compacted).
    pub live: bool,
    pub kind: u16,
    pub level: u16,
    /// Bytes stored in the file.
    pub stored: u32,
    /// The size the writer recorded before packing (for packed XML, the size
    /// of its own text layout, which this reader does not reproduce).
    pub original: u32,
    check: u8,
    payload_at: usize,
}

fn damaged(what: &str) -> String {
    format!("the .bpf file is damaged: {what}")
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    let s = b.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub(crate) fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    let s = b.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

/// The file's block list in file order, live and erased, without decoding
/// any block.
pub fn entries(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    if bytes.len() < FILE_HEADER {
        return Err("not a BLM tube part file (.bpf): too short for its header".into());
    }
    if bytes[..2] != MARK {
        return Err("not a BLM tube part file (.bpf): it does not start with the .bpf mark".into());
    }
    let field = |at: usize| u16_at(bytes, at).unwrap_or(0) as usize;
    let count = field(0x26);
    let (header, per, entry_size, block_header) = (field(0x2C), field(0x2E), field(0x30), field(0x32));
    if header < FILE_HEADER || per == 0 || entry_size < ENTRY_BYTES || block_header < BLOCK_HEADER_BYTES {
        return Err(damaged("its header gives impossible table sizes"));
    }
    let mut out = Vec::with_capacity(count.min(1024));
    let mut chunk = header;
    let mut chunks_seen = HashSet::new();
    while out.len() < count {
        if !chunks_seen.insert(chunk) {
            return Err(damaged("its block list runs in a loop"));
        }
        for k in 0..per {
            if out.len() >= count {
                break;
            }
            let at = k
                .checked_mul(entry_size)
                .and_then(|o| o.checked_add(chunk))
                .ok_or_else(|| damaged("its block list runs past the end"))?;
            out.push(read_entry(bytes, at, block_header)?);
        }
        if out.len() >= count {
            break;
        }
        let next_at = per
            .checked_mul(entry_size)
            .and_then(|o| o.checked_add(chunk))
            .ok_or_else(|| damaged("its block list runs past the end"))?;
        let next = u32_at(bytes, next_at).ok_or_else(|| damaged("its block list runs past the end"))?;
        if next == 0 {
            return Err(damaged("its block list ends before the declared count"));
        }
        chunk = next as usize;
    }
    Ok(out)
}

fn read_entry(bytes: &[u8], at: usize, block_header: usize) -> Result<Entry, String> {
    let end = at.checked_add(ENTRY_BYTES).ok_or_else(|| damaged("its block list runs past the end"))?;
    let e = bytes.get(at..end).ok_or_else(|| damaged("its block list runs past the end"))?;
    let num16 = |o: usize| u16::from_le_bytes([e[o], e[o + 1]]);
    let machine = u32::from_le_bytes([e[0], e[1], e[2], e[3]]);
    let id = format!("{machine}.{}.{}.{}", num16(4), num16(6), num16(8));
    let live = e[12] & 1 == 1;
    let offset = u32::from_le_bytes([e[16], e[17], e[18], e[19]]) as usize;
    let past = || damaged(&format!("block {id} lies past the end of the file"));
    let head = offset
        .checked_add(block_header)
        .and_then(|end| bytes.get(offset..end))
        .ok_or_else(past)?;
    let kind = u16::from_le_bytes([head[2], head[3]]);
    let level = u16::from_le_bytes([head[4], head[5]]);
    let stored = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
    let original = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
    let payload_at = offset + block_header;
    if payload_at.checked_add(stored as usize).is_none_or(|end| end > bytes.len()) {
        return Err(damaged(&format!("block {id} runs past the end of the file")));
    }
    Ok(Entry { id, live, kind, level, stored, original, check: head[0], payload_at })
}

/// TL198. A compact 3.1.6 reference has one directory and contiguous
/// records. This extra check is deliberately separate from normal reading
/// of other releases, multi-directory files and edited parts.
pub(super) fn compact(bytes: &[u8]) -> Result<Vec<Entry>, String> {
    let list = entries(bytes)?;
    let sizes = [FILE_HEADER, 16, ENTRY_BYTES, 52, 4];
    if bytes[34..37] != [3, 1, 6]
        || list.len() > 16
        || list.is_empty()
        || u16_at(bytes, 40) != Some(0)
        || bytes[43] != 0
        || sizes.iter().enumerate().any(|(i, n)| u16_at(bytes, 44 + 2 * i) != Some(*n as u16))
        || u32_at(bytes, FILE_HEADER + 16 * ENTRY_BYTES) != Some(0)
    {
        return Err("Use a compact 3.1.6 reference with one directory and no erased blocks.".into());
    }
    let mut next = FILE_HEADER + 16 * ENTRY_BYTES + 4;
    let mut total = 0;
    for (i, e) in list.iter().enumerate() {
        if bytes.get(FILE_HEADER + i * ENTRY_BYTES + 12) != Some(&3) || e.payload_at != next + 52 {
            return Err(format!("Block {} has different flags or is out of place.", e.id));
        }
        let end = e.payload_at + e.stored as usize;
        let data = &bytes[e.payload_at..end];
        if bytes.get(end..).is_none_or(|rest| !rest.starts_with(&[255, 255, 0, 0])) {
            return Err(format!("Block {} has a missing or changed trailer.", e.id));
        }
        if data.iter().fold(0u8, |x, b| x ^ b) != e.check {
            return Err(format!("Block {} fails its check byte.", e.id));
        }
        // All payloads are decoded and checked separately. The compact
        // references use one gzip member per compressed block.
        let size_ok = match e.kind {
            0 => e.original == e.stored,
            1 => e.original > 0,
            3 => {
                let raw = gzip_payload(data, true).map_err(|why|format!("Block {}. {why}",e.id))?;
                raw.len() == e.original as usize
            },
            _ => false,
        };
        if !size_ok {
            return Err(format!("Check the saved size or encoding of block {}.", e.id));
        }
        total ^= e.check;
        next = end + 4;
    }
    if next != bytes.len() {
        return Err("There are unlisted bytes after the final part block.".into());
    }
    if bytes[42] != total {
        return Err(damaged("the file check byte disagrees with its blocks"));
    }
    Ok(list)
}

/// Every live block, decoded, in file order. Packed-XML blocks (kind 1) come
/// back as XML text bytes. Fails on the first block it cannot decode (e.g. a
/// locked one); [`entries`] and [`block`] read around such a block.
#[cfg(test)]
pub fn blocks(bytes: &[u8]) -> Result<Vec<Block>, String> {
    entries(bytes)?
        .into_iter()
        .filter(|e| e.live)
        .map(|e| {
            let data = decode(bytes, &e)?;
            Ok(Block { id: e.id, kind: e.kind, level: e.level, data })
        })
        .collect()
}

/// One block's decoded payload by id (the first live block with that id).
pub fn block(bytes: &[u8], id: &str) -> Result<Vec<u8>, String> {
    let e = entries(bytes)?
        .into_iter()
        .find(|e| e.live && e.id == id)
        .ok_or_else(|| format!("block {id} is not in this .bpf file"))?;
    decode(bytes, &e)
}

/// Block 0.1.0.0 (the CAM data) as XML text.
pub fn cam_xml(bytes: &[u8]) -> Result<String, String> {
    block(bytes, CAM_BLOCK).map(|data| xml_text(&data))
}

fn decode(bytes: &[u8], e: &Entry) -> Result<Vec<u8>, String> {
    let id = &e.id;
    let stored = bytes
        .get(e.payload_at..e.payload_at + e.stored as usize)
        .ok_or_else(|| damaged(&format!("block {id} runs past the end of the file")))?;
    if stored.iter().fold(0u8, |x, b| x ^ b) != e.check {
        return Err(damaged(&format!("block {id} fails its check byte")));
    }
    match e.kind {
        0 if e.level == 1 => Err(format!(
            "block {id} is locked (scrambled); this reader opens unlocked files only"
        )),
        0 if stored.len() > MAX_DECODED => Err(format!("block {id} is larger than 256 MB")),
        0 => Ok(stored.to_vec()),
        1 if stored.starts_with(b"BZh") => Err(format!(
            "block {id} is packed XML over bzip2, which this reader does not open"
        )),
        1 => unpack_xml(stored).map_err(|m| format!("block {id}: {m}")),
        2 => Err(format!("block {id} is packed XML over bzip2, which this reader does not open")),
        3 => gunzip(stored).map_err(|m| format!("block {id}: {m}")),
        k => Err(format!("block {id} is of kind {k}, which this reader does not open")),
    }
}

/// Text of a decoded block: ISO-8859-1 when its XML declaration says so,
/// otherwise UTF-8 when the bytes are valid UTF-8, else ISO-8859-1.
pub fn xml_text(data: &[u8]) -> String {
    let declared_latin1 = data.starts_with(b"<?xml")
        && data
            .iter()
            .take(200)
            .position(|&b| b == b'>')
            .map(|end| String::from_utf8_lossy(&data[..end]).to_ascii_lowercase())
            .is_some_and(|decl| {
                ["iso-8859-1", "iso_8859-1", "latin1", "latin-1"].iter().any(|n| decl.contains(n))
            });
    if !declared_latin1 {
        if let Ok(s) = std::str::from_utf8(data) {
            return s.to_string();
        }
    }
    data.iter().map(|&b| b as char).collect()
}

// ------------------------------------------------------------ decompression

/// Inflates one zlib (or raw deflate) stream from the start of `input`.
/// Returns the data and how many input bytes the stream took, so streams
/// written back to back can be walked.
pub(super) fn inflate(input: &[u8], zlib: bool, limit: usize) -> Result<(Vec<u8>, usize), String> {
    let flags = inflate_flags::TINFL_FLAG_USING_NON_WRAPPING_OUTPUT_BUF
        | if zlib {
            inflate_flags::TINFL_FLAG_PARSE_ZLIB_HEADER | inflate_flags::TINFL_FLAG_COMPUTE_ADLER32
        } else {
            0
        };
    let mut state = Box::<DecompressorOxide>::default();
    let mut out = vec![0u8; input.len().saturating_mul(4).max(1024).min(limit)];
    let (mut in_pos, mut out_pos) = (0usize, 0usize);
    loop {
        let rest = input.get(in_pos..).unwrap_or(&[]);
        let (status, used, wrote) = decompress(&mut state, rest, &mut out, out_pos, flags);
        in_pos = in_pos.saturating_add(used);
        out_pos = out_pos.saturating_add(wrote);
        match status {
            TINFLStatus::Done => {
                out.truncate(out_pos);
                // Give the size guess back: many small streams must not
                // each keep one.
                out.shrink_to_fit();
                return Ok((out, in_pos.min(input.len())));
            }
            TINFLStatus::HasMoreOutput => {
                if out.len() >= limit {
                    return Err("it decodes to more than 256 MB".into());
                }
                let grown = out.len().saturating_mul(2).max(1024).min(limit);
                out.resize(grown, 0);
            }
            TINFLStatus::NeedsMoreInput | TINFLStatus::FailedCannotMakeProgress => {
                return Err("its compressed data ends early".into());
            }
            TINFLStatus::Adler32Mismatch => {
                return Err("its compressed data fails its checksum".into());
            }
            _ => return Err("its compressed data is damaged".into()),
        }
    }
}

/// A gzip payload (one member or several back to back).
fn gunzip(d: &[u8]) -> Result<Vec<u8>, String> {
    gzip_payload(d, false)
}

fn gzip_payload(mut d: &[u8], single: bool) -> Result<Vec<u8>, String> {
    if d.is_empty() {
        return Err("empty gzip data".into());
    }
    let short = || "its gzip data ends early".to_string();
    let mut out = Vec::new();
    while !d.is_empty() {
        if d.len() < 10 || d[0] != 0x1F || d[1] != 0x8B {
            return Err("it is not gzip data".into());
        }
        if d[2] != 8 {
            return Err("its gzip data is not deflate".into());
        }
        let flags = d[3];
        if flags & 0xe0 != 0 {
            return Err("its gzip header has reserved flags".into());
        }
        let mut p = 10usize;
        if flags & 0x04 != 0 {
            let extra = u16_at(d, p).ok_or_else(short)? as usize;
            p += 2 + extra;
        }
        for bit in [0x08u8, 0x10] {
            if flags & bit != 0 {
                let rest = d.get(p..).ok_or_else(short)?;
                p += rest.iter().position(|&b| b == 0).ok_or_else(short)? + 1;
            }
        }
        if flags & 0x02 != 0 {
            let stored = u16_at(d, p).ok_or_else(short)?;
            if stored != crc32fast::hash(&d[..p]) as u16 {
                return Err("its gzip header fails its checksum".into());
            }
            p += 2;
        }
        let body = d.get(p..).ok_or_else(short)?;
        let (plain, used) = inflate(body, false, MAX_DECODED - out.len())?;
        let after = body.get(used..).ok_or_else(short)?;
        let crc = u32_at(after, 0).ok_or_else(short)?;
        let size = u32_at(after, 4).ok_or_else(short)?;
        if crc32fast::hash(&plain) != crc || plain.len() as u32 != size {
            return Err("its gzip data fails its checksum".into());
        }
        out.extend_from_slice(&plain);
        d = &after[8..];
        if single && !d.is_empty() {
            return Err("expected one gzip member with no extra bytes".into());
        }
        while let [0, rest @ ..] = d {
            d = rest;
        }
    }
    Ok(out)
}

// ------------------------------------------------------------ packed XML

const PACKED_MARK: u32 = 0x05E3_D29E;
/// Parts (the token stream, the text containers) bigger than this get a zlib
/// stream of their own after the header stream; smaller ones sit in it.
const OWN_STREAM_ABOVE: usize = 2000;
/// Token values below this are not labels.
const FIRST_LABEL_TOKEN: u32 = 5;

/// Reads the packed format's two big-endian integer forms, where the top bits
/// of the first byte give the length: plain (7, 14 or 30 bits) and flagged
/// (one flag bit, then 6, 13 or 29 bits).
struct Ints<'a> {
    d: &'a [u8],
    p: usize,
}

impl<'a> Ints<'a> {
    fn new(d: &'a [u8]) -> Self {
        Ints { d, p: 0 }
    }
    fn done(&self) -> bool {
        self.p >= self.d.len()
    }
    fn byte(&mut self) -> Result<u32, String> {
        let b = *self.d.get(self.p).ok_or("packed XML ends early")?;
        self.p += 1;
        Ok(b as u32)
    }
    fn uint(&mut self) -> Result<u32, String> {
        let b = self.byte()?;
        Ok(match b {
            0..=0x7F => b,
            0x80..=0xBF => (b & 0x3F) << 8 | self.byte()?,
            _ => (b & 0x3F) << 24 | self.byte()? << 16 | self.byte()? << 8 | self.byte()?,
        })
    }
    fn flagged(&mut self) -> Result<(bool, u32), String> {
        let b = self.byte()?;
        Ok(match b {
            0..=0x7F => (b & 0x40 != 0, b & 0x3F),
            0x80..=0xBF => (b & 0x20 != 0, (b & 0x1F) << 8 | self.byte()?),
            _ => (b & 0x20 != 0, (b & 0x1F) << 24 | self.byte()? << 16 | self.byte()? << 8 | self.byte()?),
        })
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        let s = self.p.checked_add(n).and_then(|end| self.d.get(self.p..end)).ok_or("packed XML ends early")?;
        self.p += n;
        Ok(s)
    }
}

fn expect(got: u32, want: u32, what: &str) -> Result<(), String> {
    if got == want {
        Ok(())
    } else {
        Err(format!("packed XML has {got} for {what} where {want} was expected"))
    }
}

/// A packed-XML payload back to XML text (bytes as stored: the file's own
/// encoding, see [`xml_text`]).
pub fn unpack_xml(payload: &[u8]) -> Result<Vec<u8>, String> {
    parse_packed(payload, None)
}

fn parse_packed(payload: &[u8], mut rebuild: Option<&mut repack::Packed>) -> Result<Vec<u8>, String> {
    let streams = zlib_streams(payload)?;
    let head = &streams[0];
    let mut h = Ints::new(head);
    let (_, mark) = h.flagged()?;
    if mark != PACKED_MARK {
        return Err("it is not packed XML (no packed-XML mark)".into());
    }
    for want in [2, 0, 0] {
        expect(h.uint()?, want, "a fixed header field")?;
    }
    let total = h.uint()? as u64;
    let containers = h.uint()? as usize;
    if containers == 0 {
        return Err("packed XML has no text containers".into());
    }
    for want in [0, 3] {
        expect(h.uint()?, want, "a fixed header field")?;
    }
    let structure_size = h.uint()? as usize;
    expect(h.uint()?, 0, "a fixed header field")?;
    let mut sizes = vec![h.uint()? as usize];
    for index in 1..containers {
        let (kind, count, size) = (h.uint()?, h.uint()?, h.uint()?);
        if let Some(r) = rebuild.as_deref_mut() {
            r.layout(kind, count, size, index + 1 == containers)?;
        }
        sizes.push(size as usize);
    }
    let sum = sizes.iter().fold(structure_size as u64, |s, &n| s + n as u64);
    if sum != total {
        return Err(format!("packed XML parts add up to {sum} bytes, its header says {total}"));
    }
    let n_labels = h.uint()? as usize;
    let mut labels = Vec::with_capacity(n_labels.min(head.len()));
    for _ in 0..n_labels {
        let (attribute, len) = h.flagged()?;
        labels.push(Label { name: h.bytes(len as usize)?, attribute });
    }
    expect(h.uint()?, 0, "the field after the names")?;
    let mut parts: Vec<&[u8]> = Vec::with_capacity(sizes.len() + 1);
    let mut next_stream = 1;
    for size in std::iter::once(structure_size).chain(sizes) {
        if size > OWN_STREAM_ABOVE {
            let s = streams
                .get(next_stream)
                .filter(|s| s.len() == size)
                .ok_or_else(|| format!("packed XML has no stream of {size} bytes where one should be"))?;
            parts.push(s);
            next_stream += 1;
        } else {
            parts.push(h.bytes(size)?);
        }
    }
    if !h.done() || next_stream != streams.len() {
        return Err("packed XML streams do not add up to its part sizes".into());
    }
    emit_xml(&labels, parts[0], &parts[1..], rebuild)
}

/// The payload's zlib streams, back to back, inflated.
fn zlib_streams(mut raw: &[u8]) -> Result<Vec<Vec<u8>>, String> {
    let mut out = Vec::new();
    let mut total = 0usize;
    while !raw.is_empty() {
        // TU268. Bound the number of streams even when each expands
        // to an empty value. Each supported name needs at most one.
        if out.len() >= 4098 {
            return Err("Too many packed XML streams. Choose a supported single-part file.".into());
        }
        let (data, used) =
            inflate(raw, true, MAX_DECODED - total).map_err(|m| format!("packed XML: {m}"))?;
        if used == 0 {
            return Err("packed XML: a zlib stream takes no bytes".into());
        }
        total += data.len();
        out.push(data);
        raw = raw.get(used..).unwrap_or(&[]);
    }
    if out.is_empty() {
        return Err("packed XML is empty".into());
    }
    Ok(out)
}

struct Label<'a> {
    name: &'a [u8],
    attribute: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// `<name attrs` written; attributes may still follow.
    Start,
    /// `<name>text` written on one line.
    Inline,
    /// Holds child elements: each child goes on a line of its own.
    Lines,
}

struct Open {
    label: usize,
    serial: u64,
    shape: Shape,
}

fn xml_name(n: &[u8]) -> bool {
    let start = |b: u8| b.is_ascii_alphabetic() || b == b'_' || b == b':' || b >= 0x80;
    let rest = |b: u8| start(b) || b.is_ascii_digit() || b == b'-' || b == b'.';
    matches!(n.first(), Some(&b) if start(b)) && n.iter().all(|&b| rest(b))
}

/// Appends text, escaping `& < > "` when `escape`; control characters XML
/// cannot hold become spaces.
fn push_text(out: &mut Vec<u8>, s: &[u8], escape: bool) {
    for &b in s {
        match b {
            b'&' if escape => out.extend_from_slice(b"&amp;"),
            b'<' if escape => out.extend_from_slice(b"&lt;"),
            b'>' if escape => out.extend_from_slice(b"&gt;"),
            b'"' if escape => out.extend_from_slice(b"&quot;"),
            b'\t' | b'\n' | b'\r' => out.push(b),
            0..=0x1F => out.push(b' '),
            _ => out.push(b),
        }
    }
}

fn new_line(out: &mut Vec<u8>, depth: usize) {
    if !out.is_empty() {
        out.extend_from_slice(b"\r\n");
    }
    out.resize(out.len() + depth, b' ');
}

/// Verbatim markup (kept as is): a CDATA section, comment or processing
/// instruction, and at the very start the XML declaration.
fn verbatim_ok(s: &[u8], top_level: bool, first: bool) -> bool {
    let inner_free = |body: &[u8], stop: &[u8]| !body.windows(stop.len()).any(|w| w == stop);
    if let Some(body) = s.strip_prefix(b"<![CDATA[").and_then(|r| r.strip_suffix(b"]]>")) {
        return !top_level && inner_free(body, b"]]>");
    }
    if let Some(body) = s.strip_prefix(b"<!--").and_then(|r| r.strip_suffix(b"-->")) {
        return inner_free(body, b"--") && !body.ends_with(b"-");
    }
    if let Some(body) = s.strip_prefix(b"<?").and_then(|r| r.strip_suffix(b"?>")) {
        let target_len = body.iter().position(|b| b.is_ascii_whitespace()).unwrap_or(body.len());
        let target = &body[..target_len];
        let declaration = target.eq_ignore_ascii_case(b"xml");
        return xml_name(target) && inner_free(body, b"?>") && (!declaration || (top_level && first));
    }
    false
}

/// The next string (a plain-integer length, then the bytes) of text container `k`.
fn next_string<'a>(containers: &[&'a [u8]], cursors: &mut [usize], k: usize) -> Result<&'a [u8], String> {
    let (c, at) = containers
        .get(k)
        .zip(cursors.get(k))
        .ok_or_else(|| format!("packed XML names text container {k}, which it does not have"))?;
    let mut r = Ints { d: c, p: *at };
    if r.done() {
        return Err(format!("packed XML text container {k} has no string left"));
    }
    let n = r.uint()? as usize;
    let s = r.bytes(n)?;
    cursors[k] = r.p;
    Ok(s)
}

/// Replays the token stream into XML text. Tokens (flagged integers):
/// flag set, v: the next string of text container v (element text or
/// attribute value); v = 0: end of the open element or attribute; v = 4: the
/// next string of container 0, verbatim markup; v >= 5: open name v - 5, an
/// element or, for an attribute name, an attribute whose value runs to its end.
fn emit_xml(
    labels: &[Label],
    structure: &[u8],
    containers: &[&[u8]],
    mut rebuild: Option<&mut repack::Packed>,
) -> Result<Vec<u8>, String> {
    let valid: Vec<bool> = labels.iter().map(|l| xml_name(l.name)).collect();
    let mut attr_owner: Vec<u64> = vec![0; labels.len()];
    let mut cursors = vec![0usize; containers.len()];
    let mut take = |k: usize| next_string(containers, &mut cursors, k);
    let mut out: Vec<u8> = Vec::new();
    let mut stack: Vec<Open> = Vec::new();
    let mut in_attr = false;
    let mut root_done = false;
    let mut serial = 0u64;
    let mut t = Ints::new(structure);
    while !t.done() {
        let (text, v) = t.flagged()?;
        if text || v == 4 {
            let (s, escape) = if text { (take(v as usize)?, true) } else { (take(0)?, false) };
            if let Some(r) = rebuild.as_deref_mut() {
                r.text(s, !escape)?;
            }
            if in_attr {
                if !escape {
                    return Err("packed XML has markup inside an attribute".into());
                }
                push_text(&mut out, s, true);
            } else if let Some(top) = stack.last_mut() {
                if !escape && !verbatim_ok(s, false, false) {
                    return Err("packed XML holds verbatim markup this reader does not know".into());
                }
                match top.shape {
                    Shape::Start => {
                        out.push(b'>');
                        top.shape = Shape::Inline;
                    }
                    Shape::Inline => {}
                    Shape::Lines => new_line(&mut out, stack.len()),
                }
                push_text(&mut out, s, escape);
            } else {
                if escape || !verbatim_ok(s, true, out.is_empty()) {
                    return Err("packed XML has text outside its root element".into());
                }
                new_line(&mut out, 0);
                push_text(&mut out, s, false);
            }
        } else if v == 0 {
            if let Some(r) = rebuild.as_deref_mut() {
                r.end()?;
            }
            if in_attr {
                out.push(b'"');
                in_attr = false;
                continue;
            }
            let done = stack.pop().ok_or("packed XML closes more than it opened")?;
            let name = labels[done.label].name;
            match done.shape {
                Shape::Start => out.extend_from_slice(b"/>"),
                Shape::Inline | Shape::Lines => {
                    if done.shape == Shape::Lines {
                        new_line(&mut out, stack.len());
                    }
                    out.extend_from_slice(b"</");
                    out.extend_from_slice(name);
                    out.push(b'>');
                }
            }
            root_done |= stack.is_empty();
        } else if v < FIRST_LABEL_TOKEN {
            return Err(format!("packed XML holds token {v}, which this reader does not know"));
        } else {
            let i = (v - FIRST_LABEL_TOKEN) as usize;
            let label = labels.get(i).ok_or_else(|| format!("packed XML names entry {i}, past its name list"))?;
            if in_attr {
                return Err("packed XML opens a name inside an attribute".into());
            }
            if !valid[i] {
                return Err(format!(
                    "packed XML uses `{}`, which is not a valid XML name",
                    String::from_utf8_lossy(label.name)
                ));
            }
            if let Some(r) = rebuild.as_deref_mut() {
                r.open(label.name, label.attribute)?;
            }
            if label.attribute {
                let top = stack.last_mut().ok_or("packed XML has an attribute outside any element")?;
                if top.shape != Shape::Start {
                    return Err("packed XML gives an attribute after its element's content".into());
                }
                if attr_owner[i] == top.serial {
                    return Err(format!(
                        "packed XML repeats attribute `{}` on one element",
                        String::from_utf8_lossy(label.name)
                    ));
                }
                attr_owner[i] = top.serial;
                out.push(b' ');
                out.extend_from_slice(label.name);
                out.extend_from_slice(b"=\"");
                in_attr = true;
            } else {
                match stack.last_mut() {
                    None if root_done => return Err("packed XML has more than one root element".into()),
                    None => new_line(&mut out, 0),
                    Some(top) => {
                        if top.shape == Shape::Start {
                            out.push(b'>');
                        }
                        top.shape = Shape::Lines;
                        new_line(&mut out, stack.len());
                    }
                }
                out.push(b'<');
                out.extend_from_slice(label.name);
                serial += 1;
                stack.push(Open { label: i, serial, shape: Shape::Start });
            }
        }
        if out.len() > MAX_DECODED {
            return Err("packed XML decodes to more than 256 MB of text".into());
        }
    }
    if in_attr || !stack.is_empty() {
        return Err(format!("packed XML leaves {} element(s) open", stack.len()));
    }
    if !root_done {
        return Err("packed XML has no root element".into());
    }
    if let Some(k) = (0..containers.len()).find(|&k| cursors[k] != containers[k].len()) {
        return Err(format!("packed XML text container {k} is not used up"));
    }
    out.extend_from_slice(b"\r\n");
    Ok(out)
}

/// A made-up `.bpf` holding these blocks (id, bytes) stored as they are, for
/// tests elsewhere in the app.
#[cfg(test)]
pub(crate) fn test_file(blocks: &[(&str, &[u8])]) -> Vec<u8> {
    tests::raw_file(blocks)
}

#[cfg(test)]
pub(crate) fn test_compact(blocks: &[(String, String)]) -> Vec<u8> {
    tests::encoded_file(blocks)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn write_xml(labels: &[Label], structure: &[u8], containers: &[&[u8]]) -> Result<Vec<u8>, String> {
        emit_xml(labels, structure, containers, None)
    }

    pub(super) fn raw_file(blocks: &[(&str, &[u8])]) -> Vec<u8> {
        let tbs: Vec<TestBlock> = blocks
            .iter()
            .map(|(id, data)| {
                let n: Vec<u32> = id.split('.').map(|x| x.parse().expect("an id like 1.7.0.0")).collect();
                tb((n[0], n[1] as u16, n[2] as u16, n[3] as u16), 0, 0, data.to_vec())
            })
            .collect();
        container(&tbs, 16)
    }

    // ---------------------------------------------------- container writer

    struct TestBlock {
        id: (u32, u16, u16, u16),
        live: bool,
        kind: u16,
        level: u16,
        stored: Vec<u8>,
    }

    fn tb(id: (u32, u16, u16, u16), kind: u16, level: u16, stored: Vec<u8>) -> TestBlock {
        TestBlock { id, live: true, kind, level, stored }
    }

    /// A container with these blocks, `per` entries to a chunk. The first
    /// chunk follows the header, the others come after the blocks.
    fn container(blocks: &[TestBlock], per: usize) -> Vec<u8> {
        let chunk_len = per * 20 + 4;
        let n_chunks = blocks.len().div_ceil(per).max(1);
        let mut block_bytes = Vec::new();
        let mut offsets = Vec::new();
        let blocks_at = FILE_HEADER + chunk_len;
        for b in blocks {
            offsets.push(blocks_at + block_bytes.len());
            let mut h = vec![0u8; 52];
            h[0] = b.stored.iter().fold(0, |x, y| x ^ y);
            h[2..4].copy_from_slice(&b.kind.to_le_bytes());
            h[4..6].copy_from_slice(&b.level.to_le_bytes());
            h[8..12].copy_from_slice(&(b.stored.len() as u32).to_le_bytes());
            h[12..16].copy_from_slice(&(b.stored.len() as u32).to_le_bytes());
            block_bytes.extend_from_slice(&h);
            block_bytes.extend_from_slice(&b.stored);
            block_bytes.extend_from_slice(&[0xFF, 0xFF, 0, 0]);
        }
        let later_chunks_at = blocks_at + block_bytes.len();
        let chunk_at = |c: usize| if c == 0 { FILE_HEADER } else { later_chunks_at + (c - 1) * chunk_len };
        let mut f = vec![0u8; FILE_HEADER];
        f[0..2].copy_from_slice(&MARK);
        let text = b"(c) made-up test container";
        f[2..2 + text.len()].copy_from_slice(text);
        f[0x22..0x25].copy_from_slice(&[3, 1, 6]);
        f[0x26..0x28].copy_from_slice(&(blocks.len() as u16).to_le_bytes());
        let erased = blocks.iter().filter(|b| !b.live).count() as u16;
        f[0x28..0x2A].copy_from_slice(&erased.to_le_bytes());
        for (k, v) in [FILE_HEADER, per, 20, 52, 4].into_iter().enumerate() {
            f[0x2C + 2 * k..0x2E + 2 * k].copy_from_slice(&(v as u16).to_le_bytes());
        }
        let mut chunks = vec![vec![0u8; chunk_len]; n_chunks];
        for (i, b) in blocks.iter().enumerate() {
            let e = &mut chunks[i / per][(i % per) * 20..(i % per) * 20 + 20];
            e[0..4].copy_from_slice(&b.id.0.to_le_bytes());
            e[4..6].copy_from_slice(&b.id.1.to_le_bytes());
            e[6..8].copy_from_slice(&b.id.2.to_le_bytes());
            e[8..10].copy_from_slice(&b.id.3.to_le_bytes());
            e[12] = if b.live { 3 } else { 2 };
            e[16..20].copy_from_slice(&(offsets[i] as u32).to_le_bytes());
        }
        for c in 0..n_chunks {
            let next = if c + 1 < n_chunks { chunk_at(c + 1) as u32 } else { 0 };
            chunks[c][per * 20..].copy_from_slice(&next.to_le_bytes());
        }
        f.extend_from_slice(&chunks[0]);
        f.extend_from_slice(&block_bytes);
        for c in &chunks[1..] {
            f.extend_from_slice(c);
        }
        f
    }

    fn gzip_member(data: &[u8], name: Option<&str>) -> Vec<u8> {
        let mut g = vec![0x1F, 0x8B, 8, if name.is_some() { 0x08 } else { 0 }, 0, 0, 0, 0, 0, 0x0B];
        if let Some(n) = name {
            g.extend_from_slice(n.as_bytes());
            g.push(0);
        }
        g.extend_from_slice(&miniz_oxide::deflate::compress_to_vec(data, 6));
        g.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
        g.extend_from_slice(&(data.len() as u32).to_le_bytes());
        g
    }

    #[test]
    fn a_compact_block_requires_one_intact_member_of_the_right_size(){
        let as_file=|data:Vec<u8>,size:u32|{
            let mut bytes=container(&[tb((1,7,0,0),3,9,data)],16);
            let e=entries(&bytes).unwrap().remove(0);
            bytes[42]=e.check;
            bytes[e.payload_at-40..e.payload_at-36].copy_from_slice(&size.to_le_bytes());
            bytes
        };
        let g=gzip_member(b"DEMO",Some("test"));
        assert!(compact(&as_file(g.clone(),4)).is_ok());
        assert!(compact(&as_file(g.clone(),3)).is_err());
        for mut suffix in [vec![0],gzip_member(b"",None),g.clone()]{
            let mut multi=g.clone();
            multi.append(&mut suffix);
            let content=gunzip(&multi).unwrap();
            assert!(compact(&as_file(multi,content.len() as u32)).is_err());
        }
        let mut bad=g.clone();
        let i=bad.len()-8;
        bad[i]^=1;
        assert!(compact(&as_file(bad,4)).is_err());
        let mut header=gzip_member(b"DEMO",None);
        header[3]=2;
        let check=(crc32fast::hash(&header[..10]) as u16).to_le_bytes();
        header.splice(10..10,check);
        assert_eq!(gunzip(&header).unwrap(),b"DEMO");
        header[10]^=1;
        assert!(gunzip(&header).is_err());
        header[3]=128;
        assert!(gunzip(&header).is_err());
    }

    // ---------------------------------------------------- packed-XML writer

    enum X<'a> {
        E(&'a str, Vec<(&'a str, String)>, Vec<X<'a>>),
        T(String),
        R(&'static str),
    }

    fn e(name: &'static str, kids: Vec<X<'static>>) -> X<'static> {
        X::E(name, vec![], kids)
    }
    fn t(name: &'static str, text: &str) -> X<'static> {
        X::E(name, vec![], vec![X::T(text.to_string())])
    }

    fn put_uint(o: &mut Vec<u8>, v: usize) {
        if v < 0x80 {
            o.push(v as u8);
        } else if v < 0x4000 {
            o.extend_from_slice(&[0x80 | (v >> 8) as u8, v as u8]);
        } else {
            o.extend_from_slice(&[0xC0 | (v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
    }

    fn put_flagged(o: &mut Vec<u8>, flag: bool, v: usize) {
        let f = flag as u8;
        if v < 0x40 {
            o.push(f << 6 | v as u8);
        } else if v < 0x2000 {
            o.extend_from_slice(&[0x80 | f << 5 | (v >> 8) as u8, v as u8]);
        } else {
            o.extend_from_slice(&[0xC0 | f << 5 | (v >> 24) as u8, (v >> 16) as u8, (v >> 8) as u8, v as u8]);
        }
    }

    #[derive(Default)]
    struct Packer {
        labels: Vec<(String, bool)>,
        containers: Vec<Vec<u8>>,
        container_of: HashMap<(String, bool), usize>,
        structure: Vec<u8>,
    }

    impl Packer {
        fn label(&mut self, name: &str, attribute: bool) -> usize {
            let key = (name.to_string(), attribute);
            match self.labels.iter().position(|l| *l == key) {
                Some(i) => i,
                None => {
                    self.labels.push(key);
                    self.labels.len() - 1
                }
            }
        }
        fn put(&mut self, name: &str, attribute: bool, s: &str) {
            let next = self.containers.len();
            let c = *self.container_of.entry((name.to_string(), attribute)).or_insert(next);
            if c == next {
                self.containers.push(Vec::new());
            }
            put_uint(&mut self.containers[c], s.len());
            self.containers[c].extend_from_slice(s.as_bytes());
            put_flagged(&mut self.structure, true, c);
        }
        fn walk(&mut self, x: &X, parent: &str) {
            match x {
                X::E(name, attrs, kids) => {
                    let l = self.label(name, false);
                    put_flagged(&mut self.structure, false, l + 5);
                    for (k, v) in attrs {
                        let l = self.label(k, true);
                        put_flagged(&mut self.structure, false, l + 5);
                        self.put(k, true, v);
                        put_flagged(&mut self.structure, false, 0);
                    }
                    for kid in kids {
                        self.walk(kid, name);
                    }
                    put_flagged(&mut self.structure, false, 0);
                }
                X::T(s) => self.put(parent, false, s),
                X::R(s) => {
                    put_uint(&mut self.containers[0], s.len());
                    self.containers[0].extend_from_slice(s.as_bytes());
                    put_flagged(&mut self.structure, false, 4);
                }
            }
        }
    }

    /// Packs a document the way the notes describe; returns the payload and
    /// how many zlib streams it has.
    fn pack(items: &[X]) -> (Vec<u8>, usize) {
        let mut p = Packer {
            labels: vec![("#".into(), false), ("#".into(), true)],
            containers: vec![Vec::new()],
            ..Default::default()
        };
        for x in items {
            p.walk(x, "");
        }
        let mut h = Vec::new();
        put_flagged(&mut h, true, PACKED_MARK as usize);
        for v in [2, 0, 0] {
            put_uint(&mut h, v);
        }
        let total = p.structure.len() + p.containers.iter().map(Vec::len).sum::<usize>();
        put_uint(&mut h, total);
        put_uint(&mut h, p.containers.len());
        for v in [0, 3] {
            put_uint(&mut h, v);
        }
        put_uint(&mut h, p.structure.len());
        put_uint(&mut h, 0);
        put_uint(&mut h, p.containers[0].len());
        for c in &p.containers[1..] {
            put_uint(&mut h, 1);
            put_uint(&mut h, 1);
            put_uint(&mut h, c.len());
        }
        put_uint(&mut h, p.labels.len());
        for (name, attribute) in &p.labels {
            put_flagged(&mut h, *attribute, name.len());
            h.extend_from_slice(name.as_bytes());
        }
        put_uint(&mut h, 0);
        let parts: Vec<&Vec<u8>> = std::iter::once(&p.structure).chain(&p.containers).collect();
        let mut big = Vec::new();
        for part in parts {
            if part.len() > OWN_STREAM_ABOVE {
                big.push(part);
            } else {
                h.extend_from_slice(part);
            }
        }
        let mut payload = miniz_oxide::deflate::compress_to_vec_zlib(&h, 6);
        for part in &big {
            payload.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(part, 6));
        }
        (payload, 1 + big.len())
    }

    // TU69. Exercise each storage kind on a synthetic comparison.
    pub(super) fn encoded_file(blocks: &[(String, String)]) -> Vec<u8> {
        use crate::engine::tubecam::{Node, parse_xml};
        fn xml(n: &Node) -> X<'_> {
            let attrs = n.attrs.iter().map(|(k, v)| (k.as_str(), v.clone())).collect();
            let mut kids: Vec<_> = n.kids.iter().map(xml).collect();
            if !n.text.trim().is_empty() {
                kids.push(X::T(n.text.trim().to_string()));
            }
            X::E(&n.tag, attrs, kids)
        }
        let mut tbs = Vec::new();
        let mut sizes = Vec::new();
        for (id, s) in blocks {
            let n: Vec<u32> = id.split('.').map(|k| k.parse().unwrap()).collect();
            let data: Vec<_> = s.chars().map(|ch| ch as u8).collect();
            let (kind, level, stored) = match id.as_str() {
                "0.1.0.0" | "0.3.0.0" => (1, 9, pack(&[xml(&parse_xml(s).unwrap())]).0),
                "0.2.0.0" | "1.2.0.0" | "1.2.1.2" => (0, 0, data),
                _ => (3, 9, gzip_member(&data, None)),
            };
            tbs.push(tb((n[0], n[1] as u16, n[2] as u16, n[3] as u16), kind, level, stored));
            sizes.push(s.chars().count() as u32);
        }
        let mut bytes = container(&tbs, 16);
        for (i, size) in sizes.iter().enumerate() {
            let at = u32_at(&bytes, FILE_HEADER + i * ENTRY_BYTES + 16).unwrap() as usize;
            bytes[at + 12..at + 16].copy_from_slice(&size.to_le_bytes());
            bytes[42] ^= bytes[at];
        }
        bytes
    }

    fn small_doc() -> Vec<X<'static>> {
        vec![X::E(
            "Progetto",
            vec![("prj", "CAM".into())],
            vec![
                t("versione_output_xml", "24.1"),
                X::E("path_doc", vec![], vec![X::R(r"<![CDATA[C:\Parts\DEMO-001.part]]>")]),
                t("cliente", "Acme & Sons <demo> \"x\""),
                e("codice_commessa", vec![]),
                X::E(
                    "geometrie",
                    vec![("n", "1".into())],
                    vec![X::E("info_geo", vec![("id", "1".into())], vec![t("tipogeo", "1")])],
                ),
            ],
        )]
    }

    const SMALL_XML: &str = "<Progetto prj=\"CAM\">\r\n \
<versione_output_xml>24.1</versione_output_xml>\r\n \
<path_doc><![CDATA[C:\\Parts\\DEMO-001.part]]></path_doc>\r\n \
<cliente>Acme &amp; Sons &lt;demo&gt; &quot;x&quot;</cliente>\r\n \
<codice_commessa/>\r\n \
<geometrie n=\"1\">\r\n  \
<info_geo id=\"1\">\r\n   \
<tipogeo>1</tipogeo>\r\n  \
</info_geo>\r\n \
</geometrie>\r\n\
</Progetto>\r\n";

    /// A nesting-like document whose token stream and `x` texts are both
    /// over 2000 bytes, so they travel in streams of their own.
    fn big_doc() -> Vec<X<'static>> {
        let points = (0..400)
            .map(|i| X::E("punto", vec![("x", format!("{}.125", i * 3)), ("y", format!("{i}"))], vec![]))
            .collect();
        vec![
            X::R(r#"<?xml version="1.0" encoding="ISO-8859-1"?>"#),
            X::E("nesting", vec![("version", "1.0".into())], vec![t("Length", "723.5"), e("punti", points)]),
        ]
    }

    fn sample_file() -> Vec<u8> {
        let (cam, _) = pack(&small_doc());
        let (nest, _) = pack(&big_doc());
        let index = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\r\n<index version=\"1.0\">\r\n <Unit> mm </Unit>\r\n</index>\r\n";
        let mut two_members = gzip_member(b"first part, ", Some("demo.txt"));
        two_members.extend_from_slice(&gzip_member(b"second part", None));
        container(
            &[
                tb((0, 1, 0, 0), 1, 9, cam),
                tb((0, 2, 0, 0), 3, 9, gzip_member(index, None)),
                tb((0, 3, 0, 0), 1, 9, nest),
                tb((1, 7, 0, 0), 0, 0, b"G0 X0\r\nM30\r\n".to_vec()),
                tb((1, 8, 0, 0), 3, 9, two_members),
            ],
            16,
        )
    }

    // ---------------------------------------------------- tests

    #[test]
    fn reads_raw_gzip_and_packed_xml_blocks() {
        let f = sample_file();
        let all = blocks(&f).unwrap();
        let ids: Vec<&str> = all.iter().map(|b| b.id.as_str()).collect();
        assert_eq!(ids, ["0.1.0.0", "0.2.0.0", "0.3.0.0", "1.7.0.0", "1.8.0.0"]);
        assert_eq!(String::from_utf8(all[0].data.clone()).unwrap(), SMALL_XML);
        assert_eq!((all[0].kind, all[0].level), (1, 9));
        assert!(all[1].data.starts_with(b"<?xml") && all[1].data.ends_with(b"</index>\r\n"));
        assert_eq!(all[3].data, b"G0 X0\r\nM30\r\n");
        assert_eq!(all[4].data, b"first part, second part");
        let nest = String::from_utf8(all[2].data.clone()).unwrap();
        assert!(nest.starts_with("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\r\n<nesting version=\"1.0\">\r\n <Length>723.5</Length>\r\n <punti>\r\n  <punto x=\"0.125\" y=\"0\"/>\r\n"));
        assert!(nest.contains("  <punto x=\"1197.125\" y=\"399\"/>\r\n </punti>\r\n</nesting>\r\n"));
    }

    #[test]
    fn large_parts_travel_in_streams_of_their_own() {
        let (payload, streams) = pack(&big_doc());
        assert_eq!(streams, 3, "the token stream and the x texts are each over 2000 bytes");
        let xml = unpack_xml(&payload).unwrap();
        assert_eq!(xml.windows(7).filter(|w| w == b"<punto ").count(), 400);
        let (payload, streams) = pack(&small_doc());
        assert_eq!(streams, 1);
        assert_eq!(unpack_xml(&payload).unwrap(), SMALL_XML.as_bytes());
    }

    #[test]
    fn cam_xml_finds_the_cam_block() {
        let f = sample_file();
        assert_eq!(cam_xml(&f).unwrap(), SMALL_XML);
        assert_eq!(block(&f, "1.7.0.0").unwrap(), b"G0 X0\r\nM30\r\n");
    }

    #[test]
    fn a_missing_block_is_named() {
        let f = sample_file();
        let err = block(&f, "0.99.0.0").unwrap_err();
        assert!(err.contains("0.99.0.0"), "{err}");
        let no_cam = container(&[tb((1, 7, 0, 0), 0, 0, b"M30".to_vec())], 16);
        let err = cam_xml(&no_cam).unwrap_err();
        assert!(err.contains("0.1.0.0"), "{err}");
    }

    #[test]
    fn a_scrambled_block_is_refused() {
        let f = container(
            &[tb((0, 1, 0, 0), 3, 9, gzip_member(b"<a/>", None)), tb((1, 7, 0, 0), 0, 1, vec![0x5A; 40])],
            16,
        );
        let err = block(&f, "1.7.0.0").unwrap_err();
        assert!(err.contains("block 1.7.0.0 is locked (scrambled)"), "{err}");
        assert!(blocks(&f).is_err());
        // The other blocks still read.
        assert_eq!(cam_xml(&f).unwrap(), "<a/>");
        assert_eq!(entries(&f).unwrap()[1].level, 1);
    }

    #[test]
    fn packed_xml_over_bzip2_and_unknown_kinds_are_refused() {
        let f = container(
            &[
                tb((0, 1, 0, 0), 1, 9, b"BZh91AY&SY".to_vec()),
                tb((0, 3, 0, 0), 2, 9, b"BZh91AY&SY".to_vec()),
                tb((0, 5, 0, 0), 7, 0, b"?".to_vec()),
            ],
            16,
        );
        assert!(cam_xml(&f).unwrap_err().contains("bzip2"));
        assert!(block(&f, "0.3.0.0").unwrap_err().contains("bzip2"));
        assert!(block(&f, "0.5.0.0").unwrap_err().contains("kind 7"));
    }

    #[test]
    fn block_list_chunks_are_followed_and_erased_blocks_skipped() {
        let mut list: Vec<TestBlock> =
            (0..5u16).map(|i| tb((0, 50 + i, 0, 0), 0, 0, vec![i as u8; 3])).collect();
        list.push(TestBlock { live: false, ..tb((0, 1, 0, 0), 0, 0, b"old".to_vec()) });
        list.push(tb((0, 1, 0, 0), 0, 0, b"new".to_vec()));
        let f = container(&list, 2);
        assert_eq!(entries(&f).unwrap().len(), 7);
        assert_eq!(blocks(&f).unwrap().len(), 6);
        assert_eq!(block(&f, "0.1.0.0").unwrap(), b"new");
        assert_eq!(block(&f, "0.54.0.0").unwrap(), [4, 4, 4]);
    }

    #[test]
    fn a_block_list_that_loops_is_refused() {
        let list: Vec<TestBlock> = (0..5u16).map(|i| tb((0, 50 + i, 0, 0), 0, 0, vec![1])).collect();
        let mut f = container(&list, 2);
        // Point the second chunk's "next" back at the first.
        let second = u32_at(&f, FILE_HEADER + 40).unwrap() as usize;
        f[second + 40..second + 44].copy_from_slice(&(FILE_HEADER as u32).to_le_bytes());
        let err = entries(&f).unwrap_err();
        assert!(err.contains("loop"), "{err}");
    }

    #[test]
    fn a_damaged_block_fails_its_check_byte() {
        let mut f = container(&[tb((1, 7, 0, 0), 0, 0, b"M30".to_vec())], 16);
        let at = f.len() - 5; // last stored byte, before the FF FF 00 00 end
        f[at] ^= 1;
        assert!(block(&f, "1.7.0.0").unwrap_err().contains("check byte"));
    }

    #[test]
    fn text_and_attribute_values_are_escaped() {
        let doc = [X::E("a", vec![("v", "1 < 2 & \"3\"".into())], vec![X::T("x>y".into())])];
        let xml = unpack_xml(&pack(&doc).0).unwrap();
        assert_eq!(xml, b"<a v=\"1 &lt; 2 &amp; &quot;3&quot;\">x&gt;y</a>\r\n");
    }

    #[test]
    fn truncated_or_garbage_input_errors_without_panicking() {
        let f = sample_file();
        for n in 0..f.len() {
            let cut = &f[..n];
            assert!(blocks(cut).is_err() || n >= f.len() - 4, "cut at {n}");
            let _ = cam_xml(cut);
        }
        // Every single-byte change in the file: an error or a result, never a panic.
        for i in 0..f.len() {
            let mut g = f.clone();
            g[i] ^= 0x55;
            let _ = blocks(&g);
            let _ = entries(&g);
        }
        // Every single-byte change in packed XML itself (past the check byte).
        let (payload, _) = pack(&big_doc());
        for i in 0..payload.len() {
            for flip in [0x01, 0x80, 0xFF] {
                let mut p = payload.clone();
                p[i] ^= flip;
                let _ = unpack_xml(&p);
            }
        }
        for n in 0..payload.len() {
            assert!(unpack_xml(&payload[..n]).is_err(), "packed XML cut at {n}");
        }
        // Noise behind a valid mark.
        let mut seed = 0x2545_F491_u32;
        for len in [0usize, 1, 2, 53, 54, 55, 100, 400, 4000] {
            let mut g: Vec<u8> = (0..len)
                .map(|_| {
                    seed ^= seed << 13;
                    seed ^= seed >> 17;
                    seed ^= seed << 5;
                    seed as u8
                })
                .collect();
            let _ = blocks(&g);
            if g.len() >= 2 {
                g[..2].copy_from_slice(&MARK);
            }
            let _ = blocks(&g);
            let _ = unpack_xml(&g);
            let _ = gunzip(&g);
        }
        assert!(blocks(b"not a bpf file at all, but long enough to hold a header....").is_err());
    }

    #[test]
    fn malformed_packed_xml_is_refused() {
        // A token value no writer uses.
        let mut p = Packer {
            labels: vec![("#".into(), false), ("#".into(), true)],
            containers: vec![Vec::new()],
            ..Default::default()
        };
        p.walk(&e("a", vec![]), "");
        let structure = [0x05 + 2, 0x02, 0x00];
        let labels: Vec<Label> =
            p.labels.iter().map(|(n, a)| Label { name: n.as_bytes(), attribute: *a }).collect();
        let none: [&[u8]; 1] = [&[]];
        assert!(write_xml(&labels, &structure, &none).unwrap_err().contains("token 2"));
        // An element left open, and two roots.
        assert!(write_xml(&labels, &[0x07], &none).is_err());
        assert!(write_xml(&labels, &[0x07, 0x00, 0x07, 0x00], &none).unwrap_err().contains("root"));
        assert!(write_xml(&labels, &[0x07, 0x00], &none).is_ok());
        // A name that would not parse as XML.
        let bad = [
            Label { name: b"#", attribute: false },
            Label { name: b"#", attribute: true },
            Label { name: b"a b", attribute: false },
        ];
        assert!(write_xml(&bad, &[0x07, 0x00], &none).is_err());
    }

    #[test]
    fn xml_text_follows_the_declared_encoding() {
        assert_eq!(xml_text(b"<a>\xB0</a>"), "<a>\u{B0}</a>");
        assert_eq!(xml_text("<a>\u{B0}</a>".as_bytes()), "<a>\u{B0}</a>");
        let latin = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><a>\xC3\xA9</a>";
        assert!(xml_text(latin).ends_with("<a>\u{C3}\u{A9}</a>"));
    }

    /// Reads every `.bpf` under the folder in `NESTPRO_BPF_DIR` (real files
    /// stay out of the repository). With `NESTPRO_BPF_OUT` set, writes each
    /// live block there as `<path with / as __>.<block id>` for comparing.
    #[test]
    #[ignore = "needs a folder of .bpf files in NESTPRO_BPF_DIR"]
    fn reads_every_bpf_in_a_folder() {
        let Some(dir) = std::env::var_os("NESTPRO_BPF_DIR") else { return };
        let dir = std::path::PathBuf::from(dir);
        let out = std::env::var_os("NESTPRO_BPF_OUT").map(std::path::PathBuf::from);
        let mut todo = vec![dir.clone()];
        let (mut files, mut failed) = (0, Vec::new());
        while let Some(d) = todo.pop() {
            for entry in std::fs::read_dir(&d).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    todo.push(path);
                    continue;
                }
                if !path.extension().is_some_and(|x| x.eq_ignore_ascii_case("bpf")) {
                    continue;
                }
                files += 1;
                let bytes = std::fs::read(&path).unwrap();
                let rel = path.strip_prefix(&dir).unwrap().to_string_lossy().replace(['/', '\\'], "__");
                match blocks(&bytes).and_then(|b| cam_xml(&bytes).map(|_| b)) {
                    Ok(all) => {
                        if let Some(out) = &out {
                            for b in all {
                                std::fs::write(out.join(format!("{rel}.{}", b.id)), &b.data).unwrap();
                            }
                        }
                    }
                    Err(e) => failed.push(format!("{rel}: {e}")),
                }
            }
        }
        eprintln!("{files} .bpf files read, {} failed", failed.len());
        assert!(failed.is_empty(), "{failed:#?}");
    }
}
