//! TU257–258. Turning an open section preserves each cutting plane's
//! along and across axes. The face names and end slopes change together.

use super::{Face, On, Section, Shape, TubePart};

impl Shape {
    pub fn presentations(self) -> &'static [Self] {
        use Shape::*;
        match self {
            Angle | AngleMirrored => &[Angle, AngleMirrored],
            Channel | CChannel | CChannelMirrored => &[Channel, CChannel, CChannelMirrored],
            Round => &[Round],
            Square => &[Square],
            Rectangular => &[Rectangular],
            FlatOval => &[FlatOval],
        }
    }
}

/// A rigid rotation about positive X. No piece is reversed end for end.
#[derive(Clone, Copy)]
pub struct Roll {
    from: Shape,
    to: Shape,
    quarters: usize,
}
impl Roll {
    pub fn new(from: Shape, to: Shape) -> Result<Self, String> {
        if !from.is_open() {
            return Err("Choose angle or channel stock to turn with its cuts.".into());
        }
        if !from.presentations().contains(&to) || from == to {
            let choices =
                from.presentations().iter().filter(|&&s| s != from).map(|s| s.key()).collect::<Vec<_>>().join(" or ");
            return Err(format!("To turn {} with its cuts, choose {choices}.", from.name()));
        }
        // TU1. The outside strip keeps its order. Align the first wall
        // in the two presentations.
        let angle = to.faces()[0].angle() - from.faces()[0].angle();
        Ok(Self { from, to, quarters: (angle.rem_euclid(360.) / 90.) as usize })
    }
    pub fn swaps_sizes(self) -> bool {
        self.quarters % 2 != 0
    }

    pub fn section(self, stock: &Section) -> Result<Section, String> {
        if self.from != stock.shape {
            return Err("The section has changed. Choose the turn again.".into());
        }
        let mut section = stock.clone();
        section.shape = self.to;
        section.square_toe = stock.square_toe.map(|f| self.face(f)).transpose()?;
        if self.swaps_sizes() {
            std::mem::swap(&mut section.width, &mut section.height);
        }
        section.check_open()?;
        Ok(section)
    }

    pub fn faces(self) -> impl Iterator<Item = (Face, Face)> {
        self.from.faces().iter().copied().zip(self.to.faces().iter().copied())
    }

    fn face(self, face: Face) -> Result<Face, String> {
        self.faces().find(|(name, _)| *name == face).map(|(_, to)| to).ok_or_else(|| {
            format!("{} is missing on this section. Check the feature or cope before turning.", face.name())
        })
    }

    pub(super) fn apply(self, p: &TubePart) -> Result<TubePart, String> {
        let mut result = p.clone();
        result.section = self.section(&p.section)?;
        for e in &mut result.ends {
            for _ in 0..self.quarters {
                // The signed slopes are tan(top) and -tan(side).
                (e.top, e.side) = (e.side, -e.top);
            }
            for c in e.copes.iter_mut().flatten() {
                c.leg = self.face(c.leg)?;
            }
        }
        for f in &mut result.features {
            let On::Face(face) = f.on else {
                return Err("Choose an outside face for every feature before turning the section.".into());
            };
            f.on = On::Face(self.face(face)?);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::tube::{self, EndCut, Feature, Kind, Revision};
    use Shape::*;
    fn sample(shape: Shape) -> TubePart {
        let section = Section::with_radii(shape, 80., Some(50.), 3., Some(2.), Some(4.), Some(1.)).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", section, 410., 3).unwrap();
        let mut a = EndCut::default();
        let [first, last] = p.section.free_legs().unwrap();
        a.set_cope(&p.section, first, Some(26.), Some(9.), Some(5.)).unwrap();
        if shape.faces().len() == 3 {
            a.set_cope(&p.section, last, Some(34.), Some(9.), Some(3.)).unwrap();
        }
        p.set_ends([a, EndCut { top: 17., side: -8., bevel: 4., ..Default::default() }]).unwrap();
        for (i, &face) in shape.faces().iter().enumerate() {
            p.add_feature(Feature {
                on: On::Face(face),
                along: 80. + 60. * i as f64,
                across: -3.,
                kind: Kind::Slot { length: 23., width: 9., angle: 31. },
                tabs: Some(tube::Tabs { positions: vec![], count: 2, width: 1., position: 35., optional: true }),
                entry_angle: Some(50.),
                lead: None,
                finish: None,
            })
            .unwrap();
        }
        p.add_feature(Feature {
            on: On::Face(first),
            along: 260.,
            across: 6.,
            kind: Kind::Mark {
                joins: Default::default(),
                heights: Default::default(),
                points: vec![[0., 0.], [9., 2.], [9., 4.]],
            },
            entry_angle: None,
            lead: None,
            finish: None,
            tabs: None,
        })
        .unwrap();
        assert!(tube::problems(&p).is_empty());
        p
    }
    fn turn(p: &mut Vec<TubePart>, to: Shape) -> Result<usize, String> {
        let s = &p[0];
        let stock = Roll::new(s.section.shape, to)?.section(&s.section)?;
        let draft = Revision {
            name: s.name.clone(),
            material: None,
            section: stock,
            length: s.length,
            qty: s.qty,
            roll: true,
            reverse: false,
            copy: false,
            from_right: false,
        };
        tube::revise_part(p, 0, draft)
    }
    #[test]
    fn a_roll_preserves_the_solid_plane_and_every_feature_in_its_own_frame() {
        for (from, to, n) in [
            (Angle, AngleMirrored, 1),
            (Channel, CChannel, 3),
            (Channel, CChannelMirrored, 1),
            (CChannel, CChannelMirrored, 2),
        ] {
            let a = sample(from);
            let mut parts = vec![a.clone()];
            turn(&mut parts, to).unwrap();
            let b = &parts[0];
            assert_eq!(b.section.shape, to);
            let turned = |mut p: tube::V3| {
                for _ in 0..n {
                    p = [p[0], -p[2], p[1]];
                }
                p
            };
            let equal = |u, v| assert!(tube::dist(turned(u), v) < 1e-8, "{from:?} {to:?} {u:?} {v:?}");
            assert_eq!(b.section.width, if n == 2 { 80. } else { 50. });
            assert!((tube::shortest(&a) - tube::shortest(b)).abs() < 1e-9);
            equal(tube::end_normal(&a, true), tube::end_normal(b, true));
            for right in [false, true] {
                let (src, dst) = (tube::end_path(&a, right), tube::end_path(b, right));
                assert_eq!(src.len(), dst.len());
                for q in src {
                    assert!(dst.iter().any(|p| tube::dist(turned(q.p), p.p) < 1e-8
                        && tube::dist(turned(q.normal), p.normal) < 1e-8
                        && tube::dist(turned(q.tool), p.tool) < 1e-8));
                }
            }
            for (f, g) in a.features.iter().zip(&b.features) {
                let x = tube::feature_path(&a.section, f);
                let y = tube::feature_path(&b.section, g);
                assert_eq!(x.points.len(), y.points.len());
                assert_eq!(x.tabs.len(), y.tabs.len());
                for (u, v) in x.points.iter().zip(&y.points) {
                    equal(u.p, v.p);
                    equal(u.normal, v.normal);
                    equal(u.tool, v.tool);
                }
            }
            turn(&mut parts, from).unwrap();
            assert_eq!(parts[0], a);
        }
    }
    #[test]
    fn reject_reassignment_of_a_missing_face_or_a_different_family() {
        assert!(Roll::new(Angle, Channel).is_err());
        assert!(Roll::new(Square, Channel).is_err());
        assert!(Roll::new(Angle, Angle).is_err());
        let mut parts = vec![sample(Channel)];
        parts[0].features[0].on = On::Face(Face::Top);
        let before = parts.clone();
        assert!(turn(&mut parts, CChannel).unwrap_err().contains("Top"));
        assert_eq!(parts, before);
    }
}
