//! TU248. Read one connected closed shell. Edge and face identity are
//! topological. Coincident endpoints alone never sew separated faces.
use super::{
    Result,
    geometry::{Curve, Model, Surface, V},
    p21::{Document, Id, Value},
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

#[derive(Clone, Copy, Debug)]
pub(super) struct Use {
    pub ids: [Id; 2],
    pub curve: Curve,
    pub forward: bool,
    pub other: usize,
}
impl Use {
    pub fn at(self, t: f64) -> V {
        self.curve.at(if self.forward { t } else { 1. - t })
    }
    pub fn tangent(self, t: f64) -> Result<V> {
        if self.forward { self.curve.tangent(t) } else { Ok(-self.curve.tangent(1. - t)?) }
    }
}
#[derive(Debug)]
pub(super) struct Face {
    pub id: Id,
    pub surface: Surface,
    pub wires: Vec<Vec<Use>>,
}
impl Face {
    pub fn edges(&self) -> impl Iterator<Item = &Use> {
        self.wires.iter().flatten()
    }
    pub fn neighbours(&self) -> BTreeSet<usize> {
        self.edges().map(|edge| edge.other).collect()
    }
}
pub(super) struct Shell {
    pub scale: f64,
    pub splines: BTreeMap<Id, super::spline::Spline>,
    pub faces: Vec<Face>,
}
impl Shell {
    pub fn read(doc: &Document) -> Result<Self> {
        let (shell, scale) = doc.solid()?;
        let m = Model { doc, scale };
        let parts = doc.simple(shell, "CLOSED_SHELL", 2)?[1].refs()?;
        if !(3..=4096).contains(&parts.len()) {
            return Err("Choose one straight STEP part with 3 to 4096 faces.".into());
        }
        let mut seen = BTreeSet::new();
        let mut faces = Vec::with_capacity(parts.len());
        for id in parts {
            if !seen.insert(id) {
                return Err(format!("Repeated STEP face #{id}."));
            }
            let f = doc.simple(id, "ADVANCED_FACE", 4)?;
            let surface = m.surface(f[2].id()?, f[3].flag()?)?;
            faces.push(Face { id, surface, wires: Vec::new() });
        }
        if doc.all().any(|(id, r)| r.kind == "ADVANCED_FACE" && !seen.contains(&id)) {
            return Err("Export a STEP part without detached faces.".into());
        }
        let mut used = BTreeSet::new();
        let mut pairs = BTreeMap::<Id, Vec<(usize, usize, usize)>>::new();
        let mut budget = 65536usize;
        let mut spline_budget = 131072usize;
        let mut splines = BTreeMap::new();
        for (face, item) in faces.iter_mut().enumerate() {
            let mut outer = false;
            for bound in doc.simple(item.id, "ADVANCED_FACE", 4)?[1].refs()? {
                let r = doc.one(bound)?;
                match r.kind {
                    "FACE_BOUND" => {}
                    "FACE_OUTER_BOUND" if !outer => outer = true,
                    _ => return Err(format!("Invalid STEP face boundary #{bound}.")),
                }
                let b = r.fields(3)?;
                let wire = b[1].id()?;
                if !used.insert(wire) {
                    return Err("Repeated STEP boundary loop.".into());
                }
                let mut edges = doc.simple(wire, "EDGE_LOOP", 2)?[1].refs()?;
                if edges.is_empty() {
                    return Err(format!("Empty STEP loop #{wire}."));
                }
                budget = budget.checked_sub(edges.len()).ok_or("Too many STEP edges. Export a simpler solid.")?;
                let keep = b[2].flag()?;
                if !keep {
                    edges.reverse()
                }
                let mut ring = Vec::with_capacity(edges.len());
                let mut start = None;
                let mut prev = None;
                for oid in edges {
                    let e = doc.simple(oid, "ORIENTED_EDGE", 5)?;
                    if !matches!((&e[1], &e[2]), (Value::Derived, Value::Derived)) {
                        return Err("Unsupported explicit vertices on an oriented STEP edge.".into());
                    }
                    let id = e[3].id()?;
                    let forward = e[4].flag()? == keep;
                    let (mut ids, curve) = m.edge(id, &mut splines, &mut spline_budget)?;
                    if !forward {
                        ids.reverse()
                    }
                    start.get_or_insert(ids[0]);
                    if prev.is_some_and(|p| p != ids[0]) {
                        return Err(format!("Disconnected edge #{id} in STEP loop #{wire}."));
                    }
                    prev = Some(ids[1]);
                    if !curve.fits(item.surface) {
                        return Err(format!("STEP edge #{id} does not lie on face #{}.", item.id));
                    }
                    pairs.entry(id).or_default().push((face, item.wires.len(), ring.len()));
                    ring.push(Use { ids, curve, forward, other: usize::MAX });
                }
                if start != prev {
                    return Err(format!("Open STEP loop #{wire}."));
                }
                item.wires.push(ring);
            }
            if item.wires.is_empty() {
                return Err(format!("STEP face #{} has no boundary.", item.id));
            }
        }
        for (id, uses) in pairs {
            let &[(a, i, j), (b, k, l)] = uses.as_slice() else {
                return Err(format!("STEP edge #{id} must join exactly two boundaries."));
            };
            if faces[a].wires[i][j].forward == faces[b].wires[k][l].forward
                || (a == b && (i != k || faces[a].surface.radius.is_none()))
            {
                return Err(format!("Inconsistent STEP orientation at edge #{id}."));
            }
            faces[a].wires[i][j].other = b;
            faces[b].wires[k][l].other = a;
        }
        let mut pending = VecDeque::from([0]);
        let mut seen = vec![false; faces.len()];
        while let Some(f) = pending.pop_front() {
            if !std::mem::replace(&mut seen[f], true) {
                pending.extend(faces[f].edges().map(|e| e.other));
            }
        }
        if seen.contains(&false) {
            return Err("Disconnected faces. Export just one STEP part.".into());
        }
        Ok(Self { scale, faces, splines })
    }
}
