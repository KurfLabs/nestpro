//! TU273–277. Prove what survives a new part's forward CAM round trip.
//! This checks the app against its own second read. A comparison with an
//! independently programmed part still belongs to the paired BPF review.
use super::{DATE, Machine, lt8, lt8calc};
use crate::engine::{
    bpf::{self, repack::draft},
    tubecam::{self, FrameCheck, TubeCam},
};
use serde::Serialize;

#[derive(Serialize, Debug, Default)]
pub struct Check {
    pub status: &'static str,
    pub error: Option<String>,
    pub cuts: usize,
    pub faces: usize,
    pub points: usize,
    pub moves: usize,
    pub samples: usize,
    pub head_down_requests: usize,
    pub reverse_assumption: &'static str,
    pub joints: [usize; 2],
    pub supports: usize,
    pub cam_sha256: String,
    pub packed_bytes: usize,
    pub xml_bytes: usize,
    pub streams: usize,
    pub fields_match: bool,
    pub frames: FrameCheck,
    pub stock: Option<tubecam::stock::Check>,
    pub calculations_match: bool,
    pub matched_outputs: usize,
    pub outputs: Vec<Comparison>,
}

#[derive(Serialize, Debug)]
pub struct Comparison {
    pub output: &'static str,
    pub bytes: usize,
    pub readback_bytes: usize,
    pub matches: bool,
    pub first_different_line: Option<usize>,
}

impl Check {
    pub fn message(&self) -> String {
        if let Some(error) = &self.error {
            return format!("CAM check {}. {error}", self.status);
        }
        format!(
            "{} positions and all {} outputs agree after reading the new CAM.",
            self.frames.points, self.matched_outputs
        )
    }
    #[cfg(test)]
    pub(super) fn run(
        cam: &TubeCam,
        machine: &Machine,
        posted: &lt8::Posted,
        stock: (&str, &str, Option<&str>),
    ) -> Self {
        Self::prepare(cam, machine, posted, stock).0
    }

    // TU596. Only the package check needs the bytes after inspection.
    pub(super) fn prepare(
        cam: &TubeCam,
        machine: &Machine,
        posted: &lt8::Posted,
        stock: (&str, &str, Option<&str>),
    ) -> (Self, Option<draft::Record>) {
        let faces = cam.contours.iter().flat_map(|g| &g.faces);
        let mut report = Self {
            status: "unverified",
            cuts: cam.contours.len(),
            faces: faces.clone().count(),
            points: faces.map(|f| f.points.len()).sum(),
            moves: cam.rapids.len(),
            samples: cam.rapids.iter().map(|r| r.sampling.len()).sum(),
            reverse_assumption: "Estimated reverse order with lifted transfers. Only the forward route is posted.",
            head_down_requests: cam.rapids.iter().filter(|r| r.kind == 10).count(),
            joints: cam.joint_counts(),
            supports: cam.envelope.len(),
            ..Default::default()
        };
        let record = match report.inspect(cam, machine, posted, stock) {
            Ok(record) => {
                report.status = "match";
                Some(record)
            }
            Err(e) => {
                report.error = Some(e);
                None
            }
        };
        (report, record)
    }
    fn restored(&mut self, cam: &TubeCam, bytes: &[u8]) -> Result<TubeCam, String> {
        let xml = bpf::unpack_xml(bytes)?;
        let xml = std::str::from_utf8(&xml).map_err(|_| "Unreadable CAM text.")?;
        let root = tubecam::parse_xml(xml)?;
        let mut read = tubecam::from_root(&root, "", "")?;
        self.stock = Some(tubecam::stock::Check::inspect(&root, cam));
        if let Some(check) = self.stock.as_ref().filter(|check| check.status != "match") {
            self.status = "different";
            return Err(check.error.clone().unwrap_or_else(|| "Check the CAM stock records.".into()));
        }
        // TU310. Height samples occur in both lists, as do the two
        // approaches to each cut. Count numbered records separately.
        let expected = self.points + self.faces + 2 * self.samples;
        if read.xml_version != draft::VERSION
            || read.machine_id != draft::SLOT
            || read.source_machines != 1
            || read.source_points != expected
            || read.frame_check.face_starts != self.faces
            || read.frame_check.points != expected + 4 * self.cuts
            || read.frame_check.reverse_points != 2 * self.cuts + self.samples
        {
            self.status = "different";
            return Err("The CAM header, target or point counts changed on read-back.".into());
        }
        // Subtract only the extra metadata introduced by this exchange.
        // Every dimension, choice, face and travel point must stay intact.
        self.frames = std::mem::take(&mut read.frame_check);
        // TU287. These extra records must agree with the first drawing
        // independently. Put the exact input records back for posting.
        let centre = read.stock_centre.take();
        let planes = read.resting_planes.take();
        read.xml_version.clear();
        read.machine_id.clear();
        read.source_points = 0;
        read.source_machines = 0;
        if &read != cam {
            self.status = "different";
            if let Some(i) = read.contours.iter().zip(&cam.contours).position(|(a, b)| a != b) {
                return Err(format!("Cut {} changed on CAM read-back. Check its options and path.", i + 1));
            }
            if let Some(i) = read.rapids.iter().zip(&cam.rapids).position(|(a, b)| a != b) {
                return Err(format!("Move {} changed on CAM read-back. Check its travel and height sampling.", i + 1));
            }
            return Err("The part or stock fields changed on CAM read-back.".into());
        }
        self.fields_match = true;
        let travel = &self.frames.travel;
        if let Err(reason) = travel.require_recorded_travel(self.cuts, self.samples) {
            self.status = "different";
            return Err(reason);
        }
        if !travel.reverse_down_before.is_empty() {
            self.status = "different";
            return Err("The estimated reverse list did not retain lifted transfers.".into());
        }
        if !self.frames.matches()
            || self.frames.complete_angles != self.frames.points
            || self.frames.front_angles != self.frames.points
            || self.frames.incomplete_peaks != 0
            || self.frames.angle_peaks != 2 * (self.cuts + self.faces + 1)
            || self.frames.signed_limits != 4 * (self.cuts + self.faces + 1)
            || self.frames.incomplete_limits != 0
            || self.frames.travel.head_flags != 2 * self.cuts
            || self.frames.travel.requested_transfers != self.head_down_requests
        {
            self.status = "different";
            return Err(self.frames.error.clone().unwrap_or_else(|| "Check the angles of the restored path.".into()));
        }
        // Restore the reader's actual header before the second post.
        read.stock_centre = centre;
        read.resting_planes = planes;
        read.xml_version = draft::VERSION.into();
        read.machine_id = draft::SLOT.into();
        read.source_machines = 1;
        read.source_points = expected;
        read.frame_check = self.frames.clone();
        Ok(read)
    }
    fn compare(&mut self, output: &'static str, before: Option<&str>, after: Option<&str>) {
        if before.is_none() && after.is_none() {
            return;
        }
        let matches = before == after;
        self.matched_outputs += usize::from(matches);
        let (first, second) = (before.unwrap_or(""), after.unwrap_or(""));
        let first_different_line = (!matches).then(|| {
            let mut line = 1;
            for (a, b) in first.split_inclusive('\n').zip(second.split_inclusive('\n')) {
                if a != b {
                    break;
                }
                line += 1;
            }
            line
        });
        self.outputs.push(Comparison {
            output,
            bytes: first.len(),
            readback_bytes: second.len(),
            matches,
            first_different_line,
        });
    }
    fn inspect(
        &mut self,
        cam: &TubeCam,
        m: &Machine,
        posted: &lt8::Posted,
        stock: (&str, &str, Option<&str>),
    ) -> Result<draft::Record, String> {
        let record = draft::encode(cam)?;
        self.cam_sha256 = bpf::digest(&record.bytes);
        self.packed_bytes = record.bytes.len();
        self.xml_bytes = record.source_len;
        self.streams = record.streams;
        let read = self.restored(cam, &record.bytes)?;
        let second = lt8::inspect(&read, m, DATE, lt8::trace::Level::Off)?;
        let trim = lt8::straight_trim(&read, m, DATE)?;
        let support = lt8calc::support_table(&read, m)?;
        let weld = lt8::weld_eligible(&read).then(|| lt8::weld_clean(&read, m, DATE)).transpose()?;
        self.calculations_match = posted.facts == second.facts;
        self.compare("Main", Some(&posted.main), Some(&second.main));
        self.compare("Straight trim", Some(stock.0), Some(&trim.main));
        self.compare("Supports", Some(stock.1), Some(&support));
        self.compare("Scrap", Some(&posted.scrap), Some(&second.scrap));
        self.compare("Weld pre-clean", stock.2, weld.as_deref());
        if let Some(bad) = self.outputs.iter().find(|o| !o.matches) {
            self.status = "different";
            return Err(format!(
                "Check {} at line {} after reading CAM.",
                bad.output,
                bad.first_different_line.unwrap_or(1)
            ));
        }
        if !self.calculations_match {
            self.status = "different";
            return Err("The post calculations changed after reading CAM.".into());
        }
        Ok(record)
    }
}
