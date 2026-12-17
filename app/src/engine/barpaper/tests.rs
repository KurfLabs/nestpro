use super::*;
use crate::engine::{
    bars::{Inventory, Lot, Settings},
    tube::{EndCut, Face, Feature, Kind, On, Section, Shape},
    tubeplan::{Review, Target},
};

fn part(name: &str, shape: Shape, length: f64, qty: u32) -> TubePart {
    let s = Section::new(shape, 84., Some(56.), 4., None).unwrap();
    TubePart::new(name, 0, "Steel", s, length, qty).unwrap()
}
fn order() -> (Vec<TubePart>, std::sync::Arc<Plan>) {
    let mut a = part("L-A01 / long", Shape::Angle, 725.95, 3);
    a.add_feature(Feature {
        kind: Kind::Hole { diameter: 12. },
        on: On::Face(Face::Side),
        along: 60.,
        across: 0.,
        entry_angle: None,
        lead: None,
        finish: None,
        tabs: None,
    })
    .unwrap();
    let b = part("L-A02 / short", Shape::Angle, 310., 4);
    let mut c = part("C-Équerre Ø × 2", Shape::CChannel, 100., 36);
    c.set_end(true, EndCut { top: 12., bevel: 20., ..Default::default() }).unwrap();
    let lots =
        vec![Lot::receive(&a, "L-035", 4020., 1, false).unwrap(), Lot::receive(&c, "C-036", 5250., 1, false).unwrap()];
    let settings = Settings {
        inventory: Some(Inventory { revision: "r1".into(), lots }),
        common: true,
        remnant: 350.,
        ..Default::default()
    };
    let parts = vec![a, b, c];
    let plan = Plan::new(&parts, settings).unwrap();
    (parts, plan)
}

#[test]
fn each_page_uses_the_reviewed_placement_and_excludes_the_jaw_reserve() {
    let (parts, plan) = order();
    let (report, bytes) = render("DEMO", &parts, &plan, None, Paper::A4).unwrap();
    assert_eq!(report.bars.len(), 2);
    assert_eq!(report.pieces, 43);
    assert!(bytes.starts_with(b"%PDF-") && bytes.ends_with(b"%%EOF"));
    let review = Review::make("DEMO", &parts, Some(&plan), Target::All).unwrap();
    assert_eq!(review.plan_sha256.as_ref(), Some(&report.plan_sha256));
    let mut page = 1;
    for (s, r) in report.bars.iter().zip(&review.programs) {
        assert_eq!(r.program_name.as_ref(), Some(&s.program_name));
        assert_eq!(s.first_page, page);
        assert_eq!(s.stock_ref, r.stock_ref);
        assert_eq!(s.shared, r.pieces.iter().filter(|p| p.shared).count());
        assert_eq!(s.cuts + s.marks, r.cuts.len());
        assert_eq!(s.marks, r.cuts.iter().filter(|c| c.kind == "mark").count());
        assert_eq!(Some(s.leftover), r.leftover);
        assert_eq!(Some(s.keep), r.keep);
        assert!(s.length - r.pieces.last().unwrap().end - s.leftover >= plan.settings.tail - 1e-7);
        page += s.pages;
    }
    assert_eq!(report.pages + 1, page);
    assert!(report.bars.iter().any(|s| s.shared == 6 && s.pages == 1));
    let c = report.bars.iter().find(|s| s.pieces == 36).unwrap();
    let (letter, _) = render("DEMO", &parts, &plan, Some(c.bar - 1), Paper::Letter).unwrap();
    assert_eq!(letter.bars[0].program_name, c.program_name);
    assert_eq!(letter.plan_sha256, report.plan_sha256);
    assert_eq!(letter.bars[0].first_page, 1);
    assert!(letter.pages > 1);
}

#[test]
fn an_edit_inside_the_same_length_changes_the_printed_revision() {
    let mut p = part("Rail", Shape::Channel, 450., 1);
    let parts = std::slice::from_ref(&p);
    let plan = Plan::new(parts, Settings::default()).unwrap();
    let revision = plan.revision("DEMO", parts).unwrap();
    assert_ne!(revision, plan.revision("OTHER", parts).unwrap());
    p.set_end(true, EndCut { top: 15., ..Default::default() }).unwrap();
    plan.check(std::slice::from_ref(&p)).unwrap();
    assert_ne!(revision, plan.revision("DEMO", std::slice::from_ref(&p)).unwrap());
}

#[test]
fn a_printout_must_never_disguise_an_error_as_an_empty_cell() {
    let (mut parts, plan) = order();
    assert!(render("DEMO", &parts, &plan, Some(99), Paper::A4).is_err());
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).is_ok());
    parts[0].name = "Control\nnumber".into();
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).err().unwrap().contains("U+000A"));
    parts[0].name = "W".repeat(200);
    assert!(render("DEMO", &parts, &plan, None, Paper::Letter).err().unwrap().contains("Shorten"));
    parts[0].name = "Rail".into();
    parts[0].features[0].along = 0.;
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).is_err());
    parts[0].qty -= 1;
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).err().unwrap().contains("Nest bars again"));
}

#[test]
fn a_suppressed_gap_cannot_hide_a_double_cut_in_a_printout() {
    let parts = [part("Demo", Shape::Channel, 450., 2)];
    let plan = Plan::new(&parts, Settings { common: false, gap: 0., ..Default::default() }).unwrap();
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).err().unwrap().contains("twice"));
}

#[test]
fn every_section_has_a_printable_view_and_a_revision_stable_on_reopen() {
    let parts = Shape::ALL
        .into_iter()
        .enumerate()
        .map(|(i, shape)| part(&format!("P-{i:02}"), shape, 1234.567, 4))
        .collect::<Vec<_>>();
    let plan = Plan::new(&parts, Settings { common: true, ..Default::default() }).unwrap();
    let reopened: Plan = serde_json::from_slice(&serde_json::to_vec(plan.as_ref()).unwrap()).unwrap();
    let (doc, bytes) = render("DEMO", &parts, &plan, None, Paper::A4).unwrap();
    assert_eq!(doc.pages, Shape::ALL.len());
    assert_eq!(doc.plan_sha256, reopened.revision("DEMO", &parts).unwrap());
    let (_, same) = render("DEMO", &parts, &reopened, None, Paper::A4).unwrap();
    assert_eq!(bytes.len(), same.len());
    assert!(bytes == same);
}

#[test]
fn large_runs_can_still_print_one_physical_bar_without_overwriting_another() {
    let parts = [part("Channel", Shape::Channel, 3000., MAX_PAGES as u32 + 1)];
    let plan = Plan::new(&parts, Settings::default()).unwrap();
    assert!(render("DEMO", &parts, &plan, None, Paper::A4).err().unwrap().contains("single bar"));
    let (one, _) = render("DEMO", &parts, &plan, Some(MAX_PAGES), Paper::Letter).unwrap();
    assert_eq!(one.pages, 1);
    assert_eq!(one.bars[0].bar, MAX_PAGES + 1);
    assert_eq!(one.bars[0].first_page, 1);
    assert_eq!(one.bars[0].program_name, format!("DEMO-B{}", MAX_PAGES + 1));
}

#[test]
fn the_weld_marker_and_the_printed_requirement_follow_the_piece_that_specified_it() {
    use crate::engine::tube::Weld;
    for (shape, on, across, [y, z]) in [
        (Shape::Rectangular, On::Face(Face::Top), 12., [12., 28.]),
        (Shape::Rectangular, On::Face(Face::Side), 12., [-42., 12.]),
        (Shape::Rectangular, On::Face(Face::Bottom), 12., [-12., -28.]),
        (Shape::Rectangular, On::Face(Face::OtherSide), 12., [42., -12.]),
        (Shape::Round, On::Around(90.), 0., [-42., 0.]),
        (Shape::Round, On::Around(-90.), 0., [42., 0.]),
    ] {
        let mut parts = [part("Long", shape, 700., 1), part("Short", shape, 300., 1)];
        let w = Weld::new(&parts[1].section, on, across, 5.).unwrap();
        parts[1].weld = Some(w);
        let [u, v] = w.section_point(&parts[1].section).unwrap();
        assert!((u - y).abs() < 1e-8 && (v - z).abs() < 1e-8);
        assert_eq!(parts[1].weld_lines()[0].start, [0., u, v]);
        let plan = Plan::new(&parts, Settings::default()).unwrap();
        assert_eq!(plan.bars.len(), 1);
        assert_eq!(plan.bars[0].pieces[0].part, 0);
        for paper in [Paper::A4, Paper::Letter] {
            let (report, bytes) = render("DEMO", &parts, &plan, None, paper).unwrap();
            assert_eq!(report.bars[0].weld_position, Some(w.label()));
            assert!(bytes.starts_with(b"%PDF-"));
        }
    }
}
