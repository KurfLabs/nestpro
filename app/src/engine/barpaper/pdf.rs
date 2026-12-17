//! TU230. Vector output with measured, searchable text. Page coordinates
//! here start in the upper left. Font metrics and PDF positions use points.
use miniz_oxide::deflate::compress_to_vec_zlib;
use pdf_writer::{
    Content, Filter, Finish, Name, Pdf, Rect, Ref, Str,
    types::{CidFontType, FontFlags, SystemInfo, UnicodeCmap},
};
use std::collections::BTreeMap;
use ttf_parser::{Face, GlyphId};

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
        let face = Face::parse(data, 0).map_err(|_| "Could not read the bar plan font.")?;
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
                        format!("The bar plan font cannot print U+{:04X}. Change that character in the job, part, grade or stock reference.",c as u32))?;
                    let id = u16::try_from(self.glyphs.len())
                        .map_err(|_| "Too many different characters in the bar plan.")?;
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

    /// X is the anchor, Y the baseline. Narrow labels shrink to a readable
    /// minimum. Never clip or abbreviate an operator's part or stock number.
    pub fn label(&mut self, x: f32, y: f32, width: f32, style: Style, value: &str) -> Result<(), String> {
        self.fill(style.color);
        let font = &mut self.fonts[style.bold as usize];
        let (encoded, em) = font.encode(value)?;
        let size = style.size.min(width / em.max(0.001));
        if size < 7.5 {
            return Err(format!(
                "This text will not fit the bar plan. Shorten the name or check the dimensions ({:.42}…).",
                value
            ));
        }
        self.content
            .begin_text()
            .set_font(font.key, size)
            .set_text_matrix([1., 0., 0., 1., x - style.align * size * em, self.h - y])
            .show(Str(&encoded))
            .end_text();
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
                include_bytes!("../../../assets/IBMPlexSans-Regular.ttf"),
                Name(b"R"),
                Name(b"IBMPlexSans"),
                next.bump(),
            )?,
            Font::new(
                include_bytes!("../../../assets/IBMPlexSans-SemiBold.ttf"),
                Name(b"B"),
                Name(b"IBMPlexSans-SemiBold"),
                next.bump(),
            )?,
        ];
        Ok(Self { pdf, next, tree, children: Vec::new(), fonts, w, h })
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
