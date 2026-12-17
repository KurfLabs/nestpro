use super::*;
use crate::engine::tubebench::{fixture::profiled_angle, review};

#[test]
fn the_saved_border_and_the_cutting_outline_can_have_different_toes() {
    let result = review(&profiled_angle(|_| {}), None).unwrap();
    let p = &result.verification.stock_profile;
    assert_eq!(p.status, "match", "{p:?}");
    assert_eq!((p.mass_centre, p.resting_planes, p.support_positions, p.border_elements), ("stock", 1, 360, 6));
    assert!(result.verification.cases.contains("stock-profile"));
    let s = result.drawing.unwrap().section;
    assert_eq!((s.toe, s.root), (Some(1.), Some(4.)));
    let part = profiled_angle(|p| *p = p.replace(r#"x="0" y="-12" z="-15""#, r#"x="150" y="-11" z="-16""#));
    assert_eq!(review(&part, None).unwrap().verification.stock_profile.mass_centre, "part");
}

#[test]
fn altered_stock_must_not_become_an_editable_copy() {
    let original = review(&profiled_angle(|_| {}), None).unwrap();
    for (a, b) in [
        ("<Thick>3", "<Thick>4"),
        ("Fe", "Ni"),
        ("DimH>80", "DimH>79"),
        ("01.03.00", "01.02.00"),
        ("<Radius1>1", "<Radius1>NaN"),
        (r#"id="172""#, r#"id="173""#),
        (r#"id="1">25.000000"#, r#"id="1">24.990000"#),
        (r#"n="360""#, r#"n="359""#),
        (r#"y="-37""#, r#"y="-36""#),
        (r#"MassCenter x="0""#, r#"MassCenter x="150""#),
        ("<angM>42", "<angM>61"),
        ("<angExtM>55", "<angExtM>54"),
        (r#"<StabPlanes n="1""#, r#"<StabPlanes n="2""#),
        (r#"<plane id="1""#, r#"<plane id="0""#),
        (r#"<plane id="1"><pt1 x="0""#, r#"<plane id="1"><pt1 x="1""#),
        ("<Max>", "<Max>-"),
        ("<Radius>", "<Radius>0</Radius><Radius>"),
    ] {
        let data = profiled_angle(|p| {
            assert!(p.contains(a), "{a}");
            *p = p.replacen(a, b, 1);
        });
        let r = review(&data, None).unwrap();
        assert_eq!(r.main_program, original.main_program);
        assert_eq!(r.verification.stock_profile.status, "unverified", "{a}");
        assert!(r.verification.stock_profile.error.is_some() && r.drawing.is_none(), "{a}");
        assert!(!r.verification.cases.contains("stock-profile"));
    }
}

#[test]
fn round_height_runs_and_the_signed_sweep_are_independent() {
    let cam = TubeCam { section: 1, dim_x: 40., dim_y: 40., wall: 3., envelope: vec![20.; 360], ..Default::default() };
    let profile = r#"<Bounds><Min>20</Min><Max>20</Max><Values n="360"><Val id="1">20</Val></Values></Bounds>"#;
    let bounds = tubecam::parse_xml(profile).unwrap();
    let mut result = Check::default();
    supports(&bounds, &cam, &cam, &mut result).unwrap();
    assert_eq!(result.support_positions, 360);
    let mut wrong = cam.clone();
    wrong.envelope[217] += 0.01;
    assert!(supports(&bounds, &cam, &wrong, &mut result).unwrap_err().contains("217°"));
    for s in [
        profile.replace("id=\"1\"", "id=\"2\""),
        profile.replace("id=\"1\"", "id=\"0\""),
        profile.replace("</Values>", "<Val id=\"361\">20</Val></Values>"),
    ] {
        assert!(supports(&tubecam::parse_xml(&s).unwrap(), &cam, &cam, &mut result).is_err());
    }
    let circle = |id, r| {
        format!(
            r#"<border id="{id}"><arc><norm x="1" y="0" z="0"/><cent x="0" y="0" z="0"/><axis x="0" y="0" z="1"/><rad>{r}</rad><ang>-360</ang></arc></border>"#
        )
    };
    let borders = format!("<profile>{}{}</profile>", circle(1, 20), circle(2, 17));
    assert_eq!(border::compare(&tubecam::parse_xml(&borders).unwrap(), &cam), Ok(2));
    for s in [
        borders.replace("-360", "360"),
        borders.replace(">17<", ">18<"),
        borders.replace("norm x=\"1\"", "norm x=\"-1\""),
    ] {
        assert!(border::compare(&tubecam::parse_xml(&s).unwrap(), &cam).is_err());
    }
}
