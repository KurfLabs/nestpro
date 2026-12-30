//! TU229. Long points use the layout frame, never the reversed part program X.
use super::{Bar, Drawing, Paper, Sheet, WARNING};
use crate::engine::{
    pdf::{Color, Page, bold, text},
    tube::Section,
};
const INK: Color = [17, 40, 64];
const DIM: Color = [62, 84, 104];
const PALE: Color = [240, 245, 249];
const HAIR: Color = [198, 211, 222];
const BLUE: Color = [25, 78, 137];
const TEAL: Color = [0, 99, 84];
const WELD: Color = [108, 42, 178];
const WHITE: Color = [255, 255, 255];
const M: f32 = 33.;
const TABLE: f32 = 360.;
const LINE: f32 = 17.75;
const FOOT: f32 = 146.;

pub(super) fn rows(paper: Paper) -> usize {
    ((paper.size()[1] - FOOT - TABLE) / LINE).floor() as usize
}

fn mm(v: f64) -> String {
    let s = format!("{:.3}", v.max(0.));
    let value = s.trim_end_matches('0').trim_end_matches('.');
    if v > 0. && v < 0.0005 { "<0.001".into() } else { value.to_string() }
}

fn silhouette(p: &mut Page<'_>, s: &Section, weld: Option<[f64; 2]>) {
    let stations = s.section_view();
    let points = stations.iter().map(|pair| pair[0]).chain(stations.iter().rev().map(|pair| pair[1]));
    let scale = 57. / s.width.max(s.height);
    let map = |[y, z]: [f64; 2]| [M + 33. + (y * scale) as f32, 141. - (z * scale) as f32];
    p.polygon(points.map(map), INK);
    if let Some(pos) = weld {
        let [x, y] = map(pos);
        for (r, colour) in [(4.5, WHITE), (3.5, WELD)] {
            p.polygon([[x, y - r], [x + r, y], [x, y + r], [x - r, y]].into_iter(), colour);
        }
    }
}

impl Drawing<'_> {
    pub(super) fn page(&self, s: &Sheet, index: usize, p: &mut Page<'_>) -> Result<(), String> {
        let right = p.w - M;
        let w = right - M;
        let b = &self.plan.bars[s.bar - 1];
        let first = &self.parts[b.pieces[0].part];
        let design = &self.designs[&(b.pieces[0].part, b.pieces[0].reversed)];
        let settings = &self.plan.settings;
        let small = bold(9., DIM);
        let number = s.first_page + index;
        let code = &self.report.plan_sha256[..12];
        p.rect(M, 33., 4., 11., BLUE);
        p.label(M + 11., 43., 240., bold(10.5, BLUE), "NESTPRO    /    BAR PLAN")?;
        p.label(
            right,
            43.,
            240.,
            bold(12., INK).right(),
            &format!("BAR   {:02}   /   {:02}", s.bar, self.plan.bars.len()),
        )?;
        p.label(M, 78., w - 150., bold(23., INK), &s.program_name)?;
        p.label(right, 77., 144., text(10., DIM).right(), &format!("Plan  {code}"))?;
        p.rect(M, 94., w, 1., HAIR);

        p.rect(M, 108., 66., 66., PALE);
        let weld = crate::engine::bars::orientation(self.parts, &b.pieces)?;
        silhouette(p, &first.section, weld.and_then(|w| w.section_point(&first.section)));
        let x = M + 79.;
        let size = w - 225.;
        p.label(x, 121., size, bold(14., INK), &format!("{}   /   {}", first.section.shape.name(), design.material))?;
        p.label(x, 144., size, text(11., INK), &format!("{} mm", design.profile))?;
        let lot = s
            .stock_ref
            .as_ref()
            .map_or_else(|| "Stock   /   Check availability".into(), |r| format!("Stock   /   {r}"));
        p.label(x, 166., size, text(10., DIM), &lot)?;
        if let Some(position) = &s.weld_position {
            p.label(x, 181., w - 80., bold(10., WELD), &format!("Check weld   /   {position}    (+Y right, +Z up)"))?;
        }
        p.label(right, 121., 140., small.right(), "STOCK LENGTH")?;
        p.label(right, 145., 140., bold(18., INK).right(), &format!("{} mm", mm(s.length)))?;
        p.label(
            right,
            166.,
            140.,
            text(10., DIM).right(),
            &format!("{} mm usable", mm(s.length - settings.tail - settings.trim)),
        )?;

        let drop_name = if s.leftover <= 0. {
            "NO DROP"
        } else if s.keep {
            "KEEP DROP"
        } else {
            "SCRAP DROP"
        };
        let fields = [
            ("PIECES", s.pieces.to_string()),
            ("IN PARTS", format!("{} mm", mm(s.occupied))),
            (drop_name, format!("{} mm", mm(s.leftover))),
            ("TAIL RESERVED", format!("{} mm", mm(settings.tail))),
        ];
        let cell = w / 4.;
        for (i, (key, value)) in fields.iter().enumerate() {
            let x = M + cell * i as f32;
            let keep = i == 2 && s.keep && s.leftover > 0.;
            p.rect(x, 191., cell - 1., 51., if keep { [223, 243, 237] } else { PALE });
            p.label(x + 10., 208., cell - 20., if keep { bold(9., TEAL) } else { small }, key)?;
            p.label(x + 10., 231., cell - 20., bold(15., if keep { TEAL } else { INK }), value)?;
        }

        let per = rows(self.report.paper);
        let start = index * per;
        let end = (start + per).min(s.pieces);
        p.label(M, 264., 100., small, "STOCK FRONT")?;
        p.label(right, 264., 80., small.right(), "TAIL")?;
        let allowance = s.length - settings.trim - settings.tail - s.leftover - s.occupied;
        let other = if allowance < 1e-8 { 0. } else { allowance };
        p.label(
            M + w / 2.,
            264.,
            w - 209.,
            text(9.5, DIM).center(),
            &if s.gain > 0. {
                format!(
                    "Trim {}    /    Gaps and ends {}    /    Mitres save {} mm",
                    mm(settings.trim),
                    mm(other),
                    mm(s.gain)
                )
            } else {
                format!("Trim {} mm    /    Gaps and end allowances {} mm", mm(settings.trim), mm(other))
            },
        )?;
        self.bar(p, b, start, end)?;
        p.label(M, 322., w * 0.48, bold(11., INK), &format!("Pieces {} to {} of {}", start + 1, end, s.pieces))?;
        p.label(
            right,
            322.,
            w * 0.51,
            text(10., DIM).right(),
            &format!("Bar total    {} cuts    /    {} marks    /    {} shared starts", s.cuts, s.marks, s.shared),
        )?;

        // Table rules stay in the same positions on every continuation.
        p.rect(M, TABLE - 24., w, 24., INK);
        let header = bold(9., WHITE);
        let part = M + 44.;
        let name_width = w - 372.;
        p.label(M + 33., TABLE - 8., 29., header.right(), "NO.")?;
        p.label(part, TABLE - 8., name_width, header, "PART")?;
        for (offset, width, title) in
            [(260., 60., "LENGTH"), (193., 60., "FROM"), (126., 60., "TO"), (51., 29., "CUTS"), (9., 38., "MARKS")]
        {
            p.label(right - offset, TABLE - 8., width, header.right(), title)?;
        }
        p.label(right - 96., TABLE - 8., 49., header.center(), "START")?;
        for i in start..end {
            let piece = &b.pieces[i];
            let d = &self.designs[&(piece.part, piece.reversed)];
            let item = &self.parts[piece.part];
            let top = TABLE + LINE * (i - start) as f32;
            let y = top + 12.5;
            if i % 2 == 1 {
                p.rect(M, top, w, LINE, PALE);
            }
            p.rect(M, top + LINE - 0.45, w, 0.45, HAIR);
            p.label(M + 33., y, 29., text(9.5, DIM).right(), &(i + 1).to_string())?;
            if piece.reversed {
                p.label(part, y, 48., bold(8., TEAL), "REVERSED")?;
                p.label(part + 51., y, name_width - 51., bold(10., INK), &item.name)?;
            } else {
                p.label(part, y, name_width, bold(10., INK), &item.name)?;
            }
            let n = text(10., INK).right();
            p.label(right - 260., y, 60., bold(10., INK).right(), &mm(item.length))?;
            p.label(right - 193., y, 60., n, &mm(piece.start))?;
            p.label(right - 126., y, 60., n, &mm(piece.end))?;
            if piece.shared {
                p.label(
                    right - 96.,
                    y,
                    49.,
                    bold(9., TEAL).center(),
                    if piece.gain > 0. { "Shared M" } else { "Shared" },
                )?;
            } else {
                p.label(right - 96., y, 49., text(9., DIM).center(), if piece.gain > 0. { "Cut M" } else { "Cut" })?;
            }
            p.label(right - 51., y, 29., n, &(d.cuts - usize::from(piece.shared)).to_string())?;
            p.label(right - 9., y, 38., n, &d.marks.to_string())?;
        }

        let base = p.h - 107.;
        if end == s.pieces {
            let y = base - 20.;
            for (i, key) in ["MEASURED DROP (mm)", "RETURN REFERENCE", "CHECKED BY", "DATE"].iter().enumerate() {
                let x = M + cell * i as f32;
                p.label(x, y - 6., cell - 14., bold(8., DIM), key)?;
                p.rect(x, y + 14., cell - 11., 0.65, DIM);
            }
        } else {
            p.label(
                M,
                base - 15.,
                w,
                bold(10., BLUE),
                &format!("Continue on page {} for piece {}. This is the same bar.", number + 1, end + 1),
            )?;
        }
        p.rect(M, base + 4., w, 1., HAIR);
        p.label(
            M,
            base + 21.,
            w,
            text(9., DIM),
            "Lengths rounded to 0.001 mm. From and To measure outside long points from the stock front.",
        )?;
        p.label(
            M,
            base + 36.,
            w,
            text(9., DIM),
            if s.gain > 0. {
                "M = nested mitres. Slants show the saving. Only Shared uses the previous separation."
            } else {
                "A shared start uses the previous separation. Measure the free drop before returning it to stock."
            },
        )?;
        p.label(M, base + 55., w, bold(9.5, INK), WARNING)?;
        p.label(
            M,
            base + 76.,
            w * 0.65,
            text(9., DIM),
            &format!("Bar {:02}   /   Sheet {} of {}    ·    Plan {code}", s.bar, index + 1, s.pages),
        )?;
        p.label(
            right,
            base + 76.,
            w * 0.33,
            bold(9., DIM).right(),
            &format!("PAGE   {number}   /   {}", self.report.pages),
        )?;
        Ok(())
    }

    fn bar(&self, p: &mut Page<'_>, b: &Bar, begin: usize, end: usize) -> Result<(), String> {
        let w = p.w - 2. * M;
        let at = |mm: f64| M + (mm / b.length) as f32 * w;
        let rear = b.length - self.plan.settings.tail;
        let free = rear - b.leftover;
        let top = 272.;
        let h = 26.;
        p.rect(M, top, w, h, HAIR);
        p.rect(at(free), top, at(rear) - at(free), h, if b.keep { [187, 226, 213] } else { [229, 231, 233] });
        if at(rear) - at(free) > 38. {
            p.label(
                (at(free) + at(rear)) / 2.,
                top + 17.,
                36.,
                bold(9., INK).center(),
                if b.keep { "KEEP" } else { "DROP" },
            )?;
        }
        let tail = at(rear);
        p.rect(tail, top, M + w - tail, h, DIM);
        let mut x = tail + 3.;
        while x < M + w {
            p.rect(x, top, 0.55, h, WHITE);
            x += 4.;
        }
        // Keep continuations linear in page count, even for many short
        // repeats. The muted span shows the pieces on other sheets.
        if begin > 0 {
            p.rect(at(b.pieces[0].start), top, at(b.pieces[begin - 1].end) - at(b.pieces[0].start), h, [135, 155, 176]);
        }
        if end < b.pieces.len() {
            p.rect(
                at(b.pieces[end].start),
                top,
                at(b.pieces.last().unwrap().end) - at(b.pieces[end].start),
                h,
                [135, 155, 176],
            );
        }
        for i in begin..end {
            let piece = &b.pieces[i];
            let a = at(piece.start);
            let d = at(piece.end);
            let l = at(piece.start + piece.gain);
            let r = at(piece.end - b.pieces.get(i + 1).map_or(0., |q| q.gain));
            let color = if i % 2 == 0 { BLUE } else { INK };
            if l > a || r < d {
                p.polygon([[l, top], [d, top], [r, top + h], [a, top + h]].into_iter(), color);
            } else {
                p.rect(a, top, d - a, h, color);
            }
            if d - a > 2. && piece.shared {
                p.polygon([[l, top], [l + 0.75, top], [a + 0.75, top + h], [a, top + h]].into_iter(), WHITE);
            }
            let width = r - l;
            let a = l;
            let label = (i + 1).to_string();
            if width > label.len() as f32 * 6. + 6. {
                p.label(a + width / 2., top + 17., width - 3., bold(10., WHITE).center(), &label)?;
            }
        }
        Ok(())
    }
}
