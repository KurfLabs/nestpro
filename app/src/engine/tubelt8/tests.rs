use super::*;
use tube::{EndCut, Face, Feature, Kind, On, Section, Shape, V3};

pub(super) fn profile() -> Profile {
    Profile {
        tools: Default::default(),
        machine: Machine::for_review(tubebench::demo::MACHINE_INI).unwrap(),
        slot: Some(1),
        software: "02.01.00".into(),
        digest: crate::engine::bpf::digest(tubebench::demo::MACHINE_INI.as_bytes()),
        grades: vec!["FE".into()],
        choices: Choices::default(),
        down_before: String::new(),
        check_cam: false,
        check_package:false,
        settings:tubebench::demo::MACHINE_INI.as_bytes().into(),
    }
}

fn design(shape: Shape) -> TubePart {
    let section = Section::new(shape, 80.0, Some(50.0), 3.0, None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Demo steel", section, 350.0, 3).unwrap();
    let on = if shape == Shape::Round { On::Around(20.0) } else { On::Face(Face::Bottom) };
    for (along, kind) in [
        (65.0, Kind::Hole { diameter: 12.0 }),
        (125.0, Kind::Slot { length: 30.0, width: 8.0, angle: 10.0 }),
        (215.0, Kind::Rectangle { width: 29.0, height: 17.0, corner: 3.0 }),
    ] {
        p.add_feature(Feature {
            finish: None,
            lead: None,
            entry_angle: None,
            tabs: None,
            kind,
            on: on.clone(),
            along,
            across: 0.0,
        })
        .unwrap();
    }
    p
}

#[test]
fn target_order_respects_the_rest_on_both_start_treatments() {
    use tube::order::Goal;
    let mut target = profile();
    target.machine = Machine::for_review(super::target::DEMO_INI).unwrap();
    for shape in [Shape::Angle, Shape::Channel, Shape::CChannel, Shape::Round] {
        let mut part = design(shape);
        part.length = 2100.;
        for (f, x) in part.features.iter_mut().zip([1800., 200., 900.]) {
            f.along = x;
            f.kind = Kind::Hole { diameter: 12. };
            if shape == Shape::Round {
                f.on = On::Projected(0.);
            }
        }
        let proposal = |p: &TubePart, fixed: &str| ordering::propose(p, Goal::Travel, fixed, Some((&target, "fe")));
        let error = proposal(&part, "1").err().unwrap();
        assert!(error.contains("feature 2 before feature 1"), "{shape:?} {error}");
        let p = proposal(&part, "").unwrap();
        let c = p.check.unwrap();
        assert_eq!(c.before_peak_mm, 1612.);
        assert_eq!(c.after_peak_mm, 120.);
        assert_eq!(c.limit_mm, 900.);
        assert_eq!(c.required_pairs, 2);
        assert_eq!(c.stock_trim_start, shape == Shape::Round);
        let first = usize::from(!c.stock_trim_start);
        assert_eq!(c.over_before, [first + 2, first + 3]);
        assert_eq!(c.before[first + 1].earlier_cut, Some(first + 1));
        assert!(c.before[first + 1].extra_mm > 1400.);
        assert_eq!(p.order.steps.iter().map(|s| s.original).collect::<Vec<_>>(), [2, 3, 1]);
        let again = proposal(&p.order.part, "").unwrap();
        assert_eq!(again.order.changed, 0);
        assert_eq!(again.check.unwrap().before, c.after);
    }
    let mirror = design(Shape::AngleMirrored);
    assert!(ordering::propose(&mirror, Goal::Rotation, "", Some((&target, "FE"))).err().unwrap().contains("67"));
    target.down_before = "2".into();
    assert!(
        ordering::propose(&design(Shape::Angle), Goal::Travel, "", Some((&target, "FE")))
            .err()
            .unwrap()
            .contains("travel")
    );
}

#[test]
fn inspect_each_approach_on_angle_channel_and_tube_without_crossing_program_boundaries() {
    use tube::head::Request;
    for shape in [
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
        Shape::Round,
        Shape::Square,
        Shape::Rectangular,
    ] {
        let p = design(shape);
        let mut r = Review::make("DEMO", &[p], None, Target::Part(0), &profile(), "FE").unwrap();
        let main = r.programs[0].main_program.clone();
        let mut req = Request::parse("report", 0., Some("1:1,5:2,15:5")).unwrap();
        r.check_head(&req).unwrap();
        let measured = r.head_check.as_ref().unwrap().minimum_gap_mm;
        assert!(r.head_check.as_ref().unwrap().approaches.is_none());
        req.approaches = true;
        r.check_head(&req).unwrap_or_else(|e| panic!("{shape:?} {e}"));
        let report = r.head_check.as_ref().unwrap();
        assert_eq!(main, r.programs[0].main_program);
        assert_eq!(measured, report.minimum_gap_mm);
        let a = report.approaches.as_ref().unwrap();
        let trace = &r.programs[0].trace;
        assert_eq!(a.unknown_arrivals, 2);
        assert_eq!(a.routes, trace.len() - 1);
        let stations = trace.iter().map(|c| c.setup.totals.travel.stations).sum::<usize>();
        assert_eq!(a.stations, stations);
        assert_eq!(a.samples, if shape.is_open() { 3 } else { 0 });
        assert_eq!(a.positions + a.turned_samples, a.intervals + a.items.len());
        assert_eq!(a.positions, a.routes + stations + a.samples + a.turned_samples + a.items.len());
        for row in &a.items {
            if row.cut == 1 {
                assert!(row.height_sample && row.stations == 0 && row.start_gap_mm.is_none());
            } else {
                assert!(row.program.is_some() && row.stations >= 7 && row.start_gap_mm.is_some());
            }
        }
        // Never reuse a previous result after an incomplete route.
        r.programs[0].trace[1].setup.travel.as_mut().unwrap().route.as_mut().unwrap().stations.pop();
        assert!(r.check_head(&req).is_err());
        assert!(r.head_check.is_none());
    }
}

#[test]
fn sample_turn_checks_both_directions_and_the_direct_arrival() {
    let part = design(Shape::Channel);
    let mut r = Review::make("DEMO", &[part.clone()], None, Target::Part(0), &profile(), "FE").unwrap();
    let (mut cam, _) = paths::make(&part, false, &profile(), "FE", &mut 250000).unwrap();
    let p = &mut cam.rapids[0].sampling[0];
    // Keep the same stock point and vary only the sampling direction.
    let [_, y, z] = p.v;
    let machine = profile().machine;
    let mut req = tube::head::Request::parse("report", 1., Some("1:2,10:4")).unwrap();
    req.approaches = true;
    for (deg, expect) in [(0.9_f64, false), (1.01, true), (30., true)] {
        let (s, c) = deg.to_radians().sin_cos();
        cam.rapids[0].sampling[0].v = [0., c * y - s * z, s * y + c * z];
        let posted = lt8::inspect(&cam, &machine, DATE, lt8::trace::Level::review(true)).unwrap();
        assert_eq!(posted.trace[0].turned_sample_tool.is_some(), expect);
        r.programs[0].trace = posted.trace;
        r.check_head(&req).unwrap();
        let a = r.head_check.as_ref().unwrap().approaches.as_ref().unwrap();
        let first = &a.items[0];
        assert_eq!(first.turned_sample, expect);
        assert_eq!(first.positions, if expect { 3 } else { 2 });
        assert_eq!(first.intervals, if expect { 3 } else { 1 });
    }
    r.programs[0].trace[0].height_sample_tool = None;
    assert!(r.check_head(&req).unwrap_err().contains("sample"));
}

#[test]
fn native_designs_reach_the_post_and_use_both_actual_toes() {
    let profile = profile();
    for (shape, number, mask) in [
        (Shape::Angle, 9, "1100"),
        (Shape::AngleMirrored, 67, "0110"),
        (Shape::Channel, 10, "1110"),
        (Shape::CChannel, 11, "1101"),
        (Shape::Round, 1, "0001"),
        (Shape::Square, 2, "1111"),
        (Shape::Rectangular, 3, "1111"),
    ] {
        let p = design(shape);
        let (cam, cuts) = paths::make(&p, false, &profile, "FE", &mut 250000).unwrap();
        assert_eq!(cuts.len(), 5);
        assert_eq!(cam.section, number);
        assert!((cuts[0].minimum_x - 350.0).abs() < 1e-9 && cuts[4].maximum_x.abs() < 1e-9);
        assert!((cuts[1].maximum_x - 285.0 - 6.0).abs() < 0.05);
        assert!((cuts[1].lead - 4.).abs() < 1e-7);
        assert_eq!(cuts.iter().filter(|c| c.height_sample.is_some()).count(), if shape.is_open() { 2 } else { 0 });
        assert_eq!(cam.envelope.len(), 360);
        if shape.is_open() {
            for (k, right) in [(0, false), (4, true)] {
                let f = &cam.contours[k].faces;
                let nominal = tube::end_path(&p, right);
                let toe = |a: V3, b: V3| (a[1] - b[1]).hypot(a[2] - b[2]) < 1e-8;
                assert!(toe(f[1].start.p, nominal[0].p), "{shape:?}");
                assert!(toe(f.last().unwrap().start.p, nominal.last().unwrap().p));
                assert!(!toe(f[1].start.p, f.last().unwrap().start.p));
                assert!(!f.first().unwrap().sensor && !f.last().unwrap().sensor);
            }
        }
        let result = Review::make("Demo", &[p], None, Target::Part(0), &profile, "fe").unwrap();
        let text = &result.programs[0].main_program;
        assert!(text.contains(&format!("(MAT_SECTION,{number})")));
        assert!(text.contains(&format!("(GEO_FACES_BITMASK,'B{mask}')")), "{shape:?}");
        let count = if shape.is_open() { 5 } else { 4 };
        assert_eq!(result.programs[0].stock_trim_start, !shape.is_open());
        assert!(text.contains(&format!("pInit({count})")) && text.contains(&format!("pGeoInit({count},0,0)")));
        assert_eq!(result.weld_pre_clean.is_none(), shape.is_open());
        assert!(result.straight_trim.contains("pInit(1)"));
        assert!(result.support_table.contains("rFwTab[359]"));
        assert!(result.programs[0].scrap_table.contains("MinShfX"));
        assert_eq!(result.placements.len(), 1);
    }
}

#[test]
fn angle_support_is_measured_to_the_metal_and_tilt_reverses_with_x() {
    let mut p = design(Shape::Angle);
    p.set_end(false, EndCut { top: 15.0, side: 5.0, bevel: 5.0, ..Default::default() }).unwrap();
    let profile = profile();
    let (cam, cuts) = paths::make(&p, false, &profile, "FE", &mut 250000).unwrap();
    assert!(cam.envelope[225] < (40.0 + 25.0) / 2.0_f64.sqrt() - 10.0);
    assert!(cuts[0].max_tilt > 10.0 && cuts[0].max_tilt < 30.0);
    let q = &cam.contours[0].faces[1].start;
    let expected = tube::end_path(&p, false)[0];
    assert!((q.p[0] + expected.p[0] - p.length).abs() < 1e-8);
    assert!((q.v[0] + expected.tool[0]).abs() < 1e-8);
    let review = Review::make("Demo", &[p.clone()], None, Target::Part(0), &profile, "FE").unwrap();
    assert!(review.programs[0].main_program.contains("pSetNum(OPT_3D,1)"));
    assert!(paths::make(&p, false, &profile, "FE", &mut 2).is_err());
    let mut disabled = profile;
    disabled.machine = Machine::from_ini("[Parameters]\nNoTilt=1");
    assert!(Review::make("Demo", &[p], None, Target::Part(0), &disabled, "FE").err().unwrap().contains("3D"));
}

#[test]
fn repeated_parts_share_the_start_only_where_the_nest_says_so() {
    let parts = [design(Shape::Channel)];
    let plan = Plan::new(&parts, bars::Settings { common: true, ..Default::default() }).unwrap();
    let r = Review::make("Demo", &parts, Some(&plan), Target::Bar(0), &profile(), "FE").unwrap();
    assert_eq!(r.programs.len(), 2);
    assert_eq!(r.placements.iter().map(|p| p.program).collect::<Vec<_>>(), [1, 2, 2]);
    assert_eq!(r.programs[1].copies, 2);
    assert_eq!(r.programs[1].cuts.len(), 4);
    assert!(r.programs[1].main_program.contains("pInit(4)"));
    assert!(r.text(1, 4).is_none());
    assert_eq!(r.placements[0].end, r.placements[1].start);
    assert!(r.programs[1].shared_start);
    assert!(Review::make("Demo", &parts, None, Target::Bar(0), &profile(), "FE").is_err());
    assert!(Review::make("Demo", &parts, None, Target::Part(0), &profile(), "AL").is_err());
    assert!(
        Review::make("Demo", &[design(Shape::CChannelMirrored)], None, Target::Part(0), &profile(), "FE")
            .err()
            .unwrap()
            .contains("Mirrored C")
    );
}

#[test]
fn angle_approaches_the_bottom_at_the_start_and_the_side_at_separation() {
    let (cam, cuts) = paths::make(&design(Shape::Angle), false, &profile(), "FE", &mut 250000).unwrap();
    for (i, approach, entry, sample, exit) in [
        (0, [350.0, 46.0, -25.0], [350.0, 40.0, -25.0], [350.0, 35.0, -25.0], [350.0, -40.0, 29.0]),
        (4, [0.0, -40.0, 31.0], [0.0, -40.0, 25.0], [0.0, -40.0, 20.0], [0.0, 44.0, -25.0]),
    ] {
        let faces = &cam.contours[i].faces;
        assert_eq!(faces[0].start.p, approach);
        assert_eq!(faces[1].start.p, entry);
        assert_eq!(cuts[i].height_sample, Some(sample));
        assert_eq!(faces.last().unwrap().points.last().unwrap().p, exit);
        assert!(!faces[1].sensor && faces[2].sensor);
        assert!(!faces[faces.len() - 2].sensor && !faces[faces.len() - 3].sensor);
        assert_eq!(faces[faces.len() - 2].len, 1.0);
        assert_eq!(faces[faces.len() - 3].len, 4.0);
        assert_eq!(faces.last().unwrap().len, 4.0);
        assert_eq!(cam.rapids[i].end.as_ref().unwrap().p, approach);
        assert_eq!(cam.rapids[i + 1].start.as_ref().unwrap().p, exit);
    }
}

#[test]
fn closed_profiles_turn_opposite_ways_and_later_gaps_need_new_starts() {
    let target = profile();
    for shape in [Shape::Round, Shape::Square, Shape::Rectangular] {
        let parts = [design(shape)];
        let (cam, _) = paths::make(&parts[0], false, &target, "FE", &mut 250000).unwrap();
        for (i, sign) in [(0, 1.0), (4, -1.0)] {
            let mut turn = 0.0;
            let cut = &cam.contours[i];
            let mut a = cut.faces[0].start.a;
            for q in cut.faces.iter().flat_map(|f| &f.points) {
                turn += (q.a - a + 180.0).rem_euclid(360.0) - 180.0;
                a = q.a;
            }
            assert!((turn - sign * 360.0).abs() < 1e-6, "{shape:?} cut {i}, turn {turn}");
        }
        for trim in [0.0, 10.0] {
            let plan =
                Plan::new(&parts, bars::Settings { trim, gap: 5.0, common: false, ..Default::default() }).unwrap();
            let r = Review::make("Demo", &parts, Some(&plan), Target::Bar(0), &target, "FE").unwrap();
            assert_eq!(r.programs.len(), if trim > 0.0 { 2 } else { 1 });
            assert_eq!(r.programs[0].stock_trim_start, trim > 0.0);
            let last = r.programs.last().unwrap();
            assert!(!last.stock_trim_start && !last.shared_start);
            assert_eq!(last.cuts.len(), 5);
            assert_eq!(last.cuts[0].label, "Start");
        }
    }
}

#[test]
fn a_tangent_entry_is_one_arc_and_each_individual_tab_keeps_a_direct_restart() {
    use crate::engine::tubecam::face;
    let target = Profile { check_package: true, check_cam: true, ..profile() };
    for (i, shape) in [
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
        Shape::Square,
        Shape::Rectangular,
        Shape::Round,
        Shape::Round,
    ]
    .into_iter()
    .enumerate()
    {
        let mut part = design(shape);
        for k in 0..part.features.len() {
            let mut f = part.features[k].clone();
            f.lead = Some(tube::Lead::Arc(tube::ArcLead { radius_mm: 1.5, sweep_deg: 110. }));
            if i == 7 {
                f.on = On::Projected(315.);
                f.across = 5.;
            }
            if k == 1 {
                f.tabs =
                    Some(tube::Tabs { positions: vec![17., 76.], position: 50., count: 2, width: 1., optional: false });
            }
            part.change_feature(k, f).unwrap();
        }
        let (cam, _) = paths::make(&part, false, &target, "FE", &mut 250000).unwrap();
        for (j, f) in part.features.iter().enumerate() {
            let entry = entry_preview(&part.section, f).unwrap();
            let lead = &cam.contours[j + 1].faces[0];
            let product = &cam.contours[j + 1].faces[1];
            assert_eq!(lead.kind, face::LEAD_ARC);
            assert_eq!(lead.points.len(), entry.surface.len());
            assert_eq!(entry.drawing.len(), entry.surface.len());
            assert!(paths::distance(lead.points.last().unwrap().p, product.start.p) < 1e-6);
            for (v, q) in entry.surface.iter().zip(&lead.points) {
                let [x, y, z] = v.p;
                assert!(paths::distance([part.length - x, y, z], q.p) < 1e-6);
                assert!(paths::distance(q.v, v.tool) < 1e-6);
                if i == 7 {
                    assert_eq!(v.tool, entry.surface[0].tool);
                }
            }
        }
        let r = Review::make("Demo", &[part], None, Target::Part(0), &target, "FE").unwrap();
        r.require_cam_check().unwrap();
        let prog = &r.programs[0];
        assert_eq!(prog.cam_check.as_ref().unwrap().joints, [2, 0]);
        let check = prog.package_check.as_ref().unwrap();
        assert_eq!(check.status, "review", "{i} {:?}", check.error);
        assert!(check.rebuilt_layout && check.notices.iter().any(|s| s.contains("Arc entry")));
        assert!(r.require_package_check().is_err());
    }
}

#[test]
fn tabs_share_the_same_surface_boundaries_in_the_lt8_study_and_the_nominal_program() {
    for shape in [
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
        Shape::Round,
        Shape::Square,
        Shape::Rectangular,
    ] {
        let mut p = design(shape);
        for (i, f) in p.features.iter_mut().enumerate() {
            f.tabs = Some(tube::Tabs {
                positions: if i == 1 { vec![] } else { vec![12., 71.] },
                count: 2,
                width: 1.5,
                position: 45.0,
                optional: i == 1,
            });
        }
        let target = Profile { check_cam: true, check_package: true, ..profile() };
        let (cam, _) = paths::make(&p, false, &target, "FE", &mut 250000).unwrap();
        assert_eq!(cam.joint_counts(), [4, 2]);
        let nominal = tubeprogram::part(&p).unwrap();
        for (k, c) in nominal.cuts.iter().enumerate().skip(1).take(3) {
            let faces = &cam.contours[k].faces;
            let joint_faces: Vec<_> = faces.iter().filter(|f| f.kind == crate::engine::tubecam::face::JOINT).collect();
            assert_eq!(joint_faces.len(), 2);
            assert_eq!(c.tabs.len(), 2);
            for (&f, t) in joint_faces.iter().zip(&c.tabs) {
                let q = c.points[t.first_point - 1].position;
                assert!((q[0] + f.start.p[0] - p.length).abs() < 1e-8);
                assert_eq!(q[1..], f.start.p[1..]);
                assert_eq!(f.optional_joint, t.optional);
                assert!(c.points[t.first_point - 1..t.last_point - 1].iter().all(|q| !q.cut_to_next));
                assert!(c.points[t.last_point - 1].cut_to_next);
            }
        }
        let r = Review::make("Demo", &[p], None, Target::Part(0), &target, "FE").unwrap();
        r.require_cam_check().unwrap();
        assert_eq!(r.programs[0].cam_check.as_ref().unwrap().joints, [4, 2]);
        let check = r.programs[0].package_check.as_ref().unwrap();
        assert_eq!(check.status, "review", "{shape:?} {:?}", check.error);
        assert_eq!(check.matching_payloads, check.records.len());
        assert!(check.rebuilt_layout && !check.notices.is_empty());
        assert!(r.require_package_check().is_err());
        let text = &r.programs[0].main_program;
        assert_eq!(text.matches("pJntInit(").count(), 6);
        assert_eq!(text.matches("pJntTerm(").count(), 6);
        assert!(text.contains("bDoMjOpt(") && text.contains("bDoMjStd("));
    }
}

#[test]
fn package_round_trip_checks_all_applicable_outputs_and_restores_stock() {
    let mut target = profile();
    target.check_package = true;
    for shape in [
        Shape::Round,
        Shape::Square,
        Shape::Rectangular,
        Shape::FlatOval,
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
    ] {
        let mut p = design(shape);
        if !shape.is_open() {
            p.set_end(false, EndCut { side: 5., radial: true, ..Default::default() }).unwrap();
        }
        let r = Review::make("DEMO", &[p], None, Target::Part(0), &target, "FE").unwrap();
        r.require_package_check().unwrap();
        let prog = &r.programs[0];
        let check = prog.package_check.as_ref().unwrap();
        let count = if shape.is_open() { 14 } else { 15 };
        assert_eq!(check.records.len(), count);
        assert_eq!((check.matching_payloads, check.matching_sizes), (count, count));
        assert_eq!(check.matching_outputs, count - 10);
        assert!(check.settings_match && check.drawing_match && check.nest_match && check.rebuilt_layout);
        assert_eq!(check.offset_rows, prog.cuts.len());
        assert_eq!(check.heights, 360);
        assert_eq!(check.index_fields, check.checked_fields);
        assert!(check.checked_fields > 100);
        assert_eq!(check.records[0].sha256, prog.cam_check.as_ref().unwrap().cam_sha256);
        assert!(check.records.iter().all(|e| e.sha256.len() == 64 && e.original_bytes > 0 && e.stored_bytes > 0));
    }
}
#[test]
fn a_coped_open_section_keeps_both_toes_and_the_two_end_profiles() {
    let mut target = profile();
    target.check_package = true;
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        let s = Section::with_radii(shape, 84., Some(59.), 4.7625, Some(0.), Some(4.75742), Some(2.)).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 460., 1).unwrap();
        let mut end = EndCut::default();
        let wall = p.section.wall;
        let leg = p.section.free_legs().unwrap()[0];
        end.set_cope(&p.section, leg, Some(28.), Some(wall), Some(wall)).unwrap();
        p.set_ends([end.clone(), end]).unwrap();
        let r = Review::make("DEMO", &[p], None, Target::Part(0), &target, "FE").unwrap();
        r.require_package_check().unwrap();
        let d = &r.programs[0];
        let c = d.package_check.as_ref().unwrap();
        assert!(c.borders > 0 && c.planes > 0);
        assert!(d.end_check.start.positions > 0 && d.end_check.separation.positions > 0);
    }
}
#[test]
fn broken_settings_fail_and_explicit_square_starts_survive_a_shaped_separation() {
    let mut target = profile();
    target.check_package = true;
    let mut p = design(Shape::Channel);
    let check = |t: &Profile, p: &TubePart| {
        Review::make("DEMO", std::slice::from_ref(p), None, Target::Part(0), t, "FE").unwrap()
    };
    let mut bad = target.clone();
    bad.settings = b"DEMO".as_slice().into();
    let r = check(&bad, &p);
    r.require_cam_check().unwrap();
    assert!(r.require_package_check().unwrap_err().contains("settings"));
    assert!(r.programs[0].package_check.as_ref().unwrap().records.is_empty());
    p.set_end(true, EndCut { side: -5., ..Default::default() }).unwrap();
    let r = check(&target, &p);
    r.require_cam_check().unwrap();
    r.require_end_check().unwrap();
    r.require_package_check().unwrap();
    let p = &r.programs[0];
    let e = &p.end_check;
    assert_eq!((e.part_type, e.start.end_type, e.separation.end_type), (3, 1, 2));
    assert!(e.type_alone_loses_start);
    assert_eq!(e.start.cut, Some(1));
    assert_eq!(e.separation.cut, Some(p.cuts.len()));
    assert!(!p.stock_trim_start && !p.shared_start);
    assert!(e.start.profile.is_empty() && !e.separation.profile.is_empty());
    let c = p.package_check.as_ref().unwrap();
    assert_eq!(c.status, "match");
    assert!(!c.records.is_empty() && !c.draft_sha256.is_empty());
}

#[test]
fn signed_end_profiles_survive_the_package_on_every_postable_shape() {
    let mut target = profile();
    target.check_package = true;
    for shape in [
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Channel,
        Shape::CChannel,
        Shape::Round,
        Shape::Square,
        Shape::Rectangular,
        Shape::FlatOval,
    ] {
        let section = Section::new(shape, 80., Some(50.), 3., None).unwrap();
        let mut p = TubePart::new("DEMO", 1, "FE", section, 400., 1).unwrap();
        let e = EndCut { top: 12., side: -7., ..Default::default() };
        p.set_ends([e.clone(), e]).unwrap();
        let r = Review::make("DEMO", std::slice::from_ref(&p), None, Target::Part(0), &target, "FE").unwrap();
        r.require_package_check().unwrap_or_else(|e| panic!("{shape:?} {e}"));
        let data = &r.programs[0].end_check;
        assert!(data.nesting_checked && data.complete());
        assert_eq!(data.expected_type, Some(3));
        for end in [&data.start, &data.separation] {
            assert!(end.tilted_degrees > 0 && !end.limits_only);
            assert_eq!(end.profile.len(), end.profile_tilt_deg.len());
            assert!(end.profile.iter().zip(&end.profile_tilt_deg).all(|(x, a)| x.0 == a.0 && a.1.abs() < 15.));
            assert!(end.max_angle_error_deg <= 0.00005);
            assert!(end.max_shift_mm <= 3.000001);
        }
        if shape == Shape::Angle {
            let [lo, hi] = data.plane_limits_mm.unwrap();
            assert!(lo.abs() < 1e-6 && (hi - p.length).abs() < 1e-6);
            assert!(data.cut_limits_mm[0] > 0.1 && data.cut_limits_mm[1] < p.length - 0.1);
        }
    }
}

#[test]
fn bevel_keeps_programmed_and_corrected_limits_separate_and_bar_checks_both_walls() {
    let mut target = profile();
    target.check_package = true;
    for shape in [Shape::Angle, Shape::Channel, Shape::Round] {
        let mut p = design(shape);
        let bevel = EndCut { bevel: 17., ..Default::default() };
        p.set_ends([bevel.clone(), bevel]).unwrap();
        let parts = [p];
        let plan = crate::engine::tubeplan::Plan::new(&parts, Default::default()).unwrap();
        let r = Review::make("DEMO", &parts, Some(&plan), Target::Bar(0), &target, "FE").unwrap();
        let d = &r.programs[0];
        assert_eq!(d.package_check.as_ref().unwrap().status, "match");
        let ends = &d.end_check;
        assert_eq!(ends.cut_limits_mm, [0., 350.]);
        let shift = 3. * 17f64.to_radians().tan();
        for (end, x, a) in [(&ends.start, 350. + shift, -17.), (&ends.separation, -shift, 17.)] {
            assert!(end.limits_only && end.tilted_degrees > 0);
            assert!((end.max_shift_mm - shift).abs() < 1e-6);
            assert!(end.limits_mm.iter().all(|v| (v - x).abs() < 1e-6));
            assert!(end.profile_tilt_deg.iter().all(|&(_, v)| v == a));
        }
        r.require_package_check().unwrap_or_else(|e| panic!("{shape:?} {e}"));
        let bar = r.bar_check.as_ref().unwrap();
        assert_eq!(bar.rows.len(), 3);
        let shift = if shape.is_open() { shift * std::f64::consts::SQRT_2 } else { shift };
        assert!((bar.bevel_allowance_mm - 6. * shift).abs() < 1e-6);
        for row in &bar.rows {
            let [start, end] = row.front_mm;
            let [a, b] = row.reserved_mm;
            assert!((start - a - shift).abs() < 1e-6 && (b - end - shift).abs() < 1e-6);
            let contacts = row.tilted_wall_mm.unwrap();
            assert!((contacts[0] - a).abs() < 0.001 && (contacts[1] - b).abs() < 0.001);
        }
    }
}

#[test]
fn a_complete_plane_must_still_match_the_drawing_and_the_stock() {
    let m = profile();
    for (shape, top, side) in [(Shape::Angle, 12., -7.), (Shape::AngleMirrored, -13., -24.), (Shape::Round, -13., -24.)]
    {
        let mut p = design(shape);
        p.features.clear();
        let e = EndCut { top, side, ..Default::default() };
        p.set_ends([e.clone(), e]).unwrap();
        let cam = paths::make(&p, false, &m, "FE", &mut 250000).unwrap().0;
        let check = |c: &crate::engine::tubecam::TubeCam| tubebench::endcheck::Report::estimate(c);
        let r = check(&cam);
        assert!(r.nesting_checked && r.plane_limits_mm.is_some(), "{shape:?} {:?}", r.issue);
        let mut bad = cam.clone();
        bad.length += 0.1;
        assert!(!check(&bad).complete());
        let mut bad = cam.clone();
        let faces = &mut bad.contours[0].faces;
        let long = faces.iter_mut().filter(|f| f.is_cut()).max_by_key(|f| f.points.len()).unwrap();
        let mid = long.points.len() / 2;
        long.points[mid].p[0] += 0.1;
        assert!(!check(&bad).complete());
        let mut bad = cam;
        let faces = &mut bad.contours[0].faces;
        let i = faces.iter().position(|f| f.is_cut()).unwrap();
        faces.remove(i);
        assert!(!check(&bad).complete());
    }
}

#[test]
fn an_unresolved_tool_exit_on_a_sharp_heel_is_located_and_held_for_review() {
    let s = Section::with_radii(Shape::Angle, 116., Some(75.), 2., Some(0.), Some(4.), Some(2.)).unwrap();
    let mut p = TubePart::new("DEMO", 1, "FE", s, 500., 1).unwrap();
    let end = EndCut { top: 30., side: -15., bevel: 10., ..Default::default() };
    p.set_ends([end.clone(), end]).unwrap();
    let mut m = profile();
    m.check_package = true;
    let r = Review::make("DEMO", &[p], None, Target::Part(0), &m, "FE").unwrap();
    let d = &r.programs[0];
    assert!(d.end_check.complete() && d.end_check.nesting_checked);
    assert!(d.notices.iter().any(|n| n.contains("no verified exit")));
    let contacts = d.package_check.as_ref().unwrap().contacts.as_ref().unwrap();
    let [cut, face, point] = contacts.first_unresolved_tilt.unwrap();
    let [number, index] = contacts.first_unresolved_path.unwrap();
    assert_eq!(number, cut);
    let q = d.trace[number - 1].faces.iter().flat_map(|f| &f.path).nth(index - 1).unwrap();
    assert!(q.stock.is_none());
    assert_eq!(contacts.locate(&[]), None);
    let position = contacts.first_unresolved_mm.unwrap();
    assert!(q.position_mm.iter().zip(position).all(|(a, b)| (a - b).abs() < 1e-7));
    assert!(contacts.unresolved_tilted_contacts > 0 && contacts.first_unresolved_mm.is_some());
    assert!(r.require_package_check().unwrap_err().contains(&format!("cut {cut}, face {face}, point {point}")));
}

#[test]
fn c_channel_preserves_the_open_sector_when_the_two_flats_repeat_the_same_row() {
    let mut p = design(Shape::CChannel);
    p.features.clear();
    let end = EndCut { top: 30., ..Default::default() };
    p.set_ends([end.clone(), end]).unwrap();
    let mut m = profile();
    m.check_package = true;
    let r = Review::make("DEMO", &[p], None, Target::Part(0), &m, "FE").unwrap();
    r.require_package_check().unwrap();
    let e = &r.programs[0].end_check;
    for end in [&e.start, &e.separation] {
        assert_eq!(end.runs.len(), 2);
        let second = end.runs[1][0];
        assert!(second > end.runs[0][1] + 1);
        assert!(!end.profile.iter().any(|p| p.0 == second));
        assert!(end.profile.iter().all(|p| end.runs.iter().any(|r| (r[0]..=r[1]).contains(&p.0))));
    }
}

#[test]
fn trace_uses_toe_direction_and_sampling_on_three_open_profiles() {
    for shape in [Shape::Angle, Shape::Channel, Shape::CChannel] {
        let input = [design(shape)];
        let target = profile();
        let with = Review::make("Demo", &input, None, Target::Part(0), &target, "FE").unwrap();
        let without = Review::with_paths("Demo", &input, None, Target::Part(0), &target, "FE", false).unwrap();
        let main = &with.programs[0];
        let trace = &main.trace;
        assert_eq!(main.main_program, without.programs[0].main_program);
        assert_eq!(trace.len(), main.cuts.len());
        let (first, last) = (&trace[0], trace.last().unwrap());
        assert_eq!(first.operation, "Open start");
        assert_eq!(last.operation, "Open separation");
        assert!((first.turn_degrees.abs() - if shape == Shape::Angle { 90.0 } else { 180.0 }).abs() < 0.0001);
        assert!((first.turn_degrees + last.turn_degrees).abs() < 0.0001);
        assert_eq!(first.max_head_tilt_degrees, 0.0);
        assert_eq!(first.height_sample_mm, main.cuts[0].height_sample);
        for (i, c) in trace.iter().enumerate() {
            assert_eq!(c.number, i + 1);
            assert_eq!(main.main_program.lines().nth(c.program_lines[1] - 1), Some("pGeoTerm"));
            assert!(c.faces.iter().all(|f| f.path.len() == f.point_count));
            assert!(c.faces.iter().flat_map(|f| &f.path).all(|p| p.position_mm.iter().all(|n| n.is_finite())));
        }
    }
}

#[test]
fn a_coped_leg_keeps_the_return_and_the_chamfer_in_the_prepared_path() {
    let profile = profile();
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        let mut p = design(shape);
        p.features.clear();
        let s = &p.section;
        let leg = s.free_legs().unwrap()[0];
        let mut cut = EndCut::default();
        cut.set_cope(s, leg, Some(30.), Some(8.), Some(4.)).unwrap();
        p.set_ends([cut.clone(), cut.clone()]).unwrap();
        let (cam, _) = paths::make(&p, false, &profile, "FE", &mut 250000).unwrap();
        assert_eq!((cam.end_right, cam.end_left), (2, 2));
        assert_eq!(cam.contours.len(), 2);
        for (i, c) in cam.contours.iter().enumerate() {
            let points = c.faces.iter().filter(|f| f.is_cut()).flat_map(|f| &f.points).collect::<Vec<_>>();
            let n = leg.normal();
            let inward = |q: &crate::engine::tubecam::CamPoint| {
                (if n[1] != 0. { p.section.width } else { p.section.height }) * 0.5 - q.p[1] * n[1] - q.p[2] * n[2]
            };
            for (x, d) in [(30., 8.), (4., 8.), (0., 12.)] {
                let at = if i == 0 { p.length - x } else { x };
                assert!(
                    points.iter().any(|q| (q.p[0] - at).abs() < 1e-7 && (inward(q) - d).abs() < 1e-7),
                    "{shape:?} {i} {x} {d}"
                );
            }
            assert!(points.iter().all(|q| q.v[0].abs() < 1e-8));
        }
        crate::lt8::inspect(&cam, &profile.machine, "01/01/2000 00:00:00", crate::lt8::trace::Level::Points).unwrap();
    }
}

#[test]
fn radial_mitre_stays_transverse_and_preserves_the_sharp_corner_exit() {
    let mut p = design(Shape::Rectangular);
    p.section.corner = Some(0.);
    p.set_ends(std::array::from_fn(|_| EndCut { top: 45., radial: true, ..Default::default() })).unwrap();
    let (cam, cuts) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert!((cuts[0].maximum_x - p.length).abs() < 1e-7);
    assert!((cuts[0].minimum_x - p.length + 77.).abs() < 1e-7);
    assert!((cuts[4].maximum_x - 77.).abs() < 1e-7);
    for k in [0, 4] {
        let pts = cam.contours[k].faces.iter().flat_map(|f| &f.points);
        assert!(pts.clone().all(|q| q.v[0] == 0. && q.ang_xz == 0.));
        assert!(pts.clone().any(|q| q.wall > 3.9));
    }
}

#[test]
fn a_shoulder_on_the_join_of_a_closed_end_never_becomes_a_diagonal_cut() {
    use tube::{EndStep, StepKind};
    for kind in [StepKind::Tongue, StepKind::Notch] {
        let mut p = design(Shape::Rectangular);
        let mut end = EndCut::default();
        end.set_step(&p.section, 0, Some(EndStep { kind, face: Face::Top, across: 5., width: 10., depth: 27. }))
            .unwrap();
        p.set_ends(std::array::from_fn(|_| end.clone())).unwrap();
        let (cam, cuts) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        assert_eq!(cuts[0].minimum_x, 323.);
        assert_eq!(cuts[4].maximum_x, 27.);
        for i in [0, 4] {
            let faces = &cam.contours[i].faces;
            let mut travel = 0.;
            for (j, f) in faces.iter().enumerate() {
                let last = f.points.last().unwrap();
                let first = &faces[(j + 1) % faces.len()].points[0];
                assert!((0..3).all(|k| (last.p[k] - first.p[k]).abs() < 1e-7));
                for pair in f.points.windows(2) {
                    let (a, b) = (&pair[0], &pair[1]);
                    let dx = (b.p[0] - a.p[0]).abs();
                    if dx > 1e-8 {
                        assert!((a.p[1] - b.p[1]).hypot(a.p[2] - b.p[2]) < 1e-8);
                        assert_eq!(a.v, b.v);
                        assert!(dx <= 10.);
                        travel += dx;
                    }
                }
            }
            assert!((travel - 54.).abs() < 1e-7);
        }
    }
}

fn halfway_example() -> (TubePart, crate::engine::tubecam::TubeCam) {
    let section = Section::new(Shape::Round, 64., None, 2., None).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Demo steel", section, 360., 1).unwrap();
    let mut f = Feature {
        kind: Kind::Hole { diameter: 8. },
        on: On::Projected(48.),
        along: 180.,
        across: 0.,
        lead: None,
        finish: None,
        entry_angle: Some(330.),
        tabs: None,
    };
    f.lead = Some(tube::Lead::Straight(f.automatic_lead(2.).unwrap()));
    p.add_feature(f).unwrap();
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!(cam.contours[1].faces[0].points.len(), 3);
    (p, cam)
}

pub(in crate::engine) fn round_chord_example() -> crate::engine::tubecam::TubeCam {
    let (mut p, g) = tube::readings::chords::demo(false);
    p.end_readings[0] = tube::readings::Edge::recover(&p.section, p.length, false, &p.ends[0], &g).unwrap();
    let (cam, cuts) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!(cuts[0].end_readings.as_ref().unwrap().matched, 11);
    assert_eq!(cam.contours[0].faces[0].points.len(), 3);
    cam
}

pub(in crate::engine) fn measured_halfway_example() -> crate::engine::tubecam::TubeCam {
    let (mut p, mut cam) = halfway_example();
    let lead = &mut cam.contours[1].faces[0].points;
    lead[1].p[0] += 0.000008;
    let a = 0.000012_f64 / 32.;
    let [_, y, z] = lead[1].p;
    lead[1].p[1] = y * a.cos() + z * a.sin();
    lead[1].p[2] = z * a.cos() - y * a.sin();
    let m = tube::entry::midpoint::Midpoint::recover(&p.section, &p.features[0], lead).unwrap();
    p.features[0].straight_lead_mut().unwrap().midpoint = Some(m);
    let adjusted = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap().0;
    let read = &adjusted.contours[1].faces[0].points;
    for (a, b) in read.iter().zip(lead) {
        assert!(paths::distance(a.p, b.p) < 1e-9);
    }
    assert!((read[1].ang_yz - 0.5 * read[2].ang_yz).abs() < 1e-8);
    adjusted
}

#[test]
fn the_halfway_position_uses_the_wall_and_keeps_the_lead_endpoints() {
    let (p, plain) = halfway_example();
    let a = &plain.contours[1].faces[0].points;
    let sweep = |i: usize, j: usize| {
        let (a, b) = (a[i].p, a[j].p);
        (a[1] * b[2] - b[1] * a[2]).atan2(a[1] * b[1] + a[2] * b[2])
    };
    assert!((sweep(0, 1) - sweep(1, 2)).abs() < 1e-10);
    let actual = measured_halfway_example();
    let b = &actual.contours[1].faces[0].points;
    assert_eq!(a[0].p, b[0].p);
    assert_eq!(a[2].p, b[2].p);
    assert!((a[1].p[0] + 0.000008 - b[1].p[0]).abs() < 1e-9);
    let m = tube::entry::midpoint::Midpoint::recover(&p.section, &p.features[0], b).unwrap();
    assert!((m.across_mm - 0.000012).abs() < 1e-9);
    let mut changed = p.features[0].clone();
    changed.straight_lead_mut().unwrap().midpoint = Some(m);
    changed.along += 30.;
    changed.on = On::Projected(60.);
    assert!(lead::entry_preview(&p.section, &changed).is_ok());
    let mut bad = changed.clone();
    bad.straight_lead_mut().unwrap().midpoint.as_mut().unwrap().axial_mm += 1e-8;
    assert!(lead::entry_preview(&p.section, &bad).is_err());
    changed.across = 0.2;
    assert!(lead::entry_preview(&p.section, &changed).is_err());
    for i in 0..9 {
        let mut q = b.clone();
        match i {
            0 => q[1].p[0] += 0.00006,
            1 => q[1].v[0] = 0.01,
            2 => q[1].p[2] = f64::NAN,
            3 => q[1].p[1] += 0.01,
            4 => q[1].v[1] = f64::NAN,
            5 => q[0].v = q[2].v,
            6 => q[2].v = q[0].v,
            7 => q[1].v = q[0].v,
            _ => q.push(q[2].clone()),
        }
        assert!(tube::entry::midpoint::Midpoint::recover(&p.section, &p.features[0], &q).is_none());
    }
}

#[test]
fn a_fixed_head_study_turns_on_the_lead_then_keeps_one_direction_on_the_product() {
    let mut p = design(Shape::Round);
    p.features.truncate(1);
    p.features[0].on = On::Projected(90.);
    p.features[0].across = 4.;
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    let c = &cam.contours[1];
    assert!(!c.b3_const && c.cone_sr_max > 10. && (c.cone_max - c.cone_sr_max).abs() < 1e-8);
    let lead = &c.faces[0];
    assert!(!lead.b3_const && lead.points.len() >= 3);
    assert_eq!(lead.start.v, lead.start.n);
    assert!((lead.start.wall - p.section.wall).abs() < 1e-8);
    assert_eq!(lead.points.last().unwrap().v, c.faces[1].start.v);
    for pair in lead.points.windows(2) {
        assert!((pair[1].a - pair[0].a).abs() <= 1.5 + 1e-9);
    }
    assert!(c.faces[1..].iter().flat_map(|f| &f.points).all(|q| (q.a - 270.).abs() < 1e-7));
    let mut changed = false;
    for q in c.faces.iter().flat_map(|f| &f.points) {
        assert_eq!(q.ang_xz, 0.);
        let d = q.y2d;
        assert!((q.wall - ((1600. - d * d).sqrt() - (1369. - d * d).sqrt())).abs() < 1e-7);
        assert_eq!(q.tilt_sr, q.tilt);
        changed |= q.wall > 3.08;
    }
    assert!(changed);
}

#[test]
fn surface_strokes_get_no_pierce_lead_or_return_leg() {
    for shape in [Shape::Round, Shape::Angle, Shape::Channel, Shape::CChannel] {
        let mut p = design(shape);
        p.features.clear();
        let on = if shape == Shape::Round { On::Around(359.) } else { On::Face(Face::Side) };
        p.add_feature(Feature {
            lead: None,
            finish: None,
            entry_angle: None,
            tabs: None,
            on,
            kind: Kind::Mark { joins: Default::default(), heights: Default::default(), points: vec![[0., 0.], [13., 0.], [13., 4.]] },
            along: 40.,
            across: 0.,
        })
        .unwrap();
        let (cam, cuts) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        assert!(cuts[1].marking);
        assert_eq!(cuts[1].lead, 0.);
        assert!(cuts[1].height_sample.is_none());
        let c = &cam.contours[1];
        assert_eq!(c.kind, crate::engine::tubecam::geo::MARK);
        assert_eq!(c.faces.len(), 1);
        let f = &c.faces[0];
        assert_eq!(f.start.p[0], 310.);
        assert_eq!(f.points.last().unwrap().p[0], 297.);
        assert!((f.len - 17.).abs() < 0.01);
    }
}

#[test]
fn round_tongues_preserve_the_cylinder_radius_and_winding_on_each_return() {
    use tube::{EndStep, StepKind};
    let mut p = design(Shape::Round);
    let mut e = EndCut::default();
    let r = p.section.width / 2.;
    for (i, a) in [359., 127., 225.].into_iter().enumerate() {
        let mut f = EndStep { kind: StepKind::Tongue, face: Face::Top, across: 0., width: 20., depth: 13. };
        f.set_around(&p.section, a);
        e.set_step(&p.section, i, Some(f)).unwrap();
    }
    p.set_ends([e.clone(), e.clone()]).unwrap();
    let profile = profile();
    let (cam, _) = paths::make(&p, false, &profile, "FE", &mut 250000).unwrap();
    for (i, cut) in [cam.contours.first().unwrap(), cam.contours.last().unwrap()].iter().enumerate() {
        let mut returns = 0;
        let mut travel = 0.;
        let mut at = None;
        for f in &cut.faces {
            assert!(!f.flat && f.sensor && (f.r_min - r).abs() < 1e-8);
            if let Some(prev) = at {
                assert!(paths::distance(prev, f.points[0].p) < 1e-8);
            }
            for q in &f.points {
                assert_eq!(q.radius, r);
                assert_eq!(q.n, q.v);
                assert!((q.p[1] - r * q.n[1]).abs() < 1e-8 && (q.p[2] - r * q.n[2]).abs() < 1e-8);
            }
            let a = f.points.first().unwrap().p;
            let b = f.points.last().unwrap().p;
            if (a[0] - b[0]).abs() > 1e-6 {
                assert!((a[1] - b[1]).hypot(a[2] - b[2]) < 1e-8);
                assert!((f.len - 13.).abs() < 1e-8);
                returns += 1;
            }
            for pair in f.points.windows(2) {
                let (a, b) = (pair[0].p, pair[1].p);
                let d = b[1].atan2(b[2]) - a[1].atan2(a[2]);
                travel += d.sin().atan2(d.cos());
            }
            at = Some(b);
        }
        assert_eq!(returns, 6);
        assert!((travel - std::f64::consts::TAU * if i == 0 { 1. } else { -1. }).abs() < 1e-8);
        assert!(paths::distance(at.unwrap(), cut.faces[0].points[0].p) < 1e-8);
    }
    let study = Review::make("DEMO", &[p], None, Target::Part(0), &profile, "FE").unwrap();
    assert_eq!(study.programs[0].trace.len(), 5);
}

#[test]
fn measured_ends_turn_about_the_pivot_and_carry_their_measured_cut_depth() {
    for (shape, corner) in [(Shape::Rectangular, Some(0.)), (Shape::Square, Some(6.)), (Shape::Round, None)] {
        let s = Section::new(shape, 80., Some(50.), 3., corner).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Demo", s, 320., 2).unwrap();
        let e = tube::EndProfile::parse(&p.section, "0,0 15,0 25,16 20,22 29,22 45,9 75,0 end,0").unwrap();
        p.set_ends([e.clone(), e]).unwrap();
        let prof = profile();
        let (cam, cuts) = paths::make(&p, false, &prof, "FE", &mut 250000).unwrap();
        assert_eq!((cam.end_right, cam.end_left), (2, 2));
        assert_eq!(cuts[0].minimum_x, 298.);
        assert_eq!(cuts[1].maximum_x, 22.);
        for (k, cut) in cam.contours.iter().enumerate() {
            let pts = cut.faces.iter().flat_map(|f| &f.points).collect::<Vec<_>>();
            assert!(paths::distance(pts.first().unwrap().p, pts.last().unwrap().p) < 1e-7);
            assert_eq!(cut.faces[0].start.laser, 1);
            assert_eq!(pts.last().unwrap().laser, 2);
            assert!(pts.windows(2).all(|v| paths::distance(v[0].p, v[1].p) <= 10.000001));
            assert!(pts.iter().all(|q| q.v[0] == 0. && q.wall >= 3. - 1e-8));
            assert_eq!(pts.iter().any(|q| q.wall > 4.2), corner == Some(0.));
            for v in tube::end_path(&p, k == 1) {
                let at = [320. - v.p[0], v.p[1], v.p[2]];
                let matched = pts.iter().any(|q| {
                    paths::distance(q.p, at) < 1e-7
                        && paths::distance(q.n, v.normal) < 1e-7
                        && paths::distance(q.v, v.tool) < 1e-7
                });
                // TU214. A nominal display sample (such as the centre
                // of a flat) may fall *between* two LT8 positions. Verify
                // both skins and the direction at the exact station.
                let along = corner == Some(0.)
                    && pts.windows(2).any(|pair| {
                        let (a, b) = (pair[0], pair[1]);
                        if paths::distance(a.n, v.normal) > 1e-7 || paths::distance(b.n, v.normal) > 1e-7 {
                            return false;
                        }
                        let t = paths::distance(a.p, at) / paths::distance(a.p, b.p);
                        if !(0.0..=1.0).contains(&t) {
                            return false;
                        }
                        let p = std::array::from_fn(|i| a.p[i] * (1. - t) + b.p[i] * t);
                        let ray = std::array::from_fn(|i| a.v[i] * a.wall * (1. - t) + b.v[i] * b.wall * t);
                        let depth = 3. / (v.tool[1] * v.normal[1] + v.tool[2] * v.normal[2]);
                        paths::distance(p, at) < 1e-7 && paths::distance(ray, v.tool.map(|x| x * depth)) < 1e-7
                    });
                assert!(matched || along, "missing measured contact at {at:?}");
            }
        }
        let study = Review::make("DEMO", &[p], None, Target::Part(0), &prof, "FE").unwrap();
        let program = &study.programs[0];
        assert!(!program.shared_start && !program.stock_trim_start);
        assert_eq!(program.trace.len(), 2);
    }
}

#[test]
fn a_window_over_a_corner_and_its_scrap_split_reach_the_post_in_order() {
    for (shape, r) in [
        (Shape::Rectangular, Some(0.)),
        (Shape::Square, Some(6.)),
        (Shape::Round, None),
        (Shape::Angle, None),
        (Shape::Channel, None),
        (Shape::CChannel, None),
    ] {
        let s = Section::new(shape, 80., Some(50.), 3., r).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 300., 1).unwrap();
        let on = if shape == Shape::Round { On::Around(350.) } else { On::Face(shape.faces()[0]) };
        let across = if shape.is_open() || shape == Shape::Round { 0. } else { -34. };
        let points = tube::contour::parse(if shape.is_open() {
            "-18,-7 18,-7 15,7 -18,6 -18,-7"
        } else {
            "-18,-18 18,-18 15,12 -18,11 -18,-18"
        })
        .unwrap();
        p.add_feature(Feature {
            kind: Kind::Contour { points },
            on,
            along: 110.,
            across,
            finish: None,
            lead: None,
            entry_angle: None,
            tabs: None,
        })
        .unwrap();
        if let On::Face(face) = on {
            let line = if r == Some(6.) {
                assert!(p.split_scrap(0, face, across, 0.1).is_err());
                across + 3.
            } else {
                across
            };
            p.split_scrap(0, face, line, 0.1).unwrap();
        }
        let settings = profile();
        let (cam, cuts) = paths::make(&p, false, &settings, "FE", &mut 250000).unwrap();
        let k = p.features.len();
        let opening = &cam.contours[k];
        assert!(
            cuts[k].lead > 0.
                && cuts[k].lead <= settings.choices.resolve(p.section.wall, "FE").unwrap().lead_limit_mm + 1e-6
        );
        assert_eq!(opening.kind, 1);
        assert_eq!(opening.faces[0].kind, 2);
        assert!(opening.faces.iter().any(|f| f.kind == 10));
        if k == 2 {
            let scrap = &cam.contours[1];
            assert!(
                scrap
                    .faces
                    .iter()
                    .all(|f| f.kind == 13 && f.sensor && f.flat && f.points.iter().all(|q| q.wall == -1.))
            );
            assert!((scrap.faces[1].len - 4.).abs() < 1e-7 && (scrap.faces[2].len - 1.).abs() < 1e-7);
            assert_eq!(scrap.kind, 3);
            assert!(cuts[1].open && cuts[1].lead == 0.);
        }
        let study = Review::make("DEMO", &[p.clone()], None, Target::Part(0), &settings, "FE").unwrap();
        let trace = &study.programs[0].trace;
        let start = usize::from(!study.programs[0].stock_trim_start);
        assert_eq!(trace.len(), p.features.len() + 1 + start);
        if k == 2 {
            assert!(trace[start].faces.iter().all(|f| f.code == 13));
            p.features[0].along += 10.;
            assert!(Review::make("DEMO", &[p], None, Target::Part(0), &settings, "FE").is_err());
        }
    }
}

#[test]
fn support_heights_follow_bends_on_the_closed_side_and_toes_at_the_opening() {
    // TL183. Cross-check the contour's extreme point against a calculation
    // by quadrant. Vary the root independently of the displayed inner bend.
    let (w, h, t) = (48.25, 27.5, 3.5);
    for kind in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        for bend in [0., t / 2., t, 2. * t] {
            for toe in [0., t / 3., t] {
                let s = Section::with_radii(kind, w * 2., Some(h * 2.), t, Some(bend), Some(6.), Some(toe)).unwrap();
                let blank = paths::stock(&s, 300., "02.01.00", "FE").unwrap();
                for (a, actual) in blank.envelope.iter().enumerate() {
                    let i = if kind == Shape::AngleMirrored { (360 - a) % 360 } else { a };
                    let (y, z) = (i as f64).to_radians().sin_cos();
                    let (y, z) = (y.abs(), z.abs());
                    let heel = match kind {
                        Shape::Channel => !(91..270).contains(&i),
                        Shape::CChannel => i <= 180,
                        _ => i <= 90,
                    };
                    let expected = if heel {
                        (w - bend) * y + (h - bend) * z + bend
                    } else if matches!(kind, Shape::Angle | Shape::AngleMirrored) && (181..270).contains(&i) {
                        let vertical = (h - toe) * z - (w - t + toe) * y;
                        let horizontal = (w - toe) * y - (h - t + toe) * z;
                        vertical.max(horizontal) + toe
                    } else {
                        w * y + h * z
                    };
                    assert!((expected - actual).abs() < 1e-10, "{s:?} at {a} degrees");
                }
            }
        }
    }
}

#[test]
fn controller_side_is_a_request_and_does_not_move_the_drawn_edge() {
    let mut p = design(Shape::Channel);
    let mut target = profile();
    let make = |part: &TubePart, t: &Profile| {
        let (cam, _) = paths::make(part, false, t, "FE", &mut 250000).unwrap();
        lt8::inspect(&cam, &t.machine, DATE, lt8::trace::Level::Points).unwrap()
    };
    let first = make(&p, &target);
    assert_eq!(first.trace.iter().map(|c| c.kerf_side).collect::<Vec<_>>(), [0, 1, 1, 1, 0]);
    target.choices.controller_kerf = false;
    let second = make(&p, &target);
    assert!(second.trace.iter().all(|c| c.kerf_side == 0));
    let positions = |t: &lt8::Posted| {
        t.trace.iter().flat_map(|c| &c.faces).flat_map(|f| &f.path).map(|p| p.position_mm).collect::<Vec<_>>()
    };
    assert_eq!(positions(&first), positions(&second));
    assert_ne!(first.main, second.main);
    target.choices.controller_kerf = true;
    target.machine =
        Machine::for_review(&tubebench::demo::MACHINE_INI.replace("[Parameters]", "[Parameters]\r\nbTrcOn=0")).unwrap();
    assert!(make(&p, &target).trace.iter().all(|c| c.kerf_side == 0));
    p.features.clear();
    let mut pts = tube::contour::parse("-8,-5 8,-5 8,5 -8,5 -8,-5").unwrap();
    for side in [1, 2] {
        p.features.clear();
        p.add_feature(Feature {
            on: On::Face(Face::Bottom),
            kind: Kind::Contour { points: pts.clone() },
            along: 120.,
            across: 0.,
            lead: None,
            finish: None,
            entry_angle: None,
            tabs: None,
        })
        .unwrap();
        assert_eq!(make(&p, &profile()).trace[1].kerf_side, side);
        pts.reverse();
    }
}

#[test]
fn untabbed_openings_choose_the_far_end_even_on_sloping_and_vertical_slots() {
    let mut p = design(Shape::Angle);
    let target = profile();
    for (angle, x, y) in [
        (0., 15., 0.),
        (90., 4., 0.),
        (180., 15., 0.),
        (-90., 4., 0.),
        (60., 9.5, 11. * 60_f64.to_radians().sin()),
        (120., 9.5, -11. * 60_f64.to_radians().sin()),
    ] {
        p.features[1].kind = Kind::Slot { length: 30., width: 8., angle };
        let (c, _) = paths::make(&p, false, &target, "FE", &mut 250000).unwrap();
        let faces = &c.contours[2].faces;
        let entry = faces[1].start.p;
        assert!((entry[0] - (p.length - 125. - x)).abs() < 1e-6, "{angle}");
        assert!((entry[1] + y).abs() < 1e-6);
        assert_eq!(entry, faces.last().unwrap().points.last().unwrap().p);
        assert!((faces[0].start.p[0] - entry[0] - 4.).abs() < 1e-6);
    }
}

#[test]
fn straight_edges_slow_across_the_corner_and_at_the_final_millimetre() {
    let mut p = design(Shape::Channel);
    p.features[0].kind = Kind::Rectangle { width: 20., height: 4., corner: 0. };
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    let sides = &cam.contours[1].faces[1..];
    let lengths: Vec<_> = sides.iter().map(|f| f.len).collect();
    assert_eq!(lengths, [2., 20., 4., 17., 3., 1., 1.]);
    assert_eq!(sides[1].points.len(), 4);
    for pair in sides.windows(2) {
        assert_eq!(pair[0].points.last().unwrap().p, pair[1].start.p);
    }
}

#[test]
fn hole_samples_keep_cardinal_points_and_reach_the_exact_stopping_stations() {
    let mut p = design(Shape::Angle);
    for (r, finish, expected) in [
        (0.5, None, [1., 5.]),
        (2., None, [1., 5.]),
        (6., Some(tube::ClosingSpans::default()), [1., 5.]),
        (6., None, [1.003014, 4.999882]),
        (10., None, [1.000598, 5.002349]),
        (11., None, [1., 5.]),
        (15., Some(tube::ClosingSpans::default()), [1., 5.]),
        (15., None, [1.000141, 5.000046]),
    ] {
        p.features.clear();
        p.add_feature(Feature {
            on: On::Face(Face::Bottom),
            along: 65.,
            across: 0.,
            lead: None,
            finish,
            entry_angle: None,
            tabs: None,
            kind: Kind::Hole { diameter: 2. * r },
        })
        .unwrap();
        let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        let c = &cam.contours[1];
        let a = &c.faces[1..];
        assert_eq!(a.first().unwrap().start.p, a.last().unwrap().points.last().unwrap().p);
        assert!((c.xmin - (285. - r)).abs() < 1e-9 && (c.xmax - (285. + r)).abs() < 1e-9);
        assert_eq!(a[0].points.len(), 17);
        for f in a {
            for pair in f.points.windows(2) {
                let (x, y) = (pair[0].p, pair[1].p);
                let d = ((x[0] + y[0]) * 0.5 - 285.).hypot((x[1] + y[1]) * 0.5);
                assert!((d - r).abs() <= tube::TOL);
            }
        }
        for d in expected {
            if d >= 2. * std::f64::consts::PI * r {
                continue;
            }
            let reach = 1. - (d / r).cos();
            assert!(a.iter().any(|f| (f.start.p[0] - c.xmin - reach * r).abs() < 1e-7));
        }
    }
}

#[test]
fn every_selected_end_start_is_reached_once_without_a_second_pierce() {
    for (shape, r) in [(Shape::Rectangular, Some(0.)), (Shape::Square, Some(6.)), (Shape::Round, None)] {
        let section = Section::new(shape, 80., Some(50.), 3., r).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", section, 300., 1).unwrap();
        let lap = p.section.perimeter();
        for u in [0., 0.3, lap / 4., lap / 2., lap * 0.78, lap] {
            let end = EndCut { start_at_mm: Some(u), ..Default::default() };
            p.set_ends([end.clone(), end]).unwrap();
            let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
            for (i, c) in cam.contours.iter().enumerate() {
                let left = &c.faces[0].start;
                let right = c.faces.last().unwrap().points.last().unwrap();
                let drawn = tube::end_path(&p, i == 1);
                let expected = tube::profile::at(&p.section, u, u).outside;
                for (k, &v) in expected.iter().enumerate().skip(1) {
                    assert!((left.p[k] - v).abs() < 1e-6 && (drawn[0].p[k] - v).abs() < 1e-6, "{shape:?} {i} {u}");
                }
                assert_eq!(drawn.first(), drawn.last());
                assert!(paths::distance(left.p, right.p) < 1e-6);
                let flags = c
                    .faces
                    .iter()
                    .flat_map(|f| std::iter::once(&f.start).chain(&f.points))
                    .filter_map(|q| (q.laser != 0).then_some(q.laser))
                    .collect::<Vec<_>>();
                assert_eq!(flags, [1, 1, 2]);
            }
        }
    }
}

#[test]
fn a_returned_edge_needs_its_setback_and_does_not_change_the_solid() {
    let mut p = design(Shape::Rectangular);
    p.features.clear();
    p.section.corner = Some(0.);
    let mut end = tube::EndProfile::parse(&p.section, "0,0 8,0 16,10 12,18 22,18 30,0 end,0").unwrap();
    p.set_end(true, end.clone()).unwrap();
    let mesh = tube::mesh(&p);
    end.start_at_mm = Some(14.);
    assert!(p.set_end(true, end.clone()).is_err());
    for d in [7.5, 14., 18.] {
        end.start_setback_mm = Some(d);
        p.set_end(true, end.clone()).unwrap();
        let path = tube::end_path(&p, true);
        assert!((path[0].p[0] - (p.length - d)).abs() < 1e-8);
        let (cam, _) = paths::make(&p, true, &profile(), "FE", &mut 250000).unwrap();
        assert!((cam.contours[0].faces[0].start.p[0] - d).abs() < 1e-8);
        assert_eq!(tube::mesh(&p).len(), mesh.len());
    }
}

#[test]
fn final_distances_belong_to_the_actual_exit_even_on_a_shoulder_or_corner() {
    let inspect = |p: &TubePart| {
        let (cam, _) = paths::make(p, false, &profile(), "FE", &mut 250000).unwrap();
        for c in &cam.contours {
            let at: Vec<_> = c
                .faces
                .iter()
                .rev()
                .scan(0., |d, f| {
                    *d += f.len;
                    Some(*d)
                })
                .collect();
            for target in [1., 5.] {
                let matches = at.iter().filter(|x| (**x - target).abs() < 0.01).count();
                assert_eq!(matches, 1, "{:?} {target}: {at:?}", p.section);
            }
            for w in c.faces.windows(2) {
                assert!(paths::distance(w[0].points.last().unwrap().p, w[1].start.p) < 1e-7);
            }
            let flags: Vec<_> =
                c.faces.iter().flat_map(|f| &f.points).filter_map(|q| (q.laser != 0).then_some(q.laser)).collect();
            assert_eq!(flags, [1, 2]);
        }
    };
    for (shape, corner) in [(Shape::Rectangular, Some(0.)), (Shape::Square, Some(12.)), (Shape::Round, None)] {
        let s = Section::new(shape, 80., Some(50.), 3., corner).unwrap();
        let mut part = TubePart::new("DEMO", 1, "Steel", s, 350., 1).unwrap();
        for u in [0.5, 2.5, 28., 39., 42.75, part.section.perimeter() - 2.25] {
            for (side, radial) in [(0., false), (25., false), (30., true)] {
                let end = EndCut { start_at_mm: Some(u), side, radial, ..Default::default() };
                part.set_ends([end.clone(), end]).unwrap();
                inspect(&part);
            }
        }
        if shape == Shape::Rectangular {
            let mut e = tube::EndProfile::parse(&part.section, "0,0 10,0 10,10 25,10 25,0 end,0").unwrap();
            e.start_at_mm = Some(12.);
            part.set_ends([e.clone(), e]).unwrap();
            inspect(&part);
        }
    }
}

#[test]
fn a_projected_slot_starts_along_the_normal_and_turns_through_zero_by_the_short_route() {
    let mut p = design(Shape::Round);
    p.features.truncate(1);
    let f = &mut p.features[0];
    f.kind = Kind::Slot { length: 18., width: 6., angle: 25. };
    f.on = On::Projected(1.);
    f.across = 3.;
    f.entry_angle = Some(70.);
    let r = Review::make("Demo", &[p], None, Target::Part(0), &profile(), "FE").unwrap();
    let trace = &r.programs[0].trace[0];
    let lead = &trace.faces[0].path;
    let start = &lead[0];
    assert_eq!(start.tool, start.normal);
    assert!(start.turn_degrees < 15.);
    assert!((lead.last().unwrap().turn_degrees - 359.).abs() < 1e-8);
    assert!(trace.turn_degrees < -1. && trace.turn_degrees > -18.);
    assert!(
        lead.windows(2).all(|p| ((p[1].turn_degrees - p[0].turn_degrees + 180.).rem_euclid(360.) - 180.).abs() < 1.501)
    );
    assert!(
        trace.faces.iter().filter(|f| f.code == 10).flat_map(|f| &f.path).all(|q| (q.turn_degrees - 359.).abs() < 1e-8)
    );
}

#[test]
fn planar_samples_and_a_large_round_surface_can_share_a_numeric_radius() {
    use crate::engine::tubecam::face;
    let flat = ends::face_on(face::CUT, true, None, vec![], 3);
    let bend = ends::face_on(face::CUT, true, Some(1000.), vec![], 3);
    assert_eq!(flat.r_mid, bend.r_mid);
    assert!(flat.flat && !bend.flat);
    let mut p = design(Shape::Round);
    p.section = Section::new(Shape::Round, 2000., None, 3., None).unwrap();
    assert!(paths::make(&p, false, &profile(), "FE", &mut 250000).is_err());
}

#[test]
fn a_second_wall_cannot_be_verified_by_redrawing_just_the_first() {
    let p = design(Shape::Channel);
    let (mut cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!(section(&cam).unwrap().shape, Shape::Channel);
    cam.second_wall = 4.;
    assert!(section(&cam).unwrap_err().contains("second wall"));
    assert!(redraw(&cam).is_err());
}

#[test]
fn a_small_projected_hole_retains_one_step_into_the_cut_and_two_surface_finishes() {
    let mut p = design(Shape::Round);
    p.features.truncate(1);
    p.features[0].kind = Kind::Hole { diameter: 3.4 };
    p.features[0].on = On::Projected(270.);
    p.features[0].across = 8e-7;
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    let c = &cam.contours[1];
    assert_eq!(c.faces[0].points.len(), 2);
    assert_eq!(c.faces[0].start.n, c.faces[0].start.v);
    let lengths = c.faces[1..].iter().map(|f| f.points.len() - 1).collect::<Vec<_>>();
    assert_eq!(lengths, [32, 2, 24, 6]);
    let span = tube::ClosingSpans { begin_mm: 5.009, last_mm: 0.997, join_along: true, ..Default::default() };
    p.features[0].finish = Some(span.clone());
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    let f = &p.features[0];
    let uv = span.positions(f, &p.section).unwrap();
    let faces = &cam.contours[1].faces;
    for (xy, face) in uv.into_iter().zip(&faces[faces.len() - 2..]) {
        let (mut xyz, _) = tube::place(&p.section, f, xy);
        xyz[0] = p.length - xyz[0];
        assert!(paths::distance(xyz, face.start.p) < 1e-8);
    }
    p.features[0].across = 0.03;
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert!(cam.contours[1].faces[0].points.len() > 2);
}

#[test]
fn constant_depth_box_turns_are_sampled_after_the_end_start_and_finish() {
    let mut p = design(Shape::Rectangular);
    p.section = Section::new(Shape::Rectangular, 96., Some(62.), 3., Some(8.)).unwrap();
    p.features.clear();
    let (separation, _) = paths::make(&p, true, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!((separation.x_min_iso, separation.x_max_iso, separation.length), (0., 0., 350.));
    assert_eq!(separation.contours[0].faces.len(), 11);
    let mut left = EndCut::default();
    left.start_at_mm = Some(p.section.perimeter() / 4.);
    left.corner_run_mm = Some(3.);
    p.set_end(false, left).unwrap();
    let (both, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!((both.x_min_iso, both.x_max_iso, both.length), (0., 350., 350.));
    for (i, c) in both.contours.iter().enumerate() {
        assert_eq!(c.faces.len(), if i == 0 { 19 } else { 11 });
        assert_eq!(c.faces.iter().filter(|v| !v.flat).count(), 4);
        assert_eq!(c.faces.iter().filter(|v| (v.len - 3.).abs() < 1e-8).count(), if i == 0 { 8 } else { 0 });
        for f in c.faces.iter().filter(|v| !v.flat) {
            assert_eq!(f.points.len(), 21);
            let q = &f.points[1];
            let r = (q.p[1].abs() - 40.).hypot(q.p[2].abs() - 23.);
            assert!((r / 8. - (1. - 3.859168e-6)).abs() < 1e-10);
            assert!((q.v[1].hypot(q.v[2]) - 1.).abs() < 1e-12);
            assert_eq!(q.v, q.n);
            for pair in f.points.windows(2) {
                let d = |i: usize, off: f64| (pair[0].p[i] + pair[1].p[i]).abs() * 0.5 - off;
                assert!((d(1, 40.).hypot(d(2, 23.)) - 8.).abs() < tube::TOL);
            }
        }
        assert!((c.faces[c.faces.len() - 2].len - 4.).abs() < 1e-8);
        assert!((c.faces.last().unwrap().len - 1.).abs() < 1e-8);
    }
}

#[test]
fn sharp_heels_follow_the_inside_root_on_both_turns_and_in_both_hands() {
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        let s = Section::with_radii(shape, 76., Some(52.), 3.175, Some(0.), Some(4.7625), None).unwrap();
        let p = TubePart::new("DEMO", 1, "Steel", s, 320., 1).unwrap();
        let inside = p.section.inside();
        let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        for c in &cam.contours {
            let turns: Vec<_> = c.faces.iter().filter(|f| !f.b3_const).collect();
            assert_eq!(turns.len(), (shape.faces().len() - 1) * 2);
            assert!((c.cone_sr_max - 0.02653).abs() < 0.00002, "{shape:?} {}", c.cone_sr_max);
            for pair in turns.chunks_exact(2) {
                let a = pair[0].points.last().unwrap();
                let b = &pair[1].points[0];
                assert!(a.p == b.p && paths::distance(a.v, b.v) < 1e-9 && a.n != b.n);
                for f in pair {
                    assert!(f.flat && f.points.len() == 11 && f.sensor);
                    for q in &f.points {
                        let hit = inside.travel(q.p, q.v).unwrap();
                        assert!((hit.through_mm - q.wall).abs() < 0.0002);
                        assert!(q.tilt_sr <= 0.03 && q.v[0] == 0.);
                    }
                    assert!(f.points.windows(2).all(|w| (w[0].tilt - w[1].tilt).abs() <= 6.));
                }
            }
            for f in [&c.faces[0], c.faces.last().unwrap()] {
                assert!(f.points.iter().all(|q| q.wall == -1.));
            }
            let toe = &c.faces[1].points[0];
            let contact = c.faces[1].points.last().unwrap();
            let turn = &turns[0].points[0];
            assert!(
                (contact.wall - toe.wall - (turn.wall - toe.wall) * 5. / paths::distance(toe.p, turn.p)).abs() < 1e-9
            );
            assert!((contact.wall - inside.travel(contact.p, contact.v).unwrap().through_mm).abs() > 0.01);
        }
    }
}

#[test]
fn sharp_cope_preserves_the_chamfer_shoulder_and_short_bearing_change() {
    for shape in [Shape::Angle, Shape::Channel, Shape::CChannel] {
        let s = Section::with_radii(shape, 84., Some(59.), 4.7625, Some(0.), Some(4.75742), Some(2.)).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 460., 1).unwrap();
        let mut end = EndCut::default();
        let wall = p.section.wall;
        let leg = p.section.free_legs().unwrap()[0];
        end.set_cope(&p.section, leg, Some(28.), Some(wall), Some(wall)).unwrap();
        p.set_ends([end.clone(), end]).unwrap();
        let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        for c in &cam.contours {
            let mut points: Vec<_> = c.faces.iter().filter(|f| !f.b3_const).map(|f| f.points.len()).collect();
            points.sort();
            assert_eq!(&points[..3], &[2, 5, 7], "{shape:?} {points:?}");
            let ramp = c.faces.iter().find(|f| !f.b3_const && f.points.len() == 5).unwrap();
            for q in &ramp.points {
                let [x, y, z] = ramp.start.p;
                assert!(((q.p[0] - x).abs() - (q.p[1] - y).hypot(q.p[2] - z)).abs() < 1e-8);
            }
            let step = c.faces.iter().find(|f| !f.b3_const && f.points.len() == 2).unwrap();
            let mut slopes: Vec<_> = step.points.iter().map(|q| q.tilt.to_radians().tan()).collect();
            slopes.sort_by(f64::total_cmp);
            assert!((slopes[0] - 1. / 3.).abs() < 1e-8 && (slopes[1] - 1. / 8f64.sqrt()).abs() < 1e-8);
            assert!(c.faces.iter().any(|f| f.b3_const && (f.len - (28. - wall)).abs() < 1e-8));
        }
    }
}

fn sharp_legs(shape: Shape, legs: &[usize]) -> TubePart {
    let s = Section::with_radii(shape, 88., Some(62.), 4., Some(0.), Some(4.), Some(1.5)).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Steel", s, 420., 1).unwrap();
    let mut e = EndCut::default();
    for &i in legs {
        let leg = p.section.free_legs().unwrap()[i];
        e.set_cope(&p.section, leg, Some(28. + i as f64 * 5.), Some(4.), Some(5.)).unwrap();
    }
    p.set_ends([e.clone(), e]).unwrap();
    p
}

fn ramp(f: &crate::engine::tubecam::CamFace) -> bool {
    let (a, b) = (&f.points[0], f.points.last().unwrap());
    !f.b3_const && f.points.len() == 5 && (a.p[0] - b.p[0]).abs() > 1. && paths::distance(a.v, b.v) > 0.2
}

pub(in crate::engine) fn chamfered_angle() -> crate::engine::tubecam::TubeCam {
    paths::make(&sharp_legs(Shape::Angle, &[0]), false, &profile(), "FE", &mut 250000).unwrap().0
}

#[test]
fn rolled_tips_and_sharp_rectangles_have_separate_cam_and_stock_measurements() {
    use crate::engine::tubecam::face;
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        for toe in [0., 3.5, 3.98] {
            let s = Section::with_radii(shape, 90., Some(60.), 4., Some(0.), Some(5.), Some(toe)).unwrap();
            let p = TubePart::new("DEMO", 1, "Steel", s, 380., 1).unwrap();
            let inside = p.section.inside();
            let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
            assert_eq!(cam.wall, 4.);
            for end in &cam.contours {
                let mut cuts = end.faces.iter().filter(|f| f.kind == face::CUT);
                let first = cuts.next().unwrap();
                let last = cuts.next_back().unwrap();
                for q in [&first.points[0], last.points.last().unwrap()] {
                    let actual = inside.travel(q.p, q.v).unwrap().through_mm;
                    assert!((actual - (4. - toe)).abs() < 1e-7, "{shape:?} {toe} {actual}");
                    let expected = if toe < 3.9 { actual } else { 4. - toe + ((toe + 0.1).powi(2) - toe * toe).sqrt() };
                    assert!((q.wall - expected).abs() < 1e-7, "{shape:?} {toe} {} {expected}", q.wall);
                }
            }
        }
    }
    for wall in [1.5, 3., 5.] {
        let s = Section::new(Shape::Rectangular, 100., Some(50.), wall, Some(0.)).unwrap();
        let part = TubePart::new("DEMO", 1, "Steel", s, 420., 1).unwrap();
        let (cam, _) = paths::make(&part, false, &profile(), "FE", &mut 250000).unwrap();
        for end in &cam.contours {
            let mut turns = 0;
            for q in end.faces.iter().filter(|f| f.kind == face::CUT).flat_map(|f| &f.points) {
                let a = q.v[1].abs().min(q.v[2].abs());
                if a < 1e-8 {
                    continue;
                }
                let expected = wall / q.v[1].abs().max(q.v[2].abs());
                let actual = part.section.inside().travel(q.p, q.v).unwrap().through_mm;
                assert!((q.wall - actual).abs() < 1e-7);
                assert!((q.wall - expected).abs() < 1e-7);
                turns += 1;
            }
            assert!(turns > 0);
        }
    }
}

#[test]
fn measured_chamfer_guides_never_move_an_angle_or_channel_cut() {
    use tube::readings::Edge;
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        for legs in [&[0][..], &[1][..], &[0, 1][..]] {
            if shape.faces().len() == 2 && legs.len() > 1 {
                continue;
            }
            let mut p = sharp_legs(shape, legs);
            let draw = |p: &TubePart| paths::make(p, false, &profile(), "FE", &mut 250000).unwrap();
            let (nominal, _) = draw(&p);
            for (index, g) in nominal.contours.iter().enumerate() {
                let mut g = g.clone();
                let mut k = 0;
                for f in &mut g.faces {
                    if ramp(f) {
                        let j = if f.points[0].tilt > f.points[4].tilt { 1 } else { 3 };
                        f.points[j].p[0] += 0.00002;
                        // A front field must never be treated as a measurement.
                        for q in &mut f.points {
                            q.front = Some(45.);
                        }
                        k += 1;
                    }
                }
                assert_eq!(k, legs.len(), "{shape:?} {legs:?}");
                p.end_readings[index] = Edge::recover(&p.section, p.length, index == 1, &p.ends[index], &g).unwrap();
            }
            assert_eq!(p.end_reading_counts(), [legs.len(); 2], "{shape:?} {legs:?}");
            let (mut measured, cuts) = draw(&p);
            for c in &cuts {
                let info = c.end_readings.unwrap();
                assert_eq!((info.matched, info.chamfer_guides, info.changed), (legs.len(), legs.len(), 0));
                assert_eq!(info.largest_shift_mm, 0.);
            }
            let mut changed = 0;
            for (a, b) in nominal.contours.iter().zip(&mut measured.contours) {
                for (f, g) in a.faces.iter().zip(&mut b.faces) {
                    if !ramp(f) {
                        continue;
                    }
                    for (x, y) in f.points.iter().zip(&mut g.points) {
                        let delta = (x.front.unwrap() - y.front.unwrap()).abs();
                        assert!(delta < 0.002);
                        if delta > 0.0001 {
                            changed += 1;
                        }
                        y.front = x.front;
                    }
                    g.start.front = f.start.front;
                }
            }
            assert!(changed >= 2 * legs.len());
            assert_eq!(nominal, measured);
            p.clear_end_readings(&[false, true]);
            assert_eq!(draw(&p).0, nominal);
        }
    }
}

#[test]
fn measured_chamfers_require_the_same_land_wall_and_neighbour() {
    use tube::readings::Edge;
    let p = sharp_legs(Shape::Angle, &[0]);
    let cam = chamfered_angle();
    for (i, g) in cam.contours.iter().enumerate() {
        let read = |g: &crate::engine::tubecam::CamContour| {
            Edge::recover(&p.section, p.length, i == 1, &p.ends[i], g).unwrap()
        };
        assert!(read(g).is_some());
        let k = g.faces.iter().position(ramp).unwrap();
        let first = g.faces[k].points[0].tilt > g.faces[k].points[4].tilt;
        let next = if first { k - 1 } else { k + 1 };
        let at = if first { 1 } else { 3 };
        for change in 0..9 {
            let mut m = g.clone();
            match change {
                0 => m.faces[k].points[at].p[0] += 0.002,
                1 => m.faces[k].points[at].n = [0.; 3],
                2 => m.faces[k].points[at].v[0] = 0.1,
                3 => m.faces[k].points[at].wall += 0.001,
                4 => m.faces[k].sensor = false,
                5 => m.faces[next].points[1].p[2] += 0.02,
                6 => m.faces[next].points.clear(),
                7 => m.faces.extend(g.faces.clone()),
                _ => m.faces[k].points.reverse(),
            }
            assert!(read(&m).is_none(), "{change}");
        }
    }
}

#[test]
fn decimal_heel_boundary_and_unmatched_chamfer_spacing() {
    let w = 4.9;
    let s = Section::with_radii(Shape::Channel, 88., Some(62.), w, Some(0.), Some(w * 0.99), Some(1.)).unwrap();
    assert!(s.sharp_heel_guide());
    let other = Section::with_radii(Shape::Channel, 88., Some(62.), w, Some(0.), Some(w * 0.98), Some(1.)).unwrap();
    assert!(!other.sharp_heel_guide());
    let mut p = sharp_legs(Shape::Channel, &[0]);
    let g = &paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap().0.contours[0];
    let mut sparser = g.clone();
    let f = sparser.faces.iter_mut().find(|f| ramp(f)).unwrap();
    let j = if f.points[0].tilt > f.points[4].tilt { 1 } else { 3 };
    f.points.remove(j);
    p.end_readings[0] = tube::readings::Edge::recover(&p.section, p.length, false, &p.ends[0], &sparser).unwrap();
    assert_eq!(p.end_reading_counts(), [1, 0]);
    assert!(check_chamfer_guides(&p, false).is_err());
    assert!(paths::make(&p, false, &profile(), "FE", &mut 250000).is_err());
    p.clear_end_readings(&[false]);
    check_chamfer_guides(&p, false).unwrap();
}

#[test]
fn sharp_turns_outside_the_guide_keep_the_drawing_pivot() {
    for (root, bevel) in [(0., 0.), (2., 0.), (8., 0.), (5., 8.)] {
        let s = Section::with_radii(Shape::Angle, 80., Some(60.), 4., Some(0.), Some(root), None).unwrap();
        let mut p = TubePart::new("DEMO", 1, "Steel", s, 290., 1).unwrap();
        let end = EndCut { bevel, ..Default::default() };
        p.set_ends([end.clone(), end]).unwrap();
        for right in [false, true] {
            let rim = tube::end_path(&p, right);
            let cut = ends::open(&p, right).unwrap();
            for point in &rim {
                assert!(cut.faces.iter().flat_map(|f| &f.points).any(|q| paths::distance(
                    q.p,
                    [p.length - point.p[0], point.p[1], point.p[2]]
                ) < 1e-8
                    && paths::distance(q.v, [-point.tool[0], point.tool[1], point.tool[2]]) < 1e-8));
            }
        }
    }
}

#[test]
fn measured_sharp_box_end_divides_at_shoulders_and_the_real_tip() {
    let s = Section::new(Shape::Rectangular, 84., Some(35.), 4., Some(0.)).unwrap();
    let mut p = TubePart::new("DEMO", 1, "Demo", s, 340., 1).unwrap();
    // Two shoulders on Top. The 23 mm middle of the side needs
    // three intervals even though it straddles the face centre.
    let e = tube::EndProfile::parse(&p.section, "0,0 12,0 12,6 17,6 17,0 end,0").unwrap();
    p.set_ends([e.clone(), e]).unwrap();
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    for cut in &cam.contours {
        let mut shoulders = 0;
        let mut sides = 0;
        let mut turns = 0;
        for f in &cut.faces {
            let (a, b) = (&f.points[0], f.points.last().unwrap());
            if !f.flat {
                turns += 1;
                assert_eq!(f.points.len(), 11);
                assert!((paths::distance(a.p, f.points[6].p) - 6. * 0.56).abs() < 1e-7);
                for q in &f.points {
                    assert!((paths::distance(q.n, a.n)) < 1e-8);
                    let d = q.wall * (q.v[1] * q.n[1] + q.v[2] * q.n[2]);
                    assert!((d - 4.).abs() < 1e-7);
                }
            } else if (a.p[0] - b.p[0]).abs() > 1e-6 {
                assert!(((a.p[0] - b.p[0]).abs() - 6.).abs() < 1e-7);
                assert_eq!(f.points.len(), 2);
                shoulders += 1;
            } else if a.n[1].abs() > 0.99 {
                assert!((paths::distance(a.p, b.p) - 23.).abs() < 1e-7);
                assert_eq!(f.points.len(), 4);
                sides += 1;
            }
        }
        assert_eq!((shoulders, sides, turns), (2, 2, 8));
    }
}

#[test]
fn sloped_measured_flanks_keep_drawing_vertices_and_subdivide_only_sparse_spans() {
    let s = Section::new(Shape::Rectangular, 74., Some(44.), 4., Some(0.)).unwrap();
    let mut part = TubePart::new("DEMO", 1, "Demo", s, 230., 1).unwrap();
    let e = tube::EndProfile::parse(&part.section, "0,0 31,0 31.6,0.603 32.2,1.202 37,6 43,6 56,0 end,0").unwrap();
    part.set_ends([e.clone(), e]).unwrap();
    let (cam, _) = paths::make(&part, false, &profile(), "FE", &mut 250000).unwrap();
    for (k, cut) in cam.contours.iter().enumerate() {
        let head = |d: f64| if k == 0 { 230. - d } else { d };
        let pts = cut.faces.iter().flat_map(|f| &f.points).collect::<Vec<_>>();
        let index = |p| pts.iter().position(|v| paths::distance(v.p, p) < 1e-7).unwrap();
        assert_eq!(index([head(0.603), -31.6, 22.]).abs_diff(index([head(1.202), -32.2, 22.])), 1);
        for pair in pts.windows(2) {
            let angle = ((pair[0].a - pair[1].a + 180.).rem_euclid(360.) - 180.).abs();
            assert!(angle < 6.36, "{angle}");
        }
    }
}

#[test]
fn radial_box_mitres_divide_the_product_turns_in_both_directions() {
    let target = profile();
    for (angle, expected) in [(2., [20, 20, 20, 20]), (30., [22, 22, 22, 22]), (45., [22, 22, 23, 23])] {
        for top in [true, false] {
            for sign in [-1., 1.] {
                let section = Section::new(Shape::Rectangular, 88., Some(54.), 3., Some(6.)).unwrap();
                let mut p = TubePart::new("Rail", 1, "Steel", section, 450., 1).unwrap();
                let mut cut = EndCut { radial: true, ..Default::default() };
                if top {
                    cut.top = angle * sign;
                } else {
                    cut.side = angle * sign;
                }
                p.set_ends([cut.clone(), cut]).unwrap();
                let (cam, _) = paths::make(&p, false, &target, "FE", &mut 250000).unwrap();
                for c in &cam.contours {
                    let mut n = c
                        .faces
                        .iter()
                        .filter(|f| !f.flat && f.kind == crate::engine::tubecam::face::CUT)
                        .map(|f| f.points.len() - 1)
                        .collect::<Vec<_>>();
                    n.sort();
                    assert_eq!(n, expected, "{angle} top {top} sign {sign}");
                }
            }
        }
    }
}

#[test]
fn radial_mitre_contacts_stay_on_both_walls_after_the_closing_split() {
    let target = profile();
    for (r, wall) in [(0., 3.), (6., 3.), (16., 4.), (27., 13.5), (44., 9.), (0., 20.)] {
        for angle in [2., 15., 30., 45., 60.] {
            let section = Section::new(Shape::Rectangular, 148., Some(120.), wall, Some(r)).unwrap();
            let mut p = TubePart::new("Box", 1, "Steel", section, 1200., 1).unwrap();
            let cut = EndCut { top: angle, radial: true, ..Default::default() };
            let back = EndCut { side: -angle, radial: true, start_at_mm: Some(74. - r + 2.), ..Default::default() };
            p.set_ends([cut, back]).unwrap();
            let (cam, _) = paths::make(&p, false, &target, "FE", &mut 250000).unwrap();
            for (i, c) in cam.contours.iter().enumerate() {
                let right = i == 1;
                let mut bends = 0;
                for f in &c.faces {
                    if f.kind != crate::engine::tubecam::face::CUT {
                        continue;
                    }
                    if !f.flat {
                        bends += 1;
                    }
                    for q in &f.points {
                        assert_eq!(q.v[0], 0.);
                        let [x, y, z] = q.p;
                        let [iy, iz] = [y - q.wall * q.v[1], z - q.wall * q.v[2]];
                        let edge = |y: f64, z: f64| {
                            let u = y.abs() - (74. - r);
                            let v = z.abs() - (60. - r);
                            u.max(0.).hypot(v.max(0.)) + u.max(v).min(0.) - r
                        };
                        assert!(edge(y, z).abs() < 1e-6, "{r} {angle} {:?}", q.p);
                        assert!((edge(iy, iz) + wall).abs() < 1e-6, "{r} {angle} {:?}", q.p);
                        let slope = angle.to_radians().tan();
                        let depth =
                            if right { (60. - wall - z.min(iz)) * slope } else { (74. - wall - y.min(iy)) * slope };
                        assert!((x - if right { depth } else { p.length - depth }).abs() < 1e-6);
                    }
                    for pair in f.points.windows(2) {
                        let (a, b) = (&pair[0], &pair[1]);
                        let deg = ((a.a - b.a + 180.).rem_euclid(360.) - 180.).abs();
                        assert!(deg <= if r == 0. { 6.35001 } else { 6.00001 }, "r {r} {angle} {deg}");
                        assert!(paths::distance(a.p, b.p) <= 10.00001, "{r} {angle}");
                        if !f.flat && r > 0. {
                            let h = (a.v[1] + b.v[1]).hypot(a.v[2] + b.v[2]);
                            let y = a.p[1] + r * ((a.v[1] + b.v[1]) / h - a.v[1]);
                            let z = a.p[2] + r * ((a.v[2] + b.v[2]) / h - a.v[2]);
                            let x = p.length - tube::end_x(&p, right, y, z);
                            let mid = std::array::from_fn(|j| (a.p[j] + b.p[j]) / 2.);
                            assert!(paths::distance(mid, [x, y, z]) <= tube::TOL + 1e-7);
                        }
                    }
                }
                assert!(bends >= if r == 0. { 8 } else { 4 });
            }
        }
    }
}

#[test]
fn joined_mark_spans_follow_the_curve_and_share_one_marking_cycle() {
    use tube::MarkJoins;
    for (shape, on) in [
        (Shape::Round, On::Around(359.)),
        (Shape::Round, On::Projected(20.)),
        (Shape::Angle, On::Face(Face::Side)),
        (Shape::Channel, On::Face(Face::Bottom)),
        (Shape::CChannel, On::Face(Face::Top)),
    ] {
        let mut p = design(shape);
        p.features.clear();
        let points = vec![[0., 0.], [6., 9.], [11., 8.], [14., -8.], [0., 0.]];
        let kind = Kind::Mark { points, joins: MarkJoins::default(), heights: Default::default() };
        p.add_feature(Feature {
            kind,
            on,
            along: 110.,
            across: 0.,
            tabs: None,
            entry_angle: None,
            lead: None,
            finish: None,
        })
        .unwrap();
        let (one, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        let Kind::Mark { joins, .. } = &mut p.features[0].kind else { panic!() };
        *joins = MarkJoins::parse("2,4").unwrap();
        let (joined, cuts) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
        assert_eq!(joined.contours.len(), 3);
        let a = &one.contours[1];
        let b = &joined.contours[1];
        assert_eq!(a.options, b.options);
        assert_eq!(a.velo, b.velo);
        assert_eq!(a.faces.len(), 1);
        assert_eq!(b.faces.len(), 3);
        assert!(b.faces.iter().all(|f| f.speed == a.velo && f.kind == crate::engine::tubecam::face::CUT));
        assert!(cuts[1].marking && cuts[1].lead == 0.);
        assert!((a.len - b.len).abs() < 1e-9);
        let mut stitched = Vec::new();
        for (i, f) in b.faces.iter().enumerate() {
            assert_eq!(f.start.laser, u8::from(i == 0));
            if i > 0 {
                let last = b.faces[i - 1].points.last().unwrap();
                assert_eq!(last.p, f.points[0].p);
                assert_eq!(last.v, f.points[0].v);
                assert_eq!(last.n, f.points[0].n);
                assert_eq!(last.laser, 0);
                assert_eq!(f.points[0].laser, 0);
            }
            stitched.extend(f.points.iter().skip(usize::from(i != 0)).map(|q| (q.p, q.v, q.n, q.laser)));
        }
        assert_eq!(stitched, a.faces[0].points.iter().map(|q| (q.p, q.v, q.n, q.laser)).collect::<Vec<_>>());
    }
}

mod exchange_tests;

#[test]
fn check_cam_reads_back_a_window_across_each_supported_open_section() {
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        for (r, root, toe) in [(0., 0., 0.), (8., 4., 1.), (2., 6., 2.), (0., 8., 3.)] {
            let s = Section::with_radii(shape, 100., Some(60.), 4., Some(r), Some(root), Some(toe)).unwrap();
            let mut p = TubePart::new("DEMO", 1, "Steel", s, 360., 1).unwrap();
            let d = (shape.faces().len() - 1) as f64 * (80. - 2. * r + std::f64::consts::FRAC_PI_2 * r);
            let points = tube::contour::parse(&format!("-12,0 12,0 12,-{d} -12,-{d} -12,0")).unwrap();
            let on = On::Face(shape.faces()[0]);
            p.add_feature(Feature {
                kind: Kind::Contour { points },
                on,
                along: 140.,
                across: 0.,
                finish: None,
                lead: None,
                entry_angle: None,
                tabs: None,
            })
            .unwrap();
            p.split_scrap(0, *shape.faces().last().unwrap(), 10., 0.1).unwrap();
            let m = Profile { check_cam: true, ..profile() };
            let (cam, cuts) = paths::make(&p, false, &m, "FE", &mut 250000).unwrap();
            assert_eq!(cam.contours.len(), 4);
            assert!(cuts[2].lead > 0.);
            let report = Review::make("Demo", &[p], None, Target::Part(0), &m, "FE").unwrap();
            if let Err(e) = report.require_cam_check() {
                panic!("{shape:?} {r} {root} {e}")
            }
        }
    }
}

#[test]
fn a_recovered_angle_needs_the_heel_and_not_just_two_known_ends() {
    use crate::engine::{
        bpf,
        tubebench::{fixture, review},
    };
    let stock = Section::with_radii(Shape::Angle, 80., Some(50.), 3., Some(0.), Some(4.), Some(1.)).unwrap();
    let mut p = TubePart::new("TEST", 1, "Demo", stock, 300., 1).unwrap();
    let points = tube::contour::parse("-12,0 12,0 12,-65 -12,-65 -12,0").unwrap();
    p.add_feature(Feature {
        kind: Kind::Contour { points },
        on: On::Face(Face::Side),
        along: 140.,
        across: 0.,
        finish: None,
        lead: None,
        entry_angle: None,
        tabs: None,
    })
    .unwrap();
    let (cam, _) = paths::make(&p, false, &profile(), "FE", &mut 250000).unwrap();
    assert_eq!(cam.part_kind, 4);
    let record = bpf::repack::draft::encode(&cam).unwrap();
    let data = String::from_utf8(bpf::unpack_xml(&record.bytes).unwrap()).unwrap();
    let file = fixture::angle(|xml, _| *xml = data);
    let result = review(&file, None).unwrap();
    let copy = &result.verification.editable_copy;
    assert!(copy.available, "{:?}", copy.reason);
    assert!(result.verification.cases.contains("heel-opening"));
    assert!(!result.verification.cases.contains("corner-opening"));
    let draft = result.drawing.unwrap().part("Second", 1, "Demo", 1).unwrap();
    let a = tube::cut_path(&p, 0);
    let b = tube::cut_path(&draft, 0);
    assert_eq!(a.len(), b.len());
    for (a, b) in a.iter().zip(b.iter()) {
        for (q, r) in [(a.p, b.p), (a.tool, b.tool), (a.normal, b.normal)] {
            assert!(q.iter().zip(r).all(|(q, r)| (q - r).abs() < 1e-6));
        }
    }
}

#[test]
fn both_hands_of_angle_and_both_channel_directions_keep_start_and_separation_separate() {
    use crate::engine::tubebench::endcheck::Report;
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        let mut p = design(shape);
        p.features.clear();
        let mut cope = EndCut::default();
        let s = &p.section;
        cope.set_cope(s, s.free_legs().unwrap()[0], Some(30.), Some(8.), Some(4.)).unwrap();
        for (a, b, stock, kind) in
            [(0, 0, false, 4), (1, 0, false, 2), (1, 1, false, 3), (0, 0, true, 1), (0, 1, true, 5), (0, 1, false, 3)]
        {
            let end = |k| if k == 0 { EndCut::default() } else { cope.clone() };
            p.set_ends([end(a), end(b)]).unwrap();
            let (cam, _) = paths::make(&p, stock, &profile(), "FE", &mut 250000).unwrap();
            let r = Report::estimate(&cam);
            assert_eq!(cam.part_kind, kind);
            assert!(r.complete(), "{shape:?} {kind} {:?}", r.issue);
            assert_eq!(r.type_alone_loses_start, !stock && a == 0 && b == 1);
            assert_eq!(r.start.cut, (!stock).then_some(1));
            assert_eq!(r.separation.cut, Some(cam.contours.len()));
            assert_eq!(!r.start.profile.is_empty(), a == 1);
            assert_eq!(!r.separation.profile.is_empty(), b == 1);
            assert_eq!(r.expected_type, Some(kind));
            let mut corrupt = cam.clone();
            corrupt.part_kind = if kind == 4 { 3 } else { 4 };
            let bad = Report::estimate(&corrupt);
            assert!(!bad.complete() && !bad.nesting_checked);
            assert!(bad.issue.unwrap().contains("disagrees"));
            assert_eq!(r.status, "estimated");
            assert!(r.nesting_checked && !r.index_checked && r.packed_bytes > 0 && r.packed_match.is_none());
            for e in [&r.start, &r.separation] {
                assert!(e.common.is_none());
                if e.end_type == 2 {
                    assert!((1..360).contains(&e.positions), "{shape:?} {:?}", e.runs);
                    assert_eq!(e.runs.iter().map(|[a, b]| b - a + 1).sum::<usize>(), e.positions);
                    assert!(e.runs.iter().all(|[a, _]| e.profile.iter().any(|p| p.0 == *a)));
                    assert!(e.max_error_mm <= 0.00500001);
                }
            }
        }
    }
}

#[test]
fn selected_tools_survive_cam_and_reach_every_start_and_the_separate_trim() {
    let ini = super::target::DEMO_INI.replace("iNumSections=6", "iNumSections=7\niSectionCode(6)=67");
    for shape in [
        Shape::Channel,
        Shape::CChannel,
        Shape::Angle,
        Shape::AngleMirrored,
        Shape::Round,
        Shape::Rectangular,
        Shape::Square,
    ] {
        let mut p = Profile::from_settings(None, "02.01.00".into(), ini.as_bytes().to_vec()).unwrap();
        p.check_cam = true;
        p.check_package = true;
        p.choices.nozzle = Some(9);
        p.choices.extension = Some(2);
        let parts = [design(shape)];
        let plan = Plan::new(&parts, bars::Settings { common: true, ..Default::default() }).unwrap();
        let r = Review::make("Demo", &parts, Some(&plan), Target::Bar(0), &p, "FE").unwrap();
        r.require_cam_check().unwrap();
        r.require_package_check().unwrap();
        assert!(r.programs.iter().any(|q| q.shared_start));
        for q in &r.programs {
            let c = &q.calculated.setting_check;
            assert!(c.complete() && !c.fallback());
            assert_eq!((c.nozzle.row, c.extension.row), (Some(2), Some(2)));
            assert_eq!((c.nozzle.requested, c.extension.requested), (Some(9), Some(2)));
            assert_eq!(c.head_configuration, 2);
            assert_eq!(q.cam_check.as_ref().unwrap().status, "match");
            let stored = q.package_check.as_ref().unwrap();
            let stock = stored.stock_tools.as_ref().unwrap();
            assert_eq!((stock.nozzle, stock.extension), (Some(9), Some(2)));
            assert_eq!((stock.default_tools.len(), stock.selected_tools.len()), (3, 3));
            assert!(stock.selected_tools.iter().all(|s| matches!(s.status, "match" | "not_applicable")));
            assert!(stock.default_tools.iter().any(|s| s.status == "different"));
            assert_eq!(stored.matching_payloads, stored.records.len());
            assert!(stored.rebuilt_layout);
            let mut wrong = c.clone();
            wrong.nozzle.code = Some(0);
            assert!(stock.verify(&wrong).unwrap_err().contains("nozzle"));
            wrong = c.clone();
            wrong.extension.requested = None;
            assert!(stock.verify(&wrong).unwrap_err().contains("extension"));
            wrong = c.clone();
            wrong.nozzle.basis = "fallback";
            assert!(stock.verify(&wrong).unwrap_err().contains("nozzle"));
        }
        for program in r.programs.iter().map(|q| &q.main_program).chain(std::iter::once(&r.straight_trim)) {
            assert!(program.contains("pSetNum(MACH_NOZZLE_LEN,17)"));
            assert!(program.contains("pSetNum(MACH_HEAD_INSERT_LEN,35)"));
            assert!(program.contains("pSetNum(MACH_HEAD_CONF,2)"));
        }
        p.choices.nozzle = Some(33);
        let err = Review::make("Demo", &parts, Some(&plan), Target::Bar(0), &p, "FE").err().unwrap();
        assert!(err.contains("nozzle 33"));
    }
}

#[test]
fn transverse_heel_spacing_tracks_normal_depth_in_either_direction() {
    // TU399. Compare the first and last advances as fractions of
    // one full pivot. They are independent of flange length and bar X.
    for shape in [Shape::Angle, Shape::AngleMirrored, Shape::Channel, Shape::CChannel] {
        for (wall, root, incoming, outgoing) in [
            (3.175, 4.7625, [0.095778179, 0.108052411], [0.109931640, 0.090190078]),
            (4.7625, 4.75742, [0.090788809, 0.110087228], [0.100000098, 0.097322405]),
        ] {
            let section=Section::with_radii(shape,91.,Some(63.),wall,Some(0.),Some(root),None).unwrap();
            let part=TubePart::new("DEMO",1,"Steel",section,595.,1).unwrap();
            for right in [false,true] {
                let cut=ends::open(&part,right).unwrap();
                let mut count=[0,0];
                for f in &cut.faces {
                    let q=&f.points;
                    if q.len()!=11 || paths::distance(q[0].v,q[10].v)<0.75 {continue;}
                    let enter=paths::distance(q[0].v,q[0].n)<1e-8;
                    count[usize::from(enter)]+=1;
                    let expected=if enter{incoming}else{outgoing};
                    for (j,fraction) in [0,9].into_iter().zip(expected) {
                        let got=paths::distance(q[j].p,q[j+1].p)/(1.5*wall);
                        assert!((got-fraction).abs()<0.00000004,"{shape:?} {right} {wall} {j}: {got} vs {fraction}");
                    }
                }
                assert_eq!(count,[shape.faces().len()-1;2]);
            }
        }
    }
}
