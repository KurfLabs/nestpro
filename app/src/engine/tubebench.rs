//! TU39. Generate the LT8 programs and tables from CAM and settings.
//! Compare all expected payloads, including line endings, and retain a
//! separate line-only score for the main program for existing clients.

use std::path::{Path, PathBuf};
use super::{bpf, tubecam};
use crate::formats::mec::latin1;

pub mod coverage;
pub mod design;
mod groups;
pub mod fresh;
mod input;
mod indexes;
mod nesting;
pub(crate) use nesting::ends as endcheck;
mod offsets;
mod outputs;
mod package;
pub mod prepared;
pub mod rebuild;
mod profile;
mod recover;
mod walls;
#[cfg(test)]
mod acceptance;
#[cfg(test)]
pub(crate) mod fixture;
#[cfg(test)]
pub(crate) use rebuild::fixture_record;
#[cfg(test)]
pub(crate) mod units;
pub use coverage::{Inspection, Requirements};
pub use groups::CutChecks;
pub use recover::preparation::Required as RequiredPreparation;
pub use input::{slots, profile_data};
pub use outputs::{Checks, Programs, summary};

/// Folders and files at most, so a wrong folder can't run for ever.
const MAX_FILES: usize = 5000;
/// Edits at most the line comparison looks for before giving up on a part
/// (it then counts the lines that match in place).
const MAX_EDITS: usize = 20_000;

/// One part's score.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PartScore {
    /// The file's name without `.bpf`.
    pub name: String,
    pub verification: Checks,
    /// Lines in the maker's program and in ours (0 when ours wasn't made).
    pub theirs: usize,
    pub ours: usize,
    /// Lines the two programs share in order (their longest common run);
    /// when they differ in more than `MAX_EDITS` lines, only the lines that
    /// match in place (at least that many are shared), and `same_estimated`.
    pub same: usize,
    pub same_estimated: bool,
    /// The first line that differs: its number in the maker's program (from
    /// 1), the maker's line and ours.
    pub first_diff: Option<(usize, String, String)>,
    /// Where the programs differ, first ones first (at most the number
    /// asked for), and how many places in all (`None` when they differ in
    /// more than `MAX_LISTED_EDITS` lines, too many to list).
    pub hunks: Vec<Hunk>,
    pub hunk_count: Option<usize>,
    /// Why our program wasn't made, or why the file couldn't be read.
    pub error: Option<String>,
}

impl PartScore {
    /// Whether our program is the maker's, line for line.
    pub fn exact(&self) -> bool {
        self.theirs > 0 && self.error.is_none() && self.first_diff.is_none() && self.theirs == self.ours
    }
    /// Shared lines over the longer program, 0–100.
    pub fn percent(&self) -> f64 {
        let n = self.theirs.max(self.ours);
        if n == 0 {
            0.0
        } else {
            100.0 * self.same as f64 / n as f64
        }
    }
}

/// One place where the programs differ: the line it starts at in the
/// maker's program and in ours (from 1), the maker's lines there and ours
/// (each at most `HUNK_LINES`; `more` counts the lines left out).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hunk {
    pub line: usize,
    pub our_line: usize,
    pub theirs: Vec<String>,
    pub ours: Vec<String>,
    pub more: usize,
}

/// Lines a side of a hunk lists at most.
pub const HUNK_LINES: usize = 6;
/// Edits at most for which the places that differ are listed (beyond, only
/// the first difference and the count of shared lines are given).
const MAX_LISTED_EDITS: usize = 1500;

/// The lines of a program, without line ends (CR LF or LF).
pub fn program_lines(text: &str) -> Vec<String> {
    let t = text.strip_suffix("\r\n").or_else(|| text.strip_suffix('\n')).unwrap_or(text);
    if t.is_empty() {
        return Vec::new();
    }
    t.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l).to_string()).collect()
}

/// The date and time a program's header gives (`dd/MM/yyyy HH:mm:ss`).
pub fn program_stamp(text: &str) -> Option<String> {
    const KEY: &str = "pSetStr(INFO_DATE_TIME,\"";
    let i = text.find(KEY)? + KEY.len();
    let rest = &text[i..];
    Some(rest[..rest.find('"')?].to_string())
}

#[cfg(test)]
pub fn our_program(bytes: &[u8], stamp: Option<&str>) -> Result<String, String> {
    let input = input::Input::read(bytes,None)?;
    let time = input.reference(7)?.as_deref().and_then(program_stamp);
    crate::lt8::main_program(&input.cam, &input.machine, stamp.or(time.as_deref()).unwrap_or("01/01/2000 00:00:00"))
}

#[cfg(test)]
pub fn review(bytes: &[u8], machine: Option<u32>) -> Result<Programs,String> {
    review_paths(bytes, machine, false)
}

pub fn review_paths(bytes: &[u8], machine: Option<u32>, paths: bool) -> Result<Programs, String> {
    let input = input::Input::read(bytes, machine)?;
    outputs::build(&input, &mut PartScore::default(), 0, crate::lt8::trace::Level::review(paths))
}

/// A missing or broken companion must not erase the main's line score.
pub fn score_file(name: &str, bytes: &[u8], machine: Option<u32>, max_hunks: usize) -> PartScore {
    let mut score = PartScore { name: name.to_string(), ..Default::default() };
    let result = input::Input::read(bytes,machine).and_then(|input|outputs::build(&input,&mut score,max_hunks, crate::lt8::trace::Level::Off));
    match result {
        Ok(programs) => score.verification = programs.verification,
        Err(e) => score.error = Some(e),
    }
    score
}

/// The `.bpf` files in a folder and its sub-folders, sorted by path.
pub fn part_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    files_with_extension(dir, "bpf")
}

fn files_with_extension(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    let mut seen = 0usize;
    while let Some(d) = todo.pop() {
        let rd = std::fs::read_dir(&d).map_err(|e| format!("can't read the folder {}: {e}", d.display()))?;
        for ent in rd {
            let ent = ent.map_err(|e|format!("Cannot read an entry of {}: {e}",d.display()))?;
            seen += 1;
            if seen > MAX_FILES {
                return Err(format!("more than {MAX_FILES} files under {}: name a smaller folder", dir.display()));
            }
            let p = ent.path();
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(e) => return Err(format!("Cannot read the file type of {}: {e}",p.display())),
            };
            if ft.is_dir() {
                todo.push(p);
            } else if ft.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(extension)) {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

fn score_path(path: &Path, name: String, machine: Option<u32>, max_hunks: usize) -> PartScore {
    match std::fs::read(path) {
        Ok(bytes) => score_file(&name, &bytes, machine, max_hunks),
        Err(e) => PartScore { name, error: Some(format!("can't read {}: {e}", path.display())), ..Default::default() },
    }
}

/// Score every part file under a folder (or only the one named `only`,
/// its file name without `.bpf`, any case).
pub fn score_folder(dir: &Path, only: Option<&str>, machine: Option<u32>, max_hunks: usize) -> Result<Vec<PartScore>, String> {
    let mut files = part_files(dir)?;
    if files.is_empty() {
        return Err(format!("no .bpf part files under {}", dir.display()));
    }
    if let Some(n) = only {
        files.retain(|p| p.file_stem().map(|x| x.to_string_lossy().eq_ignore_ascii_case(n.trim())).unwrap_or(false));
        if files.is_empty() {
            return Err(format!("no part file {n}.bpf under {}", dir.display()));
        }
    }
    Ok(files
        .iter()
        .map(|p| {
            let name = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            score_path(p, name, machine, max_hunks)
        })
        .collect())
}

/// How many lines two programs share in order (the longest common
/// subsequence), by the shortest edit script; past `MAX_EDITS` edits, the
/// lines that match in place, marked as an estimate (`true`).
pub fn common_lines(a: &[String], b: &[String]) -> (usize, bool) {
    // Same start and end first: most programs differ in a few places.
    let pre = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let (a2, b2) = (&a[pre..], &b[pre..]);
    let suf = a2.iter().rev().zip(b2.iter().rev()).take_while(|(x, y)| x == y).count();
    let (a3, b3) = (&a2[..a2.len() - suf], &b2[..b2.len() - suf]);
    let (n, m) = (a3.len() as isize, b3.len() as isize);
    if n == 0 || m == 0 {
        return (pre + suf, false);
    }
    match forward(a3, b3, MAX_EDITS, None) {
        Some(d) => (pre + suf + ((n + m - d) / 2) as usize, false),
        None => (pre + suf + a3.iter().zip(b3).filter(|(x, y)| x == y).count(), true),
    }
}

/// The shortest edit script's forward pass: how many lines it adds and
/// removes, or `None` past `max`; into `trace`, if given, the furthest
/// reach on each diagonal before each step.
fn forward(a: &[String], b: &[String], max: usize, mut trace: Option<&mut Vec<Vec<isize>>>) -> Option<isize> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = ((n + m) as usize).min(max) as isize;
    let off = max + 1;
    let mut v = vec![0isize; (2 * max + 3) as usize];
    for d in 0..=max {
        if let Some(t) = trace.as_deref_mut() {
            t.push(v.clone());
        }
        let mut k = -d;
        while k <= d {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) { v[i + 1] } else { v[i - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a[x as usize] == b[y as usize] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                return Some(d);
            }
            k += 2;
        }
    }
    None
}

/// The places two programs differ, by the shortest edit script; `None`
/// when they differ in more than `MAX_LISTED_EDITS` lines.
pub fn hunks(a: &[String], b: &[String]) -> Option<Vec<Hunk>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    // `trace[d]` is the furthest reach on each diagonal before step d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let dmax = forward(a, b, MAX_LISTED_EDITS, Some(&mut trace))?;
    let off = ((n + m) as usize).min(MAX_LISTED_EDITS) as isize + 1;
    // Walk back from the end: (Some(i), None) a line only in theirs,
    // (None, Some(j)) only in ours, (Some, Some) a shared line.
    let mut steps: Vec<(Option<usize>, Option<usize>)> = Vec::new();
    let (mut x, mut y) = (n, m);
    for d in (0..=dmax).rev() {
        let v = &trace[d as usize];
        let k = x - y;
        let i = (k + off) as usize;
        let prev_k = if k == -d || (k != d && v[i - 1] < v[i + 1]) { k + 1 } else { k - 1 };
        let px = v[(prev_k + off) as usize];
        let py = px - prev_k;
        while x > px && y > py {
            steps.push((Some((x - 1) as usize), Some((y - 1) as usize)));
            x -= 1;
            y -= 1;
        }
        if d > 0 {
            if x == px {
                steps.push((None, Some((y - 1) as usize)));
            } else {
                steps.push((Some((x - 1) as usize), None));
            }
        }
        x = px;
        y = py;
    }
    steps.reverse();
    // Neighbouring edits make one place.
    let mut out: Vec<Hunk> = Vec::new();
    let mut open = false;
    let (mut ti, mut oj) = (0usize, 0usize);
    for st in steps {
        match st {
            (Some(_), Some(_)) => {
                open = false;
                ti += 1;
                oj += 1;
            }
            (t, o) => {
                if !open {
                    out.push(Hunk { line: ti + 1, our_line: oj + 1, ..Default::default() });
                    open = true;
                }
                let h = out.last_mut().expect("a place");
                if let Some(i) = t {
                    if h.theirs.len() < HUNK_LINES {
                        h.theirs.push(a[i].clone());
                    } else {
                        h.more += 1;
                    }
                    ti += 1;
                }
                if let Some(j) = o {
                    if h.ours.len() < HUNK_LINES {
                        h.ours.push(b[j].clone());
                    } else {
                        h.more += 1;
                    }
                    oj += 1;
                }
            }
        }
    }
    Some(out)
}

/// A made-up part for tests: a 10 × 10 mm hole in the top of a 50 mm
/// square tube 300 mm long, with a line lead-in from its centre, and a
/// made-up LT8 settings file.
#[cfg(test)]
pub(crate) mod demo {
    fn point(tag: &str, x: f64, y: f64, laser: u8) -> String {
        format!(
            "<{tag}><pt_3d x=\"{x}\" y=\"{y}\" z=\"25\"/><versore x=\"0\" y=\"0\" z=\"1\"/><normale x=\"0\" y=\"0\" z=\"1\"/><ang_vers_norm>0</ang_vers_norm><ang_vers_norm_SR>0</ang_vers_norm_SR><ang_xz>0</ang_xz><ang_yz>0</ang_yz><raggiatura>1000000</raggiatura><pt_2d><a>0</a><y_disass>{y}</y_disass><z>25</z></pt_2d><accensione>{laser}</accensione><spessore>2</spessore></{tag}>"
        )
    }

    fn face(kind: u16, len: f64, pts: &[(f64, f64)]) -> String {
        let mut t = format!(
            "<info_faccia><b3_costante>1</b3_costante><tipo_faccia>{kind}</tipo_faccia><tipo_faccia_tubo>1</tipo_faccia_tubo><raggiatura_min_faccia_tubo>1000000</raggiatura_min_faccia_tubo><raggiatura_max_faccia_tubo>1000000</raggiatura_max_faccia_tubo><raggiatura_pt_medio_faccia_tubo>1000000</raggiatura_pt_medio_faccia_tubo><velocita>3</velocita><sensore_capacitivo>1</sensore_capacitivo><angoli><ang_conico_max>0</ang_conico_max><ang_conico_SR_max>0</ang_conico_SR_max></angoli><dimensioni><l>{len}</l><xmin>145</xmin><xmax>155</xmax></dimensioni>"
        );
        t.push_str(&point("pt_inizio", pts[0].0, pts[0].1, 1));
        t.push_str("<punti>");
        for (k, (x, y)) in pts.iter().enumerate() {
            t.push_str(&point("punto", *x, *y, if k + 1 == pts.len() && kind == 10 { 2 } else { 1 }));
        }
        t.push_str("</punti></info_faccia>");
        t
    }

    pub fn cam_xml() -> String {
        let mut t = String::from("<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?>\r\n<Progetto prj=\"CAM\"><versione_output_xml>1.8</versione_output_xml><unita_di_misura>mm</unita_di_misura><unita_di_misura_cad>mm</unita_di_misura_cad>");
        t.push_str("<info_tubo><materiale>Fe</materiale><sezione><tipo>2</tipo><dim_x>50</dim_x><dim_y>50</dim_y><spessore>2</spessore><raggiatura>3</raggiatura></sezione><ingombri>");
        for i in 0..360 {
            // The support touches the 3 mm corner of a 50 mm square.
            let (s,c)=(i as f64).to_radians().sin_cos();
            let w=22.0*(s.abs()+c.abs())+3.0;
            t.push_str(&format!("<ingombro id=\"{i}\"><w>{w}</w></ingombro>"));
        }
        t.push_str("</ingombri></info_tubo>");
        t.push_str("<info_pezzo><nome>DEMO-001</nome><lunghezza>300</lunghezza><x_min_iso>0</x_min_iso><x_max_iso>300</x_max_iso><tolleranze><toll_lin>10</toll_lin><toll_ang>6</toll_ang><toll_prec>0.02</toll_prec></tolleranze><macchine n=\"1\"><macchina_valida id=\"1\"><famiglia>LT8</famiglia><descrizione>0000000000001</descrizione><versione>V02.01.00</versione><info_macchina/></macchina_valida></macchine></info_pezzo>");
        t.push_str("<geometrie><info_geo><tipogeo>1</tipogeo><velo>3</velo><dimensioni><l>45</l><xmin>145</xmin><xmax>155</xmax><xmingeo>145</xmingeo><xmaxgeo>155</xmaxgeo></dimensioni><angoli><ang_conico_max>0</ang_conico_max><ang_conico_SR_max>0</ang_conico_SR_max></angoli><facce>");
        t.push_str(&face(2, 5.0, &[(150.0, 0.0), (150.0, -5.0)]));
        t.push_str(&face(10, 40.0, &[(150.0, -5.0), (155.0, -5.0), (155.0, 5.0), (145.0, 5.0), (145.0, -5.0), (150.0, -5.0)]));
        t.push_str("</facce></info_geo></geometrie>");
        t.push_str("<rapidi><info_rapido><tipo>0</tipo></info_rapido><info_rapido><tipo>99</tipo></info_rapido></rapidi></Progetto>");
        t
    }

    /// One tab across two faces at the far edge of a square hole.
    pub fn jointed(optional:bool,lead:bool)->String{
        let mut xml=cam_xml();
        let mode=if optional {2}else{1};
        let group=format!(r#"<microgiunzioni n="1"><microgiunzione id="1"><modalita>{mode}</modalita><facce n="2"><faccia id="3"/><faccia id="4"/></facce></microgiunzione></microgiunzioni>"#);
        xml=xml.replace("<facce>",&format!("{group}<facce>"));
        let from=xml.find("</info_faccia><info_faccia>").unwrap()+"</info_faccia>".len();
        let to=xml.find("</facce></info_geo>").unwrap();
        let piece=|kind,len,pts:&[(f64,f64)]|face(kind,len,pts).replacen("<accensione>1","<accensione>0",1);
        let mut edges=piece(10,9.0,&[(150.0,-5.0),(155.0,-5.0),(155.0,-1.0)]);
        edges.push_str(&piece(11,1.0,&[(155.0,-1.0),(155.0,0.0)]));
        edges.push_str(&piece(11,1.0,&[(155.0,0.0),(155.0,1.0)]));
        if lead {edges.push_str(&face(6,1.0,&[(154.0,1.0),(155.0,1.0)]));}
        let finish=[(155.0,1.0),(155.0,5.0),(145.0,5.0),(145.0,-5.0),(150.0,-5.0)];
        let last=if lead {piece(10,29.0,&finish)}else{face(10,29.0,&finish)};
        edges.push_str(&last);
        xml.replace_range(from..to,&edges);
        xml
    }

    /// Two separate holes so the high end can move relative to the low end.
    pub fn two_holes() -> String {
        let xml=cam_xml();
        let hole=xml.split_once("<geometrie>").unwrap().1.split_once("</geometrie>").unwrap().0;
        let near=hole.replace("145","45").replace("150","50").replace("155","55");
        xml.replace("<geometrie>",&format!("<geometrie>{near}"))
            .replace("<info_rapido><tipo>99","<info_rapido><tipo>20</tipo></info_rapido><info_rapido><tipo>99")
    }

    pub const SHIFTED: &str = r#"<geoOffsets><versione>0.0.0.3</versione><bend id="0">
        <geometria id="0"><dX>1</dX><dA>0</dA></geometria>
        <geometria id="1"><dX>4.5</dX><dA>0</dA></geometria>
        <type>0</type><xStart>-1.25</xStart></bend></geoOffsets>"#;

    pub const PART_INDEX: &str = "<index>
        <Unit>mm</Unit><UnitCAD>mm</UnitCAD><Material>Fe</Material><SecType>2</SecType>
        <PartType>0</PartType><Trim1>0</Trim1><Trim2>0</Trim2><DimX>50</DimX><DimY>50</DimY>
        <Thick>2</Thick><Thick2>0</Thick2><Radius>3</Radius><Radius2>0</Radius2><Radius3>0</Radius3>
        <MaxTilt>0</MaxTilt><XMin>0</XMin><XMax>300</XMax><XGeoMin>0</XGeoMin><XGeoMax>0</XGeoMax>
        <DrawLen>300</DrawLen><CutLen>45</CutLen><toll_lin>10</toll_lin><toll_ang>6</toll_ang><toll_prec>0.02</toll_prec>
        <ang_xz_max>0</ang_xz_max><ang_xz_min>0</ang_xz_min><ang_yz_max>0</ang_yz_max><ang_yz_min>0</ang_yz_min>
        <MachineNum>1</MachineNum><GeoNum>1</GeoNum><MoveNum>2</MoveNum><FaceNum>2</FaceNum><PointNum>10</PointNum>
        <TagNum>951</TagNum><PierceNum>1</PierceNum><IntTrimNum>0</IntTrimNum><Inversion>0</Inversion>
        <OriginalMachineNum>1</OriginalMachineNum><MachCode_1>1</MachCode_1><Family_1>LT8</Family_1>
        <Desc_1>0000000000001</Desc_1><Ver_1>V02.01.00</Ver_1>
        <MJointNum>0</MJointNum><MJointOptNum>0</MJointOptNum></index>";

    pub const MACHINE_INDEX: &str = "<index>
        <MachCode>1</MachCode><OriginalMachCode>1</OriginalMachCode><Family>LT8</Family>
        <Desc>0000000000001</Desc><Ver>02.01.00</Ver>
        <parameters>21</parameters><rectParameters>21;22</rectParameters>
        <OffsetApplied>0</OffsetApplied><OffsetX>0</OffsetX><OffsetA>0</OffsetA>
        <SpindleShift>0</SpindleShift><TiltBound>0</TiltBound>
        <ScrpAntMinGeoX>145</ScrpAntMinGeoX><ScrpAntMinShfX>145</ScrpAntMinShfX>
        <dStretchGeosLength>2</dStretchGeosLength><dTrcOffset>0.5</dTrcOffset><bTrcOn>1</bTrcOn>
        <CroppingCutsNumber>0</CroppingCutsNumber><LabelsNumber>0</LabelsNumber><AccuracyGeoNum>0</AccuracyGeoNum></index>";

    pub const MACHINE_INI: &str = "[Parameters]\r\niDecimaliPunti=3\r\niDecimaliVersori=5\r\ndSoglia_A_OUT_5=1\r\n[hardware]\r\nb2D3DValue=1\r\ndDist_testa_lunetta=81\r\ntipoTesta=5\r\ndOffsetSpostLunetta=4\r\niCodiceUgello(0)=10\r\ndLunghUgello(0)=20\r\n";
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(s: &str) -> Vec<String> {
        s.split(' ').map(String::from).collect()
    }

    #[test]
    fn common_lines_counts_the_longest_shared_run() {
        assert_eq!(common_lines(&lines("a b c d"), &lines("a b c d")), (4, false));
        assert_eq!(common_lines(&lines("a b c d"), &lines("a x c d")), (3, false));
        assert_eq!(common_lines(&lines("a b c d e"), &lines("a c e")), (3, false));
        assert_eq!(common_lines(&lines("x y z"), &lines("p q")), (0, false));
        assert_eq!(common_lines(&lines("a b c"), &[]), (0, false));
        assert_eq!(common_lines(&lines("a b x c d"), &lines("a b c y d")), (4, false));
    }

    #[test]
    fn hunks_list_each_place_the_programs_differ() {
        let h = hunks(&lines("a b c d e"), &lines("a x c d e f")).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!((h[0].line, h[0].our_line), (2, 2));
        assert_eq!(h[0].theirs, vec!["b"]);
        assert_eq!(h[0].ours, vec!["x"]);
        assert_eq!((h[1].line, h[1].our_line), (6, 6));
        assert!(h[1].theirs.is_empty());
        assert_eq!(h[1].ours, vec!["f"]);
        assert!(hunks(&lines("a b"), &lines("a b")).unwrap().is_empty());
        let h = hunks(&lines("p q r"), &lines("r")).unwrap();
        assert_eq!(h.len(), 1);
        assert_eq!(h[0].theirs, vec!["p", "q"]);
    }

    #[test]
    fn programs_split_into_lines_and_give_their_stamp() {
        let t = "pInit(1)\r\npSetStr(INFO_DATE_TIME,\"01/02/2026 10:20:30\")\r\nRet\r\n";
        assert_eq!(program_lines(t), vec!["pInit(1)", "pSetStr(INFO_DATE_TIME,\"01/02/2026 10:20:30\")", "Ret"]);
        assert_eq!(program_stamp(t).as_deref(), Some("01/02/2026 10:20:30"));
        assert_eq!(program_stamp("Ret"), None);
        assert!(program_lines("").is_empty());
    }

    /// The bench over a folder of real part files, which never go in the
    /// repository: `NESTPRO_TUBE_BENCH=<folder> cargo test bench_folder --
    /// --ignored --nocapture`; `NESTPRO_TUBE_BENCH_OUT=<folder>` also keeps
    /// our programs there (`<name>.spf`).
    #[test]
    #[ignore = "needs BLM part files: NESTPRO_TUBE_BENCH=<folder>"]
    fn bench_folder() {
        let dir = std::env::var("NESTPRO_TUBE_BENCH").expect("NESTPRO_TUBE_BENCH=<folder of .bpf files>");
        let out = std::env::var("NESTPRO_TUBE_BENCH_OUT").ok();
        let only = std::env::var("NESTPRO_TUBE_BENCH_PART").ok();
        let scores = score_folder(Path::new(&dir), only.as_deref(), None, 3).unwrap();
        let mut exact = 0;
        for s in &scores {
            if s.exact() {
                exact += 1;
            }
            let diff = match (&s.error, &s.first_diff) {
                (Some(e), _) => format!("ERROR {e}"),
                (None, Some((k, a, b))) => format!("line {k}: {a:?} | {b:?}"),
                _ => String::new(),
            };
            println!("{:<28} {:>6} {:>6} {:>6.2}% {}", s.name, s.theirs, s.ours, s.percent(), diff);
            if let Some(o) = &out {
                let p = part_files(Path::new(&dir)).unwrap().into_iter().find(|p| p.file_stem().map(|x| x.to_string_lossy() == s.name).unwrap_or(false)).unwrap();
                if let Ok(t) = our_program(&std::fs::read(p).unwrap(), None) {
                    std::fs::write(Path::new(o).join(format!("{}.spf", s.name)), t.chars().map(|c| c as u32 as u8).collect::<Vec<u8>>()).unwrap();
                }
            }
        }
        let (a, b): (usize, usize) = scores.iter().fold((0, 0), |(x, y), s| (x + s.same, y + s.theirs.max(s.ours)));
        let suite = summary(&scores);
        println!("main {exact}/{}, lines {a}/{b}. All outputs {}/{}, lines {}/{}", scores.len(),
            suite.matching_outputs,suite.expected_outputs,suite.shared_lines,suite.lines);
        for part in &scores {
            assert!(part.verification.verified(), "{}: {:?} {:?}",part.name,part.error,part.verification.outputs);
        }
        assert_eq!(exact,scores.len());
    }
}
