use super::{
    chain::{Chain, Curve},
    *,
};

fn bounds(pts: &[P]) -> [P; 2] {
    let mut b = [[f64::INFINITY; 2], [f64::NEG_INFINITY; 2]];
    for p in pts {
        for i in 0..2 {
            b[0][i] = b[0][i].min(p[i]);
            b[1][i] = b[1][i].max(p[i])
        }
    }
    b
}
fn centre([a, b]: [P; 2]) -> P {
    [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5]
}

impl Chain {
    fn extents(&self) -> [P; 2] {
        let (a, b, r) = match self.curve {
            Some(Curve::Circle(c, r)) => (c, c, r),
            Some(Curve::Slot(a, b, r)) => (a, b, r),
            _ => return bounds(&self.path),
        };
        [std::array::from_fn(|i| a[i].min(b[i]) - r), std::array::from_fn(|i| a[i].max(b[i]) + r)]
    }

    fn transform(&mut self, map: impl Fn(P) -> P) {
        for p in &mut self.path {
            *p = map(*p)
        }
        self.curve = self.curve.map(|c| match c {
            Curve::Circle(p, r) => Curve::Circle(map(p), r),
            Curve::Slot(a, b, r) => Curve::Slot(map(a), map(b), r),
        });
    }
}

// TU875. An axis-aligned rectangular window has four straight
// edges in either order. Do not replace a rotated outline with its box.
fn window(p: &[P], b: [P; 2]) -> Option<Kind> {
    let [a, d, c, e, z] = p else { return None };
    if a != z {
        return None;
    }
    let axis = |a: P, b: P| {
        if (a[0] - b[0]).abs() <= 1e-8 {
            Some(0)
        } else if (a[1] - b[1]).abs() <= 1e-8 {
            Some(1)
        } else {
            None
        }
    };
    let x = axis(*a, *d)?;
    let y = axis(*d, *c)?;
    if x == y || axis(*c, *e)? != x || axis(*e, *z)? != y {
        return None;
    }
    Some(Kind::Rectangle { width: b[1][0] - b[0][0], height: b[1][1] - b[0][1], corner: 0. })
}

impl Placement {
    fn check(&self, part: &TubePart) -> Result<On, String> {
        if ![self.along, self.across, self.angle].iter().all(|v| v.is_finite()) || self.angle.abs() > 360. {
            return Err("Use finite positions in mm and rotation between −360° and 360°.".into());
        }
        let on = match (part.section.shape, self.on) {
            (Shape::Round, On::Face(f)) => On::Around(f.angle()),
            (_, o) => o,
        };
        if matches!(on, On::Around(_)) && self.across != 0. {
            return Err("Set Across to zero for a wrapped pattern. Use Around to position it.".into());
        }
        Ok(on)
    }

    /// TU876. Reflect across the length axis before rotating. Keep all
    /// paths in the same coordinate system, including disconnected marks.
    pub fn map(&self, point: P, reference: P) -> P {
        let (sn, cs) = self.angle.to_radians().sin_cos();
        let x = point[0] - reference[0];
        let y = if self.mirror { reference[1] - point[1] } else { point[1] - reference[1] };
        [x * cs - y * sn, x * sn + y * cs]
    }

    fn design(&self, part: &TubePart, on: On, chain: Chain) -> Feature {
        let b = chain.extents();
        let [x, y] = centre(b);
        // TU877. Positive Across on the current wall runs against
        // the angle scale on a round part. Rotate every local centre.
        let (on, across) = match on {
            On::Around(a) => (On::Around(a - (2. * y / part.section.width).to_degrees()), 0.),
            other => (other, self.across + y),
        };
        let mut points = chain.path;
        for p in &mut points {
            p[0] -= x;
            p[1] -= y;
        }
        let flat = if let On::Face(f) = on {
            let (lo, hi) = part.section.flat_limits(f, true);
            self.across + b[0][1] >= lo - 1e-7 && self.across + b[1][1] <= hi + 1e-7
        } else {
            true
        };
        let kind = if chain.mark {
            Kind::Mark { points, joins: Default::default(), heights: Default::default() }
        } else if !flat {
            // A developed window may span a heel. It must pass the
            // same heel and inside-root checks as an entered contour.
            Kind::Contour { points }
        } else {
            match chain.curve {
                Some(Curve::Circle(_, r)) => Kind::Hole { diameter: 2. * r },
                Some(Curve::Slot(a, b, r)) => Kind::Slot {
                    length: distance(a, b) + 2. * r,
                    width: 2. * r,
                    angle: (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees().rem_euclid(180.),
                },
                None => window(&points, b).unwrap_or(Kind::Contour { points }),
            }
        };
        Feature { on, along: self.along + x, across, kind, lead: None, finish: None, entry_angle: None, tabs: None }
    }
}

impl Source {
    // TU878–880. Preview and commit use exactly the same checked copy.
    pub fn propose(&self, part: &TubePart, roles: &Roles, placement: Placement) -> Result<Proposal, String> {
        let on = placement.check(part)?;
        let source = self.inventory(roles);
        let (mut chains, elevation_mm) = self.collect(roles, &source)?;
        if part.features.len() + chains.len() > tubeprogram::MAX_FEATURES {
            return Err("The DXF would put more than 512 features on the part. Select fewer layers.".into());
        }
        let source_bounds_mm = bounds(&chains.iter().flat_map(Chain::extents).collect::<Vec<_>>());
        let reference_mm = if placement.drawing_zero { [0., 0.] } else { centre(source_bounds_mm) };
        for c in &mut chains {
            c.transform(|p| placement.map(p, reference_mm));
        }
        if matches!(on, On::Around(_)) {
            let [lo, hi] = bounds(&chains.iter().flat_map(Chain::extents).collect::<Vec<_>>());
            if hi[1] - lo[1] >= part.section.perimeter() - 1e-6 {
                return Err(
                    "The selected DXF pattern wraps a full turn. Select fewer paths or change the rotation.".into()
                );
            }
        }
        let mut draft = part.clone();
        let mut largest_join_mm = 0_f64;
        let mut features = Vec::new();
        let mut marks = 0;
        let mut n = 0;
        for c in chains {
            let objects = c.objects.iter().map(|&i| self.data.drawing.pieces[i].id.clone()).collect::<Vec<_>>();
            let layer = c.layer.clone();
            let joined_gap_mm = c.gap;
            largest_join_mm = largest_join_mm.max(joined_gap_mm);
            marks += usize::from(c.mark);
            let center_from_reference_mm = centre(c.extents());
            let f = placement.design(part, on, c);
            n += match &f.kind {
                Kind::Mark { points, .. } | Kind::Contour { points } => points.len(),
                _ => 1,
            };
            if n > 16_384 {
                return Err("Select fewer layers. A pattern can add at most 16384 contour and mark points.".into());
            }
            let i = draft.add_feature(f).map_err(|e| format!("Layer {layer}, object {}. {e}", objects[0]))?;
            let feature = draft.features[i].clone();
            let crosses_corner = tube::contour::crosses_corner(&draft.section, &feature);
            features.push(Item {
                number: i + 1,
                layer,
                objects,
                joined_gap_mm,
                center_from_reference_mm,
                kind: feature.kind.key(),
                feature,
                crosses_corner,
            });
        }
        tubeprogram::check(&draft)?;
        let review_sha256 = digest(
            &serde_json::to_vec(&(&source, &placement, part, &features))
                .map_err(|_| "Check the pattern and part dimensions.")?,
        );
        let report = Report {
            source,
            review_sha256,
            placement,
            reference_mm,
            source_bounds_mm,
            elevation_mm,
            openings: features.len() - marks,
            marks,
            largest_join_mm,
            features,
        };
        Ok(Proposal { part: draft, report })
    }
}
