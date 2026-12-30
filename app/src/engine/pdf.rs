//! TU230, NP1. Vector output with measured, searchable text, for the bar plan
//! and the nest report. Page coordinates here start in the upper left. Font
//! metrics and PDF positions use points.
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{
    Content, Filter, Finish, Name, Pdf, Rect, Ref, Str,
    types::{CidFontType, FontFlags, LineCapStyle, LineJoinStyle, SystemInfo, UnicodeCmap},
};
use std::collections::BTreeMap;
use ttf_parser::{Face, GlyphId};

/// The smallest text a page may carry, in points.
const SMALLEST: f32 = 7.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Paper {
    #[default]
    A4,
    Letter,
}

impl Paper {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.to_ascii_lowercase().as_str() {
            "a4" => Ok(Self::A4),
            "letter" => Ok(Self::Letter),
            _ => Err("Choose paper=a4 or paper=letter.".into()),
        }
    }
    pub(super) fn size(self) -> [f32; 2] {
        match self {
            Self::A4 => [210. * 72. / 25.4, 297. * 72. / 25.4],
            Self::Letter => [612., 792.],
        }
    }
}

pub(super) type Color = [u8; 3];

struct Font {
    data: &'static [u8],
    face: Face<'static>,
    key: Name<'static>,
    name: Name<'static>,
    id: Ref,
    codes: BTreeMap<char, u16>,
    glyphs: Vec<GlyphId>,
}

impl Font {
    fn new(data: &'static [u8], key: Name<'static>, name: Name<'static>, id: Ref) -> Result<Self, String> {
        let face = Face::parse(data, 0).map_err(|_| "Could not read the PDF font.")?;
        Ok(Self { data, face, key, name, id, codes: BTreeMap::new(), glyphs: vec![GlyphId(0)] })
    }

    fn advance(&self, glyph: GlyphId) -> f32 {
        self.face.glyph_hor_advance(glyph).unwrap_or_default() as f32 / self.face.units_per_em() as f32
    }

    fn encode(&mut self, text: &str) -> Result<(Vec<u8>, f32), String> {
        let mut width = 0.;
        let mut encoded = Vec::new();
        for c in text.chars() {
            let code = match self.codes.get(&c) {
                Some(&id) => id,
                None => {
                    let glyph = self.face.glyph_index(c).filter(|g| g.0 != 0 && !c.is_control()).ok_or_else(||
                        format!("The PDF font cannot print U+{:04X}. Change that character in the job, part, grade or stock reference.",c as u32))?;
                    let id = u16::try_from(self.glyphs.len())
                        .map_err(|_| "Too many different characters in the PDF.")?;
                    self.glyphs.push(glyph);
                    self.codes.insert(c, id);
                    id
                }
            };
            encoded.extend(code.to_be_bytes());
            width += self.advance(self.glyphs[code as usize]);
        }
        Ok((encoded, width))
    }

    fn embed(self, pdf: &mut Pdf, next: &mut Ref) {
        let cid = next.bump();
        let descriptor = next.bump();
        let file = next.bump();
        let glyph_ids = next.bump();
        let unicode = next.bump();
        let name = self.name;
        let info = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"Identity"), supplement: 0 };
        pdf.type0_font(self.id)
            .base_font(name)
            .encoding_predefined(Name(b"Identity-H"))
            .descendant_font(cid)
            .to_unicode(unicode);
        let mut font = pdf.cid_font(cid);
        font.subtype(CidFontType::Type2)
            .base_font(name)
            .system_info(info)
            .font_descriptor(descriptor)
            .cid_to_gid_map_stream(glyph_ids);
        font.widths().consecutive(0, self.glyphs.iter().map(|&g| self.advance(g) * 1000.));
        font.finish();
        let scale = |v: i16| v as f32 * 1000. / self.face.units_per_em() as f32;
        let b = self.face.global_bounding_box();
        pdf.font_descriptor(descriptor)
            .name(name)
            .flags(FontFlags::NON_SYMBOLIC)
            .bbox(Rect::new(scale(b.x_min), scale(b.y_min), scale(b.x_max), scale(b.y_max)))
            .ascent(scale(self.face.ascender()))
            .descent(scale(self.face.descender()))
            .cap_height(scale(self.face.capital_height().unwrap_or(self.face.ascender())))
            .italic_angle(0.)
            .stem_v(80.)
            .font_file2(file);
        pdf.stream(file, &compress_to_vec_zlib(self.data, 6))
            .filter(Filter::FlateDecode)
            .pair(Name(b"Length1"), self.data.len() as i32);
        // Distinct codes preserve a part reference even when two characters
        // share one outline. Keep a separate reverse map for text extraction.
        let map: Vec<u8> = self.glyphs.iter().flat_map(|g| g.0.to_be_bytes()).collect();
        pdf.stream(glyph_ids, &map);
        let uinfo = SystemInfo { registry: Str(b"Adobe"), ordering: Str(b"UCS"), supplement: 0 };
        let mut cmap = UnicodeCmap::new(name, uinfo);
        for (c, id) in self.codes {
            cmap.pair(id, c);
        }
        pdf.cmap(unicode, &cmap.finish()).name(name).system_info(uinfo);
    }
}

#[derive(Clone, Copy)]
pub(super) struct Style {
    size: f32,
    color: Color,
    bold: bool,
    align: f32,
}
pub(super) fn text(size: f32, color: Color) -> Style {
    Style { size, color, bold: false, align: 0. }
}
pub(super) fn bold(size: f32, color: Color) -> Style {
    Style { bold: true, ..text(size, color) }
}
impl Style {
    pub fn right(self) -> Self {
        Self { align: 1., ..self }
    }
    pub fn center(self) -> Self {
        Self { align: 0.5, ..self }
    }
}

/// NP3: `value` over as many lines as it takes to print whole within
/// `width`, each line as long as fits at the style's size, broken at a
/// space or a dash where there is one.
fn lines_of(fonts: &mut [Font; 2], style: Style, width: f32, value: &str) -> Result<Vec<String>, String> {
    let font = &mut fonts[style.bold as usize];
    let mut lines = vec![];
    let mut line = String::new();
    for c in value.chars() {
        line.push(c);
        if font.encode(&line)?.1 * style.size <= width || line.chars().count() < 2 {
            continue;
        }
        let cut = line[..line.len() - c.len_utf8()].rfind([' ', '-', '_', '/']).map_or(line.len() - c.len_utf8(), |i| i + 1);
        let rest = line.split_off(cut);
        lines.push(std::mem::replace(&mut line, rest).trim_end().to_string());
    }
    lines.push(line);
    Ok(lines)
}

pub(super) struct Page<'a> {
    content: Content,
    fonts: &'a mut [Font; 2],
    pub w: f32,
    pub h: f32,
}

impl Page<'_> {
    fn fill(&mut self, [r, g, b]: Color) {
        self.content.set_fill_rgb(r as f32 / 255., g as f32 / 255., b as f32 / 255.);
    }
    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, color: Color) {
        if w <= 0. || h <= 0. {
            return;
        }
        self.fill(color);
        self.content.rect(x, self.h - y - h, w, h).fill_nonzero();
    }
    pub fn polygon(&mut self, mut outline: impl Iterator<Item = [f32; 2]>, color: Color) {
        let Some([x, y]) = outline.next() else { return };
        self.fill(color);
        self.content.move_to(x, self.h - y);
        for [x, y] in outline {
            self.content.line_to(x, self.h - y);
        }
        self.content.close_path().fill_even_odd();
    }

    /// NP2: an area with its openings left out (even-odd).
    pub fn area(&mut self, rings: &[Vec<[f32; 2]>], color: Color) {
        let mut any = false;
        self.fill(color);
        for ring in rings.iter().filter(|r| r.len() >= 3) {
            self.trace(ring);
            self.content.close_path();
            any = true;
        }
        if any {
            self.content.fill_even_odd();
        }
    }
    /// A line `width` points wide, with rounded ends and corners.
    pub fn stroke(&mut self, pts: &[[f32; 2]], closed: bool, dash: Option<[f32; 2]>, width: f32, [r, g, b]: Color) {
        if pts.len() < 2 {
            return;
        }
        self.content
            .set_stroke_rgb(r as f32 / 255., g as f32 / 255., b as f32 / 255.)
            .set_line_width(width)
            .set_line_cap(LineCapStyle::RoundCap)
            .set_line_join(LineJoinStyle::RoundJoin)
            .set_dash_pattern(dash.unwrap_or_default().into_iter().filter(|d| *d > 0.), 0.);
        self.trace(pts);
        if closed {
            self.content.close_path();
        }
        self.content.stroke();
    }
    fn trace(&mut self, pts: &[[f32; 2]]) {
        for (i, &[x, y]) in pts.iter().enumerate() {
            if i == 0 {
                self.content.move_to(x, self.h - y);
            } else {
                self.content.line_to(x, self.h - y);
            }
        }
    }

    /// NP3: `value` on one line in `big` where it fits, else on two in
    /// `small`, ending in "…" when it is longer still. Both end at `y`.
    pub fn block(&mut self, x: f32, y: f32, width: f32, [big, small]: [Style; 2], value: &str) -> Result<(), String> {
        if lines_of(self.fonts, big, width, value)?.len() == 1 {
            return self.label(x, y, width + 1., big, value);
        }
        let lines = lines_of(self.fonts, small, width - small.size, value)?;
        let more = if lines.len() > 2 { "…" } else { "" };
        match &lines[..] {
            [one] => self.label(x, y, width, small, one),
            [first, second, ..] => {
                self.label(x, y - small.size * 1.15, width, small, first)?;
                self.label(x, y, width, small, &format!("{second}{more}"))
            }
            [] => Ok(()),
        }
    }

    /// NP2: a number on a drawing, as small as its part needs it. The table
    /// beside the drawing says what it stands for.
    pub fn tag(&mut self, x: f32, y: f32, size: f32, color: Color, value: &str) -> Result<(), String> {
        let (encoded, em) = self.fonts[1].encode(value)?;
        self.show(1, size, x - size * em / 2., y, color, &encoded);
        Ok(())
    }
    fn show(&mut self, font: usize, size: f32, x: f32, y: f32, color: Color, encoded: &[u8]) {
        self.fill(color);
        self.content
            .begin_text()
            .set_font(self.fonts[font].key, size)
            .set_text_matrix([1., 0., 0., 1., x, self.h - y])
            .show(Str(encoded))
            .end_text();
    }

    /// X is the anchor, Y the baseline. Narrow labels shrink to a readable
    /// minimum. Never clip or abbreviate an operator's part or stock number.
    pub fn label(&mut self, x: f32, y: f32, width: f32, style: Style, value: &str) -> Result<(), String> {
        let (encoded, em) = self.fonts[style.bold as usize].encode(value)?;
        let size = style.size.min(width / em.max(0.001));
        if size < SMALLEST {
            return Err(format!(
                "This text will not fit the page. Shorten the name or check the dimensions ({:.42}…).",
                value
            ));
        }
        self.show(style.bold as usize, size, x - style.align * size * em, y, style.color, &encoded);
        Ok(())
    }
}

pub(super) struct Book {
    pdf: Pdf,
    next: Ref,
    tree: Ref,
    children: Vec<Ref>,
    fonts: [Font; 2],
    w: f32,
    h: f32,
}

impl Book {
    pub fn new([w, h]: [f32; 2]) -> Result<Self, String> {
        let mut pdf = Pdf::new();
        let mut next = Ref::new(1);
        let catalog = next.bump();
        let tree = next.bump();
        pdf.catalog(catalog).pages(tree);
        let fonts = [
            Font::new(
                include_bytes!("../../assets/IBMPlexSans-Regular.ttf"),
                Name(b"R"),
                Name(b"IBMPlexSans"),
                next.bump(),
            )?,
            Font::new(
                include_bytes!("../../assets/IBMPlexSans-SemiBold.ttf"),
                Name(b"B"),
                Name(b"IBMPlexSans-SemiBold"),
                next.bump(),
            )?,
        ];
        Ok(Self { pdf, next, tree, children: Vec::new(), fonts, w, h })
    }
    /// `lines_of` with this file's fonts.
    pub fn lines(&mut self, style: Style, width: f32, value: &str) -> Result<Vec<String>, String> {
        lines_of(&mut self.fonts, style, width, value)
    }
    pub fn page(&mut self, draw: impl FnOnce(&mut Page<'_>) -> Result<(), String>) -> Result<(), String> {
        let mut canvas = Page { content: Content::new(), fonts: &mut self.fonts, w: self.w, h: self.h };
        draw(&mut canvas)?;
        let bytes = canvas.content.finish();
        let id = self.next.bump();
        let data = self.next.bump();
        let mut page = self.pdf.page(id);
        page.media_box(Rect::new(0., 0., self.w, self.h)).parent(self.tree).contents(data);
        let mut resources = page.resources();
        let mut fonts = resources.fonts();
        for font in &self.fonts {
            fonts.pair(font.key, font.id);
        }
        fonts.finish();
        resources.finish();
        page.finish();
        self.pdf.stream(data, &compress_to_vec_zlib(&bytes, 4)).filter(Filter::FlateDecode);
        self.children.push(id);
        Ok(())
    }
    pub fn finish(mut self) -> Vec<u8> {
        self.pdf.pages(self.tree).count(self.children.len() as i32).kids(self.children);
        for f in self.fonts {
            f.embed(&mut self.pdf, &mut self.next);
        }
        self.pdf.finish()
    }
}
