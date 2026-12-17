//! TL281–285, TU267–269. Build a clean single-directory representation
//! in memory. Only the measurements leave this module, never a file
//! for a controller. Each live record must have exactly one supplier.
pub(in crate::engine) mod bundle;
pub(in crate::engine) mod draft;
mod packed;
use super::{ENTRY_BYTES, Entry, FILE_HEADER, MARK, compact, decode, parse_packed};
pub(in crate::engine::bpf) use packed::Packed;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
type Result<T> = std::result::Result<T, String>;
const LIMIT: usize = 64 * 1024 * 1024;
const COUNT: usize = 16;
const BODY: usize = FILE_HEADER + COUNT * ENTRY_BYTES + 4;
const HEAD: usize = 52;
const TOO_LARGE: &str = "Use a compact reference with at most 64 MB per record and 64 MB in total storage.";

pub enum Source {
    Document,
    Nesting(draft::Record),
    Input,
    Text(&'static str, String),
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Check {
    pub block: String,
    pub origin: &'static str,
    pub streams: usize,
    pub source_bytes: usize,
    pub rebuilt_bytes: usize,
    pub recorded_size: usize,
    pub calculated_size: usize,
    pub stored_match: bool,
    pub readback_match: bool,
    pub first_difference: Option<usize>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Storage {
    pub checks: Vec<Check>,
    pub source_bytes: usize,
    pub rebuilt_bytes: usize,
    pub ignored_bytes: usize,
    pub reference_layout_sha256: String,
    pub rebuilt_layout_sha256: String,
    pub layout_matches: bool,
    pub readback_matches: bool,
    pub payloads_matched: usize,
    pub original_sizes_matched: usize,
    pub empty_xml_columns: usize,
    pub xml_streams: usize,
    pub gzip_members: usize,
}

/// TU370. Compare the independent packed value before the full
/// directory rebuild. A plain XML source offers no packed comparison.
pub(in crate::engine) fn compare_nesting(source: &[u8], id: &str, record: &draft::Record) -> Result<Option<bool>> {
    let mut list = super::entries(source)?.into_iter().filter(|e| e.live && e.id == id);
    let e = list.next().ok_or("Missing end record.")?;
    if list.next().is_some() {
        return Err("Check repeated end records.".into());
    }
    if e.kind != 1 {
        return Ok(None);
    }
    let bytes = source.get(e.payload_at..e.payload_at + e.stored as usize).ok_or("Incomplete end record.")?;
    Ok(Some(bytes == record.bytes && e.original as usize == record.source_len))
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut out = vec![31, 139, 8, 0, 0, 0, 0, 0, 0, 11];
    out.extend(zlib_bitexact_rs::deflate_raw(data));
    out.extend_from_slice(&crc32fast::hash(data).to_le_bytes());
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out
}

fn latin1(text: &str) -> Result<Vec<u8>> {
    text.chars()
        .map(|c| u8::try_from(u32::from(c)).map_err(|_| "A rebuilt record cannot be stored in Latin-1.".to_string()))
        .collect()
}

fn header(n: usize) -> Vec<u8> {
    let mut out = vec![0; BODY];
    out[..2].copy_from_slice(&MARK);
    out[34..37].copy_from_slice(&[3, 1, 6]);
    out[38..40].copy_from_slice(&(n as u16).to_le_bytes());
    for (i, w) in [FILE_HEADER, COUNT, ENTRY_BYTES, HEAD, 4].into_iter().enumerate() {
        out[44 + 2 * i..46 + 2 * i].copy_from_slice(&(w as u16).to_le_bytes());
    }
    out
}

fn append(out: &mut Vec<u8>, i: usize, e: &Entry, stored: &[u8], original: usize) -> Result<()> {
    if out.len() + HEAD + stored.len() + 4 > LIMIT || original > LIMIT {
        return Err(TOO_LARGE.into());
    }
    let mut parts = e.id.split('.');
    let mut component = || parts.next().and_then(|v| v.parse::<u32>().ok()).ok_or("Invalid block identity.");
    let start = out.len();
    let pos = FILE_HEADER + i * ENTRY_BYTES;
    out[pos..pos + 4].copy_from_slice(&component()?.to_le_bytes());
    for k in [4, 6, 8] {
        let id = u16::try_from(component()?).map_err(|_| "Invalid block component.")?;
        out[pos + k..pos + k + 2].copy_from_slice(&id.to_le_bytes());
    }
    out[pos + 12] = 3;
    out[pos + 16..pos + 20].copy_from_slice(&(start as u32).to_le_bytes());
    let mut head = [0; HEAD];
    head[0] = stored.iter().fold(0, |a, &v| a ^ v);
    head[2..4].copy_from_slice(&e.kind.to_le_bytes());
    head[4..6].copy_from_slice(&e.level.to_le_bytes());
    head[8..12].copy_from_slice(&(stored.len() as u32).to_le_bytes());
    head[12..16].copy_from_slice(&(original as u32).to_le_bytes());
    out[42] ^= head[0];
    out.extend_from_slice(&head);
    out.extend_from_slice(stored);
    out.extend_from_slice(&[255, 255, 0, 0]);
    Ok(())
}

// TL281. The ownership notice is not part of the calculation. Unused
// alignment bytes can differ between saves. Preserve all data fields,
// including spare space, unused entry IDs, flags, pointers and checks.
fn normalized(source: &[u8], entries: &[Entry]) -> (Vec<u8>, usize) {
    let mut checked = source.to_vec();
    checked[2..34].fill(0);
    checked[37] = 0;
    for i in entries.len()..COUNT {
        let p = FILE_HEADER + ENTRY_BYTES * i;
        checked[p + 10..p + 12].fill(0);
        checked[p + 13..p + 16].fill(0);
    }
    for entry in entries {
        let p = entry.payload_at - HEAD;
        checked[p + 6..p + 8].fill(0);
    }
    (checked, 33 + 5 * (COUNT - entries.len()) + 2 * entries.len())
}

fn assemble(source: &[u8], mut plan: BTreeMap<String, Source>) -> Result<(Storage, Vec<u8>)> {
    if source.len() > LIMIT {
        return Err(TOO_LARGE.into());
    }
    let list = compact(source)?;
    let mut out = header(list.len());
    let mut hashes = Vec::new();
    let mut report = Storage { source_bytes: source.len(), ..Default::default() };
    for (i, e) in list.iter().enumerate() {
        let item = plan.remove(&e.id).ok_or_else(|| format!("No source for block {}.", e.id))?;
        let mut check = Check {
            block: e.id.clone(),
            recorded_size: e.original as usize,
            source_bytes: e.stored as usize,
            ..Default::default()
        };
        let reference = &source[e.payload_at..e.payload_at + e.stored as usize];
        let (raw, stored) = match item {
            Source::Nesting(record) if e.kind == 1 => {
                check.origin = "calculated-ends";
                check.streams = record.streams;
                report.xml_streams += record.streams;
                check.calculated_size = record.source_len;
                (super::unpack_xml(&record.bytes)?, record.bytes)
            }
            Source::Document if e.kind == 1 => {
                let mut writer = Packed::new(e.id == super::CAM_BLOCK);
                let raw = parse_packed(reference, Some(&mut writer))?;
                report.empty_xml_columns += usize::from(writer.last_empty);
                let (stored, len, streams) = writer.finish()?;
                check.origin = "source-xml";
                check.streams = streams;
                report.xml_streams += streams;
                check.calculated_size = len;
                (raw, stored)
            }
            Source::Input | Source::Text(..) if e.kind == 0 || e.kind == 3 => {
                let data = match item {
                    Source::Text(role, text) => {
                        check.origin = role;
                        latin1(&text)?
                    }
                    _ => {
                        check.origin = "source-data";
                        decode(source, e)?
                    }
                };
                if data.len() > LIMIT {
                    return Err(TOO_LARGE.into());
                }
                check.calculated_size = data.len();
                let stored = if e.kind == 3 {
                    check.streams = 1;
                    report.gzip_members += 1;
                    gzip(&data)
                } else {
                    data.clone()
                };
                (data, stored)
            }
            _ => return Err(format!("Unsupported storage for block {}.", e.id)),
        };
        append(&mut out, i, e, &stored, check.calculated_size)?;
        hashes.push(Sha256::digest(&raw));
        check.rebuilt_bytes = stored.len();
        check.stored_match = stored == reference;
        if !check.stored_match {
            check.first_difference = Some(
                1 + stored.iter().zip(reference).position(|(a, b)| a != b).unwrap_or(stored.len().min(reference.len())),
            );
        }
        report.payloads_matched += usize::from(check.stored_match);
        report.original_sizes_matched += usize::from(check.recorded_size == check.calculated_size);
        report.checks.push(check);
    }
    if !plan.is_empty() {
        return Err("The reference is missing a required record.".into());
    }
    let readback = compact(&out)?;
    if readback.len() != list.len() {
        return Err("The rebuilt directory has a different record count.".into());
    }
    for ((e, check), digest) in readback.iter().zip(&mut report.checks).zip(hashes) {
        check.readback_match = e.id == check.block && Sha256::digest(decode(&out, e)?) == digest;
    }
    report.readback_matches = report.checks.iter().all(|c| c.readback_match);
    let (comparison, ignored) = normalized(source, &list);
    report.ignored_bytes = ignored;
    report.layout_matches = comparison == out;
    report.reference_layout_sha256 = super::digest(&comparison);
    report.rebuilt_layout_sha256 = super::digest(&out);
    report.rebuilt_bytes = out.len();
    Ok((report, out))
}

pub fn compare(source: &[u8], plan: BTreeMap<String, Source>) -> Result<Storage> {
    assemble(source, plan).map(|(r, _)| r)
}

#[cfg(test)]
pub(crate) fn fixture(source: &[u8], plan: BTreeMap<String, Source>) -> Result<Vec<u8>> {
    assemble(source, plan).map(|(_, bytes)| bytes)
}

#[cfg(test)]
mod tests {
    use super::super::super::tubebench::{fixture_record, review, score_file, summary};
    use super::*;

    #[test]
    fn compression_has_an_independent_golden_record() {
        let packed = gzip(b"DEMO-001\r\n");
        let hex: String = packed.iter().map(|v| format!("{v:02x}")).collect();
        assert_eq!(hex, "1f8b080000000000000b7371f5f5d7353030e4e502007315ef7a0a000000");
        assert!(latin1("DEMO β").is_err());
        assert_eq!(latin1("DEMO °").unwrap().last(), Some(&0xb0));
    }

    #[test]
    fn layout_ignores_only_non_data_positions() {
        let mut bytes = fixture_record();
        let a = score_file("DEMO", &bytes, None, 0);
        let v = &a.verification;
        let r = v.rebuild.as_ref().unwrap();
        assert_eq!(r.status, "match", "{r:?}");
        assert!(v.cases.contains("rebuilt-package"));
        assert_eq!(r.retained_fields, 2);
        assert_eq!(r.generated_fields, v.indexes.iter().map(|i| i.checked).sum::<usize>());
        assert!(r.support_timer);
        let old = r.storage.as_ref().unwrap();
        assert_eq!(old.checks.len(), 14);
        assert_eq!(old.payloads_matched, 14);
        assert_eq!(
            old.xml_streams,
            old.checks.iter().filter(|c| c.origin == "source-xml").map(|c| c.streams).sum::<usize>()
        );
        assert!(old.readback_matches);
        let list = compact(&bytes).unwrap();
        for pos in [
            2,
            37,
            FILE_HEADER + 10 + ENTRY_BYTES * 14,
            FILE_HEADER + 15 + ENTRY_BYTES * 15,
            list[0].payload_at - HEAD + 6,
        ] {
            bytes[pos] ^= 3;
        }
        let changed = score_file("DEMO", &bytes, None, 0);
        assert_ne!(v.bpf_sha256, changed.verification.bpf_sha256);
        assert_eq!(changed.verification.rebuild.as_ref().unwrap(), r);
        let totals = summary(&[a, changed]);
        assert_eq!(totals.rebuild.matching_payloads, 28);
        assert_eq!(totals.rebuild.matched, 2);
        for pos in [FILE_HEADER + 10, FILE_HEADER + ENTRY_BYTES * 15, list[0].payload_at - HEAD + 16] {
            let mut bad = bytes.clone();
            bad[pos] ^= 1;
            let r = review(&bad, None).unwrap().verification.rebuild.unwrap();
            assert_eq!(r.status, "different");
            assert!(r.error.unwrap().contains("headers"));
            let s = r.storage.unwrap();
            assert!(!s.layout_matches && s.readback_matches);
            assert_eq!(s.payloads_matched, 14);
        }
    }

    #[test]
    fn xml_size_and_compressed_bytes_have_separate_checks() {
        let bytes = fixture_record();
        let list = compact(&bytes).unwrap();
        for (id, change_size) in [("0.1.0.0", true), ("0.3.0.0", true), ("1.7.0.0", false)] {
            let e = list.iter().find(|e| e.id == id).unwrap();
            let mut changed = bytes.clone();
            if change_size {
                changed[e.payload_at - HEAD + 12] ^= 2;
            } else {
                // Change two bytes of gzip time together to preserve XOR.
                changed[e.payload_at + 4] ^= 1;
                changed[e.payload_at + 5] ^= 1;
            }
            let p = review(&changed, None).unwrap();
            assert!(p.verification.verified());
            let r = p.verification.rebuild.unwrap();
            assert_eq!(r.status, "different");
            let s = r.storage.unwrap();
            assert!(s.readback_matches);
            let check = s.checks.iter().find(|c| c.block == id).unwrap();
            assert_eq!(check.stored_match, change_size);
            assert_eq!(check.calculated_size != check.recorded_size, change_size);
            assert_eq!(check.first_difference, (!change_size).then_some(5));
            assert_ne!(s.reference_layout_sha256, s.rebuilt_layout_sha256);
        }
    }
}
