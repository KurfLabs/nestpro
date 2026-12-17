//! TL307–310, TU305–307. Check the alternate route on the drawing.
//! The normal post's reader finishes before this list. The destination
//! owns the height sample even when the previous cut changes.
use super::{Check, DEGREES, MM, Node, UNIT, distance, point, turn_error};
use crate::engine::tubecam::{face, geo, validate};

// A record repeats 3 coordinates, 2 vectors, 3 turned coordinates,
// the switch, wall, radius, 4 signed or cone angles and the front angle.
const BASE: usize = 13;
const FULL: usize = 20;

impl Check {
    pub fn require_travel(&self, cuts: usize, samples: usize) -> Result<(), String> {
        if let Some(e) = &self.error {
            return Err(e.clone());
        }
        if cuts == 0
            || self.forward_endpoints != 2 * cuts
            || self.reverse_endpoints != 2 * cuts
            || self.reverse_order.len() != cuts
        {
            return Err("Supply both complete travel lists and their endpoints.".into());
        }
        if self.forward_modes != cuts + 1 || self.reverse_modes != cuts + 1 {
            return Err("Check each travel request including the first and last move in both directions.".into());
        }
        if self.reverse_samples.len() != samples {
            return Err("Supply the selected target’s height sample on both approaches to each measured cut.".into());
        }
        if self.repeated_fields != self.front_angles + (FULL - 1) * (4 * cuts + samples) {
            return Err("Supply complete endpoint and height records, including wall and surface angles.".into());
        }
        if self.order_matches != Some(true) {
            return Err("Review the alternate order. Check that each scrap split stays before its opening.".into());
        }
        Ok(())
    }
    pub fn require_recorded_travel(&self, cuts: usize, samples: usize) -> Result<(), String> {
        self.require_travel(cuts, samples)?;
        if self.front_angles != 4 * cuts + samples {
            return Err("Supply the cutting-front angles at each endpoint and height sample.".into());
        }
        Ok(())
    }

    pub(super) fn record_mode(&mut self, m: &Node, i: usize, n: usize, to: usize, reverse: bool) -> Result<(), String> {
        let invalid = || format!("Move {} has a missing, repeated or invalid travel type.", i + 1);
        let Some(q) = m.child("tipo") else { return Err(invalid()) };
        if m.children("tipo").count() != 1 || !q.kids.is_empty() {
            return Err(invalid());
        }
        let kind = q.text.trim().parse::<i64>().map_err(|_| invalid())?;
        if !(if i == 0 {
            kind == 0
        } else if i == n {
            kind == 99
        } else {
            matches!(kind, 10 | 20)
        }) {
            return Err(invalid());
        }
        if reverse {
            self.reverse_modes += 1;
            if kind == 10 {
                self.reverse_down_before.push(to);
            }
        } else {
            self.forward_modes += 1
        }
        Ok(())
    }

    // TU306. Frames are also tested individually. Compare the copied
    // values directly, including switch state and local wall information.
    pub(super) fn same_point(&mut self, a: &Node, b: &Node, scale: f64) -> Result<(), String> {
        let (q, p) = (point(a), point(b));
        let mm = distance(q.p, p.p).max((q.y2d - p.y2d).hypot(q.z2d - p.z2d)) * scale;
        let direction = distance(q.v, p.v).max(distance(q.n, p.n));
        let turn = turn_error(q.a, p.a);
        self.max_position_error_mm = self.max_position_error_mm.max(mm);
        self.max_direction_error = self.max_direction_error.max(direction);
        self.max_turn_error_deg = self.max_turn_error_deg.max(turn);
        if !(mm <= MM && turn <= DEGREES && direction <= UNIT) {
            return Err("Check the position, turn, normal and tool direction.".into());
        }
        if a.text_at("accensione") != b.text_at("accensione") {
            return Err("The laser switches differ.".into());
        }
        self.repeated_fields += BASE;
        for (key, unit, tol) in [
            ("spessore", scale, MM),
            ("raggiatura", scale, MM),
            ("ang_xz", 1., DEGREES),
            ("ang_yz", 1., DEGREES),
            ("ang_vers_norm", 1., DEGREES),
            ("ang_vers_norm_SR", 1., DEGREES),
            ("ang_fronte", 1., DEGREES),
        ] {
            // Older records can omit individual columns. Never count
            // an implied zero as a checked measurement.
            let (Some(x), Some(y)) = (a.child(key), b.child(key)) else { continue };
            let read = |s: &Node| s.text.trim().parse::<f64>().ok().filter(|v| v.is_finite());
            let valid = read(x).zip(read(y)).is_some_and(|(x, y)| (x - y).abs() * unit <= tol);
            if !valid || !x.kids.is_empty() || !y.kids.is_empty() {
                let dimension = match key {
                    "spessore" => "wall depth",
                    "raggiatura" => "surface radius",
                    "ang_fronte" => "cutting-front angle",
                    _ => "tool angle",
                };
                return Err(format!("Check the {dimension}."));
            }
            self.repeated_fields += 1;
            self.front_angles += usize::from(key == "ang_fronte");
        }
        Ok(())
    }

    pub(super) fn alternate(
        &mut self,
        root: &Node,
        cuts: &[Node],
        targets: [&str; 2],
        scale: f64,
    ) -> Result<(), String> {
        let Some(rev) = root.child("rapidi_invertiti") else { return Ok(()) };
        let mut after = false;
        for g in &root.kids {
            if after
                && matches!(g.tag.as_str(), "info_tubo" | "info_pezzo" | "geometrie" | "rapidi" | "marcature_param")
            {
                return Err("The forward reader stops at the alternate list. Put all cutting data before it.".into());
            }
            after |= g.tag == "rapidi_invertiti";
        }
        if self.reverse_order.is_empty() {
            return Ok(());
        }
        self.compare_order(cuts);
        let Some(fwd) = root.child("rapidi") else { return Ok(()) };
        if self.forward_endpoints != 2 * cuts.len() {
            return Ok(());
        }
        for i in 0..=cuts.len() {
            let to = self.reverse_order.get(i).copied().unwrap_or(0);
            let incoming = if to == 0 { cuts.len() } else { to - 1 };
            let a = sample(&fwd.kids[incoming], targets).map_err(|e| format!("Forward move {}. {e}", incoming + 1))?;
            let b = sample(&rev.kids[i], targets).map_err(|e| format!("Reverse move {}. {e}", i + 1))?;
            match (a, b) {
                (Some(x), Some(y)) if to != 0 => {
                    self.same_point(x, y, scale)
                        .map_err(|e| format!("Reverse height sample for cut {to} differs. {e}"))?;
                    self.reverse_samples.push(to);
                }
                (None, None) => {}
                _ if to == 0 => return Err("The last move has no cut for a height sample.".into()),
                _ => {
                    return Err(format!(
                        "Only one approach to cut {to} has a height sample. Compare both travel lists."
                    ));
                }
            }
        }
        Ok(())
    }

    fn compare_order(&mut self, cuts: &[Node]) {
        // TL310. Check a descending walk without reversing any of
        // the cutting strokes. Leave unknown open cuts unassessed.
        let mut left = cuts.len();
        while left > 0 {
            let at = cuts.len() - left;
            if left >= 2 && cuts[left - 2].int("tipogeo") == i64::from(geo::OPEN) {
                let split = &cuts[left - 2];
                if cuts[left - 1].int("tipogeo") != i64::from(geo::CLOSED)
                    || !split.child("facce").is_some_and(|n| {
                        !n.kids.is_empty()
                            && n.kids.iter().all(|f| f.int("tipo_faccia") == i64::from(face::SCRAP_SPLIT))
                    })
                {
                    return;
                }
                if self.reverse_order[at..at + 2] != [left - 1, left] {
                    self.order_matches = Some(false);
                    return;
                }
                self.split_pairs += 1;
                left -= 2;
            } else {
                if !matches!(cuts[left - 1].int("tipogeo"), 1 | 2 | 4 | 5) {
                    return;
                }
                if self.reverse_order[at] != left {
                    self.order_matches = Some(false);
                    return;
                }
                left -= 1;
            }
        }
        self.order_matches = Some(true);
    }
}

fn sample<'a>(m: &'a Node, [id, base]: [&str; 2]) -> Result<Option<&'a Node>, String> {
    if m.children("funzioni").count() > 1 {
        return Err("Repeated travel function group.".into());
    }
    let Some(target) = validate::machine(m.child("funzioni"), id, base)? else { return Ok(None) };
    let mut entries = target.children("funzione");
    let Some(f) = entries.next() else { return Ok(None) };
    if entries.next().is_some() || f.attr("id").map(str::trim) != Some("5") {
        return Err("Expected a single height sampling function on this approach.".into());
    }
    let invalid = || "Supply a single measured height point for this approach.".to_string();
    let unique = |p: &'a Node, tag: &'static str| {
        let mut nodes = p.children(tag);
        match (nodes.next(), nodes.next()) {
            (Some(q), None) => Ok(q),
            _ => Err(invalid()),
        }
    };
    let params = unique(f, "parametri")?;
    let param = unique(params, "parametro")?;
    let pt = unique(param, "punto")?;
    if params.kids.len() != 1
        || params.attr("n").map(str::trim) != Some("1")
        || param.attr("id").map(str::trim) != Some("0")
        || unique(param, "tipo_parametro")?.text.trim() != "5"
        || pt.attr("id").map(str::trim) != Some("1")
    {
        return Err(invalid());
    }
    Ok(Some(pt))
}
