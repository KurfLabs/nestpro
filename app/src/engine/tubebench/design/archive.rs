//! TL277, TU262. Inspect an observed version of the design archive in
//! memory. Never unpack its filenames or follow a stored reference.
use crate::engine::bpf;
use std::collections::BTreeMap;

const BLOCK: usize = 512;
const MAX_ENTRIES: usize = 4096;
const SIGNATURE: &str = "__ACF_FILE_SIGNATURE__";
const META: &str = "_files/metadata";

fn octal(bytes: &[u8]) -> Result<usize, String> {
    let value = std::str::from_utf8(bytes).unwrap_or("").trim_matches(['\0', ' ']);
    if value.is_empty() || !value.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
        return Err("Invalid number in the design archive header.".into());
    }
    usize::from_str_radix(value, 8).map_err(|_| "Design archive field is too large.".into())
}

pub(super) struct Archive<'a>(BTreeMap<&'a str, &'a [u8]>);
impl<'a> Archive<'a> {
    pub fn read(mut data: &'a [u8]) -> Result<Self, String> {
        if !data.len().is_multiple_of(BLOCK) {
            return Err("The design archive is truncated.".into());
        }
        let mut entries = BTreeMap::new();
        loop {
            let Some(header) = data.get(..BLOCK) else { return Err("The design archive has no end marker.".into()) };
            if header.iter().all(|&v| v == 0) {
                if data.len() < 2 * BLOCK || !data.iter().all(|&v| v == 0) {
                    return Err("The end of the design archive is incomplete or followed by more entries.".into());
                }
                break;
            }
            if entries.len() >= MAX_ENTRIES {
                return Err("Choose a smaller design archive with fewer entries.".into());
            }
            let checksum: usize =
                header[..148].iter().chain(&header[156..]).map(|&v| v as usize).sum::<usize>() + 8 * 32;
            if octal(&header[148..156])? != checksum {
                return Err("A design archive header checksum failed. Save the design again.".into());
            }
            if !matches!(header[156], 0 | b'0') || header[157..].iter().any(|&v| v != 0) {
                return Err("Choose a design with ordinary files and no extended archive headers or links.".into());
            }
            let stop = header[..100].iter().position(|&v| v == 0).unwrap_or(100);
            let name = std::str::from_utf8(&header[..stop]).map_err(|_| "Unreadable design entry name.")?;
            if header[stop..100].iter().any(|&v| v != 0)
                || name.contains(['\\', ':'])
                || name.chars().any(char::is_control)
                || name.split('/').any(|s| matches!(s, "" | "." | ".."))
            {
                return Err("Invalid entry name in the design archive.".into());
            }
            let n = octal(&header[124..136])?;
            if n > data.len() - BLOCK {
                return Err("The design archive has a short entry.".into());
            }
            let end = BLOCK + n;
            let next = end.next_multiple_of(BLOCK);
            if data[end..next].iter().any(|&v| v != 0) {
                return Err("A design entry has invalid padding.".into());
            }
            let value = &data[BLOCK..end];
            if entries.is_empty() {
                if name != SIGNATURE || value != b"1" {
                    return Err("Choose a supported .artube design.".into());
                }
            } else if !name.starts_with("_files/") {
                return Err("Unexpected entry in the design archive. Check the file version.".into());
            }
            if entries.insert(name, value).is_some() {
                return Err("A design entry appears twice. Save a fresh design.".into());
            }
            data = &data[next..];
        }
        if entries.get("_files/artube").is_none_or(|a| a.is_empty()) {
            return Err("The archive has no design body. Save a complete design.".into());
        }
        Ok(Self(entries))
    }
    fn stream(&self, key: &str, limit: usize) -> Result<Vec<u8>, String> {
        let input = self.0.get(key).ok_or("The design is missing its metadata or its matching part preview.")?;
        let (bytes, used) = bpf::inflate(input, true, limit)
            .map_err(|_| "Cannot read the design record. Check the file and preview size.")?;
        if used != input.len() {
            return Err("Extra bytes follow a compressed design record.".into());
        }
        Ok(bytes)
    }
    pub fn metadata(&self) -> Result<Vec<u8>, String> {
        self.stream(META, 2 * 1024 * 1024)
    }
    pub fn preview(&self, key: u64) -> Result<Vec<u8>, String> {
        if self.0.keys().filter(|n| n.starts_with("_files/obj/parts/")).count() != 1 {
            return Err("Choose a single-part design with one preview.".into());
        }
        self.stream(&format!("_files/obj/parts/{key}.obj"), 32 * 1024 * 1024)
    }
}
