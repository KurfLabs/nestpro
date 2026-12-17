//! TU267–271. A paired calculation can pass the text check but differ
//! on disk. Account for every supplier before comparing stored bytes.
use super::{
    Programs,
    bpf::repack::{self, Source, Storage},
    indexes,
    input::Input,
    outputs,
};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Rebuild {
    pub status: &'static str,
    pub error: Option<String>,
    pub generated_fields: usize,
    pub retained_fields: usize,
    pub program_dates: usize,
    pub support_timer: bool,
    pub storage: Option<Storage>,
}

type Plan = BTreeMap<String, Source>;

fn plan(input: &Input<'_>, programs: &Programs, report: &mut Rebuild) -> Result<Plan, String> {
    let slot = input.slot;
    let mut plan = BTreeMap::new();
    plan.insert("0.1.0.0".into(), Source::Document);
    // TU370. Rebuild from the cuts wherever the end check applies.
    // Older inputs still support the original storage-only comparison.
    let ends = if input.end_check.nesting_checked && input.end_check.packed_match.is_some() {
        Source::Nesting(input.end_check.encode()?)
    } else {
        Source::Document
    };
    plan.insert("0.3.0.0".into(), ends);
    let shifts =
        input.initial_offsets.as_ref().map_or(Source::Input, |text| Source::Text("initial-offsets", text.clone()));
    plan.insert("0.4.0.0".into(), shifts);
    for id in ["0.2.100.0".into(), format!("{slot}.2.1.1")] {
        plan.insert(id, Source::Input);
    }
    // TL282. Reproduce a clean pair of message bodies, never copy
    // diagnostic text from a previous run.
    plan.insert("0.6.0.0".into(), Source::Text("messages", " ".into()));
    plan.insert(format!("{slot}.6.0.0"), Source::Text("messages", " \r\n\r\n".into()));
    let v = &programs.verification;
    let facts = v.calculated.as_ref().ok_or("No calculated values for the indexes.")?;
    for record in indexes::rebuild::build(input, facts)? {
        report.generated_fields += record.generated;
        report.retained_fields += record.retained;
        plan.insert(record.id, Source::Text("index", record.xml));
    }
    // Only volatile values already validated by the program comparison
    // may be aligned. The review itself keeps the zero timer.
    for (i, check) in v.outputs.iter().enumerate() {
        let Some(body) = programs.text(i) else { continue };
        let text = if i == 2 && check.aligned == Some("calculation_seconds") {
            let original = input.reference(9)?.ok_or("Check the support timer.")?;
            let seconds = outputs::duration(&original).ok_or("Invalid support timer.")?;
            report.support_timer = true;
            body.replacen(";Calculation time: 0s", &format!(";Calculation time: {seconds}s"), 1)
        } else {
            report.program_dates += usize::from(check.aligned == Some("date_time"));
            body.to_owned()
        };
        plan.insert(format!("{slot}.{}.0.0", i + 7), Source::Text("post", text));
    }
    Ok(plan)
}

impl Rebuild {
    pub(super) fn check(input: &Input<'_>, programs: &Programs) -> Self {
        let mut r = Self { status: "unverified", ..Self::default() };
        match plan(input, programs, &mut r).and_then(|p| repack::compare(input.bytes, p)) {
            Ok(storage) => {
                let n = storage.checks.len();
                r.status = if storage.readback_matches
                    && storage.layout_matches
                    && storage.payloads_matched == n
                    && storage.original_sizes_matched == n
                {
                    "match"
                } else {
                    "different"
                };
                if let Some(c) = storage
                    .checks
                    .iter()
                    .find(|c| !c.stored_match || c.recorded_size != c.calculated_size || !c.readback_match)
                {
                    let reason = if !c.readback_match {
                        "read-back"
                    } else if c.recorded_size != c.calculated_size {
                        "recorded size"
                    } else {
                        "stored bytes"
                    };
                    r.error = Some(format!("Check the {reason} for block {}.", c.block));
                } else if !storage.layout_matches {
                    r.error = Some("Check directory fields, sizes and block headers.".into());
                }
                r.storage = Some(storage);
            }
            Err(e) => r.error = Some(e),
        }
        r
    }
    pub fn message(&self) -> String {
        if let Some(s) = &self.storage {
            let n = s.checks.len();
            format!(
                "{} of {n} stored payloads, {} of {n} sizes. Layout {}. Read-back {}. {} fields generated, {} retained.",
                s.payloads_matched,
                s.original_sizes_matched,
                if s.layout_matches { "agrees" } else { "differs" },
                if s.readback_matches { "agrees" } else { "differs" },
                self.generated_fields,
                self.retained_fields
            )
        } else {
            "Stored records could not be rebuilt.".into()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Totals {
    pub compared: usize,
    pub matched: usize,
    pub read_back: usize,
    pub matching_layouts: usize,
    pub records: usize,
    pub matching_payloads: usize,
    pub matching_sizes: usize,
    pub gzip_members: usize,
    pub xml_streams: usize,
    pub empty_xml_columns: usize,
    pub generated_fields: usize,
    pub retained_fields: usize,
    pub program_dates: usize,
    pub support_timers: usize,
    pub source_bytes: usize,
    pub rebuilt_bytes: usize,
    pub ignored_bytes: usize,
}

impl Totals {
    pub(super) fn add(&mut self, r: &Rebuild) {
        self.compared += 1;
        self.matched += usize::from(r.status == "match");
        self.generated_fields += r.generated_fields;
        self.retained_fields += r.retained_fields;
        self.program_dates += r.program_dates;
        self.support_timers += usize::from(r.support_timer);
        if let Some(s) = &r.storage {
            self.read_back += usize::from(s.readback_matches);
            self.matching_layouts += usize::from(s.layout_matches);
            self.records += s.checks.len();
            self.matching_payloads += s.payloads_matched;
            self.matching_sizes += s.original_sizes_matched;
            self.gzip_members += s.gzip_members;
            self.xml_streams += s.xml_streams;
            self.empty_xml_columns += s.empty_xml_columns;
            self.source_bytes += s.source_bytes;
            self.rebuilt_bytes += s.rebuilt_bytes;
            self.ignored_bytes += s.ignored_bytes;
        }
    }
}

// Exercise the alternate storage check with a self-contained fictitious
// part. An internal round trip does not count as a reference program.
#[cfg(test)]
pub(crate) fn fixture_record() -> Vec<u8> {
    let start = super::fixture::compact(|items| {
        for (id, tag) in [("0.2.0.0", "SourceFile"), ("1.2.0.0", "P.P.Comments")] {
            let xml = &mut items.iter_mut().find(|(k, _)| k == id).unwrap().1;
            *xml = xml.replace("</index>", &format!("<{tag}>DEMO</{tag}></index>"));
        }
        let table = &mut items.iter_mut().find(|(k, _)| k == "1.9.0.0").unwrap().1;
        *table = table.replace("Calculation time: 0s", "Calculation time: 0.123s");
    });
    pack_fixture(&start)
}

#[cfg(test)]
pub(super) fn pack_fixture(start: &[u8]) -> Vec<u8> {
    let input = Input::read(start, None).unwrap();
    let programs = super::review(start, None).unwrap();
    let records = plan(&input, &programs, &mut Rebuild::default()).unwrap();
    repack::fixture(start, records).unwrap()
}
