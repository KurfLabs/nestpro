use super::Check;
use crate::engine::tubecam::parse_xml;

fn point(name: &str, x: usize) -> String {
    format!(
        r#"<{name}><pt_3d x="{x}" y="0" z="10"/><versore x="0" y="0" z="1"/><normale x="0" y="0" z="1"/><pt_2d><a>0</a><y_disass>0</y_disass><z>10</z></pt_2d><accensione>1</accensione></{name}>"#
    )
}

fn sequence(reverse: bool, order: [usize; 3]) -> String {
    let name = if reverse { "rapidi_invertiti" } else { "rapidi" };
    let mut xml = String::from("<cam><geometrie>");
    for id in 1..=3 {
        let start = point("pt_inizio", 10 * id);
        let end = point("punto", 10 * id + 1);
        xml += &format!("<info_geo><facce><info_faccia>{start}<punti>{end}</punti></info_faccia></facce></info_geo>");
    }
    xml += &format!(r#"</geometrie><{name} n="4">"#);
    let mut previous = 0;
    for (i, next) in order.into_iter().chain([0]).enumerate() {
        xml += &format!(
            r#"<info_rapido id="{}"><geo_iniziale>{previous}</geo_iniziale><geo_finale>{next}</geo_finale>"#,
            i + 1
        );
        if previous > 0 {
            xml += &point("pt_inizio", previous * 10 + 1);
        }
        if next > 0 {
            xml += &point("pt_fine", next * 10);
        }
        xml += "</info_rapido>";
        previous = next;
    }
    xml + &format!("</{name}></cam>")
}

fn inspect(xml: &str, inch: bool) -> Check {
    Check::inspect(&parse_xml(xml).unwrap(), inch, ["1", "1"])
}

#[test]
fn reverse_travel_follows_the_declared_order_with_an_early_scrap_split() {
    let r = inspect(&sequence(true, [3, 1, 2]), false);
    assert_eq!(r.error, None);
    assert_eq!(r.reverse_order, [3, 1, 2]);
    assert_eq!((r.forward_endpoints, r.reverse_endpoints), (0, 6));
    for (reverse, order) in [(false, [3, 1, 2]), (true, [3, 1, 3]), (true, [3, 0, 2]), (true, [3, 4, 1])] {
        assert!(inspect(&sequence(reverse, order), false).error.is_some());
    }
    let r = inspect("<cam><geometrie/><rapidi><info_rapido/></rapidi></cam>", false);
    assert!(r.error.is_none());
    assert_eq!(r.forward_endpoints, 0);
}

#[test]
fn require_complete_travel_and_scale_positions_without_scaling_turns() {
    let xml = sequence(false, [1, 2, 3]);
    let r = inspect(&xml, false);
    assert!(r.error.is_none());
    assert_eq!((r.forward_endpoints, r.reverse_endpoints), (6, 0));
    let (cuts, travel) = xml.split_once("</geometrie>").unwrap();
    let check = |a: &str, b: &str, inch: bool| {
        assert!(travel.contains(a));
        inspect(&format!("{cuts}</geometrie>{}", travel.replacen(a, b, 1)), inch)
    };
    let end = point("pt_fine", 10);
    let twice = end.repeat(2);
    for (a, b) in [
        (r#"n="4""#, r#"n="3""#),
        (r#"id="2""#, r#"id="4""#),
        (r#"id="2""#, ""),
        ("<geo_iniziale>1", "<geo_iniziale>2"),
        ("<geo_finale>2</geo_finale>", ""),
        ("<geo_finale>1", "<geo_finale>1</geo_finale><geo_finale>1"),
        (&end, ""),
        (&end, &twice),
        (r#"x="10""#, r#"x="20""#),
        ("<z>10", "<z>12"),
        ("<a>0", "<a>1"),
        ("<versore x=\"0\"", "<versore x=\"0.1\""),
        ("<normale x=\"0\"", "<normale x=\"0.1\""),
    ] {
        assert!(check(a, b, false).error.is_some(), "{a}");
    }
    let pos = |inch| check(r#"x="10""#, r#"x="10.00001""#, inch);
    assert!(pos(false).error.is_none());
    assert!(pos(true).error.is_some());
    assert!((pos(true).max_position_error_mm - 0.000254).abs() < 1e-10);
    assert!(check("<a>0", "<a>360", true).error.is_none());
}

#[test]
fn forward_head_flags_follow_the_request_on_each_side_of_the_cut() {
    let mut xml = sequence(false, [1, 2, 3]);
    for (from, to) in [(0, 1), (1, 0), (0, 0)] {
        xml = xml.replacen("<facce>", &format!("<tb_in>{from}</tb_in><tb_out>{to}</tb_out><facce checked=\"1\">"), 1);
    }
    for (i, mode) in [0, 10, 20, 99].into_iter().enumerate() {
        let tag = format!(r#"<info_rapido id="{}">"#, i + 1);
        xml = xml.replace(&tag, &format!("{tag}<tipo>{mode}</tipo>"));
    }
    let r = inspect(&xml, false);
    assert_eq!(r.error, None);
    assert_eq!((r.head_flags, r.requested_transfers), (6, 1));
    for (from, to) in [
        ("<tb_out>1", "<tb_out>0"),
        ("<tb_in>1", "<tb_in>0"),
        ("<tb_in>0", "<tb_in>2"),
        ("<tipo>10", "<tipo>20"),
        ("<tipo>10", "<tipo>9.9"),
        ("<tb_in>1", "<tb_in>1</tb_in><tb_in>1"),
    ] {
        assert!(inspect(&xml.replacen(from, to, 1), false).error.is_some(), "{from}");
    }
    let r = inspect(&xml.replacen("<tb_in>0</tb_in>", "", 1), false);
    assert_eq!(r.error, None);
    assert_eq!(r.head_flags, 5);
}
