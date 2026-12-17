//! TL106–107, TL188. A tab may span several consecutive faces. Count
//! its record once. Only the following lead may restart the cut.
use super::{CamContour, Node, TubeCam, face, geo, validate};
use std::collections::BTreeSet;

impl TubeCam {
    /// Actual interruptions, including standard tabs without a saved list.
    pub fn path_tabs(&self) -> [usize; 2] {
        let mut counts = [0, 0];
        for c in &self.contours {
            let mut tab = false;
            for f in &c.faces {
                if !tab && f.kind == face::JOINT {
                    counts[usize::from(f.optional_joint)] += 1;
                }
                tab = f.kind == face::JOINT;
            }
        }
        counts
    }

    pub fn joint_counts(&self) -> [usize; 2] {
        let mut counts = [0, 0];
        for c in &self.contours {
            for (i, n) in c.joints.iter().enumerate() {
                counts[i] += n;
            }
        }
        counts
    }
}

pub(super) fn read(g: &Node, c: &mut CamContour) -> Result<(), String> {
    let group = g.child("microgiunzioni");
    if g.children("microgiunzioni").count() > 1 {
        return Err("Repeated micro-joint list. Export the cut again.".into());
    }
    let mut used = vec![false; c.faces.len()];
    let mut seen = BTreeSet::new();
    if let Some(group) = group {
        validate::count(group, group.kids.len())?;
        if !matches!(group.text.trim(), "" | "0") {
            return Err("Incomplete micro-joint list.".into());
        }
        for joint in &group.kids {
            if joint.tag != "microgiunzione"
                || joint.children("modalita").count() != 1
                || joint.children("facce").count() != 1
            {
                return Err("Each micro-joint needs one mode and its face list.".into());
            }
            if let Some(id) = joint.attr("id") {
                let id = id.trim().parse::<usize>().map_err(|_| "Invalid micro-joint number.")?;
                if !seen.insert(id) {
                    return Err("Repeated micro-joint number.".into());
                }
            }
            let optional = match joint.text_at("modalita").as_str() {
                "0" | "1" => false,
                "2" => true,
                _ => return Err("Unknown micro-joint mode. Check the CAM export.".into()),
            };
            let faces = joint.child("facce").unwrap();
            validate::count(faces, faces.kids.len())?;
            if faces.kids.is_empty() {
                return Err("A micro-joint has no faces.".into());
            }
            let mut previous = None;
            for item in &faces.kids {
                let i = item
                    .attr("id")
                    .and_then(|s| s.trim().parse::<usize>().ok())
                    .and_then(|n| n.checked_sub(1))
                    .filter(|&i| i < c.faces.len() && item.tag == "faccia")
                    .ok_or("A micro-joint refers to an unknown face.")?;
                if used[i] || previous.is_some_and(|n| n + 1 != i) || c.faces[i].kind != face::JOINT {
                    return Err("A micro-joint must refer to a unique run of consecutive joint faces.".into());
                }
                c.faces[i].optional_joint = optional;
                used[i] = true;
                previous = Some(i);
            }
            c.joints[usize::from(optional)] += 1;
        }
    }
    let mut runs = 0;
    for (i, f) in c.faces.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| c.faces[j].kind);
        let next = c.faces.get(i + 1);
        if f.kind == face::JOINT {
            if c.kind == geo::MARK {
                return Err(
                    "A marking cannot contain micro-joints. Remove the tab or change the path to cutting.".into(),
                );
            }
            if group.is_some() && !used[i] {
                return Err("The micro-joint list does not cover every joint face.".into());
            }
            if prev != Some(face::JOINT) {
                runs += 1;
            }
            if !prev.is_some_and(|k| (10..20).contains(&k)) || !f.points.windows(2).any(|v| v[0].p != v[1].p) {
                return Err("A micro-joint needs a preceding cut and a path of positive length.".into());
            }
            if let Some(n) = next {
                if n.kind != face::JOINT && !matches!(n.kind, 5..=7) && !n.is_exit() && n.start.laser != 1 {
                    return Err("A cut after a micro-joint needs a restart lead or a laser-on point.".into());
                }
            }
        } else if matches!(f.kind, 5..=7)
            && (!matches!(prev, Some(5..=7 | face::JOINT))
                || !next.is_some_and(|n| matches!(n.kind, 5..=7 | 10 | 12 | 13)))
        {
            return Err("A micro-joint restart lead must connect a tab to the next cutting face.".into());
        }
    }
    if group.is_some() && runs != c.joints.iter().sum::<usize>() {
        return Err("Adjacent micro-joint faces need one shared record.".into());
    }
    Ok(())
}
