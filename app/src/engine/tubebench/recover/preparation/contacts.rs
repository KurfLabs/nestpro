//! TL266, TU235. Give every product contact a fixed place in the
//! comparison. A face can repeat a contact without printing a move.
use super::{Cut, POSITION_MM, Serialize, TOOL_DEGREES, V3, distance, product};

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Peak {
    /// One-based within the product path. Includes repeated contacts.
    pub contact: usize,
    pub gap: f64,
}
impl Peak {
    fn include(&mut self, contact: usize, gap: f64) {
        if self.contact == 0 || gap > self.gap {
            *self = Self { contact, gap };
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Gaps {
    pub position_mm: Peak,
    pub tool_degrees: Peak,
    pub normal_degrees: Peak,
}

/// TU316. Compare the incoming CAM field at like-for-like product
/// contacts only. A matching position alone says nothing about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Front {
    pub status: &'static str,
    pub compared: usize,
    pub missing: usize,
    pub different: usize,
    pub first_difference: Option<usize>,
    pub peak_degrees: Peak,
}

impl Front {
    fn new() -> Self {
        Self {
            status: "unaligned",
            compared: 0,
            missing: 0,
            different: 0,
            first_difference: None,
            peak_degrees: Peak::default(),
        }
    }
    fn include(&mut self, contact: usize, a: &crate::lt8::trace::Point, b: &crate::lt8::trace::Point) {
        let pair = a
            .cam_front_degrees
            .zip(b.cam_front_degrees)
            .filter(|(x, y)| !a.joined && !b.joined && x.is_finite() && y.is_finite() && (x - y).is_finite());
        let Some((x, y)) = pair else {
            self.missing += 1;
            return;
        };
        self.compared += 1;
        let gap = (x - y).abs();
        self.peak_degrees.include(contact, gap);
        // TU316. A signed angle, without wrapping or absolute values.
        if gap > 0.0001 {
            self.different += 1;
            self.first_difference.get_or_insert(contact);
        }
    }
    fn finish(&mut self) {
        self.status = if self.different > 0 {
            "different"
        } else if self.missing > 0 || self.compared == 0 {
            "missing"
        } else {
            "match"
        };
    }
    pub fn note(&self) -> String {
        if self.status == "unaligned" {
            return "Compare the ordered contacts and face divisions before comparing cutting-front angles.".into();
        }
        if self.compared == 0 {
            return format!("Missing cutting-front angles at {} product contacts.", self.missing);
        }
        format!(
            "Cutting-front angles  ·  {} compared  ·  {} missing  ·  {} differ  ·  largest gap {:.5}° at contact {}.",
            self.compared, self.missing, self.different, self.peak_degrees.gap, self.peak_degrees.contact
        )
    }
}

/// TU816. Compare the two CAM readings, independently of the
/// first wall reached by a ray through the uncut stock.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Depth {
    pub status: &'static str,
    pub compared: usize,
    pub missing: usize,
    pub unspecified_splits: usize,
    pub first_missing: Option<usize>,
    pub different: usize,
    pub first_difference: Option<usize>,
    pub peak_mm: Peak,
}

impl Depth {
    fn new() -> Self {
        Self { status: "unaligned", ..Self::default() }
    }

    fn include(&mut self, contact: usize, a: &crate::lt8::trace::Point, b: &crate::lt8::trace::Point) {
        if a.split_gauge_unset
            && b.split_gauge_unset
            && a.saved_wall_mm.is_none()
            && b.prepared_wall_mm.is_none()
            && !a.joined
            && !b.joined
        {
            self.unspecified_splits += 1;
            return;
        }
        let pair = a
            .saved_wall_mm
            .zip(b.prepared_wall_mm)
            .filter(|&(x, y)| !a.joined && !b.joined && x.is_finite() && y.is_finite() && x > 0. && y > 0.);
        let Some((x, y)) = pair else {
            self.missing += 1;
            self.first_missing.get_or_insert(contact);
            return;
        };
        self.compared += 1;
        let gap = (x - y).abs();
        self.peak_mm.include(contact, gap);
        if gap > crate::engine::tubebench::walls::BAND {
            self.different += 1;
            self.first_difference.get_or_insert(contact);
        }
    }

    fn finish(&mut self) {
        self.status = if self.different > 0 {
            "different"
        } else if self.missing > 0 || self.compared + self.unspecified_splits == 0 {
            "missing"
        } else {
            "match"
        };
    }

    fn note(&self) -> String {
        if self.status == "unaligned" {
            return "Align product contacts and face divisions before comparing CAM gauges.".into();
        }
        let mut text = format!(
            "CAM gauge  ·  {} compared  ·  {} missing  ·  {} differ.",
            self.compared, self.missing, self.different
        );
        if self.unspecified_splits > 0 {
            text.push_str(&format!(
                " {} scrap split contacts explicitly blank on both paths.",
                self.unspecified_splits
            ));
        }
        if let Some(i) = self.first_missing {
            text.push_str(&format!(" First missing at contact {i}."));
        }
        if let Some(i) = self.first_difference {
            text.push_str(&format!(" First difference at contact {i}."));
        }
        if self.compared > 0 {
            text.push_str(&format!(" Largest gap {:.6} mm at contact {}.", self.peak_mm.gap, self.peak_mm.contact));
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Check {
    pub original: usize,
    pub prepared: usize,
    pub original_faces: usize,
    pub prepared_faces: usize,
    pub first_changed_face: Option<usize>,
    pub first_failed_contact: Option<usize>,
    /// TU245. The full trace includes the leads, exits and tab moves.
    pub original_point: Option<usize>,
    pub prepared_point: Option<usize>,
    pub gaps: Option<Gaps>,
    pub front: Front,
    pub depths: Depth,
}

fn degrees(a: V3, b: V3) -> Option<f64> {
    let norm = distance(a, [0.; 3]) * distance(b, [0.; 3]);
    if norm <= 0. || !norm.is_finite() {
        return None;
    }
    let cosine = (a[0] * b[0] + a[1] * b[1] + a[2] * b[2]) / norm;
    cosine.is_finite().then(|| cosine.clamp(-1., 1.).acos().to_degrees())
}

fn trace_point(c: &Cut, mut contact: usize) -> Option<usize> {
    let mut before = 0;
    for f in &c.faces {
        if product(f) {
            if contact <= f.path.len() {
                return Some(before + contact);
            }
            contact -= f.path.len();
        }
        before += f.path.len();
    }
    None
}

impl Check {
    pub(super) fn compare(a: &Cut, b: &Cut) -> Self {
        let mut result = Self::scan(a, b);
        if let Some(index) = result.first_failed_contact {
            result.original_point = trace_point(a, index);
            result.prepared_point = trace_point(b, index);
        }
        result
    }

    fn scan(a: &Cut, b: &Cut) -> Self {
        let faces = |c: &Cut| c.faces.iter().filter(|f| product(f)).map(|f| (f.code, f.path.len())).collect::<Vec<_>>();
        let l = faces(a);
        let r = faces(b);
        let mut result = Self {
            original: l.iter().map(|q| q.1).sum(),
            prepared: r.iter().map(|q| q.1).sum(),
            original_faces: l.len(),
            prepared_faces: r.len(),
            first_changed_face: (0..l.len().max(r.len())).find(|&i| l.get(i) != r.get(i)).map(|i| i + 1),
            first_failed_contact: None,
            original_point: None,
            prepared_point: None,
            gaps: None,
            front: Front::new(),
            depths: Depth::new(),
        };
        if result.original == 0 || result.original != result.prepared {
            return result;
        }
        let left = a.faces.iter().filter(|f| product(f)).flat_map(|f| &f.path);
        let right = b.faces.iter().filter(|f| product(f)).flat_map(|f| &f.path);
        let mut gaps = Gaps::default();
        let mut front = Front::new();
        let mut depths = Depth::new();
        for (i, (u, v)) in left.zip(right).enumerate() {
            let pos = distance(u.position_mm, v.position_mm);
            let (Some(tool), Some(normal)) = (degrees(u.tool, v.tool), degrees(u.normal, v.normal)) else {
                result.first_failed_contact.get_or_insert(i + 1);
                return result;
            };
            if !pos.is_finite() {
                result.first_failed_contact.get_or_insert(i + 1);
                return result;
            }
            if pos > POSITION_MM || tool > TOOL_DEGREES || normal > TOOL_DEGREES {
                result.first_failed_contact.get_or_insert(i + 1);
            }
            front.include(i + 1, u, v);
            depths.include(i + 1, u, v);
            gaps.position_mm.include(i + 1, pos);
            gaps.tool_degrees.include(i + 1, tool);
            gaps.normal_degrees.include(i + 1, normal);
        }
        result.gaps = Some(gaps);
        if result.matches() && result.same_faces() {
            front.finish();
            result.front = front;
            depths.finish();
            result.depths = depths;
        }
        result
    }
    pub(super) fn matches(&self) -> bool {
        self.gaps.is_some() && self.first_failed_contact.is_none()
    }
    pub(super) fn front_angles(&self) -> bool {
        self.front.status == "match"
    }
    pub(super) fn depths(&self) -> bool {
        self.depths.status == "match"
    }
    pub(super) fn same_faces(&self) -> bool {
        self.original > 0 && self.first_changed_face.is_none()
    }
    pub fn note(&self) -> String {
        let mut message = format!(
            "Product contacts {} → {}. Faces {} → {}.",
            self.original, self.prepared, self.original_faces, self.prepared_faces
        );
        if let Some(i) = self.first_changed_face {
            message.push_str(&format!(" First changed face {i}."));
        }
        if let Some(i) = self.first_failed_contact {
            message.push_str(&format!(" Check contact {i}."));
            if let (Some(l), Some(r)) = (self.original_point, self.prepared_point) {
                message.push_str(&format!(" Saved point {l}, new point {r}."));
            }
        }
        if let Some(g) = &self.gaps {
            message.push_str(&format!(
                " Largest gaps {:.5} mm at {}, tool {:.4}° at {}, normal {:.4}° at {}.",
                g.position_mm.gap,
                g.position_mm.contact,
                g.tool_degrees.gap,
                g.tool_degrees.contact,
                g.normal_degrees.gap,
                g.normal_degrees.contact
            ));
        }
        message.push(' ');
        message.push_str(&self.front.note());
        message.push(' ');
        message.push_str(&self.depths.note());
        message
    }
}
