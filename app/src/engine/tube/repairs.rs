//! TU165–168. Keep a record of what an editable copy needed at
//! import time. Later edits do not alter the history of that copy.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum EndAdjustment {
    Radius,
    Wall,
    Bridge,
    Retrace,
    PostedJoin,
    MeasuredGauge,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EndRepair {
    /// Cut and product contact numbers counted from one.
    pub cut: usize,
    pub point: usize,
    pub kind: EndAdjustment,
    pub amount_mm: f64,
    /// TU860. One-based move in the verified source main program.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program_line: Option<usize>,
    /// TU864. Prepared sample number in that cut, including lead moves.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepared_point: Option<usize>,
    /// Original outside station from the top and axial setback.
    pub at_mm: [f64; 2],
    /// The other end of a proposed join or a doubled-back edge.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to_mm: Option<[f64; 2]>,
}

impl EndRepair {
    pub fn description(&self) -> String {
        let what = match self.kind {
            EndAdjustment::Radius => "Project to outside",
            EndAdjustment::Wall => "Use nominal wall",
            EndAdjustment::Bridge => "Join missing span",
            EndAdjustment::Retrace => "Remove retrace",
            EndAdjustment::PostedJoin => "Use posted endpoint",
            EndAdjustment::MeasuredGauge => "Measured CAM gauge differs by",
        };
        let location = |[u, d]: [f64; 2]| format!("{u:.4}, {d:.4}");
        let mut at = location(self.at_mm);
        if let Some(q) = self.to_mm {
            at.push_str(&format!(" to {}", location(q)));
        }
        if let Some(n) = self.program_line {
            at.push_str(&format!("  ·  Main line {n}"));
        }
        format!("Cut {} · point {} · {} {:.6} mm · {}", self.cut, self.point, what, self.amount_mm, at)
    }
}
