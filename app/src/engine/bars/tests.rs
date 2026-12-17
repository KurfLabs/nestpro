use super::*;
use crate::engine::{
    tube::{EndCut, Shape},
    tubeplan::Plan,
};

fn part(name: &str, shape: Shape, len: f64, qty: u32) -> TubePart {
    let s = Section::with_radii(shape, 84., Some(52.), 4., Some(0.), Some(5.), Some(1.)).unwrap();
    TubePart::new(name, 0, "Demo steel", s, len, qty).unwrap()
}
fn inventory(lots: Vec<Lot>) -> Inventory {
    Inventory { revision: "v1".into(), lots }
}
fn offer(p: &TubePart, r: &str, length: f64, qty: u32) -> Lot {
    Lot::receive(p, r, length, qty, false).unwrap()
}
fn settings(i: &Inventory, p: &[TubePart]) -> Settings {
    Settings { inventory: Some(i.for_order(p)), trim: 0., tail: 0., gap: 0., ..Default::default() }
}

#[test]
fn stock_does_not_cross_a_flange_opening_radius_or_grade() {
    let p = part("Rail", Shape::CChannel, 500., 3);
    let parts = [p.clone()];
    let mut rack = inventory(vec![offer(&p, "C-1", 1000., 1)]);
    for (i, shape) in
        [Shape::Channel, Shape::CChannelMirrored, Shape::Angle, Shape::CChannel, Shape::CChannel, Shape::CChannel]
            .into_iter()
            .enumerate()
    {
        let mut other = part("Other", shape, 200., 1);
        match i {
            3 => other.section.root = Some(6.),
            4 => other.section.toe = Some(0.),
            5 => {
                other.material = 1;
                other.material_name = "Other".into();
            }
            _ => {}
        }
        rack.add(offer(&other, &format!("Other{i}"), 4000., 6)).unwrap();
    }
    let s = settings(&rack, &parts);
    assert_eq!(s.inventory.as_ref().unwrap().lots.len(), 1);
    assert!(nest(&parts, &s).unwrap_err().contains("No complete layout"));
    assert!(rack.add(offer(&p, "c-1", 2000., 1)).is_err());
    rack.add(offer(&p, "C-2", 500., 1)).unwrap();
    let s = settings(&rack, &parts);
    let out = nest(&parts, &s).unwrap();
    assert_eq!(out.len(), 2);
    assert_eq!(out.iter().map(|b| b.pieces.len()).sum::<usize>(), 3);
    assert!(out.iter().all(|b| b.stock_ref.as_deref().unwrap().starts_with("C-") && b.leftover == 0.));
    assert_eq!(out, nest(&parts, &s).unwrap());
}

#[test]
fn bounded_repack_can_undo_an_infeasible_best_fit() {
    let parts = [600., 500., 300., 200., 200., 200.].map(|v| part("Bar", Shape::Angle, v, 1));
    let store = inventory(vec![offer(&parts[0], "A", 1000., 2)]);
    let s = settings(&store, &parts);
    // Filling 600+300 and 500+200+200 strands the last piece.
    let bars = nest(&parts, &s).unwrap();
    assert_eq!(bars.len(), 2);
    for bar in &bars {
        assert_eq!(bar.used, 1000.);
        assert_eq!(bar.leftover, 0.);
    }
    assert_eq!(bars.iter().map(|b| b.pieces.len()).sum::<usize>(), 6);
    let mut more = parts.clone();
    more[5].qty = 2;
    assert!(nest(&more, &s).is_err());
}

#[test]
fn a_short_first_choice_does_not_strand_a_longer_pair() {
    let parts = [700., 600., 500., 400.].map(|v| part("Angle", Shape::Angle, v, 1));
    let stock = inventory(vec![offer(&parts[0], "Short", 1000., 1), offer(&parts[0], "Long", 1200., 1)]);
    let bars = nest(&parts, &settings(&stock, &parts)).unwrap();
    assert_eq!(bars.iter().map(|b| b.length).collect::<Vec<_>>(), [1200., 1000.]);
    assert_eq!(bars[0].pieces[1].part, 2);
}

#[test]
fn counted_stock_reserves_the_bevel_and_the_required_cut_gap() {
    let mut p = part("Angle", Shape::Angle, 320., 2);
    p.set_ends([EndCut { bevel: 30., ..Default::default() }, EndCut::default()]).unwrap();
    let span = allowance(&p, false) + p.length;
    let parts = [p];
    let mut rack = inventory(vec![offer(&parts[0], "A", 2. * span + 5. + 210., 1)]);
    let mut s = Settings { inventory: Some(rack.clone()), common: true, ..Default::default() };
    let b = nest(&parts, &s).unwrap();
    assert!(!b[0].pieces[1].shared && b[0].leftover < 1e-8);
    rack.lots[0].length -= 0.001;
    s.inventory = Some(rack);
    assert!(nest(&parts, &s).is_err());
    let mut square = parts.clone();
    square[0].set_ends(Default::default()).unwrap();
    assert!(nest(&square, &s).unwrap()[0].pieces[1].shared);
}

#[test]
fn explicit_measured_returns_and_no_credit_for_a_forecast() {
    let parts = [part("U", Shape::Channel, 300., 2)];
    let row = offer(&parts[0], "Whole", 1000., 3);
    let mut drop = offer(&parts[0], "Short", 900., 1);
    drop.remnant = true;
    let rack = inventory(vec![row, drop]);
    let s = Settings { trim: 10., tail: 100., remnant: 100., ..settings(&rack, &parts) };
    let plan = Plan::new(&parts, s).unwrap();
    assert_eq!(plan.bars[0].stock_ref.as_deref(), Some("Short"));
    assert!(plan.bars[0].keep);
    assert_eq!(plan.bars[0].leftover, 190.);
    let (next, used) = rack.issue(&parts, &plan, &[], 4).unwrap();
    assert!(used.returned.is_empty() && next.lots.len() == 1);
    for rejected in [
        vec![(1, 200.), (1, 200.)],
        vec![(0, 50.)],
        vec![(2, 50.)],
        vec![(1, 290.01)],
        vec![(1, -1.)],
        vec![(1, f64::NAN)],
    ] {
        assert!(rack.issue(&parts, &plan, &rejected, 4).is_err());
    }
    let (next, receipt) = rack.issue(&parts, &plan, &[(1, 260.)], 4).unwrap();
    let back = receipt.returned.first().unwrap();
    assert_eq!(receipt.taken["Short"], 1);
    assert_eq!(back.source, "Short");
    assert_eq!(back.length, 260.);
    let lot = &next.lots[1];
    assert_eq!(lot.reference, back.stock_ref);
    assert!(lot.remnant && lot.length == 260. && lot.qty == 1 && lot.section == parts[0].section);
    assert_eq!(rack.lots.len(), 2);
    assert!(next.check_plan(&parts, &plan).is_err());
    let mut bad = (*plan).clone();
    bad.bars[0].stock_ref = Some("Whole".into());
    assert!(rack.issue(&parts, &bad, &[], 4).is_err());
}

#[test]
fn old_bar_layouts_do_not_read_or_write_any_inventory() {
    let parts = [part("U", Shape::Channel, 350., 2)];
    let plan = Plan::new(&parts, Settings::default()).unwrap();
    let stored = serde_json::to_string(&plan).unwrap();
    assert!(!stored.contains("inventory") && !stored.contains("stock_ref"));
    let decoded: Plan = serde_json::from_str(&stored).unwrap();
    assert_eq!(*plan, decoded);
    decoded.check(&parts).unwrap();
    assert!(inventory(vec![]).issue(&parts, &decoded, &[], 1).is_err());
}

#[test]
fn huge_quantities_do_not_expand_the_rack_and_invalid_lots_are_rejected() {
    let p = part("U", Shape::Channel, 350., 2);
    let mut rack = inventory(vec![offer(&p, "Bundles", 1000., u32::MAX)]);
    let parts = [p];
    assert_eq!(nest(&parts, &settings(&rack, &parts)).unwrap().len(), 1);
    for length in [0., -1., f64::INFINITY, f64::NAN] {
        rack.lots[0].length = length;
        assert!(nest(&parts, &settings(&rack, &parts)).is_err());
    }
}

#[test]
fn a_shorter_piece_can_lead_the_bar_to_preserve_a_chosen_start() {
    let section = Section::new(Shape::Square, 50., None, 3., Some(5.)).unwrap();
    let first = TubePart::new("Long", 0, "Steel", section.clone(), 610., 1).unwrap();
    let mut second = TubePart::new("Short", 0, "Steel", section, 390., 1).unwrap();
    second.set_ends([EndCut { start_at_mm: Some(10.), ..Default::default() }, EndCut::default()]).unwrap();
    let parts = [first, second];
    let rack = inventory(vec![offer(&parts[0], "Box", 1000., 1)]);
    for gap in [0., 5.] {
        let s = Settings { common: true, gap, ..settings(&rack, &parts) };
        let p = Plan::new(&parts, s).unwrap();
        p.check(&parts).unwrap();
        assert_eq!(p.bars.len(), 1);
        let pieces = &p.bars[0].pieces;
        assert_eq!((pieces[0].part, pieces[0].shared), (1, false));
        assert_eq!((pieces[1].part, pieces[1].shared), (0, true));
        assert_eq!(pieces[1].end, 1000.);
    }
}

fn welded(name: &str, length: f64, around: Option<f64>) -> TubePart {
    let mut p =
        TubePart::new(name, 0, "Demo steel", Section::new(Shape::Round, 80., None, 3., None).unwrap(), length, 1)
            .unwrap();
    p.weld = around.map(|a| tube::Weld::new(&p.section, tube::On::Around(a), 0., 3.).unwrap());
    p
}

#[test]
fn orientation_follows_the_first_constrained_piece_even_after_a_free_start() {
    let mut parts = vec![
        welded("Free", 400., None),
        welded("Top", 300., Some(0.)),
        welded("Side", 240., Some(90.)),
        welded("Top again", 200., Some(360.)),
    ];
    parts[3].weld.as_mut().unwrap().clearance_mm = 1.;
    let s = Settings { length: 1500., trim: 0., gap: 0., tail: 0., common: true, ..Default::default() };
    let bars = nest(&parts, &s).unwrap();
    assert_eq!(bars.len(), 2);
    assert_eq!(bars[0].pieces.iter().map(|p| p.part).collect::<Vec<_>>(), [0, 1, 3]);
    assert_eq!(bars[1].pieces[0].part, 2);
    assert_eq!(bars[0].weld_position(&parts).unwrap(), Some(parts[1].weld.unwrap().label()));
    let program = crate::engine::tubeprogram::bar(&parts, &bars[0]).unwrap();
    assert_eq!(program.weld_position, bars[0].weld_position(&parts).unwrap());
    let mut changed = parts.clone();
    changed[3].weld = changed[2].weld;
    assert!(bars[0].weld_position(&changed).unwrap_err().contains("different weld"));
    assert!(crate::engine::tubeprogram::bar(&changed, &bars[0]).is_err());
    let lot = offer(&parts[0], "Demo", 1500., 1);
    let short = inventory(vec![lot.clone()]);
    assert!(nest(&parts, &settings(&short, &parts)).is_err());
    let enough = inventory(vec![Lot { qty: 2, ..lot }]);
    let from_stock = nest(&parts, &settings(&enough, &parts)).unwrap();
    assert_eq!(from_stock.len(), 2);
    for b in &from_stock {
        assert!(b.weld_position(&parts).unwrap().is_some());
    }
}

#[test]
fn box_stations_are_distinguished_by_both_face_and_offset() {
    let base =
        TubePart::new("DEMO", 1, "Steel", Section::new(Shape::Rectangular, 80., Some(50.), 3., None).unwrap(), 200., 1)
            .unwrap();
    let mut parts = Vec::new();
    for (i, (face, across)) in [
        (tube::Face::Top, 0.),
        (tube::Face::Side, 0.),
        (tube::Face::Top, -5.),
        (tube::Face::Top, 5.),
        (tube::Face::Top, -0.),
    ]
    .into_iter()
    .enumerate()
    {
        let mut p = base.clone();
        p.name = format!("DEMO-{i}");
        p.weld = Some(tube::Weld::new(&p.section, tube::On::Face(face), across, 0.).unwrap());
        parts.push(p);
    }
    parts.push(base);
    let bars = nest(&parts, &Settings::default()).unwrap();
    assert_eq!(bars.len(), 4);
    assert_eq!(bars[0].pieces.len(), 3);
    parts[0].weld.as_mut().unwrap().across = 39.;
    assert!(nest(&parts, &Settings::default()).unwrap_err().contains("weld"));
}
