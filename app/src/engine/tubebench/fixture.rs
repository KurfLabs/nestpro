//! A made-up angle. Two toe-to-toe trims, one rectangular window in
//! the upright. Build from known coordinates independently of the fit.
use super::{bpf, demo};

const NEST: &str = r#"<nesting version="1.0">
<PartType>4</PartType><DrawLen>300</DrawLen><Length>300</Length>
<XMin>0</XMin><XMax>300</XMax><XCutMin>0</XCutMin><XCutMax>300</XCutMax>
<Reversed>0</Reversed><WeldAngle>0</WeldAngle><OffsetX>0</OffsetX><OffsetA>0</OffsetA>
<Trim1><Type>1</Type><Geo>3</Geo><XMin>0</XMin><XMax>0</XMax></Trim1>
<Trim2><Type>1</Type><Geo>1</Geo><XMin>300</XMin><XMax>300</XMax></Trim2></nesting>"#;

type P = [f64; 3];

fn face(kind: u16, side: bool, points: &[P], last: bool) -> String {
    let len =
        points.windows(2).map(|p| (p[0][0] - p[1][0]).hypot(p[0][1] - p[1][1]).hypot(p[0][2] - p[1][2])).sum::<f64>();
    let lo = points.iter().map(|p| p[0]).fold(f64::INFINITY, f64::min);
    let hi = points.iter().map(|p| p[0]).fold(f64::NEG_INFINITY, f64::max);
    let mut out = format!(
        "<info_faccia><tipo_faccia>{kind}</tipo_faccia><tipo_faccia_tubo>1</tipo_faccia_tubo><velocita>3</velocita><sensore_capacitivo>1</sensore_capacitivo><dimensioni><l>{len}</l><xmin>{lo}</xmin><xmax>{hi}</xmax></dimensioni>"
    );
    let point = |tag: &str, [x, y, z]: P, laser: u8| {
        let (ny, nz, a, u, v) = if side { (-1, 0, 270, z, -y) } else { (0, -1, 180, -y, -z) };
        let reference = if y == -40. && z == -25. { 45 } else { 0 };
        format!(
            r#"<{tag}><pt_3d x="{x}" y="{y}" z="{z}"/><versore x="0" y="{ny}" z="{nz}"/><normale x="0" y="{ny}" z="{nz}"/><ang_vers_norm>0</ang_vers_norm><ang_vers_norm_SR>{reference}</ang_vers_norm_SR><ang_xz>0</ang_xz><ang_yz>0</ang_yz><raggiatura>1000000</raggiatura><pt_2d><a>{a}</a><y_disass>{u}</y_disass><z>{v}</z></pt_2d><accensione>{laser}</accensione><spessore>3</spessore></{tag}>"#
        )
    };
    out.push_str(&point("pt_inizio", points[0], 1));
    out.push_str("<punti>");
    for (i, &p) in points.iter().enumerate() {
        out.push_str(&point(
            "punto",
            p,
            if last && i + 1 == points.len() {
                2
            } else if i == 0 {
                1
            } else {
                0
            },
        ));
    }
    out.push_str("</punti></info_faccia>");
    out
}

fn contour(kind: u16, lo: f64, hi: f64, len: f64, faces: &[String]) -> String {
    format!(
        "<info_geo><tipogeo>{kind}</tipogeo><velo>3</velo><dimensioni><l>{len}</l><xmin>{lo}</xmin><xmax>{hi}</xmax><xmingeo>{lo}</xmingeo><xmaxgeo>{hi}</xmaxgeo></dimensioni><facce>{}</facce></info_geo>",
        faces.concat()
    )
}

pub fn angle(adjust: impl FnOnce(&mut String, &mut String)) -> Vec<u8> {
    let base = demo::cam_xml();
    let mut xml =
        base[..base.find("<info_tubo>").unwrap()].replace(">1.8</versione_output_xml>", ">3.0</versione_output_xml>");
    xml.push_str("<info_tubo><materiale>Fe</materiale><sezione><tipo>9</tipo><dim_x>80</dim_x><dim_y>50</dim_y><spessore>3</spessore><raggiatura>0</raggiatura><raggiatura1>1</raggiatura1><raggiatura2>4</raggiatura2></sezione><ingombri>");
    for i in 0..360 {
        let (s, c) = (i as f64).to_radians().sin_cos();
        let h = (40.0 * s + 25.0 * c).max(-40.0 * s + 25.0 * c).max(40.0 * s - 25.0 * c);
        xml.push_str(&format!("<ingombro id=\"{i}\"><w>{h}</w></ingombro>"));
    }
    xml.push_str("</ingombri></info_tubo>");
    xml.push_str(&base[base.find("<info_pezzo>").unwrap()..base.find("<info_geo>").unwrap()].replace("<tolleranze>","<x_min_geo>0</x_min_geo><x_max_geo>300</x_max_geo><tipo_pezzo>4</tipo_pezzo><tipo_intestatura_dx>1</tipo_intestatura_dx><tipo_intestatura_sx>1</tipo_intestatura_sx><tolleranze>"));
    let a = [300., 40., -25.];
    let b = [300., -40., -25.];
    let c = [300., -40., 25.];
    xml.push_str(&contour(
        4,
        300.,
        300.,
        140.,
        &[
            face(4, false, &[[300., 46., -25.], a], false),
            face(10, false, &[a, b], false),
            face(10, true, &[b, c], true),
            face(24, true, &[c, [300., -40., 29.]], false),
        ],
    ));
    xml.push_str(&contour(
        1,
        200.,
        220.,
        65.,
        &[
            face(2, true, &[[210., -40., 3.], [210., -40., -2.]], false),
            face(
                10,
                true,
                &[
                    [210., -40., -2.],
                    [220., -40., -2.],
                    [220., -40., 8.],
                    [200., -40., 8.],
                    [200., -40., -2.],
                    [210., -40., -2.],
                ],
                true,
            ),
        ],
    ));
    let a = [0., -40., 25.];
    let b = [0., -40., -25.];
    let c = [0., 40., -25.];
    xml.push_str(&contour(
        4,
        0.,
        0.,
        140.,
        &[
            face(4, true, &[[0., -40., 31.], a], false),
            face(10, true, &[a, b], false),
            face(10, false, &[b, c], true),
            face(24, false, &[c, [0., 44., -25.]], false),
        ],
    ));
    xml.push_str("</geometrie><rapidi>");
    for (i, k) in [0, 10, 10, 99].into_iter().enumerate() {
        let sample = if matches!(i, 0 | 2) {
            r#"<funzioni><macchina_valida id="1"><funzione id="5"/></macchina_valida></funzioni>"#
        } else {
            ""
        };
        xml.push_str(&format!("<info_rapido><tipo>{k}</tipo>{sample}</info_rapido>"));
    }
    xml.push_str("</rapidi></Progetto>");
    let mut nesting = NEST.to_string();
    adjust(&mut xml, &mut nesting);
    bpf::test_file(&[
        ("0.1.0.0", xml.as_bytes()),
        ("0.3.0.0", nesting.as_bytes()),
        ("1.2.0.0", b"<index><MachCode>1</MachCode><Family>LT8</Family><Ver>02.01.00</Ver></index>"),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
    ])
}

/// TU66. A longitudinal step on the upright, independent of the
/// drawing generator. The return starts over the root and ends on
/// the flat. The 45-degree diagonal changes X by 4 mm.
pub fn coped_angle(adjust: impl FnOnce(&mut String, &mut String)) -> Vec<u8> {
    angle(|xml, nest| {
        let g = contour(
            4,
            0.,
            30.,
            164. + 4. * 2.0f64.sqrt(),
            &[
                face(4, true, &[[30., -40., 31.], [30., -40., 25.]], false),
                face(10, true, &[[30., -40., 25.], [30., -40., -25.]], false),
                face(10, false, &[[30., -40., -25.], [30., -34., -25.]], false),
                face(10, false, &[[30., -34., -25.], [4., -34., -25.]], false),
                face(10, false, &[[4., -34., -25.], [0., -30., -25.], [0., 40., -25.]], true),
                face(24, false, &[[0., 40., -25.], [0., 44., -25.]], false),
            ],
        );
        let first = xml.rfind("<info_geo>").unwrap();
        let last = xml.find("</geometrie>").unwrap();
        xml.replace_range(first..last, &g);
        *xml = xml.replace("tipo_intestatura_sx>1", "tipo_intestatura_sx>2");
        let first = nest.find("<Trim1>").unwrap();
        let last = nest.find("<Trim2>").unwrap();
        nest.replace_range(
            first..last,
            r#"<Trim1><Type>2</Type><Geo>3</Geo><XMin>0</XMin><XMax>30</XMax>
            <Values n="360"><Val id="53" Ang="0">30</Val><Val id="127" Ang="0">4</Val>
             <Val id="128" Ang="0">3</Val><Val id="129" Ang="0">2</Val>
             <Val id="130" Ang="0">1</Val><Val id="131" Ang="0">0</Val></Values></Trim1>"#,
        );
        adjust(xml, nest);
    })
}

/// TU67. Hand-drawn borders. The profile uses square returns, with
/// rounded toes still present in the CAM and the measured heights.
pub fn profiled_angle(adjust: impl FnOnce(&mut String)) -> Vec<u8> {
    let mut heights = String::new();
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let raw = angle(|xml, _| {
        let mut values = String::new();
        for i in 0..360 {
            let (s, c) = (i as f64).to_radians().sin_cos();
            // Extreme corners of the two legs and the two 1 mm toe arcs.
            let mut h = (40. * s + 25. * c).max(-40. * s + 25. * c).max(40. * s - 25. * c);
            if s < 0. && c < 0. {
                h = h.max(38. * s - 24. * c + 1.).max(-39. * s + 23. * c + 1.);
            }
            low = low.min(h);
            high = high.max(h);
            heights.push_str(&format!(r#"<Val id="{}">{h:.6}</Val>"#, i + 1));
            values.push_str(&format!(r#"<ingombro id="{i}"><w>{h}</w></ingombro>"#));
        }
        let start = xml.find("<ingombri>").unwrap() + "<ingombri>".len();
        let end = xml.find("</ingombri>").unwrap();
        xml.replace_range(start..end, &values);
        *xml = xml
            .replace(
                "</sezione>",
                r#"<baricentro x="0" y="-12" z="-15"/>
        <piani_equilibrio n="1"><piano_equilibrio id="1">
        <p_ini x="0" y="-40" z="-25"/><p_fin x="0" y="40" z="-25"/>
        <angolo>0</angolo><angolo_loc_pos>61</angolo_loc_pos><angolo_loc_neg>42</angolo_loc_neg>
        <angolo_glob_pos>75</angolo_glob_pos><angolo_glob_neg>55</angolo_glob_neg>
        </piano_equilibrio></piani_equilibrio></sezione>"#,
            )
            .replace("<info_pezzo>", r#"<info_pezzo><baricentro x="150" y="-11" z="-16"/>"#);
    });
    let mut profile = format!(
        r#"<profile version="01.03.00">
        <SecType>9</SecType><Material>Fe</Material><Thick>3</Thick><DimH>80</DimH><DimV>50</DimV>
        <Radius>0</Radius><Radius1>1</Radius1>
        <Bounds><Min>{low:.6}</Min><Max>{high:.6}</Max><Values n="360">{heights}</Values></Bounds>
        <border id="1">"#
    );
    for (a, b, c, d) in [
        (-40, 25, -40, -25),
        (-40, -25, 40, -25),
        (40, -25, 40, -22),
        (-37, -22, 40, -22),
        (-37, 25, -37, -22),
        (-40, 25, -37, 25),
    ] {
        profile.push_str(&format!(r#"<line><pt1 x="0" y="{a}" z="{b}"/><pt2 x="0" y="{c}" z="{d}"/></line>"#));
    }
    profile.push_str(r#"</border><border id="2"/><MassCenter x="0" y="-12" z="-15"/>
        <StabPlanes n="1"><plane id="1"><pt1 x="0" y="-40" z="-25"/><pt2 x="0" y="40" z="-25"/>
        <ang>0</ang><angP>61</angP><angM>42</angM><angExtP>75</angExtP><angExtM>55</angExtM></plane></StabPlanes></profile>"#);
    adjust(&mut profile);
    let mut blocks: Vec<_> = bpf::entries(&raw)
        .unwrap()
        .into_iter()
        .map(|e| {
            let data = bpf::block(&raw, &e.id).unwrap();
            (e.id, data)
        })
        .collect();
    blocks.push(("0.2.100.0".into(), profile.into_bytes()));
    bpf::test_file(&blocks.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect::<Vec<_>>())
}

/// A complete toy package for exercising the directory and negative
/// tests. This round trip is never counted as independent reference data.
pub fn compact(adjust: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    with_outputs(profiled_angle(|_| {}), adjust)
}

/// A synthetic versioned target so tests can check the same file
/// independently before and after loading a drawing.
pub fn target_angle(ini: &str) -> Vec<u8> {
    let base = profiled_angle(|_| {});
    let mut items = bpf::entries(&base)
        .unwrap()
        .into_iter()
        .map(|e| {
            let text = super::latin1(&bpf::block(&base, &e.id).unwrap());
            (e.id, text)
        })
        .collect::<Vec<_>>();
    items.iter_mut().find(|x| x.0 == "1.2.1.1").unwrap().1 = ini.into();
    with_outputs(bpf::test_compact(&items), |_| {})
}

pub fn with_outputs(base: Vec<u8>, adjust: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    with_table(base, r#"<geoOffsets><versione>0.0.0.3</versione><bend id="0"/></geoOffsets>"#, adjust)
}

/// A made-up pair of square cuts, with an independent shared-cut
/// record at each end. Keep the raw version for one-field mutations.
pub fn square_ends(adjust: impl FnOnce(&mut Vec<(String, String)>), packed: bool) -> Vec<u8> {
    let base = profiled_angle(|_| {});
    let items=bpf::entries(&base).unwrap().into_iter().map(|e|{
        let id=e.id;
        let mut value=super::latin1(&bpf::block(&base,&id).unwrap());
        let text=&mut value;
            match id.as_str(){
                "0.1.0.0"=>{
                    let group=|side:&str,code:&str|format!("<irc_{side}><irc_flag>1</irc_flag><irc_codice>{code}</irc_codice><irc_angolo>-1</irc_angolo><irc_guadagno>0</irc_guadagno></irc_{side}>");
                    *text=text.replace("</info_pezzo>",&format!("{}{}</info_pezzo>",group("dx","DEMO-A"),group("sx","DEMO-B")));
                }
                "0.3.0.0"=>{
                    let trim=|id:&str,code:&str|format!("<Trim{id}><CommonCut><Code>{code}</Code><Ang>359</Ang><Gain>0</Gain><OffN>0</OffN><OffX>0</OffX></CommonCut>");
                    *text=text.replace("<Trim1>",&trim("1","DEMO-B"))
                        .replace("<Trim2>",&trim("2","DEMO-A"))
                        .replace("</nesting>","<AngIn>180</AngIn><AngOut>180</AngOut></nesting>");
                }
                _=>{}
        }
        (id,value)
    }).collect::<Vec<_>>();
    let data = bpf::test_file(&items.iter().map(|(id, text)| (id.as_str(), text.as_bytes())).collect::<Vec<_>>());
    let bytes = with_outputs(data, |items| {
        for (id, text) in items.iter_mut() {
            match id.as_str() {
                "0.2.0.0" => *text = text.replace("</index>", "<SourceFile>DEMO</SourceFile></index>"),
                "1.2.0.0" => *text = text.replace("</index>", "<P.P.Comments>DEMO</P.P.Comments></index>"),
                _ => {}
            }
        }
        adjust(items);
    });
    if packed {
        return super::rebuild::pack_fixture(&bytes);
    }
    let v = bpf::entries(&bytes)
        .unwrap()
        .into_iter()
        .map(|e| {
            let data = bpf::block(&bytes, &e.id).unwrap();
            (e.id, data)
        })
        .collect::<Vec<_>>();
    bpf::test_file(&v.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect::<Vec<_>>())
}

// TU349. A window moves although both ends and the net values stay put.
pub fn shifted_window() -> Vec<u8> {
    let base = angle(|drawing, _| {
        for (end, id) in [(2, 1), (1, 2)] {
            *drawing=drawing.replacen("<tipogeo>4</tipogeo><velo>",
                &format!("<tipogeo>4</tipogeo><rifilo><tipo_rifilo>{end}</tipo_rifilo><id_rifilo>{id}</id_rifilo><n_geo_mancanti>0</n_geo_mancanti></rifilo><velo>"),1);
        }
    });
    with_table(
        base,
        r#"<geoOffsets><versione>0.0.0.3</versione><bend id="0">
      <geometria id="0"><trim>2</trim><dX>2</dX><dA>0</dA></geometria>
      <geometria id="1"><trim>0</trim><dX>5.5</dX><dA>15</dA></geometria>
      <geometria id="2"><trim>1</trim><dX>2</dX><dA>0</dA></geometria>
      <type>0</type><xStart>-1.25</xStart>
    </bend></geoOffsets>"#,
        |_| {},
    )
}

/// The segment origin is independent of the end face and part limits.
pub fn initial_table(origin: &str, change: impl FnOnce(&mut String)) -> Vec<u8> {
    let base = angle(|drawing, _| {
        *drawing=drawing.replace("<info_pezzo>",&format!("<info_pezzo><tratti_tubo n=\"1\"><tratto_tubo id=\"0\" tipo=\"0\" x_inizio=\"{origin}\"/></tratti_tubo>"));
        for (end, id) in [(2, 1), (1, 2)] {
            *drawing=drawing.replacen("<tipogeo>4</tipogeo><velo>",&format!("<tipogeo>4</tipogeo><rifilo><tipo_rifilo>{end}</tipo_rifilo><id_rifilo>{id}</id_rifilo><n_geo_mancanti>0</n_geo_mancanti></rifilo><velo>"),1);
        }
    });
    let mut xml = String::from(
        "<?xml version=\"1.0\"?>\r\n<!--DEMO-->\r\n<geoOffsets>\r\n  <versione>0.0.0.3</versione>\r\n  <bend id=\"0\">\r\n",
    );
    for (id, role) in [2, 0, 1].into_iter().enumerate() {
        xml.push_str(&format!("    <geometria id=\"{id}\">\r\n      <trim>{role}</trim>\r\n      <dA>0</dA>\r\n      <dX>0</dX>\r\n    </geometria>\r\n"));
    }
    xml.push_str("    <type>0</type>\r\n    <xStart>-1.25</xStart>\r\n  </bend>\r\n</geoOffsets>");
    change(&mut xml);
    with_table(base, &xml, |_| {})
}

fn with_table(base: Vec<u8>, table: &str, adjust: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    use super::{indexes, input::Input, latin1, review};
    let mut items: Vec<_> = bpf::entries(&base)
        .unwrap()
        .into_iter()
        .map(|e| {
            let text = latin1(&bpf::block(&base, &e.id).unwrap());
            (e.id, text)
        })
        .collect();
    for (id, s) in [("0.4.0.0", table), ("0.6.0.0", " "), ("1.6.0.0", " \r\n"), ("1.2.1.2", "<index/>")] {
        items.push((id.into(), s.into()))
    }
    let b = bpf::test_compact(&items);
    let input = Input::read(&b, None).unwrap();
    let r = review(&b, None).unwrap();
    let fields = indexes::mock_indexes(&input, r.verification.calculated.as_ref().unwrap());
    items.retain(|(k, _)| k != "1.2.0.0" && k != "1.2.1.2");
    for (id, text) in ["0.2.0.0", "1.2.0.0", "1.2.1.2"].into_iter().zip(fields) {
        items.push((id.into(), text));
    }
    for i in 0..5 {
        if let Some(text) = r.text(i) {
            items.push((format!("1.{}.0.0", 7 + i), text.to_string()));
        }
    }
    adjust(&mut items);
    bpf::test_compact(&items)
}

/// One round end with a small radial discrepancy. No output payload is
/// used to prove a match. The saved angles and nesting limits follow
/// directly from the drawing equation.
pub fn round_with_offset(offset: f64) -> Vec<u8> {
    round_sample(offset, None, None)
}

pub fn round_join(gap: f64) -> Vec<u8> {
    round_sample(0., Some(gap), None)
}

pub fn round_join_gauge(gauge: f64) -> Vec<u8> {
    round_sample(0., Some(0.012), Some(gauge))
}

fn round_sample(offset: f64, gap: Option<f64>, gauge: Option<f64>) -> Vec<u8> {
    let base = demo::cam_xml();
    let mut xml =
        base[..base.find("<info_tubo>").unwrap()].replace(">1.8</versione_output_xml>", ">3.0</versione_output_xml>");
    xml.push_str("<info_tubo><materiale>Fe</materiale><sezione><tipo>1</tipo><dim_x>50</dim_x><dim_y>50</dim_y><spessore>2</spessore><raggiatura>0</raggiatura></sezione><ingombri>");
    for i in 0..360 {
        xml.push_str(&format!(r#"<ingombro id="{i}"><w>25</w></ingombro>"#));
    }
    xml.push_str("</ingombri></info_tubo>");
    xml.push_str(&base[base.find("<info_pezzo>").unwrap()..base.find("<info_geo>").unwrap()].replace("<tolleranze>","<x_min_geo>0</x_min_geo><x_max_geo>300</x_max_geo><tipo_pezzo>2</tipo_pezzo><tipo_intestatura_dx>2</tipo_intestatura_dx><tipo_intestatura_sx>1</tipo_intestatura_sx><tolleranze>"));
    let depth = |a: f64| 296. + 4. * a.to_radians().cos();
    for start in [true, false] {
        let (lo, hi) = if start { (292., 300.) } else { (0., 0.) };
        let mut f = format!(
            "<info_faccia><tipo_faccia>10</tipo_faccia><tipo_faccia_tubo>0</tipo_faccia_tubo><velocita>3</velocita><sensore_capacitivo>1</sensore_capacitivo><dimensioni><l>157.08</l><xmin>{lo}</xmin><xmax>{hi}</xmax></dimensioni>"
        );
        let point = |tag: &str, i: usize| {
            let a = if i == 361 {
                90. + (gap.unwrap() / 25.).to_degrees()
            } else if start {
                i as f64
            } else {
                -(i as f64)
            };
            let x = if i == 361 {
                296.
            } else if start {
                depth(a)
            } else {
                0.
            };
            let (ny, nz) = a.to_radians().sin_cos();
            let r = if start && i == 45 { 25. + offset } else { 25. };
            let (y, z) = (r * ny, r * nz);
            let laser = match i {
                0 => 1,
                360 => 2,
                _ => 0,
            };
            format!(
                r#"<{tag}><pt_3d x="{x}" y="{y}" z="{z}"/><versore x="0" y="{ny}" z="{nz}"/><normale x="0" y="{ny}" z="{nz}"/><ang_vers_norm>0</ang_vers_norm><ang_vers_norm_SR>0</ang_vers_norm_SR><ang_xz>0</ang_xz><ang_yz>0</ang_yz><raggiatura>25</raggiatura><pt_2d><a>{a}</a><y_disass>0</y_disass><z>{r}</z></pt_2d><accensione>{laser}</accensione><spessore>2</spessore></{tag}>"#
            )
        };
        if gap.is_some() && start {
            // TU860. Two faces meet at the 90° station. The first
            // has an independently measured endpoint before joining.
            let spans = if gauge.is_some() { vec![(0, 60), (60, 90), (90, 360)] } else { vec![(0, 90), (90, 360)] };
            let faces = spans
                .into_iter()
                .map(|(begin, stop)| {
                    let mut face =
                        f.replace("<l>157.08</l>", &format!("<l>{}</l>", 157.08 * (stop - begin) as f64 / 360.));
                    face.push_str(&point("pt_inizio", begin));
                    face.push_str("<punti>");
                    for i in begin..=stop {
                        face.push_str(&point("punto", if i == 90 && stop == 90 { 361 } else { i }));
                    }
                    face.push_str("</punti></info_faccia>");
                    if let Some(w) = gauge.filter(|_| begin == 60) {
                        face = face.replace("<spessore>2</spessore>", &format!("<spessore>{w}</spessore>"));
                    }
                    face
                })
                .collect::<Vec<_>>();
            xml.push_str(&contour(2, lo, hi, 157.08, &faces));
        } else {
            f.push_str(&point("pt_inizio", 0));
            f.push_str("<punti>");
            for i in 0..=360 {
                f.push_str(&point("punto", i));
            }
            f.push_str("</punti></info_faccia>");
            xml.push_str(&contour(2, lo, hi, 157.08, &[f]));
        }
    }
    xml.push_str("</geometrie><rapidi><info_rapido><tipo>0</tipo></info_rapido><info_rapido><tipo>10</tipo></info_rapido><info_rapido><tipo>99</tipo></info_rapido></rapidi></Progetto>");
    let mut nesting =
        NEST[..NEST.find("<Trim2>").unwrap()].replace("PartType>4", "PartType>2").replace("<Geo>3", "<Geo>2");
    nesting.push_str(r#"<Trim2><Type>2</Type><Geo>1</Geo><XMin>292</XMin><XMax>300</XMax><Values n="360">"#);
    for i in 0..360 {
        nesting.push_str(&format!(r#"<Val id="{}" Ang="0">{}</Val>"#, i + 1, depth(i as f64)));
    }
    nesting.push_str("</Values></Trim2></nesting>");
    bpf::test_file(&[
        ("0.1.0.0", xml.as_bytes()),
        ("0.3.0.0", nesting.as_bytes()),
        ("1.2.0.0", b"<index><MachCode>1</MachCode><Family>LT8</Family><Ver>02.01.00</Ver></index>"),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
    ])
}

/// TU750. A whole synthetic file with independently moved end starts.
/// Reopen using the public import path, including the two step fits.
pub fn round_shoulders() -> Vec<u8> {
    demo_cut(&crate::engine::tubelt8::shoulders::tests::demo().1)
}

pub fn lead_midpoint() -> Vec<u8> {
    demo_cut(&crate::engine::tubelt8::measured_halfway_example())
}

pub fn round_chord() -> Vec<u8> {
    demo_cut(&crate::engine::tubelt8::round_chord_example())
}

pub fn sharp_chamfer() -> Vec<u8> {
    demo_cut(&crate::engine::tubelt8::chamfered_angle())
}

pub fn demo_cut(cam: &crate::engine::tubecam::TubeCam) -> Vec<u8> {
    let body = bpf::repack::draft::encode(cam).unwrap();
    let ends = super::endcheck::Report::estimate(cam).encode().unwrap();
    let xml = bpf::unpack_xml(&body.bytes).unwrap();
    let nesting = bpf::unpack_xml(&ends.bytes).unwrap();
    let bytes = bpf::test_file(&[
        ("0.1.0.0", &xml),
        ("0.3.0.0", &nesting),
        ("1.2.0.0", b"<index><MachCode>1</MachCode><Family>LT8</Family><Ver>02.01.00</Ver></index>"),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
    ]);
    with_outputs(bytes, |_| {})
}

/// TU676. Entry on a short side. The last corner separates the two
/// closing stations. Give the first and last join independent readings.
pub fn narrow_window(first: f64, last: f64) -> Vec<u8> {
    angle(|xml, _| {
        let q = |x, z| [x, -40., z];
        let start = q(192., 3.);
        let p = q(192., 4.5);
        let b = q(228., 4.5);
        let c = q(228., 1.5 + last);
        let stop = q(195.5, 1.5 + last);
        let d = q(192., 1.5 + last);
        let e = q(192., 2.);
        let faces = [
            face(2, true, &[q(194., 3.), start], false),
            face(10, true, &[start, p], false),
            face(10, true, &[q(192. + first, 4.5), b], false),
            face(10, true, &[b, c], false),
            face(10, true, &[c, stop], false),
            face(10, true, &[stop, d], false),
            face(10, true, &[q(192., 1.5), e], false),
            face(10, true, &[e, start], true),
        ];
        let i = xml.find("<info_geo><tipogeo>1</tipogeo>").unwrap();
        let j = i + xml[i..].find("</info_geo>").unwrap() + "</info_geo>".len();
        xml.replace_range(i..j, &contour(1, 192., 228., 80., &faces));
    })
}

/// TU670. A closed stroke crossing the top of a round tube. The start
/// is halfway along a chord. Point 3 stands slightly proud of the skin.
pub fn wrapped_mark(delta: f64) -> Vec<u8> {
    mark_gauge(delta,false,false)
}

pub fn mark_gauge(delta: f64, half: bool, damaged: bool) -> Vec<u8> {
    let base = round_with_offset(0.);
    let read = |key: &str| String::from_utf8(bpf::block(&base, key).unwrap()).unwrap();
    let r = 25_f64;
    let y = 0.25;
    let z = (r * r - y * y).sqrt();
    let k = (r + delta) / r;
    let vertices = [[200., 0., z], [200., y, z], [197., k * y, k * z], [197., -y, z], [200., -y, z], [200., 0., z]];
    let point = |tag: &str, i: usize| {
        let [x, y, z] = vertices[i];
        let radius = y.hypot(z);
        let (ny, nz) = (y / radius, z / radius);
        let a = y.atan2(z).to_degrees().rem_euclid(360.);
        let laser = match i {
            0 => 1,
            5 => 2,
            _ => 0,
        };
        format!(
            r#"<{tag}><pt_3d x="{x}" y="{y}" z="{z}"/><versore x="0" y="{ny}" z="{nz}"/><normale x="0" y="{ny}" z="{nz}"/><ang_vers_norm>0</ang_vers_norm><ang_vers_norm_SR>0</ang_vers_norm_SR><ang_xz>0</ang_xz><ang_yz>0</ang_yz><raggiatura>25</raggiatura><pt_2d><a>{a}</a><y_disass>0</y_disass><z>{radius}</z></pt_2d><accensione>{laser}</accensione><spessore>{}</spessore></{tag}>"#,
            if half && !(damaged && i == 2) { radius/r } else { 2. }
        )
    };
    let spans=[(0,1),(1,4),(4,5)].map(|(a,b)|{
        let v=&vertices[a..=b];
        let len=v.windows(2).map(|q|q[0].iter().zip(q[1]).map(|(x,y)|(x-y).powi(2)).sum::<f64>().sqrt()).sum::<f64>();
        let lo=v.iter().map(|x|x[0]).fold(300., f64::min);
        let begin=point("pt_inizio",a);
        let contacts=(a..=b).map(|i|point("punto",i)).collect::<String>();
        format!("<info_faccia><tipo_faccia>10</tipo_faccia><tipo_faccia_tubo>0</tipo_faccia_tubo><velocita>3</velocita><sensore_capacitivo>1</sensore_capacitivo><dimensioni><l>{len}</l><xmin>{lo}</xmin><xmax>200</xmax></dimensioni>{begin}<punti>{contacts}</punti></info_faccia>")
    });
    let mark = contour(5, 197., 200., 7., &spans);
    let xml = read("0.1.0.0")
        .replacen("</info_geo>", &format!("</info_geo>{mark}"), 1)
        .replace("<info_rapido><tipo>99", "<info_rapido><tipo>10</tipo></info_rapido><info_rapido><tipo>99");
    let nesting = read("0.3.0.0").replace("<Geo>2", "<Geo>3");
    let bytes = bpf::test_file(&[
        ("0.1.0.0", xml.as_bytes()),
        ("0.3.0.0", nesting.as_bytes()),
        ("1.2.0.0", read("1.2.0.0").as_bytes()),
        ("1.2.1.1", demo::MACHINE_INI.as_bytes()),
    ]);
    with_outputs(bytes, |_| {})
}

/// TU180. A hand-dimensioned hole with two independent boundaries at
/// closure. Use a different sample spacing from the native outline.
pub fn finishing_angle(along: bool, begin: f64, last: f64) -> Vec<u8> {
    finishing_angle_at(along, 0., &[begin, last], true)
}

pub fn finishing_angle_at(along: bool, entry: f64, stops: &[f64], keep_zero: bool) -> Vec<u8> {
    use std::f64::consts::{FRAC_PI_2, PI, TAU};
    angle(|xml, _| {
        let r = 10.;
        let at = |a: f64| [210. - r * a.cos(), -40., 3. + r * a.sin()];
        let mut faces = vec![face(2, true, &[[205., -40., 3.], at(entry)], false)];
        let mut angles = if along { vec![PI] } else { vec![FRAC_PI_2, 3. * FRAC_PI_2] };
        let end = TAU + entry;
        angles.extend(stops.iter().map(|d| end - d / r));
        angles.push(end);
        let mut a = entry;
        for b in angles {
            let mut pts = vec![at(a)];
            let first = if keep_zero { 0 } else { 1 };
            pts.extend((first..96).map(|i| i as f64 * TAU / 96.).filter(|&v| v > a + 1e-8 && v < b - 1e-8).map(at));
            pts.push(at(b));
            faces.push(face(10, true, &pts, b == end));
            a = b;
        }
        let start = xml.find("<info_geo><tipogeo>1</tipogeo>").unwrap();
        let end = start + xml[start..].find("</info_geo>").unwrap() + "</info_geo>".len();
        xml.replace_range(start..end, &contour(1, 200., 220., TAU * r + 5., &faces));
    })
}

/// Rebuild the compact test package from an explicitly edited source.
fn edited_angle(
    edit: impl FnOnce(&mut String, &mut String),
    adjust: impl FnOnce(&mut Vec<(String, String)>),
) -> Vec<u8> {
    let base = profiled_angle(|_| {});
    let mut xml = super::latin1(&bpf::block(&base, "0.1.0.0").unwrap());
    let mut nest = super::latin1(&bpf::block(&base, "0.3.0.0").unwrap());
    edit(&mut xml, &mut nest);
    let mut items = Vec::new();
    for entry in bpf::entries(&base).unwrap() {
        let bytes = match entry.id.as_str() {
            "0.1.0.0" => xml.as_bytes().to_vec(),
            "0.3.0.0" => nest.as_bytes().to_vec(),
            _ => bpf::block(&base, &entry.id).unwrap(),
        };
        items.push((entry.id, bytes));
    }
    with_outputs(bpf::test_file(&items.iter().map(|(k, v)| (k.as_str(), v.as_slice())).collect::<Vec<_>>()), adjust)
}

/// TU239. One 300 mm angle, an intermediate separation at X=100
/// and a final one at X=0. Keep the front trim and the window.
pub fn cropped_angle(adjust: impl FnOnce(&mut Vec<(String, String)>)) -> Vec<u8> {
    edited_angle(
        |xml, nest| {
            let start = xml.rfind("<info_geo>").unwrap();
            let a = [100., -40., 25.];
            let b = [100., -40., -25.];
            let c = [100., 40., -25.];
            let extra = contour(
                4,
                100.,
                100.,
                140.,
                &[
                    face(4, true, &[[100., -40., 31.], a], false),
                    face(10, true, &[a, b], false),
                    face(10, false, &[b, c], true),
                    face(24, false, &[c, [100., 44., -25.]], false),
                ],
            );
            let extra=extra.replace("<facce>",r#"<opzioni_geo><macchina_valida id="1"><opzione_geo id="23"><valore>True</valore></opzione_geo></macchina_valida></opzioni_geo><facce>"#);
            xml.insert_str(start, &extra);
            let last = xml.rfind("<info_rapido><tipo>10</tipo>").unwrap();
            let next = xml[last..].find("</info_rapido>").unwrap() + last + "</info_rapido>".len();
            let approach = xml[last..next].replace("<tipo>10", "<tipo>20");
            xml.insert_str(next, &approach);
            *nest = nest.replace("<Geo>3</Geo>", "<Geo>4</Geo>");
        },
        adjust,
    )
}

/// TU242. Only the hole has CAM compensation. Its supplied coordinates
/// are the same as on the original test, so a second offset is visible.
pub fn compensated_angle() -> Vec<u8> {
    edited_angle(
        |xml, _| {
            let k = xml.find("<tipogeo>1</tipogeo>").unwrap();
            xml.insert_str(
                k,
                concat!(
                    "<richiesto_offset_da_cam>1</richiesto_offset_da_cam><offset_da_cam>1</offset_da_cam>",
                    r#"<opzioni_geo><macchina_valida id="1"><opzione_geo id="10"><valore>2</valore></opzione_geo>"#,
                    r#"<opzione_geo id="15"><valore>1</valore></opzione_geo></macchina_valida></opzioni_geo>"#
                ),
            );
        },
        |_| {},
    )
}
