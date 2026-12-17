use super::*;
use crate::engine::{
    bars::{Inventory, Lot, nest},
    tube::{EndCut, On, Section, Shape, Weld},
    tubeplan::Plan,
    tubeprogram,
};

fn rail(shape: Shape) -> TubePart {
    let section = if shape.is_open() {
        Section::with_radii(shape, 84., Some(52.), 4., Some(0.), Some(5.), Some(1.)).unwrap()
    } else {
        Section::new(shape, 84., Some(52.), 4., None).unwrap()
    };
    let mut p = TubePart::new("DEMO-RAIL", 0, "Steel", section, 300., 2).unwrap();
    p.set_ends([
        EndCut { top: -30., side: 20., ..Default::default() },
        EndCut { top: 30., side: -20., ..Default::default() },
    ])
    .unwrap();
    p
}
fn stock(mitres: Mitres) -> Settings {
    Settings { length: 710., trim: 10., tail: 60., gap: 5., mitres, ..Default::default() }
}

#[test]
fn signed_compound_planes_match_the_material_on_every_section() {
    for shape in Shape::ALL {
        let p = rail(shape);
        for mode in [Mitres::Gap, Mitres::Share] {
            let parts = std::slice::from_ref(&p);
            let plan = Plan::new(parts, stock(mode)).unwrap();
            plan.check(parts).unwrap();
            let bar = &plan.bars[0];
            assert_eq!(bar.pieces.len(), 2, "{shape:?}");
            let (a, b) = (&bar.pieces[0], &bar.pieces[1]);
            let shared = mode == Mitres::Share;
            let gap = if shared { 0. } else { 5. };
            assert!(!a.shared && a.gain == 0.);
            assert_eq!(b.shared, shared);
            assert!(b.gain > 0. && b.gain == bar.gain() && b.start < a.end);
            assert!((b.start + b.gain - a.end - gap).abs() < 1e-8);
            assert!((bar.occupied() + gap + 10. + 60. + bar.leftover - 710.).abs() < 1e-8);
            // Evaluate both ends at each actual outer and inner wall point.
            for q in p.section.stock_outline().edges() {
                for t in 0..=16 {
                    let [y, z] = q.at(t as f64 / 16.);
                    let x1 = a.start + tube::end_x(&p, true, y, z);
                    let x2 = b.start + tube::end_x(&p, false, y, z);
                    assert!((x2 - x1 - gap).abs() < 1e-8, "{shape:?}");
                }
            }
            let program = tubeprogram::bar(parts, bar).unwrap();
            assert_eq!(program.cuts.len(), if shared { 3 } else { 4 });
            assert_eq!(program.pieces[1].gain, b.gain);
            let mut edited = bar.clone();
            edited.pieces[1].gain += 1.;
            assert!(tubeprogram::bar(parts, &edited).is_err());
            let mut edited = bar.clone();
            edited.pieces[1].start -= 1.;
            assert!(tubeprogram::bar(parts, &edited).is_err());
        }
    }
}

#[test]
fn complementary_ends_can_save_a_drop_and_reorder_the_pair() {
    let mut first = rail(Shape::Channel);
    first.qty = 1;
    first.length = 235.;
    first.set_end(false, EndCut::default()).unwrap();
    let mut last = rail(Shape::Channel);
    last.qty = 1;
    last.set_end(true, EndCut::default()).unwrap();
    let p = [last, first];
    let s = Settings { length: 570., ..stock(Mitres::Gap) };
    assert_eq!(nest(&p, &Settings { mitres: Mitres::Off, ..s.clone() }).unwrap().len(), 2);
    let plan = nest(&p, &s).unwrap();
    assert_eq!(plan.len(), 1);
    assert_eq!(plan[0].pieces[0].part, 1);
    assert!(plan[0].gain() > 40.);
    let drop = Lot::receive(&p[0], "DEMO-DROP", 570., 1, true).unwrap();
    let rack = Inventory { revision: "rack".into(), lots: vec![drop] };
    let mut actual = Settings { inventory: Some(rack), ..s };
    let layout = nest(&p, &actual).unwrap();
    assert_eq!(layout[0].stock_ref.as_deref(), Some("DEMO-DROP"));
    assert_eq!(layout[0].pieces, plan[0].pieces);
    actual.mitres = Mitres::Off;
    assert!(nest(&p, &actual).is_err());
}

#[test]
fn tiny_angle_differences_and_nonplanar_work_never_share() {
    let a = rail(Shape::Round);
    let mut b = a.clone();
    let s = stock(Mitres::Share);
    b.ends[0].top = -30.00000001;
    assert_eq!(pair(&a, &b, &s), None);
    b.ends[0].top = -30.;
    b.ends[0].bevel = 1.;
    assert_eq!(pair(&a, &b, &s), None);
    b.ends[0].bevel = 0.;
    b.ends[0].start_at_mm = Some(3.);
    assert!(!pair(&a, &b, &s).unwrap().shared);
    assert!(pair(&a, &b, &Settings { gap: 0., ..s }).is_none());
    assert!(nest(&[a], &Settings { gap: 0., ..stock(Mitres::Gap) }).is_err());
}

#[test]
fn a_radial_pair_has_two_cuts_and_keeps_gap_on_the_limiting_skin() {
    for shape in [Shape::Round, Shape::Square, Shape::Rectangular] {
        let mut p = rail(shape);
        let radial = |side| EndCut { radial: true, side, ..Default::default() };
        p.set_ends([radial(-45.), radial(45.)]).unwrap();
        let parts = std::slice::from_ref(&p);
        let bar = nest(parts, &stock(Mitres::Share)).unwrap().remove(0);
        assert!((bar.gain() - (p.section.height - 2. * p.section.wall)).abs() < 1e-8);
        assert!(!bar.pieces[1].shared);
        let mut gap = f64::INFINITY;
        let mut max = 0f64;
        for q in tube::end_path(&p, true) {
            let [_, y, z] = q.p;
            let dx =
                bar.pieces[1].start + tube::end_x(&p, false, y, z) - bar.pieces[0].start - tube::end_x(&p, true, y, z);
            gap = gap.min(dx);
            max = max.max(dx);
        }
        assert!((gap - 5.).abs() < 1e-7 && (max - 9.).abs() < 1e-7, "{shape:?} {gap} {max}");
        assert_eq!(tubeprogram::bar(parts, &bar).unwrap().cuts.len(), 4);
    }
}
#[test]
fn unequal_planes_keep_two_cuts_and_the_gap_at_the_closest_metal() {
    let mut saw_rounded_contact = false;
    for shape in Shape::ALL {
        let mut p = rail(shape);
        let end = |top, side| EndCut { top, side, ..Default::default() };
        p.set_ends([end(-18., 17.), end(30., -11.)]).unwrap();
        for mode in [Mitres::Off, Mitres::Gap, Mitres::Share] {
            assert!(pair(&p, &p, &stock(mode)).is_none());
        }
        let s = stock(Mitres::Fit);
        let j = pair(&p, &p, &s).unwrap();
        assert!(j.gain > 0. && !j.shared);
        let parts = std::slice::from_ref(&p);
        let bar = nest(parts, &s).unwrap().remove(0);
        assert_eq!(bar.pieces.len(), 2);
        assert_eq!(bar.pieces[1].gain, j.gain);
        assert!(!bar.pieces[1].shared);
        let mut nearest = f64::INFINITY;
        for e in p.section.stock_outline().edges() {
            for k in 0..=256 {
                let [y, z] = e.at(k as f64 / 256.);
                let dx = bar.pieces[1].start + tube::end_x(&p, false, y, z)
                    - bar.pieces[0].start
                    - tube::end_x(&p, true, y, z);
                assert!(dx >= s.gap - 1e-8, "{shape:?} {dx}");
                nearest = nearest.min(dx);
            }
        }
        assert!(nearest - s.gap < 0.002, "{shape:?} {nearest}");
        saw_rounded_contact |= nearest - s.gap > 1e-7;
        assert_eq!(tubeprogram::bar(parts, &bar).unwrap().cuts.len(), 4);
        let mut edited = bar.clone();
        edited.pieces[1].shared = true;
        assert!(tubeprogram::bar(parts, &edited).is_err());
    }
    assert!(saw_rounded_contact);
}

#[test]
fn fitting_unequal_planes_can_use_one_available_drop() {
    let mut p = rail(Shape::Channel);
    let end = |top| EndCut { top, ..Default::default() };
    p.set_ends([end(-15.), end(30.)]).unwrap();
    let mut s = stock(Mitres::Gap);
    s.inventory =
        Some(Inventory { lots: vec![Lot::receive(&p, "DEMO-A", 660., 1, true).unwrap()], revision: "demo".into() });
    let parts = std::slice::from_ref(&p);
    assert!(nest(parts, &s).is_err());
    s.mitres = Mitres::Fit;
    let plan = Plan::new(parts, s.clone()).unwrap();
    plan.check(parts).unwrap();
    assert_eq!(plan.bars.len(), 1);
    let b = &plan.bars[0];
    assert_eq!(b.stock_ref.as_deref(), Some("DEMO-A"));
    assert!((b.gain() - 84. * 15f64.to_radians().tan()).abs() < 1e-8);
    assert!((b.leftover - (b.gain() - 15.)).abs() < 1e-8);
    s.gap = 0.;
    assert!(nest(parts, &s).unwrap_err().contains("positive"));
}

#[test]
fn fitting_keeps_opposing_and_nonplanar_ends_apart() {
    let mut p = rail(Shape::Square);
    let cut = |top, radial, bevel| EndCut { top, radial, bevel, ..Default::default() };
    for a in [cut(15., false, 0.), cut(-15., true, 0.), cut(-15., false, 10.)] {
        p.set_ends([a, cut(30., false, 0.)]).unwrap();
        assert!(pair(&p, &p, &stock(Mitres::Fit)).is_none());
    }
}

#[test]
fn a_larger_local_gain_cannot_cost_an_extra_bar() {
    let mut parts = [rail(Shape::Channel), rail(Shape::Channel)];
    let cut = |top| EndCut { top, ..Default::default() };
    for (p, (length, a, b)) in parts.iter_mut().zip([(400., 15., -30.), (380., 0., -15.)]) {
        p.length = length;
        p.qty = 3;
        p.set_ends([cut(a), cut(b)]).unwrap();
    }
    // The 400s have two usable ends. Pairing them first can strand a
    // shorter piece. Three 380 + 400 pairs use just three bars.
    for reverse in [false, true] {
        let s = Settings { length: 850., reverse, ..stock(Mitres::Fit) };
        let plan = Plan::new(&parts, s).unwrap();
        assert_eq!(plan.bars.len(), 3);
        for b in &plan.bars {
            assert_eq!(b.pieces.len(), 2);
            tubeprogram::check_spacing(&parts, b).unwrap();
        }
    }
}

#[test]
fn old_jobs_and_weld_constraints_survive_matching() {
    let s: Settings = serde_json::from_str(r#"{"common":true}"#).unwrap();
    assert_eq!(s.mitres, Mitres::Off);
    assert!(!serde_json::to_string(&s).unwrap().contains("mitres"));
    let mut a = rail(Shape::Round);
    a.qty = 1;
    let mut b = a.clone();
    a.weld = Some(Weld::new(&a.section, On::Around(90.), 0., 0.).unwrap());
    b.weld = Some(Weld::new(&b.section, On::Around(180.), 0., 0.).unwrap());
    let bars = nest(&[a, b], &stock(Mitres::Share)).unwrap();
    assert_eq!(bars.len(), 2);
    assert!(bars.iter().all(|b| b.gain() == 0.));
}
