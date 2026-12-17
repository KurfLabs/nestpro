//! TU590. A compact study is built entirely in memory. Only the
//! checks, record counts and digests are exposed to the user.
use super::{BODY, COUNT, Entry, HEAD, LIMIT, Result, TOO_LARGE, append, draft::Record, gzip, header, latin1};
use serde::Serialize;

#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Item {
    pub block: String,
    pub purpose: &'static str,
    pub storage: &'static str,
    pub original_bytes: usize,
    pub stored_bytes: usize,
    pub sha256: String,
}
struct Data {
    item: Item,
    kind: u16,
    bytes: Vec<u8>,
}
#[derive(Default)]
pub(in crate::engine) struct Bundle {
    records: Vec<Data>,
    size: usize,
}

impl Bundle {
    fn add(&mut self, id: &str, purpose: &'static str, kind: u16, original: usize, bytes: Vec<u8>) -> Result<()> {
        let n = self.records.len();
        if n >= COUNT || self.records.iter().any(|v| v.item.block == id) {
            return Err("Repeated or extra study record. Check the single-target layout.".into());
        }
        let size = self.size.checked_add(HEAD + 4 + bytes.len()).ok_or(TOO_LARGE)?;
        if original > LIMIT || size > LIMIT - BODY {
            return Err(TOO_LARGE.into());
        }
        let storage = match kind {
            0 => "plain",
            1 => "packed XML",
            3 => "gzip",
            _ => return Err("Unknown storage for a study record.".into()),
        };
        let item = Item {
            block: id.into(),
            purpose,
            storage,
            original_bytes: original,
            stored_bytes: bytes.len(),
            sha256: super::super::digest(&bytes),
        };
        self.records.push(Data { item, kind, bytes });
        self.size = size;
        Ok(())
    }
    pub fn packed(&mut self, id: &str, purpose: &'static str, record: Record) -> Result<()> {
        self.add(id, purpose, 1, record.source_len, record.bytes)
    }
    pub fn settings(&mut self, bytes: &[u8]) -> Result<()> {
        if bytes.is_empty() || bytes.len() > LIMIT {
            return Err("Select a complete LT8 settings file up to 64 MB.".into());
        }
        self.add("1.2.1.1", "Selected settings", 3, bytes.len(), gzip(bytes))
    }
    pub fn text(&mut self, id: &str, purpose: &'static str, compressed: bool, value: &str) -> Result<()> {
        if value.len() > LIMIT {
            return Err(TOO_LARGE.into());
        }
        let bytes = latin1(value)?;
        if compressed {
            self.add(id, purpose, 3, bytes.len(), gzip(&bytes))
        } else {
            self.add(id, purpose, 0, bytes.len(), bytes)
        }
    }
    // TL407. The programs and the native target refer to a single,
    // local slot. Use one observed directory order consistently.
    fn ordered(&self) -> Result<Vec<&Data>> {
        const ORDER: [&str; 15] = [
            "0.1.0.0",
            "0.3.0.0",
            "0.4.0.0",
            "0.2.100.0",
            "0.6.0.0",
            "1.2.0.0",
            "1.2.1.2",
            "1.2.1.1",
            "1.7.0.0",
            "1.8.0.0",
            "1.9.0.0",
            "1.10.0.0",
            "1.11.0.0",
            "1.6.0.0",
            "0.2.0.0",
        ];
        let rows: Vec<_> =
            ORDER.into_iter().filter_map(|key| self.records.iter().find(|v| v.item.block == key)).collect();
        if rows.len() != self.records.len() || rows.is_empty() {
            return Err("Unknown or empty LT8 study directory.".into());
        }
        Ok(rows)
    }
    pub fn inventory(&self) -> Result<Vec<Item>> {
        Ok(self.ordered()?.into_iter().map(|r| r.item.clone()).collect())
    }
    pub fn validate(items: &[Item], bytes: &[u8]) -> Result<()> {
        let entries = super::compact(bytes)?;
        if entries.len() != items.len() {
            return Err("The record count changed during assembly.".into());
        }
        for (e, item) in entries.iter().zip(items) {
            let data = &bytes[e.payload_at..e.payload_at + e.stored as usize];
            let expected = match item.storage {
                "plain" => 0,
                "packed XML" => 1,
                "gzip" => 3,
                _ => return Err("Unknown record type.".into()),
            };
            if !e.live
                || e.id != item.block
                || e.kind != expected
                || e.stored as usize != item.stored_bytes
                || e.original as usize != item.original_bytes
                || super::super::digest(data) != item.sha256
            {
                return Err(format!("The {} record changed during assembly.", item.purpose));
            }
        }
        Ok(())
    }
    pub fn bytes(&self) -> Result<Vec<u8>> {
        let rows = self.ordered()?;
        let mut out = header(rows.len());
        out.reserve(self.size);
        for (i, r) in rows.into_iter().enumerate() {
            let entry = Entry {
                id: r.item.block.clone(),
                live: true,
                kind: r.kind,
                level: if r.kind == 0 { 0 } else { 9 },
                check: 0,
                payload_at: 0,
                stored: 0,
                original: 0,
            };
            append(&mut out, i, &entry, &r.bytes, r.item.original_bytes)?;
        }
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_the_directory_and_content_against_the_original_inventory() {
        let mut b = Bundle::default();
        assert!(b.bytes().is_err());
        b.text("0.2.0.0", "Part index", false, "XY").unwrap();
        assert!(b.text("0.2.0.0", "Repeated", true, "ABC").is_err());
        b.text("0.6.0.0", "Messages", true, " ").unwrap();
        let rows = b.inventory().unwrap();
        let data = b.bytes().unwrap();
        assert_eq!(rows[0].block, "0.6.0.0");
        assert_eq!(rows[1].block, "0.2.0.0");
        Bundle::validate(&rows, &data).unwrap();
        assert!(Bundle::validate(&rows[1..], &data).is_err());
        let mut changed = rows.clone();
        changed.swap(0, 1);
        assert!(Bundle::validate(&changed, &data).is_err());
        let mut changed = data.clone();
        let last = changed.len() - 6;
        // A byte swap retains the single-byte check. It still changes
        // the stored digest, so the inventory comparison must fail.
        changed.swap(last, last + 1);
        super::super::compact(&changed).unwrap();
        assert!(Bundle::validate(&rows, &changed).unwrap_err().contains("Part index"));
        assert!(Bundle::validate(&rows, &data[..last]).is_err());
        let mut wrong = Bundle::default();
        wrong.text("8.2.0.0", "Unknown", true, " ").unwrap();
        assert!(wrong.bytes().is_err());
        assert!(wrong.settings(&[]).is_err());
    }
}
