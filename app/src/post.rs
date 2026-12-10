//! The machine's post-processor settings, as the original keeps them: a post
//! library file (.CFF in a machine's seed, .CF1 in MchFiles) whose `Annn` lines
//! say how a CNC program is written — block numbers, units, axis signs,
//! extension, circles in one move. Our G-code writer follows them, so loading
//! the LC5's own file makes our programs take its form. See MECHANICS.md
//! "How Expert makes a machine's programs".

use std::path::Path;

/// Expert's own post library template (LANTEKPR.CFF in the install).
pub const EXPERT_CFF: &str = "LANTEKPR.CFF";

#[derive(Clone, Debug, PartialEq)]
pub struct PostConfig {
    /// Where these settings came from.
    pub source: String,
    /// A001 machine type (0 cut, 1 cut-punch, 2 punch).
    pub machine_type: u8,
    /// A005 machine tolerance.
    pub tolerance: f64,
    /// A006 output units: 1 = mm, 25.4 = inch.
    pub units: f64,
    /// A007 characters in a block number.
    pub block_digits: u8,
    /// A008 zero suppression in block numbers (0 = keep leading zeros).
    pub zero_suppress: u8,
    /// A009 text before the block number.
    pub prefix: String,
    /// A011 first block number, A012 increment.
    pub first: u32,
    pub step: u32,
    /// A013 CNC folder, A014 extension.
    pub cnc_dir: String,
    pub extension: String,
    /// A016 / A017 sign of X and Y.
    pub sign_x: f64,
    pub sign_y: f64,
    /// A024 circles in one move.
    pub circles_one_move: bool,
    /// The machine is an OMAX waterjet: its programs are `.omx` path files
    /// (omax.rs), not G-code; the values above then only name old programs.
    pub omax: bool,
    /// Post files the machine names that couldn't be read (EXP2). Programs
    /// written without them would take the built-in form, so none are.
    pub missing: Vec<String>,
    /// PO5: the post the machine is saved with when this version doesn't
    /// have it; its programs are refused. Empty when it has.
    pub unknown: String,
    /// BV61: the machine is a ByStar Fiber laser: its programs are `.bvc`
    /// jobs written with this post (bystar.rs), not G-code; the values above
    /// then only name old programs.
    pub bystar: Option<Box<crate::bystar::Post>>,
}

impl Default for PostConfig {
    /// The values of Expert's LANTEKPR.CFF on this install.
    fn default() -> Self {
        PostConfig {
            source: "built-in (LANTEKPR.CFF values)".into(),
            machine_type: 1,
            tolerance: 0.010,
            units: 1.0,
            block_digits: 5,
            zero_suppress: 1,
            prefix: "N".into(),
            first: 10,
            step: 10,
            cnc_dir: r"C:\LANTEK\EXPERT\CNC\".into(),
            extension: ".CNC".into(),
            sign_x: 1.0,
            sign_y: 1.0,
            circles_one_move: false,
            omax: false,
            missing: vec![],
            unknown: String::new(),
            bystar: None,
        }
    }
}

fn quoted(rest: &str) -> Option<String> {
    let a = rest.find('"')?;
    let b = rest[a + 1..].find('"')? + a + 1;
    Some(rest[a + 1..b].to_string())
}

/// Is `v` a number written plainly with two decimals: an optional minus,
/// digits with no extra zero in front, a point and two digits, 14 characters
/// at most? Such a number reads back as the value nearest to it, and that
/// value written with two decimals is the same text again.
fn two_decimals(v: &str) -> bool {
    let b = v.as_bytes();
    let d = b.strip_prefix(b"-").unwrap_or(b);
    let Some(k) = d.len().checked_sub(3) else { return false };
    b.len() <= 14 && k >= 1 && d[k] == b'.' && d[k + 1].is_ascii_digit() && d[k + 2].is_ascii_digit() && d[..k].iter().all(u8::is_ascii_digit) && (k == 1 || d[0] != b'0')
}

impl PostConfig {
    /// Read the `Annn` lines of a post library (.CFF / .CF1). Lines it doesn't
    /// have keep the defaults.
    pub fn parse(text: &str, source: &str) -> PostConfig {
        let mut p = PostConfig { source: source.to_string(), ..Default::default() };
        for line in text.lines() {
            let mut it = line.splitn(2, char::is_whitespace);
            let key = it.next().unwrap_or("");
            let rest = it.next().unwrap_or("").split(';').next().unwrap_or("").trim();
            let num = || rest.split_whitespace().next().and_then(|v| v.parse::<f64>().ok());
            let on = || rest.split_whitespace().next().is_some_and(|v| v.eq_ignore_ascii_case("ON"));
            match key {
                "A001" => p.machine_type = num().map_or(p.machine_type, |v| v as u8),
                "A005" => p.tolerance = num().unwrap_or(p.tolerance),
                "A006" => p.units = num().filter(|v| *v > 0.0).unwrap_or(p.units),
                "A007" => p.block_digits = num().map_or(p.block_digits, |v| v as u8),
                "A008" => p.zero_suppress = num().map_or(p.zero_suppress, |v| v as u8),
                "A009" => p.prefix = quoted(rest).unwrap_or(p.prefix.clone()),
                "A011" => p.first = num().map_or(p.first, |v| v as u32),
                "A012" => p.step = num().map_or(p.step, |v| (v as u32).max(1)),
                "A013" => p.cnc_dir = quoted(rest).unwrap_or(p.cnc_dir.clone()),
                "A014" => p.extension = quoted(rest).unwrap_or(p.extension.clone()),
                "A016" => p.sign_x = num().map_or(p.sign_x, |v| if v < 0.0 { -1.0 } else { 1.0 }),
                "A017" => p.sign_y = num().map_or(p.sign_y, |v| if v < 0.0 { -1.0 } else { 1.0 }),
                "A024" => p.circles_one_move = on(),
                _ => {}
            }
        }
        p
    }

    /// Read a post library file (Latin-1 text).
    pub fn load(path: &Path) -> Option<PostConfig> {
        let bytes = std::fs::read(path).ok()?;
        let text: String = bytes.iter().map(|&c| c as char).collect();
        Some(PostConfig::parse(&text, &path.display().to_string()))
    }

    /// EXP2: why no program can be written while a post file the machine
    /// names can't be read, or None.
    pub fn refusal(&self) -> Option<String> {
        // PO5: written with another post, the programs would be wrong for the machine.
        if !self.unknown.is_empty() {
            return Some(format!(
                "The machine is set to the post \"{}\", which this version of the program doesn't have (a newer version saved it). Nothing was written. Update this PC, or pick another post for the machine in Settings → Machines.",
                self.unknown
            ));
        }
        let first = self.missing.first()?;
        let more = match self.missing.len() {
            1 => String::new(),
            n => format!(" (and {} more)", n - 1),
        };
        Some(format!(
            "The machine's post file {first}{more} can't be read, so its programs would come out in the built-in form. Nothing was written. Check the file is there (or the shop folder is reachable) and apply the settings again, or clear the path in Settings → Machines to use the built-in values."
        ))
    }

    /// Block number `n`: prefix, then the number — padded with zeros to A007
    /// characters when A008 keeps the zeros.
    pub fn block(&self, n: u32) -> String {
        let mut s = String::new();
        self.write_block(&mut s, n);
        s
    }

    fn write_block(&self, out: &mut String, n: u32) {
        use std::fmt::Write;
        let _ = if self.zero_suppress == 0 { write!(out, "{}{:0w$}", self.prefix, n, w = self.block_digits as usize) } else { write!(out, "{}{}", self.prefix, n) };
    }

    /// Decimals for coordinates (mm 2, inch 4).
    fn decimals(&self) -> usize {
        if self.units > 1.0 { 4 } else { 2 }
    }

    /// Rewrite a program written in mm with N10, N20… blocks into this post's
    /// form: block numbers, units and axis signs. Comments are left alone.
    pub fn apply(&self, program: &str) -> String {
        use std::fmt::Write;
        let mut out = String::with_capacity(program.len() + program.len() / 8);
        let mut n = self.first;
        // One axis turned round mirrors the path, so the scrap side of every
        // cut swaps: G41 ↔ G42 (KC2, our rule for the axis signs), and every
        // arc turns the other way: G2 ↔ G3.
        let mirrored = self.sign_x * self.sign_y < 0.0;
        let decimals = self.decimals();
        for line in program.lines() {
            let (code, comment) = match line.find('(') {
                Some(k) => (&line[..k], &line[k..]),
                None => (line, ""),
            };
            let mut any = false;
            for (i, t) in code.split_whitespace().enumerate() {
                if i == 0 && t.starts_with('N') && t[1..].chars().all(|c| c.is_ascii_digit()) && t.len() > 1 {
                    self.write_block(&mut out, n);
                    out.push(' ');
                    n += self.step;
                    continue;
                }
                if any {
                    out.push(' ');
                }
                any = true;
                let axis = t.chars().next().unwrap_or(' ');
                // A coordinate already written the way this post writes it
                // (mm, the axis not turned, two decimals) is read and written
                // back as the same text, so it is copied.
                let kept = match axis {
                    'X' | 'I' => self.sign_x == 1.0,
                    'Y' | 'J' => self.sign_y == 1.0,
                    _ => false,
                };
                if kept && self.units == 1.0 && two_decimals(&t[1..]) {
                    out.push_str(t);
                    continue;
                }
                let val = t.get(1..).and_then(|v| v.parse::<f64>().ok());
                match (axis, val) {
                    ('X' | 'I', Some(v)) => {
                        let _ = write!(out, "{axis}{:.*}", decimals, v / self.units * self.sign_x);
                    }
                    ('Y' | 'J', Some(v)) => {
                        let _ = write!(out, "{axis}{:.*}", decimals, v / self.units * self.sign_y);
                    }
                    ('F', Some(v)) if self.units > 1.0 => {
                        let _ = write!(out, "F{:.1}", v / self.units);
                    }
                    ('G', Some(v)) if mirrored && (v == 41.0 || v == 42.0) => out.push_str(if v == 41.0 { "G42" } else { "G41" }),
                    ('G', Some(v)) if mirrored && (v == 2.0 || v == 3.0) => out.push_str(if v == 2.0 { "G3" } else { "G2" }),
                    ('G', Some(v)) if self.units > 1.0 && (v - 21.0).abs() < 1e-9 => out.push_str("G20"),
                    _ => out.push_str(t),
                }
            }
            if !comment.is_empty() {
                if any {
                    out.push(' ');
                }
                out.push_str(comment);
            }
            out.push('\n');
        }
        out
    }

    /// `apply` building each line from a list of its words, every number read
    /// and written again. Kept to check the quick version against.
    #[cfg(test)]
    fn apply_plain(&self, program: &str) -> String {
        let mut out = String::with_capacity(program.len());
        let mut n = self.first;
        // One axis turned round mirrors the path, so the scrap side of every
        // cut swaps: G41 ↔ G42 (KC2, our rule for the axis signs), and every
        // arc turns the other way: G2 ↔ G3.
        let mirrored = self.sign_x * self.sign_y < 0.0;
        for line in program.lines() {
            let (code, comment) = match line.find('(') {
                Some(k) => (&line[..k], &line[k..]),
                None => (line, ""),
            };
            let mut toks: Vec<String> = vec![];
            let mut numbered = false;
            for (i, t) in code.split_whitespace().enumerate() {
                if i == 0 && t.starts_with('N') && t[1..].chars().all(|c| c.is_ascii_digit()) && t.len() > 1 {
                    numbered = true;
                    continue;
                }
                let axis = t.chars().next().unwrap_or(' ');
                let val = t.get(1..).and_then(|v| v.parse::<f64>().ok());
                match (axis, val) {
                    ('X' | 'I', Some(v)) => toks.push(format!("{axis}{:.*}", self.decimals(), v / self.units * self.sign_x)),
                    ('Y' | 'J', Some(v)) => toks.push(format!("{axis}{:.*}", self.decimals(), v / self.units * self.sign_y)),
                    ('F', Some(v)) if self.units > 1.0 => toks.push(format!("F{:.1}", v / self.units)),
                    ('G', Some(v)) if mirrored && (v == 41.0 || v == 42.0) => toks.push(if v == 41.0 { "G42".into() } else { "G41".into() }),
                    ('G', Some(v)) if mirrored && (v == 2.0 || v == 3.0) => toks.push(if v == 2.0 { "G3".into() } else { "G2".into() }),
                    ('G', Some(v)) if self.units > 1.0 && (v - 21.0).abs() < 1e-9 => toks.push("G20".into()),
                    _ => toks.push(t.to_string()),
                }
            }
            if numbered {
                out.push_str(&self.block(n));
                out.push(' ');
                n += self.step;
            }
            out.push_str(&toks.join(" "));
            if !comment.is_empty() {
                if !toks.is_empty() {
                    out.push(' ');
                }
                out.push_str(comment);
            }
            out.push('\n');
        }
        out
    }

    /// File name of a sheet's program: Expert names it after the job (CFT A007
    /// "CNC name = job name") plus the sheet, with the post's extension.
    pub fn file_name(&self, job: &str, sheet: usize) -> String {
        if self.omax { Self::name_with(job, sheet, crate::omax::EXTENSION) } else { self.iso_file_name(job, sheet) }
    }

    /// The G-code program's name, whatever the machine writes now (to
    /// remove an old one, EXP1).
    pub fn iso_file_name(&self, job: &str, sheet: usize) -> String {
        Self::name_with(job, sheet, &self.extension)
    }

    /// EXP7: the G-code program extensions a post may have given a job's
    /// programs (the built-in one first). A job's earlier programs are found
    /// under any of them, so one left from before the post's extension
    /// changed is removed; other files in the folder are left alone.
    pub const PROGRAM_EXTENSIONS: &'static [&'static str] = &[".CNC", ".NC", ".ISO", ".MPF", ".EIA", ".TXT", ".PRG", ".TAP", ".GCODE"];

    pub fn name_with(job: &str, sheet: usize, ext: &str) -> String {
        let j: String = job.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_uppercase();
        format!("{}X{}{}", if j.is_empty() { "JOB".into() } else { j }, sheet, ext)
    }
}

#[cfg(test)]
mod post_tests {
    use super::*;

    #[test]
    fn reads_a_post_library_and_writes_its_form() {
        let cff = "A001 1 ; t\nA006 25.4 ; in\nA007 5\nA008 0 ; keep zeros\nA009 \"N\"\nA011 3\nA012 3\nA014 \".TXT\"\nA017 -1\nA024 ON ; one move\n";
        let p = PostConfig::parse(cff, "test");
        assert_eq!((p.first, p.step, p.block_digits, p.zero_suppress), (3, 3, 5, 0));
        assert!(p.circles_one_move && p.sign_y < 0.0 && p.extension == ".TXT");
        let out = p.apply("( HEAD )\nN10 G90 G21 G17\nN20 G0 X25.40 Y50.80\nN30 G1 X0 Y0 F2540 ( CUT )\nN40 G1 G42 D2 X1 Y1\n");
        let lines: Vec<&str> = out.lines().collect();
        assert_eq!(lines[0], "( HEAD )");
        assert_eq!(lines[1], "N00003 G90 G20 G17");
        assert_eq!(lines[2], "N00006 G0 X1.0000 Y-2.0000");
        assert_eq!(lines[3], "N00009 G1 X0.0000 Y-0.0000 F100.0 ( CUT )");
        // Y turned round mirrors the path: the scrap side swaps.
        assert_eq!(lines[4], "N00012 G1 G41 D2 X0.0394 Y-0.0394");
        // ... and an arc turns the other way, or it would cut the rest of the circle.
        let arc = p.apply("N10 G3 X0 Y0 I25.4 J0\nN20 G02 X0 Y0 I25.4 J0\n");
        assert_eq!(arc.lines().map(|l| l.split(' ').nth(1).unwrap()).collect::<Vec<_>>(), vec!["G2", "G3"], "{arc}");
        // Expert's own template: N10, N20… in mm, .CNC files.
        let d = PostConfig::default();
        assert_eq!(d.block(10), "N10");
        assert_eq!(d.file_name("Sample job 1", 2), "SAMPLEJOB1X2.CNC");
    }

    #[test]
    fn a_program_comes_out_the_same_written_straight_as_word_by_word() {
        let mut r = crate::cnc::testrand::Rng(0x5EED_0021);
        let posts: Vec<PostConfig> = [(1.0, 1.0, 1.0), (1.0, 1.0, -1.0), (1.0, -1.0, 1.0), (1.0, -1.0, -1.0), (25.4, 1.0, 1.0), (25.4, -1.0, 1.0), (0.5, 1.0, 1.0), (2.0, 1.0, -1.0)]
            .into_iter()
            .enumerate()
            .map(|(k, (units, sign_x, sign_y))| PostConfig { units, sign_x, sign_y, zero_suppress: (k % 3 == 0) as u8, first: [10, 1, 5][k % 3], step: [10, 1, 7][k % 3], prefix: ["N", "", "N:"][k % 3].into(), block_digits: [5, 3, 0][k % 3], ..PostConfig::default() })
            .chain([PostConfig::default()])
            .collect();
        // Numbers as the writer gives them, and every odd way a number or a
        // word could be written.
        let odd = ["X0", "X-0.00", "Y007.50", "Y+1.00", "X.5", "I1e3", "XNaN", "Yinf", "J-inf", "X", "Y", "N", "N12", "NX", "G", "G2", "G02", "G3", "G41", "G42", "G21", "G21.0", "G40", "D2", "F", "F2540", "F12.5", "M30", "X1.005", "X-0.005", "Y0.5", "Y-.25", "I12345678901.23", "J-12345678901.23", "X123456789012.34", "X0.00", "Y00.00", "X-", "X-.", "X1.2.3", "Y1.", "Y1.0", "Y1.000", "X--1.00", "É1.00", "XÉ.00", "Y1.0É", "x1.00", "T1"];
        let number = |r: &mut crate::cnc::testrand::Rng| {
            let v = match r.below(6) {
                0 => r.range(-10.0, 10.0),
                1 => r.range(-0.02, 0.02),
                2 => r.range(-1e6, 1e6),
                3 => (r.range(-3000.0, 3000.0) * 100.0).round() / 100.0 + 0.005,
                4 => r.range(-1e13, 1e13),
                _ => r.range(-4000.0, 4000.0),
            };
            match r.below(8) {
                0 => format!("{v:.3}"),
                1 => format!("{v:.1}"),
                2 => format!("{v}"),
                3 => format!("{v:.0}"),
                _ => format!("{v:.2}"),
            }
        };
        let mut text = String::new();
        let mut copied = 0;
        for line in 0..6000 {
            let mut words: Vec<String> = vec![];
            match r.below(10) {
                0 => {}
                1 => words.push(odd[r.below(odd.len())].to_string()),
                _ => words.push(format!("N{}", line * 10)),
            }
            for _ in 0..r.below(7) {
                if r.below(6) == 0 {
                    words.push(odd[r.below(odd.len())].to_string());
                } else {
                    let w = format!("{}{}", ["X", "Y", "I", "J", "F", "G", "D"][r.below(7)], number(&mut r));
                    copied += usize::from(two_decimals(&w[1..]));
                    words.push(w);
                }
            }
            let gap = ["", " ", "  ", "\t"][r.below(4)];
            text.push_str(gap);
            text.push_str(&words.join([" ", "  ", " \t"][r.below(3)]));
            match r.below(6) {
                0 => text.push_str(" ( CUT X1.00 )"),
                1 => text.push_str("( PART (A) Y2 )"),
                2 => text.push(' '),
                _ => {}
            }
            text.push_str(["\n", "\r\n"][usize::from(r.below(9) == 0)]);
        }
        assert!(copied > 4000, "{copied} plain numbers");
        for p in &posts {
            assert_eq!(p.apply(&text), p.apply_plain(&text), "units {} signs {} {}", p.units, p.sign_x, p.sign_y);
        }
        for p in &posts {
            for t in ["", "\n", "N10", "N10\n", "( A )", "N10 ( A )", " ", "X1.00", "N10 X1.00 Y-0.00 I0.00 J-12.50\nN20 M30"] {
                assert_eq!(p.apply(t), p.apply_plain(t), "{t:?}");
            }
        }
    }

    #[test]
    fn a_plain_two_decimal_number_reads_and_writes_back_as_itself() {
        let mut r = crate::cnc::testrand::Rng(0x5EED_0022);
        for (t, plain) in [("0.00", true), ("-0.00", true), ("7.50", true), ("-12345678901.23", false), ("12345678901.23", true), ("-1234567890.12", true), ("07.50", false), ("00.00", false), (".50", false), ("-.50", false), ("1.5", false), ("1.500", false), ("+1.50", false), ("1e3", false), ("", false), ("-", false), ("1.5a", false), ("a.50", false), ("1,50", false), ("--1.50", false)] {
            assert_eq!(two_decimals(t), plain, "{t:?}");
        }
        for _ in 0..200_000 {
            let v = match r.below(4) {
                0 => r.range(-1.0, 1.0),
                1 => r.range(-5000.0, 5000.0),
                2 => r.range(-1e10, 1e10),
                _ => r.range(-0.006, 0.006),
            };
            let t = format!("{v:.2}");
            assert!(two_decimals(&t), "{t}");
            assert_eq!(format!("{:.2}", t.parse::<f64>().unwrap() / 1.0 * 1.0), t);
        }
    }
}
