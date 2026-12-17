//! TU53. Change only the units of a made-up job. Compare the whole
//! output, as well as dimensions which do not appear in its text.
use super::{bpf, demo, input::Input, review, score_file, summary, tubecam};

/// Square stock, one hole. Keep the drawing in mm while measuring the
/// same CAM in inches, including the input values of the part index.
pub(crate) fn inch_cam() -> String {
    let mut sample = demo::cam_xml()
        .replace(">1.8</versione_output_xml>", ">3.0</versione_output_xml>")
        .replace(">mm</unita_di_misura>", ">in</unita_di_misura>");
    for (name, n) in [
        ("dim_x", 50.),
        ("dim_y", 50.),
        ("spessore", 2.),
        ("raggiatura", 3.),
        ("lunghezza", 300.),
        ("x_max_iso", 300.),
        ("toll_lin", 10.),
        ("toll_prec", 0.02),
        ("l", 45.),
        ("l", 40.),
        ("l", 5.),
        ("xmin", 145.),
        ("xmax", 155.),
        ("xmingeo", 145.),
        ("xmaxgeo", 155.),
        ("z", 25.),
        ("y_disass", 5.),
        ("y_disass", -5.),
        ("raggiatura_min_faccia_tubo", 1000000.),
        ("raggiatura_max_faccia_tubo", 1000000.),
        ("raggiatura_pt_medio_faccia_tubo", 1000000.),
    ] {
        sample = sample.replace(&format!("<{name}>{n}<"), &format!("<{name}>{}<", n / 25.4));
    }
    for n in [145., 150., 155., -5., 5., 25.] {
        sample = sample.replace(&format!("=\"{n}\""), &format!("=\"{}\"", n / 25.4));
    }
    let (before, rest) = sample.split_once("<ingombri>").unwrap();
    let (_, after) = rest.split_once("</ingombri>").unwrap();
    let mut out = format!("{before}<ingombri>");
    for i in 0..360 {
        let (s, c) = (i as f64).to_radians().sin_cos();
        let height = (22.0 * (s.abs() + c.abs()) + 3.0) / 25.4;
        out.push_str(&format!("<ingombro id=\"{i}\"><w>{height}</w></ingombro>"));
    }
    format!("{out}</ingombri>{after}")
}

fn index() -> String {
    let mut index = demo::PART_INDEX.replace("<Unit>mm", "<Unit>in");
    for (tag, n) in [
        ("DimX", 50.),
        ("DimY", 50.),
        ("Thick", 2.),
        ("Radius", 3.),
        ("XMax", 300.),
        ("DrawLen", 300.),
        ("CutLen", 45.),
    ] {
        index = index.replace(&format!("<{tag}>{n}<"), &format!("<{tag}>{}<", n / 25.4));
    }
    index
}

#[test]
fn equivalent_metric_and_inch_cam_generate_the_same_five_outputs() {
    let file = super::acceptance::package(|blocks| {
        blocks[0].1 = inch_cam();
        blocks[7].1 = index();
    });
    let p = score_file("DEMO", &file, None, 1);
    assert!(p.verification.verified(), "{:?} {:?}", p.error, p.verification);
    assert!(p.verification.native_stock_matches());
    let report = summary(&[p]);
    assert_eq!(report.cam_units["in"], 1);
    assert_eq!(report.drawing_units["mm"], 1);
    assert_eq!(report.cam_formats["3.0"], 1);
    assert_eq!(report.matching_outputs, 5);
    assert_eq!(report.notices, 1);

    let stale = super::acceptance::package(|blocks| blocks[0].1 = inch_cam());
    let p = review(&stale, None).unwrap();
    assert!(p.verification.programs_match());
    assert!(!p.verification.verified());
    assert!(p.verification.indexes[0].different.iter().any(|k| k == "DimX"));
    let parsed = Input::read(&file, None).unwrap().cam;
    let first = &parsed.contours[0].faces[0];
    assert_eq!(first.start.radius, 1_000_000.);
    assert!((first.r_min - 1_000_000.).abs() < 1e-8);
    assert_eq!(first.start.v, [0., 0., 1.]);
    assert!((first.start.p[0] - 150.).abs() < 1e-9);
    assert!((first.points[1].y2d + 5.).abs() < 1e-9);
    assert_eq!(parsed.tol_ang, 6.0);
}

#[test]
fn legacy_unit_rules_do_not_convert_drawing_tags_or_scale_supports_twice() {
    let xml = demo::cam_xml()
        .replace(">mm</unita_di_misura>", ">IN</unita_di_misura>")
        .replace("<lunghezza>300", "<lunghezza>325")
        .replace("</sezione>", "<raggiatura1>0.25</raggiatura1></sezione>");
    for (version, height, length, radius, cad_inch) in [
        ("1.8", 635., 300., 0., true),
        ("1.9", 25., 300., 0., true),
        ("2.0", 635., 325., 0., true),
        ("2.1", 635., 325., 0.25, true),
        ("3.0", 635., 325., 0.25, false),
        ("24.1", 635., 325., 0.25, false),
    ] {
        let data = xml.replace(">1.8</versione", &format!(">{version}</versione"));
        let cam = tubecam::from_xml(&data).unwrap();
        assert_eq!(cam.envelope[0], height);
        assert_eq!(cam.length, length * 25.4);
        assert_eq!(cam.corner_r1, radius * 25.4);
        assert_eq!(cam.cad_inch, cad_inch);
    }
    for unit in ["in", "mm", "", "?"] {
        let xml = inch_cam().replace(">mm</unita_di_misura_cad>", &format!(">{unit}</unita_di_misura_cad>"));
        let raw = bpf::test_file(&[("0.1.0.0", xml.as_bytes()), ("1.2.1.1", demo::MACHINE_INI.as_bytes())]);
        let program = review(&raw, None).unwrap();
        assert_eq!(program.main_program.contains("INFO_UNIT,\"mm_in\""), unit != "mm");
    }
}

#[test]
fn only_linear_options_are_converted_in_cam_and_selected_index() {
    let xml=inch_cam().replace("<info_macchina/>",r#"<info_macchina><opzione_cam id="2"><valore>0.5</valore></opzione_cam><opzione_cam id="18"><valore>1</valore></opzione_cam></info_macchina>"#)
        .replace("<facce>",r#"<opzioni_geo><macchina_valida id="1"><opzione_geo id="9"><valore>0.5</valore></opzione_geo><opzione_geo id="10"><valore>1</valore></opzione_geo></macchina_valida></opzioni_geo><facce>"#)
        .replace("</info_faccia>",r#"<opzioni_faccia><macchina_valida id="1"><opzione_faccia id="7"><valore>0.25</valore></opzione_faccia></macchina_valida></opzioni_faccia></info_faccia>"#);
    let cam = tubecam::from_xml(&xml).unwrap();
    assert_eq!(cam.option(2), Some("12.7"));
    assert_eq!(cam.option(18), Some("1"));
    assert_eq!(cam.contours[0].option(9), Some(12.7));
    assert_eq!(cam.contours[0].option(10), Some(1.0));
    assert_eq!(cam.contours[0].faces[0].options, vec![(7, "6.35".into())]);
    let raw = bpf::test_file(&[
        ("0.1.0.0", xml.as_bytes()),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
        ("1.2.1.0", b"<index><Opt_2>1</Opt_2><Opt_18>0</Opt_18></index>"),
    ]);
    let actual = Input::read(&raw, None).unwrap().cam;
    assert_eq!(actual.option(2), Some("25.4"));
    assert_eq!(actual.option(18), Some("0"));
    assert!(tubecam::from_xml(&xml.replace(">0.5</valore>", ">NaN</valore>")).is_err());
}

#[test]
fn ambiguous_and_overflowing_lengths_are_refused() {
    let xml = inch_cam();
    let tag = "<unita_di_misura>in</unita_di_misura>";
    for bad in [
        xml.replace(tag, ""),
        xml.replace(tag, "<unita_di_misura>ft</unita_di_misura>"),
        xml.replace(tag, &tag.repeat(2)),
        xml.replace(tag, "").replace("<info_pezzo>", &format!("{tag}<info_pezzo>")),
        xml.replace("ingombri", "missing"),
        xml.replace(&format!("<dim_x>{}<", 50.0 / 25.4), "<dim_x>1e308<"),
    ] {
        assert!(tubecam::from_xml(&bad).is_err());
    }
}
