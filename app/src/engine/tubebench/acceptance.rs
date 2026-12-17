use super::*;

pub(super) fn package(adjust: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    let xml = demo::cam_xml();
    let ini = demo::MACHINE_INI;
    let raw = bpf::test_file(&[("0.1.0.0", xml.as_bytes()), ("1.2.1.1", ini.as_bytes())]);
    let programs = review(&raw, None).unwrap();
    let mut blocks = vec![("0.1.0.0".into(), xml), ("1.2.1.1".into(), ini.into())];
    for i in 0..5 {
        let text = programs
            .text(i)
            .unwrap()
            .replace("01/01/2000 00:00:00", &format!("29/02/2024 10:00:0{i}"))
            .replace(";Calculation time: 0s", ";Calculation time: 0.031s");
        blocks.push((format!("1.{}.0.0", i + 7), text));
    }
    blocks.push(("0.2.0.0".into(), demo::PART_INDEX.into()));
    blocks.push(("1.2.0.0".into(), demo::MACHINE_INDEX.into()));
    adjust(&mut blocks);
    let data: Vec<Vec<u8>> = blocks.iter().map(|(_, s)| s.chars().map(|c| c as u8).collect()).collect();
    bpf::test_file(&blocks.iter().zip(&data).map(|((id, _), b)| (id.as_str(), b.as_slice())).collect::<Vec<_>>())
}

#[test]
fn complete_comparison_only_aligns_the_independent_clock_fields() {
    let original = package(|_| {});
    let p = score_file("DEMO", &original, None, 0);
    assert!(p.exact() && p.verification.verified(), "{:?}", p.verification);
    assert!(p.verification.native_stock_matches(), "{:?}", p.verification.native_stock);
    assert_eq!(p.verification.outputs.iter().filter(|c| c.aligned == Some("date_time")).count(), 3);
    assert_eq!(p.verification.outputs[2].aligned, Some("calculation_seconds"));
    assert!(review(&original, None).unwrap().support_table.unwrap().contains(";Calculation time: 0s\r\n"));
    for i in 0..5 {
        let edited = package(|b| b[i + 2].1.push_str("extra\r\n"));
        let q = score_file("DEMO", &edited, None, 1);
        assert_eq!(q.exact(), i != 0);
        assert!(!q.verification.programs_match());
        let c = &q.verification.outputs[i];
        assert_eq!(c.status, "different");
        assert_eq!(c.first_different_line, Some(c.our_lines + 1));
        assert_eq!(summary(&[q]).matching_outputs, 4);
        let missing = package(|b| {
            b.remove(i + 2);
        });
        let q = score_file("DEMO", &missing, None, 0);
        assert_eq!(q.verification.outputs[i].status, "missing");
        assert!(!q.verification.programs_match());
    }
    for (i, old, new) in [
        (2, "29/02/2024", "29/02/2023"),
        (3, "10:00:01", "25:00:00"),
        (4, "0.031s", "NaNs"),
        (4, "time: ", "time= "),
        (5, "AppId", "ID"),
    ] {
        let bytes = package(|b| b[i].1 = b[i].1.replacen(old, new, 1));
        assert!(!score_file("DEMO", &bytes, None, 0).verification.programs_match(), "{old}");
    }
    let lf = package(|b| b[2].1 = b[2].1.replace("\r\n", "\n"));
    let q = score_file("DEMO", &lf, None, 0);
    assert!(q.exact());
    assert_eq!(q.verification.outputs[0].status, "line_endings");
    assert!(!q.verification.programs_match());
    let mut damaged = original;
    let marker = b"AppId;MinX;";
    let start = damaged.windows(marker.len()).position(|s| s == marker).unwrap();
    damaged[start] += 1;
    let q = score_file("DEMO", &damaged, None, 0);
    assert!(q.exact());
    assert_eq!(q.verification.outputs[3].status, "unreadable");
    assert!(!q.verification.programs_match());
    assert!(!PartScore::default().exact());
}

#[test]
fn native_stock_is_independent_of_the_cam_outline_and_tolerances() {
    let original = package(|blocks| {
        // Repost a consistent pair with the wrong envelope. Replaying
        // the CAM is exact, but redrawing the stock has to catch it.
        blocks[0].1 = blocks[0].1.replacen("<w>25</w>", "<w>23.5</w>", 1);
        let bare = bpf::test_file(&[("0.1.0.0", blocks[0].1.as_bytes()), ("1.2.1.1", blocks[1].1.as_bytes())]);
        let fresh = review(&bare, None).unwrap();
        for i in 0..5 {
            blocks[i + 2].1 = fresh.text(i).unwrap().into();
        }
    });
    let score = score_file("DEMO", &original, None, 0);
    assert!(score.verification.verified());
    assert!(!score.verification.native_stock_matches());
    let support = &score.verification.native_stock[1];
    assert_eq!(support.status, "different");
    assert!(support.first_different_line.is_some());
    let reconfigured = package(|b| b[0].1 = b[0].1.replace("<toll_ang>6", "<toll_ang>3"));
    let score = score_file("DEMO", &reconfigured, None, 0);
    assert!(!score.verification.programs_match());
    assert!(score.verification.native_stock_matches());
}

#[test]
fn failed_targets_do_not_disappear_from_the_totals() {
    let bytes = package(|b| b[1].1.push_str("\n[Parameters]\niNumSections=1\niSectionCode(0)=9\n"));
    let failed = score_file("DEMO", &bytes, None, 0);
    assert!(failed.error.is_some() && failed.theirs > 0 && !failed.exact());
    let counts = summary(&[failed, score_file("BROKEN", &[], None, 0)]);
    assert_eq!(counts.failed_parts, 2);
    assert_eq!(counts.unscored_inputs, 1);
    assert_eq!(counts.by_output["main"]["not_generated"], 1);
    assert_eq!(counts.expected_outputs, 5);
    assert_eq!(counts.matching_outputs, 0);
}

#[test]
fn slot_code_and_options_stay_on_their_own_target() {
    let cam=demo::cam_xml()
        .replace("<macchine n=\"1\">","<macchine n=\"2\"><macchina_valida id=\"other\"><famiglia>Other</famiglia></macchina_valida>")
        .replace("<facce>",r#"<opzioni_geo><macchina_valida id="other"><opzione_geo id="3"><valore>2</valore></opzione_geo></macchina_valida><macchina_valida id="BASE"><opzione_geo id="10"><valore>1</valore></opzione_geo></macchina_valida></opzioni_geo><facce>"#);
    let ini = demo::MACHINE_INI;
    let bytes = bpf::test_file(&[
        ("0.1.0.0", cam.as_bytes()),
        ("1.2.1.1", b"[hardware]\ntipoTesta=9"),
        ("1.2.0.0", b"<index><MachCode>other</MachCode></index>"),
        ("3.2.1.1", ini.as_bytes()),
        (
            "3.2.0.0",
            b"<index><MachCode>1</MachCode><DerivationMachCode>base</DerivationMachCode><Opt_14>First</Opt_14></index>",
        ),
        ("3.2.1.0", b"<index><Opt_14>Selected</Opt_14></index>"),
        ("3.2.1.2", b"<index><Opt_14>Old result</Opt_14></index>"),
        ("3.6.0.0", b"Check original"),
        ("1.7.0.0", b"No match"),
    ]);
    assert_eq!(slots(&bytes).unwrap(), vec![1, 3]);
    assert!(review(&bytes, None).err().unwrap().contains("several"));
    assert!(review(&bytes, Some(2)).is_err());
    let input = input::Input::read(&bytes, Some(3)).unwrap();
    assert_eq!(input.cam.contours[0].options, vec![(10, "1".into())]);
    let result = review(&bytes, Some(3)).unwrap();
    assert!(result.main_program.starts_with(";--> Selected\r\n") && result.main_program.contains("(MACH_HEAD_TYPE,5)"));
    assert_eq!(result.verification.outputs[0].block, "3.7.0.0");
    assert_eq!(result.verification.outputs[0].status, "missing");
    assert_eq!(result.verification.notices.len(), 1);
}

#[test]
fn missing_settings_shifted_cuts_and_duplicate_targets_fail_closed() {
    let xml = demo::cam_xml();
    let mut b = vec![("0.1.0.0", xml.as_bytes())];
    assert!(review(&bpf::test_file(&b), None).is_err());
    b.push(("1.2.1.1", demo::MACHINE_INI.as_bytes()));
    for entry in [
        ("1.2.1.1", demo::MACHINE_INI),
        ("1.2.0.0", "<index><OffsetApplied>1</OffsetApplied></index>"),
        ("1.2.0.0", "<index><Ver>02.03.00</Ver></index>"),
        ("0.4.0.0", "<geoOffsets><bend><geometria><dX>1</dX></geometria></bend></geoOffsets>"),
    ] {
        b.push((entry.0, entry.1.as_bytes()));
        assert!(review(&bpf::test_file(&b), None).is_err(), "{}", entry.0);
        b.pop();
    }
}

#[test]
fn changing_only_the_index_must_not_pass_a_strict_comparison() {
    for (block, key, old, new) in [
        (7, "Thick", "2", "2.1"),
        (7, "PointNum", "10", "8"),
        (7, "TagNum", "951", "950"),
        (7, "PierceNum", "1", "0"),
        (7, "Inversion", "0", "1"),
        (7, "OriginalMachineNum", "1", "2"),
        (7, "Family_1", "LT8", "Other"),
        (7, "Ver_1", "V02.01.00", "V00.01.00"),
        (7, "IntTrimNum", "0", "1"),
        (8, "OriginalMachCode", "1", "2"),
        (7, "UnitCAD", "mm", "in"),
        (8, "ScrpAntMinGeoX", "145", "144.999"),
        (8, "SpindleShift", "0", "0.1"),
        (8, "TiltBound", "0", "1"),
        (8, "rectParameters", "21;22", "21"),
        (8, "parameters", "21", "22"),
        (8, "dTrcOffset", "0.5", "1"),
    ] {
        let bytes = package(|b| b[block].1 = b[block].1.replace(&format!("<{key}>{old}"), &format!("<{key}>{new}")));
        let q = score_file("DEMO", &bytes, None, 0);
        assert!(q.exact() && q.verification.programs_match());
        assert!(!q.verification.verified(), "{key}");
        let check = &q.verification.indexes[block - 7];
        assert_eq!(check.different, [key]);
        assert!(check.reason().contains(key));
    }
    for i in 7..=8 {
        let q = score_file(
            "DEMO",
            &package(|b| {
                b.remove(i);
            }),
            None,
            0,
        );
        assert_eq!(q.verification.indexes[i - 7].status, "missing");
        assert!(!q.verification.verified());
    }
    let opts = package(|b| {
        b[8].1 = b[8].1.replace("</index>", "<Opt_48>1</Opt_48></index>");
        b.push(("1.2.1.2".into(), "<index><Opt_48>2</Opt_48></index>".into()));
    });
    let q = score_file("DEMO", &opts, None, 0);
    assert_eq!(q.verification.indexes[2].different, ["Opt_48"]);
    assert!(!q.verification.verified());
}

#[test]
fn target_settings_need_a_unique_head_mode_and_a_real_distance() {
    use crate::lt8::Machine;
    let ini = demo::MACHINE_INI;
    for bad in [
        ini.replace("=81", "=NaN"),
        ini.replace("=81", "=0"),
        ini.replace("=81", "=-1"),
        ini.replace("=81", "=bad1"),
        ini.replace("=81", "=81,5 ; mm"),
        ini.replace("b2D3DValue=1", "b2D3DValue="),
        ini.replace("b2D3DValue=1", "b2D3DValue=2"),
        format!("{ini}\r\n[HARDWARE]\nb2D3dValue=0"),
        format!("{ini}\r\n[Parameters]\nFamilyName=OTHER"),
    ] {
        assert!(Machine::for_review(&bad).is_err());
        let b = bpf::test_file(&[("0.1.0.0", demo::cam_xml().as_bytes()), ("1.2.1.1", bad.as_bytes())]);
        assert!(review(&b, None).is_err());
    }
    assert!(
        !Machine::for_review(&ini.replace("=81", "=81.5 ; mm").replace("b2D3DValue=1", "b2D3DValue=false"))
            .unwrap()
            .tilts()
    );
}

#[test]
fn check_offsets_without_using_the_recorded_result_as_input() {
    let xml = demo::two_holes();
    let read = |table: &str, index: &str| {
        bpf::test_file(&[
            ("0.1.0.0", xml.as_bytes()),
            ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
            ("0.4.0.0", table.as_bytes()),
            ("1.2.0.0", index.as_bytes()),
            ("0.2.0.0", demo::PART_INDEX.as_bytes()),
        ])
    };
    let adjusted =
        demo::MACHINE_INDEX.replace("<OffsetApplied>0", "<OffsetApplied>1").replace("<OffsetX>0", "<OffsetX>3.5");
    let b = read(demo::SHIFTED, &adjusted);
    let input = input::Input::read(&b, None).unwrap();
    let c = &input.cam;
    assert_eq!((c.x_min_iso, c.x_max_iso, c.length), (45.0, 158.5, 300.0));
    assert_eq!(c.rapids[1].end.as_ref().unwrap().p, [153.5, 0.0, 25.0]);
    assert_eq!(c.rapids[2].start.as_ref().unwrap().p, [153.5, -5.0, 25.0]);
    let p = review(&b, None).unwrap();
    let checks = &p.verification;
    assert!(checks.offsets.applied);
    assert_eq!(checks.offsets.shifted_cuts, 1);
    assert_eq!((checks.offsets.x_mm, checks.offsets.a_deg), (3.5, 0.0));
    assert!(!checks.indexes[0].different.iter().any(|v| v.starts_with('X') || v == "DrawLen"));
    assert!(!checks.indexes[1].different.iter().any(|v| v.starts_with("Offset")));
    let wrong = review(&read(demo::SHIFTED, demo::MACHINE_INDEX), None).unwrap();
    assert_eq!(p.main_program, wrong.main_program);
    assert!(wrong.verification.indexes[1].different.contains(&"OffsetApplied".into()));
    assert!(wrong.verification.indexes[1].different.contains(&"OffsetX".into()));
    let uniform = demo::SHIFTED.replace("4.5", "1").replace("<dA>0", "<dA>90");
    let zero = review(&read(&uniform, demo::MACHINE_INDEX), None).unwrap();
    assert!(!zero.verification.offsets.applied);
    assert_ne!(p.main_program, zero.main_program);
    assert!(
        review(&read(&demo::SHIFTED.replace("4.5", "-200"), demo::MACHINE_INDEX), None)
            .err()
            .unwrap()
            .contains("required end")
    );
}

#[test]
fn bad_cut_offset_tables_are_not_silently_treated_as_zero() {
    for table in [
        demo::SHIFTED.replace("4.5", "NaN"),
        demo::SHIFTED.replace("4.5", ""),
        demo::SHIFTED.replace("4.5", "3</dX><dX>4.5"),
        demo::SHIFTED.replace("id=\"1\"", "id=\"0\""),
        demo::SHIFTED.replace("id=\"1\"", "id=\"-1\""),
        demo::SHIFTED.replace("id=\"1\"", "id=\"2\""),
        demo::SHIFTED.replace("0.0.0.3", "0.0.0.5"),
        demo::SHIFTED.replace("</bend>", "</bend><bend id=\"1\"/>"),
    ] {
        let b = bpf::test_file(&[
            ("0.1.0.0", demo::two_holes().as_bytes()),
            ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
            ("0.4.0.0", table.as_bytes()),
        ]);
        assert!(review(&b, None).is_err(), "{table}");
    }
}

#[test]
fn joint_spanning_two_faces_has_one_cycle_and_correct_return_path() {
    for optional in [false, true] {
        for lead in [false, true] {
            let xml = demo::jointed(optional, lead);
            let b = bpf::test_file(&[
                ("0.1.0.0", xml.as_bytes()),
                ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
                ("0.2.0.0", demo::PART_INDEX.as_bytes()),
            ]);
            let result = review(&b, None).unwrap();
            let v = &result.verification;
            assert_eq!((v.standard_joints, v.optional_joints), (!optional as usize, optional as usize));
            let index = &v.indexes[0].different;
            assert!(index.iter().any(|k| k == if optional { "MJointOptNum" } else { "MJointNum" }));
            let text = result.main_program;
            let (mode, other) = if optional { ("Opt", "Std") } else { ("Std", "Opt") };
            assert_eq!(text.matches("pJntInit(").count(), 1);
            assert!(text.contains(if optional { "pJntInit(2,1)" } else { "pJntInit(2)" }));
            assert!(text.contains(&format!("bDoMj{mode}(jLn>2)iDo\"pJntPt(")), "{text}");
            assert!(text.contains(&format!("bDoMj{mode}((jLn>1)And(jLn<=2))")));
            assert!(text.contains(&format!("bDoMj{mode}((jLn>0)And(jLn<=1))")));
            assert!(!text.contains(&format!("bDoMj{other}")));
            assert_eq!(text.matches("pJntTerm(").count(), 1);
            assert_eq!(text.matches("\"pLdiInit\"").count(), 2);
            assert_eq!(text.matches("pPointer(").count(), 2);
            if lead {
                assert!(text.contains(&format!("bDoMi{mode}((jLd>0)And(jLd<1))iDo\"pJntLd(")), "{text}");
                assert!(text.contains(&format!("bDoMi{mode}(jLd>=1)iDo")));
                assert!(text.contains(&format!("bDoMi{mode}(jLd>0)iDo")));
                assert!(text.contains("pJntTerm(0,1,21)"));
            } else {
                assert!(text.contains("pJntTerm(0,0,21)"));
                assert!(!text.contains("pJntLd("));
            }
        }
    }
}
#[test]
fn reject_ambiguous_joint_lists_marks_and_restarts() {
    let xml = demo::jointed(true, true);
    for bad in [
        xml.replace("<tipogeo>1", "<tipogeo>5"),
        xml.replace("<faccia id=\"3\"", "<faccia id=\"2\""),
        xml.replace("<faccia id=\"4\"", "<faccia id=\"3\""),
        xml.replace("<faccia id=\"4\"", "<faccia id=\"999\""),
        xml.replace("<facce n=\"2\"", "<facce n=\"1\""),
        xml.replace("<modalita>2", "<modalita>9"),
        xml.replace("<tipo_faccia>11", "<tipo_faccia>10"),
        demo::cam_xml().replace("<tipo_faccia>2", "<tipo_faccia>6"),
        demo::cam_xml().replace("<tipo_faccia>10", "<tipo_faccia>11"),
        demo::cam_xml().replace("<info_pezzo>", "<info_pezzo><microgiunzioni>1</microgiunzioni>"),
    ] {
        assert!(tubecam::from_xml(&bad).is_err());
    }
}

#[test]
fn path_review_uses_prepared_points_and_never_changes_the_program() {
    let bytes = package(|_| {});
    let summary = review(&bytes, None).unwrap();
    let detail = review_paths(&bytes, None, true).unwrap();
    assert_eq!(summary.verification, detail.verification);
    assert_eq!(summary.trace.len(), 1);
    assert!(summary.trace[0].faces.iter().all(|f| f.path.is_empty()));
    assert!(summary.trace[0].at(0).is_none());
    assert!(summary.stock_path()[0].at(0).is_none());
    assert_eq!(detail.trim_trace.len(), 1);
    let trim = &detail.stock_path()[0];
    assert_eq!(trim.operation, "Straight trim");
    assert_eq!(trim.at(0).unwrap().2.position_mm, trim.from_mm);
    assert_eq!(trim.points, trim.faces.iter().map(|f| f.path.len()).sum::<usize>());
    assert!(trim.faces.iter().flat_map(|f| &f.path).any(|p| p.stock.is_some()));
    let [lo, hi] = trim.program_lines;
    let code = detail.straight_trim.as_deref().unwrap().lines().collect::<Vec<_>>();
    assert!(lo >= 1 && hi > lo);
    assert_eq!(code[hi - 1], "pGeoTerm");
    let plain = score_file("DEMO", &bytes, None, 0);
    assert_eq!(plain.verification, detail.verification);
    for i in 0..5 {
        assert_eq!(detail.text(i), summary.text(i));
    }
    let c = &detail.trace[0];
    let [lo, hi] = c.program_lines;
    let lines: Vec<_> = detail.main_program.lines().collect();
    assert!(lines[lo - 1..hi].contains(&"pGeoInit(1,145,155)"));
    assert_eq!(lines[hi - 1], "pGeoTerm");
    assert_eq!(c.points, c.faces.iter().map(|f| f.path.len()).sum::<usize>());
    assert_eq!(c.at(0).unwrap().2.position_mm, c.from_mm);
    assert_eq!(c.at(c.points - 1).unwrap().2.position_mm, c.to_mm);
    assert!(c.at(c.points).is_none());
    assert_eq!(c.at(0).unwrap().1.role, "Lead");
    assert_eq!(c.at(c.faces[0].point_count).unwrap().0, 2);
    assert_eq!(c.max_head_tilt_degrees, 0.0);
    assert_eq!(c.turn_degrees, 0.0);
    assert!(c.faces.iter().any(|f| f.role == "Exit"));

    let shifted = bpf::test_file(&[
        ("0.1.0.0", demo::two_holes().as_bytes()),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
        ("0.4.0.0", demo::SHIFTED.as_bytes()),
    ]);
    let p = review_paths(&shifted, None, true).unwrap();
    assert!(p.trace[0].program_lines[1] < p.trace[1].program_lines[0]);
    assert_eq!(p.trace[1].x_range_mm, [148.5, 158.5]);
    assert_eq!(p.trace[1].from_mm[0], 153.5);
}

/// TU60. Fixed expected values for the unversioned demo machine.
/// Keep this independent of the code that calculates active choices.
fn option_record() -> String {
    let mut r = String::from("<index>");
    for k in (1..=54).chain([56, 1100]) {
        let value = match k {
            10 | 31 | 49 | 50 => "-999",
            14 => "Dati Settings P.P.",
            24 | 25 | 39 | 40 | 47 | 48 | 56 => "1",
            32 => "2",
            1100 => "81.000000000",
            _ => "0",
        };
        r += &format!("<Opt_{k}>{value}</Opt_{k}>");
    }
    r + "</index>"
}

fn with_options(choices: &str, record: &str) -> Vec<u8> {
    package(|b| {
        b[8].1 = b[8].1.replace("</index>", &format!("{choices}</index>"));
        if !record.is_empty() {
            b.push(("1.2.1.2".into(), record.into()));
        }
    })
}

#[test]
fn the_whole_option_record_must_match_even_when_every_program_agrees() {
    let record = option_record();
    let p = review(&with_options("", &record), None).unwrap();
    assert!(p.verification.verified(), "{:?}", p.verification.indexes);
    assert_eq!(p.verification.indexes[2].checked, 56);
    assert!(p.verification.cases.contains("effective-options"));
    for (old, new, status) in [
        (">2</Opt_32>", ">1</Opt_32>", "different"),
        (">81.000000000<", ">81.01<", "different"),
        ("P.P.", "New", "different"),
        ("<Opt_8>0</Opt_8>", "", "incomplete"),
        ("</index>", "<Opt_55>more</Opt_55></index>", "unexpected"),
        ("</index>", "<Opt_32>2</Opt_32></index>", "unreadable"),
        (">0</Opt_9>", ">0<bad/></Opt_9>", "different"),
    ] {
        let edited = with_options("", &record.replace(old, new));
        let q = review(&edited, None).unwrap();
        assert!(q.verification.programs_match());
        assert!(!q.verification.verified(), "{old}");
        assert_eq!(q.verification.indexes[2].status, status, "{old}");
    }
    let no_choices = review(&with_options("<Opt_48>1</Opt_48>", ""), None).unwrap();
    assert_eq!(no_choices.verification.indexes[2].status, "missing");
    let choices = "<Opt_2>7.5</Opt_2><Opt_14>free text</Opt_14><Opt_27>True</Opt_27><Opt_48>2</Opt_48><Opt_55>extra</Opt_55><Opt_1000>DEMO</Opt_1000><Opt_1100>72</Opt_1100>";
    let altered = record
        .replace(">0</Opt_2>", ">7.500000000</Opt_2>")
        .replace(">81.000000000<", ">72<")
        .replace("</index>", "<Opt_55>extra</Opt_55><Opt_1000>DEMO</Opt_1000></index>");
    let q = review(&with_options(choices, &altered), None).unwrap();
    assert_eq!(q.verification.indexes[2].status, "match", "{:?}", q.verification.indexes[2]);
    assert_eq!(q.verification.indexes[2].checked, 58);
}

#[test]
fn a_part_that_is_itself_the_trim_uses_the_same_program_twice() {
    let record = option_record().replace(">0</Opt_11>", ">1</Opt_11>");
    let bytes = package(|b| {
        b[8].1 = b[8].1.replace("</index>", "<Opt_11>1</Opt_11></index>");
        b[3].1 = b[2].1.clone();
        b.push(("1.2.1.2".into(), record));
    });
    let p = review(&bytes, None).unwrap();
    let checks = &p.verification;
    assert_eq!(p.straight_trim.as_ref(), Some(&p.main_program));
    assert!(checks.cases.contains("trim-program"));
    assert!(checks.calculated.as_ref().unwrap().trim_rows.is_empty());
    assert!(p.trim_trace.is_empty());
    assert!(std::ptr::eq(p.stock_path(), p.trace.as_slice()));
    assert!(checks.verified(), "{checks:?}");
    assert!(!checks.native_stock_matches());
    assert!(p.drawing.is_none());
}

#[test]
fn ambiguous_or_malformed_inputs_do_not_get_defaults() {
    for bad in [
        "<Opt_1>1</Opt_1><Opt_01>0</Opt_01>",
        "<Opt_bad>1</Opt_bad>",
        "<Opt_1><value>0</value></Opt_1>",
        "<Opt_48>True</Opt_48>",
        "<Opt_39>2.5</Opt_39>",
        "<Opt_19>2</Opt_19>",
        "<Opt_1100>NaN</Opt_1100>",
        "<Opt_1101>0</Opt_1101>",
    ] {
        assert!(review(&with_options(bad, ""), None).is_err(), "{bad}");
    }
    let mut cam = tubecam::from_xml(&demo::cam_xml()).unwrap();
    let machine = crate::lt8::Machine::for_review(demo::MACHINE_INI).unwrap();
    for (id, value) in [(3, "false"), (3, "1.2"), (5, "9"), (9, "Inf"), (36, "0.1"), (54, "a\"b"), (61, "1")] {
        cam.contours[0].options = vec![(id, value.into())];
        assert!(machine.target(&cam).is_err(), "{id}");
    }
    cam.contours[0].options = vec![(4, "False".into())];
    for (id, value) in [(3, "2"), (5, "True"), (8, "0"), (9, "1.4")] {
        cam.contours[0].faces[0].options = vec![(id, value.into())];
        assert!(machine.target(&cam).is_err(), "{id}");
    }
    cam.contours[0].faces[0].options = vec![(3, "true".into()), (9, "0".into())];
    machine.target(&cam).unwrap();
}

#[test]
fn a_derived_target_reads_its_original_machine_and_keeps_its_options() {
    let cam = demo::cam_xml().replace(r#"<macchina_valida id="1""#, r#"<macchina_valida id="Basis""#)
        .replace("<facce>", r#"<opzioni_geo><macchina_valida id="Basis"><opzione_geo id="10"><valore>1</valore></opzione_geo></macchina_valida></opzioni_geo><facce>"#);
    let file = |extra: &str| {
        bpf::test_file(&[
            ("0.1.0.0", cam.as_bytes()),
            ("2.2.1.1", demo::MACHINE_INI.as_bytes()),
            (
                "2.2.0.0",
                format!("<index><MachCode>2</MachCode><OriginalMachCode>basis</OriginalMachCode>{extra}</index>")
                    .as_bytes(),
            ),
        ])
    };
    let b = file("<Opt_14>Derived</Opt_14>");
    let input = input::Input::read(&b, None).unwrap();
    assert_eq!(input.cam.machine_id, "Basis");
    assert_eq!(input.cam.contours[0].options, vec![(10, "1".into())]);
    assert_eq!(input.cam.part_options, vec![(14, "Derived".into())]);
    let bad = file("<DerivationMachCode>3</DerivationMachCode>");
    assert!(input::Input::read(&bad, None).err().unwrap().contains("disagree"));
}

#[test]
fn compare_drawing_values_before_target_overrides_and_keep_values_private() {
    let prepare = |edit: fn(&mut Vec<(String, String)>)| {
        let b = fixture::angle(|xml, _| {
            *xml=xml.replace("<info_tubo>",r#"<path_doc>DEMO-ONLY &amp; CUT</path_doc><sw>DemoCAM</sw><versione_sw>1</versione_sw><control_mode>2</control_mode><info_tubo>"#)
                .replace("<sezione>","<sezione><id_sez>7</id_sez><superficie>381.5</superficie>")
                .replace("<info_pezzo>",r#"<info_pezzo><volume>100.25</volume><baricentro x="100" y="-15" z="-10"/><irc_dx><irc_flag>3</irc_flag></irc_dx><irc_sx><irc_flag>0</irc_flag></irc_sx><tratti_tubo n="1"><tratto_tubo/></tratti_tubo>"#)
                .replace("<info_macchina/>",r#"<info_macchina><opzione_cam id="48"><valore>1</valore></opzione_cam></info_macchina>"#);
        });
        fixture::with_outputs(b, edit)
    };
    let b = prepare(|_| {});
    let good = review(&b, None).unwrap();
    assert!(good.verification.verified(), "{:?}", good.verification.indexes);
    let p = bpf::xml_text(&bpf::block(&b, "0.2.0.0").unwrap());
    for field in [
        "<CommonCut>3",
        "<MassCenterX>100",
        "<MassCenterY>-15",
        "<MassCenterZ>-10",
        "<SecArea>381.5",
        "<CAM>DemoCAM",
        "<CAM_ver>1",
        "<CtrlMode>2",
        "<SecID>7",
        "<Volume>100.25",
        "<BendNum>1",
        "<PierceNum>3",
    ] {
        assert!(p.contains(field), "{field}");
    }
    let edited = prepare(|v| {
        let p = &mut v.iter_mut().find(|(k, _)| k == "0.2.0.0").unwrap().1;
        *p = p
            .replace("<SecID>7</SecID>", "")
            .replace("DEMO-ONLY", "DEMO-ALTERED")
            .replace("<CommonCut>3", "<CommonCut>0")
            .replace("<MassCenterY>-15", "<MassCenterY>15");
        let m = &mut v.iter_mut().find(|(k, _)| k == "1.2.0.0").unwrap().1;
        *m = m.replace("<Opt_48>1", "<Opt_48>2");
    });
    let alt = review(&edited, None).unwrap();
    assert!(!alt.verification.verified());
    let checks = &alt.verification.indexes;
    assert_eq!(checks[0].missing, ["SecID"]);
    assert_eq!(checks[0].different, ["PathDoc", "CommonCut", "MassCenterY"]);
    assert_eq!(checks[1].different, ["Opt_48"]);
    assert_eq!(checks[2].status, "match");
    let json = serde_json::to_string(checks).unwrap();
    assert!(!json.contains("DEMO-ONLY") && !json.contains("DEMO-ALTERED"));
}
