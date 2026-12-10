//! The LT8 post bench (TUB-14): score the programs our LT8 post writes
//! against the ones the maker's post wrote, part by part, from BLM part
//! files (`.bpf`) that hold all three: the part's cut paths as the tube CAD
//! handed them over (block 0.1.0.0), the machine's settings file the post
//! read (1.2.1.1) and the main program it wrote (1.7.0.0).
//!
//! The date and time in a program's header is taken from the maker's
//! program, so a part scores 100% only when every other line is the same.

use std::path::{Path, PathBuf};

use super::bpf;
use super::tubecam;

/// The block with the machine's settings file the post read.
pub const MACHINE_BLOCK: &str = "1.2.1.1";
/// The block with the main program the maker's post wrote.
pub const PROGRAM_BLOCK: &str = "1.7.0.0";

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
        self.error.is_none() && self.first_diff.is_none() && self.theirs == self.ours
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

/// Text of a program or settings block: one byte a character (the post
/// writes ISO-8859-1).
pub fn latin1(data: &[u8]) -> String {
    data.iter().map(|&b| b as char).collect()
}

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

/// Our LT8 program for a part file, with the date and time `stamp` (the
/// maker's program's own when `None` and the file holds one).
pub fn our_program(bytes: &[u8], stamp: Option<&str>) -> Result<String, String> {
    let cam = tubecam::from_xml(&bpf::cam_xml(bytes)?)?;
    let ini = bpf::block(bytes, MACHINE_BLOCK).map_err(|e| format!("{e}: the part file has no machine settings; open and save it once in the tube CAD for the LT8"))?;
    let machine = crate::lt8::Machine::from_ini(&latin1(&ini));
    let theirs = bpf::block(bytes, PROGRAM_BLOCK).ok().map(|d| latin1(&d));
    let stamp = match stamp {
        Some(s) => s.to_string(),
        None => theirs.as_deref().and_then(program_stamp).unwrap_or_else(|| "01/01/2000 00:00:00".into()),
    };
    crate::lt8::main_program(&cam, &machine, &stamp)
}

/// Score one part file, listing at most `max_hunks` places that differ.
pub fn score_file(name: &str, bytes: &[u8], max_hunks: usize) -> PartScore {
    let mut s = PartScore { name: name.to_string(), ..Default::default() };
    let theirs = match bpf::block(bytes, PROGRAM_BLOCK) {
        Ok(d) => latin1(&d),
        Err(e) => {
            s.error = Some(format!("{e}: the part file holds no program to compare with"));
            return s;
        }
    };
    let a = program_lines(&theirs);
    s.theirs = a.len();
    match our_program(bytes, None) {
        Ok(ours) => {
            let b = program_lines(&ours);
            s.ours = b.len();
            (s.same, s.same_estimated) = common_lines(&a, &b);
            let k = a.iter().zip(&b).position(|(x, y)| x != y).or(if a.len() != b.len() { Some(a.len().min(b.len())) } else { None });
            s.first_diff = k.map(|k| (k + 1, a.get(k).cloned().unwrap_or_default(), b.get(k).cloned().unwrap_or_default()));
            if let Some(h) = hunks(&a, &b) {
                s.hunk_count = Some(h.len());
                s.hunks = h.into_iter().take(max_hunks).collect();
            }
        }
        Err(e) => s.error = Some(e),
    }
    s
}

/// The `.bpf` files in a folder and its sub-folders, sorted by path.
pub fn part_files(dir: &Path) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    let mut seen = 0usize;
    while let Some(d) = todo.pop() {
        let rd = std::fs::read_dir(&d).map_err(|e| format!("can't read the folder {}: {e}", d.display()))?;
        for ent in rd.flatten() {
            seen += 1;
            if seen > MAX_FILES {
                return Err(format!("more than {MAX_FILES} files under {}: name a smaller folder", dir.display()));
            }
            let p = ent.path();
            let ft = match ent.file_type() {
                Ok(t) => t,
                Err(_) => continue,
            };
            if ft.is_dir() {
                todo.push(p);
            } else if ft.is_file() && p.extension().map(|e| e.eq_ignore_ascii_case("bpf")).unwrap_or(false) {
                out.push(p);
            }
        }
    }
    out.sort();
    Ok(out)
}

/// Score every part file under a folder (or only the one named `only`,
/// its file name without `.bpf`, any case).
pub fn score_folder(dir: &Path, only: Option<&str>, max_hunks: usize) -> Result<Vec<PartScore>, String> {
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
            match std::fs::read(p) {
                Ok(bytes) => score_file(&name, &bytes, max_hunks),
                Err(e) => PartScore { name, error: Some(format!("can't read {}: {e}", p.display())), ..Default::default() },
            }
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
    let max = ((n + m) as usize).min(MAX_EDITS) as isize;
    let off = max + 1;
    let mut v = vec![0isize; (2 * max + 3) as usize];
    for d in 0..=max {
        let mut k = -d;
        while k <= d {
            let i = (k + off) as usize;
            let mut x = if k == -d || (k != d && v[i - 1] < v[i + 1]) { v[i + 1] } else { v[i - 1] + 1 };
            let mut y = x - k;
            while x < n && y < m && a3[x as usize] == b3[y as usize] {
                x += 1;
                y += 1;
            }
            v[i] = x;
            if x >= n && y >= m {
                return (pre + suf + ((n + m - d) / 2) as usize, false);
            }
            k += 2;
        }
    }
    (pre + suf + a3.iter().zip(b3).filter(|(x, y)| x == y).count(), true)
}

/// The places two programs differ, by the shortest edit script; `None`
/// when they differ in more than `MAX_LISTED_EDITS` lines.
pub fn hunks(a: &[String], b: &[String]) -> Option<Vec<Hunk>> {
    let (n, m) = (a.len() as isize, b.len() as isize);
    let max = ((n + m) as usize).min(MAX_LISTED_EDITS) as isize;
    let off = max + 1;
    let mut v = vec![0isize; (2 * max + 3) as usize];
    // `trace[d]` is the furthest reach on each diagonal before step d.
    let mut trace: Vec<Vec<isize>> = Vec::new();
    let mut found = None;
    'outer: for d in 0..=max {
        trace.push(v.clone());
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
                found = Some(d);
                break 'outer;
            }
            k += 2;
        }
    }
    let dmax = found?;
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
            t.push_str(&format!("<ingombro id=\"{i}\"><w>25</w></ingombro>"));
        }
        t.push_str("</ingombri></info_tubo>");
        t.push_str("<info_pezzo><nome>DEMO-001</nome><lunghezza>300</lunghezza><x_min_iso>0</x_min_iso><x_max_iso>300</x_max_iso><macchine n=\"1\"><macchina_valida id=\"1\"><famiglia>LT8</famiglia><descrizione>0000000000001</descrizione><versione>V02.01.00</versione><info_macchina/></macchina_valida></macchine></info_pezzo>");
        t.push_str("<geometrie><info_geo><tipogeo>1</tipogeo><velo>3</velo><dimensioni><l>45</l><xmin>145</xmin><xmax>155</xmax><xmingeo>145</xmingeo><xmaxgeo>155</xmaxgeo></dimensioni><angoli><ang_conico_max>0</ang_conico_max><ang_conico_SR_max>0</ang_conico_SR_max></angoli><facce>");
        t.push_str(&face(2, 5.0, &[(150.0, 0.0), (150.0, -5.0)]));
        t.push_str(&face(10, 40.0, &[(150.0, -5.0), (155.0, -5.0), (155.0, 5.0), (145.0, 5.0), (145.0, -5.0), (150.0, -5.0)]));
        t.push_str("</facce></info_geo></geometrie>");
        t.push_str("<rapidi><info_rapido><tipo>0</tipo></info_rapido><info_rapido><tipo>99</tipo></info_rapido></rapidi></Progetto>");
        t
    }

    pub const MACHINE_INI: &str = "[Parameters]\r\niDecimaliPunti=3\r\niDecimaliVersori=5\r\ndSoglia_A_OUT_5=1\r\n[hardware]\r\nb2D3DValue=1\r\ntipoTesta=5\r\ndOffsetSpostLunetta=4\r\niCodiceUgello(0)=10\r\ndLunghUgello(0)=20\r\n";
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
        let scores = score_folder(Path::new(&dir), only.as_deref(), 3).unwrap();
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
        println!("exact {exact}/{}, lines {a}/{b}", scores.len());
    }
}
