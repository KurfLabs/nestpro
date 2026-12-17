use super::*;
use crate::engine::{
    bars::{Inventory, Lot, Mitres, Settings, nest},
    tube::{self, EndCut, Face, Feature, Kind, On, Section, Shape, Weld},
    tubeplan::Plan,
    tubeprogram,
};
fn sample(shape: Shape) -> TubePart {
    use Shape::*;
    let h = if matches!(shape, Round | Square | Angle | AngleMirrored) { 80. } else { 50. };
    let stock = Section::new(shape, 80., Some(h), 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 0, "Steel", stock, 300., 2).unwrap();
    let (top, side) = match shape {
        Angle => (30., 30.),
        AngleMirrored => (30., -30.),
        CChannel | CChannelMirrored => (0., 30.),
        _ => (30., 0.),
    };
    p.set_end(true, EndCut { top, side, ..Default::default() }).unwrap();
    p.add_feature(Feature {
        kind: Kind::Hole { diameter: 8. },
        along: 95.,
        across: 0.,
        on: if shape == Round { On::Around(35.) } else { On::Face(shape.faces()[0]) },
        lead: None,
        entry_angle: Some(25.),
        finish: None,
        tabs: None,
    })
    .unwrap();
    p
}
fn settings() -> Settings {
    Settings { length: 620., trim: 10., tail: 30., gap: 4., reverse: true, mitres: Mitres::Share, ..Default::default() }
}

#[test]
fn a_rigid_turn_makes_complementary_planes_on_all_matching_stock() {
    for shape in Shape::ALL {
        let parts = [sample(shape)];
        let plain = Settings { reverse: false, ..settings() };
        assert_eq!(nest(&parts, &plain).unwrap().len(), 2);
        for mode in [Mitres::Share, Mitres::Gap] {
            let s = Settings { mitres: mode, ..settings() };
            let plan = Plan::new(&parts, s.clone()).unwrap();
            assert_eq!(plan.bars.len(), 1, "{shape:?}");
            let bar = &plan.bars[0];
            let (a, b) = (&bar.pieces[0], &bar.pieces[1]);
            assert!(!a.reversed && b.reversed && a.part == b.part);
            assert!(b.gain > 24.);
            let share = mode == Mitres::Share;
            assert_eq!(b.shared, share);
            let turned = parts[0].reversed().unwrap();
            for edge in parts[0].section.stock_outline().edges() {
                for step in 0..=16 {
                    let [y, z] = edge.at(step as f64 / 16.);
                    let first = a.start + tube::end_x(&parts[0], true, y, z);
                    let second = b.start + tube::end_x(&turned, false, y, z);
                    assert!((second - first - if share { 0. } else { s.gap }).abs() < 1e-8);
                }
            }
            let review = tubeprogram::bar(&parts, bar).unwrap();
            assert_eq!(review.cuts.len(), if share { 5 } else { 6 });
            assert!(review.pieces[1].reversed);
            assert_eq!(review.pieces[1].ends, turned.ends);
            let mut bad = bar.clone();
            bad.pieces[1].reversed = false;
            assert!(tubeprogram::bar(&parts, &bad).is_err());
            let lot = Lot::receive(&parts[0], "DEMO-DROP", s.length, 1, true).unwrap();
            let stock = Some(Inventory { revision: "DEMO".into(), lots: vec![lot] });
            let on_hand = Settings { inventory: stock, ..s };
            let again = nest(&parts, &on_hand).unwrap();
            assert_eq!(again[0].pieces, bar.pieces);
            assert_eq!(again[0].stock_ref.as_deref(), Some("DEMO-DROP"));
            assert!(nest(&parts, &Settings { reverse: false, ..on_hand }).is_err());
        }
    }
}

#[test]
fn a_weld_must_have_one_real_position_even_on_a_reversed_copy() {
    let mut p = sample(Shape::Rectangular);
    p.weld = Some(Weld::new(&p.section, On::Face(Face::Side), 3., 1.).unwrap());
    assert_eq!(nest(&[p.clone()], &settings()).unwrap().len(), 2);
    p.qty = 1;
    let mut b = p.clone();
    b.weld = Some(Weld::new(&b.section, On::Face(Face::OtherSide), -3., 1.).unwrap());
    b.name = "DEMO-B".into();
    let parts = [p, b];
    let layout = nest(&parts, &settings()).unwrap();
    assert_eq!(layout.len(), 1);
    let bar = &layout[0];
    assert!(bar.pieces[1].reversed);
    assert_eq!(bar.weld_position(&parts).unwrap(), Some(parts[0].weld.unwrap().label()));
    let mut changed = bar.clone();
    changed.pieces[1].reversed = false;
    assert!(changed.weld_position(&parts).is_err());
}

#[test]
fn reverse_only_eligible_drawings_and_only_for_a_better_layout() {
    let mut p = sample(Shape::Angle);
    p.section.height = 50.;
    assert!(restriction(&p).unwrap().contains("leg"));
    assert_eq!(nest(&[p], &settings()).unwrap().len(), 2);
    let mut q = sample(Shape::Channel);
    q.set_end(true, EndCut::default()).unwrap();
    let original = q.clone();
    let parts = [q];
    let plain = Settings { length: 1200., reverse: false, ..settings() };
    assert!(!serde_json::to_string(&plain).unwrap().contains("reverse"));
    let a = nest(&parts, &plain).unwrap();
    let b = nest(&parts, &Settings { reverse: true, ..plain }).unwrap();
    assert_eq!(a, b);
    assert!(!serde_json::to_string(&b).unwrap().contains("reversed"));
    assert_eq!(parts[0], original);
}

#[test]
fn a_left_mitre_can_require_starting_with_the_reversed_copy() {
    let mut q = sample(Shape::Channel);
    q.ends.swap(0, 1);
    let layout = nest(&[q], &settings()).unwrap();
    assert_eq!(layout.len(), 1);
    assert!(layout[0].pieces[0].reversed);
    assert!(!layout[0].pieces[1].reversed);
}
