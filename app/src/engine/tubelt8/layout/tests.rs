use super::*;
use crate::engine::{
    bars,
    tube::{EndCut, Section, Shape, TubePart},
    tubebench,
    tubelt8::Profile,
    tubeplan::{Plan, Target},
};
fn study(shape: Shape, shared: bool) -> Review {
    let stock = Section::new(shape, 80., Some(50.), 3., None).unwrap();
    let a = TubePart::new("DEMO-A", 1, "DEMO", stock.clone(), 301., 3).unwrap();
    let b = TubePart::new("DEMO-B", 1, "DEMO", stock, 205., 2).unwrap();
    let parts = [a, b];
    let plan = Plan::new(
        &parts,
        bars::Settings { length: 1800., trim: 12., tail: 110., gap: 4., common: shared, ..Default::default() },
    )
    .unwrap();
    let mut profile =
        Profile::from_settings(None, "02.01.00".into(), tubebench::demo::MACHINE_INI.as_bytes().into()).unwrap();
    profile.check_package = true;
    Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &profile, "FE").unwrap()
}
fn matched(shape: Shape, radial: bool) -> Review {
    let stock = Section::new(shape, 80., Some(50.), 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "DEMO", stock, 320., 3).unwrap();
    let cut = |top| EndCut { top, radial, ..Default::default() };
    p.set_ends([cut(-20.), cut(20.)]).unwrap();
    let parts = [p];
    let plan =
        Plan::new(&parts, bars::Settings { length: 1300., gap: 4., mitres: bars::Mitres::Share, ..Default::default() })
            .unwrap();
    let mut profile =
        Profile::from_settings(None, "02.01.00".into(), tubebench::demo::MACHINE_INI.as_bytes().into()).unwrap();
    profile.check_package = true;
    Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &profile, "FE").unwrap()
}

#[test]
fn profile_trials_are_advisory_and_follow_section_symmetry() {
    for (shape, step) in [(Shape::Round, 1), (Shape::Rectangular, 180), (Shape::Square, 90)] {
        let report = matched(shape, true);
        let bar = report.bar_check.as_ref().unwrap();
        assert_eq!(bar.end_pairs.len(), 1);
        let pair = &bar.end_pairs[0];
        let sample = pair.estimate.unwrap();
        assert_eq!(pair.occurrences, 2);
        assert_eq!(sample.common_degrees, 360);
        assert_eq!(sample.step_deg, step);
        assert_eq!(sample.best.unwrap().rotation_deg % step, 0);
        assert_eq!(sample.current.rotation_deg, 0);
        assert_eq!(pair.placed_gain_mm, bar.rows[1].gain_mm);
        assert_eq!(sample.test_depth_mm, 3.);
        let e = &report.programs[0].end_check;
        let fixed = e.fit_after(e, &report.section, true).unwrap();
        assert!(fixed.best.is_none());
        assert_eq!(fixed.step_deg, 0);
        assert_eq!(fixed.current, sample.current);
    }
    let flat = study(Shape::Channel, false);
    assert!(flat.bar_check.unwrap().end_pairs.is_empty());
}

#[test]
fn a_saved_gain_on_a_radial_pair_reopens_with_two_distinct_cuts() {
    for shape in [Shape::Square, Shape::Rectangular, Shape::Round] {
        let mut s = matched(shape, true);
        s.require_package_check().unwrap_or_else(|e| panic!("{shape:?} {e}"));
        let c = s.bar_check.as_ref().unwrap();
        let gain = 74. * 20f64.to_radians().tan();
        assert_eq!((c.rows.len(), c.shared_starts, c.gap_mm), (3, 0, 8.));
        assert!((c.gain_mm - 2. * gain).abs() < 0.000001);
        assert_eq!(c.rows[0].gain_mm, 0.);
        for row in &c.rows[1..] {
            assert!((row.gain_mm - gain).abs() < 0.000001);
            assert_eq!(row.start_source, "own cut");
        }
        let xml = draft::build(&s).unwrap();
        s.placements[1].gain += 0.01;
        assert!(Check::default().restore(&s, &xml).is_err());
        // Even a consistent total cannot override the actual mating planes.
        s.placements[2].gain -= 0.01;
        let changed = draft::build(&s).unwrap();
        assert!(Check::default().restore(&s, &changed).unwrap_err().contains("saving"));
    }
}

#[test]
fn a_reversed_channel_is_prepared_once_before_building_the_bar_record() {
    use crate::engine::tube::{Feature, Kind, On};
    for shape in [Shape::Channel, Shape::CChannel, Shape::Angle, Shape::AngleMirrored] {
        let stock = Section::new(shape, 70., Some(70.), 3., None).unwrap();
        let mut p = TubePart::new("DEMO", 1, "DEMO", stock, 300., 2).unwrap();
        let mut start = EndCut::default();
        let leg = shape.faces()[0];
        start.set_cope(&p.section, leg, Some(26.), Some(10.), Some(3.)).unwrap();
        p.set_end(false, start).unwrap();
        p.add_feature(Feature {
            on: On::Face(leg),
            kind: Kind::Hole { diameter: 10. },
            along: 96.,
            across: 4.,
            entry_angle: None,
            lead: None,
            finish: None,
            tabs: None,
        })
        .unwrap();
        let parts = [p];
        let plan = Plan::new(
            &parts,
            bars::Settings {
                length: 640.,
                trim: 10.,
                tail: 30.,
                gap: 6.,
                common: true,
                reverse: true,
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(plan.bars.len(), 1);
        let mut profile =
            Profile::from_settings(None, "02.01.00".into(), tubebench::demo::MACHINE_INI.as_bytes().into()).unwrap();
        profile.check_package = true;
        let mut s = Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &profile, "FE").unwrap();
        s.require_package_check().unwrap();
        let c = s.bar_check.as_ref().unwrap();
        assert_eq!(s.programs.len(), 2);
        assert!(!s.programs[0].reversed && s.programs[1].reversed);
        assert!(c.rows[1].reversed && s.placements[1].reversed);
        assert_eq!(c.rows[1].front_mm, [310., 610.]);
        assert_eq!(c.rows[1].start_source, "previous separation");
        let xml = draft::build(&s).unwrap();
        assert_eq!(xml.matches("<Reverse>0</Reverse>").count(), 2);
        let read = |r: &Review, x: &str| Check::default().restore(r, x);
        read(&s, &xml).unwrap();
        assert!(read(&s, &xml.replacen("<Reverse>0", "<Reverse>1", 1)).is_err());
        s.placements[1].reversed = false;
        assert!(read(&s, &xml).is_err());
        s.placements[1].reversed = true;
        s.settings.as_mut().unwrap().reverse = false;
        assert!(read(&s, &xml).is_err());
    }
}

#[test]
fn a_shared_mitre_removes_only_the_start_and_holds_the_bar_for_review() {
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel, Shape::Round, Shape::Rectangular]
    {
        let s = matched(shape, false);
        assert_eq!(s.programs.len(), 2);
        assert_eq!(s.programs[0].cuts.len(), 2);
        assert_eq!(s.programs[1].cuts.len(), 1);
        assert_eq!(s.programs[1].copies, 2);
        assert!(s.programs[1].shared_start);
        assert!(!s.programs[1].end_check.complete());
        assert!(s.placements[1].gain > 0. && s.placements[1].shared);
        assert!(s.require_package_check().is_err());
        assert_eq!(s.bar_check.unwrap().layout_bytes, 0);
    }
}

#[test]
fn each_start_links_to_one_program_and_uses_the_correct_frame() {
    for shape in [
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
        Shape::Square,
        Shape::Rectangular,
        Shape::Round,
    ] {
        let r = study(shape, true);
        r.require_package_check().unwrap_or_else(|e| panic!("{shape:?} {e}"));
        let c = r.bar_check.unwrap();
        assert_eq!(c.rows.len(), 5);
        assert_eq!((c.linked_programs, c.shared_starts, c.counters), (3, 4, 5));
        assert_eq!(c.trim_starts, usize::from(!shape.is_open()));
        assert_eq!(c.rows[0].front_mm, [12., 313.]);
        assert_eq!(c.rows[0].tail_offset_mm, 1487.);
        assert_eq!(c.rows[1].start_source, "previous separation");
        assert_eq!(c.rows[1].start_cut, None);
        assert_eq!(c.rows[1].front_mm, [313., 614.]);
        assert_eq!(c.rows[3].front_mm, [915., 1120.]);
        assert_eq!(c.rows[4].inside_mm, [1325., 1325.]);
        assert_eq!(c.leftover_mm, 365.);
        assert_eq!(c.gap_mm, 0.);
        assert!(c.contacts > 10);
    }
}
#[test]
fn a_stale_placement_link_or_contact_is_detected_even_when_the_bar_totals_are_correct() {
    let mut s = study(Shape::Channel, false);
    s.require_package_check().unwrap();
    let c = s.bar_check.as_ref().unwrap();
    assert_eq!(c.linked_programs, 2);
    assert_eq!(c.shared_starts, 0);
    assert_eq!(c.rows[0].start_source, "own cut");
    assert_eq!(c.rows[2].gap_mm, 4.);
    assert_eq!(c.gap_mm, 16.);
    assert_eq!(c.leftover_mm, 349.);
    let xml = draft::build(&s).unwrap();
    let read = |study: &Review, t: &str| Check::default().restore(study, t);
    read(&s, &xml).unwrap();
    let id = &s.programs[0].package_check.as_ref().unwrap().draft_sha256;
    assert!(read(&s, &xml.replace(id, &"a".repeat(64))).unwrap_err().contains("reference"));
    assert!(read(&s, &xml.replacen("<Gap>4.", "<Gap>5.", 1)).is_err());
    s.placements[1].part = 2;
    assert!(read(&s, &xml).unwrap_err().contains("different design"));
    s.placements[1].part = 1;
    s.placements[1].start += 0.01;
    assert!(read(&s, &xml).unwrap_err().contains("Placement 2"));
    s.placements[1].start -= 0.01;
    s.programs[0].package_check.as_mut().unwrap().contacts.as_mut().unwrap().inside_x_mm[0] = -0.01;
    assert!(read(&s, &xml).unwrap_err().contains("both walls"));
}
#[test]
fn a_bevel_reservation_does_not_excuse_a_bad_wall_or_wrong_orientation() {
    let stock = Section::new(Shape::Channel, 80., Some(50.), 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "FE", stock, 330., 2).unwrap();
    p.set_ends([EndCut { bevel: 20., ..Default::default() }, EndCut { bevel: 35., ..Default::default() }]).unwrap();
    let parts = [p];
    let plan = Plan::new(&parts, Default::default()).unwrap();
    let mut profile =
        Profile::from_settings(None, "02.01.00".into(), tubebench::demo::MACHINE_INI.as_bytes().into()).unwrap();
    profile.check_package = true;
    let mut r = Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &profile, "FE").unwrap();
    r.require_package_check().unwrap();
    let xml = draft::build(&r).unwrap();
    let check = |s: &Review| Check::default().restore(s, &xml);
    r.programs[0].bevel_allowance_mm.swap(0, 1);
    assert!(check(&r).unwrap_err().contains("Placement 1"));
    r.programs[0].bevel_allowance_mm.swap(0, 1);
    let contacts = r.programs[0].package_check.as_mut().unwrap().contacts.as_mut().unwrap();
    contacts.tilted_wall_x_mm.as_mut().unwrap()[0] -= 0.01;
    assert!(check(&r).unwrap_err().contains("both walls"));
}

#[test]
fn a_tilted_start_on_an_angle_can_be_checked_through_the_bar_layout() {
    let stock = Section::new(Shape::Angle, 80., Some(50.), 3., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "DEMO", stock, 320., 1).unwrap();
    p.set_end(false, EndCut { side: 10., ..Default::default() }).unwrap();
    let parts = [p];
    let plan = Plan::new(&parts, Default::default()).unwrap();
    let mut profile =
        Profile::from_settings(None, "02.01.00".into(), tubebench::demo::MACHINE_INI.as_bytes().into()).unwrap();
    profile.check_package = true;
    let r = Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &profile, "FE").unwrap();
    let c = r.bar_check.as_ref().unwrap();
    r.require_package_check().unwrap();
    assert_eq!(c.status, "match");
    assert!(c.layout_bytes > 0);
    assert_eq!(c.rows.len(), 1);
    let end = &r.programs[0].end_check.start;
    assert!(end.tilted_degrees > 0 && end.peak_tilt_deg == 10.);
    assert_eq!(c.rows[0].start_cut, Some(1));
}
