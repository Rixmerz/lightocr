use hayro::hayro_interpret::font::{Glyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::util::TransformExt;
use hayro::hayro_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image as PdfImage, ImageDrawProps,
    InterpreterCache, InterpreterSettings, SoftMask, interpret_page,
};
use hayro::hayro_syntax::page::Page;
use hayro::hayro_syntax::{DecryptionError, LoadPdfError, Pdf};
use hayro::kurbo::{BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{PixmapSettings, RenderCache, RenderSettings};

use crate::{Error, Image, Source, Span, layout};

const OCR_SCALE: f32 = 150.0 / 72.0;
const MIN_OCR_SIDE: f32 = 1200.0;
const MAX_OCR_SIDE: f32 = 3000.0;

// Gaps between glyphs, in ems.
const WORD_GAP: f64 = 0.17;
/// A space character needs some gap too: word processors leave runs of spaces
/// lying over other text.
const SPACE_GAP: f64 = 0.08;
const SPAN_GAP: f64 = 0.7;
/// The same character this close to itself is bold faked by drawing it twice.
const DUPLICATE_GAP: f64 = 0.1;

/// Fewer characters than this do not make a text page.
const MIN_CHARACTERS: usize = 10;
/// Smaller pictures, as a fraction of the page, are logos and ornaments.
const MIN_PICTURE: f64 = 0.03;

pub(crate) fn open(data: Vec<u8>, password: &str) -> Result<Pdf, Error> {
    let pdf = Pdf::new_with_password(data, password).map_err(|error| match error {
        LoadPdfError::Decryption(DecryptionError::PasswordProtected) => Error::Password,
        _ => Error::InvalidPdf,
    })?;
    if pdf.pages().is_empty() { Err(Error::InvalidPdf) } else { Ok(pdf) }
}

pub(crate) struct PageText {
    pub lines: Vec<Vec<Span>>,
    /// Where the page has images large enough to carry text.
    pub pictures: Vec<[f32; 4]>,
    unreadable: bool,
}

fn center_inside(inner: [f32; 4], outer: [f32; 4]) -> bool {
    let (x, y) = ((inner[0] + inner[2]) / 2.0, (inner[1] + inner[3]) / 2.0);
    (outer[0]..=outer[2]).contains(&x) && (outer[1]..=outer[3]).contains(&y)
}

impl PageText {
    /// The page's characters have no known meaning, or were drawn as shapes.
    pub fn needs_ocr(&self) -> bool {
        self.unreadable
    }

    /// Adds what OCR found inside the pictures and is not already text.
    pub fn with_pictures(self, recognized: Vec<Vec<Span>>) -> (Vec<Vec<Span>>, Source) {
        let mut spans: Vec<Span> = self.lines.iter().flatten().cloned().collect();
        let exact = spans.len();
        for span in recognized.into_iter().flatten() {
            let in_picture = self.pictures.iter().any(|picture| center_inside(span.bbox, *picture));
            let is_text = spans[..exact]
                .iter()
                .any(|text| center_inside(text.bbox, span.bbox) || center_inside(span.bbox, text.bbox));
            if in_picture && !is_text {
                spans.push(span);
            }
        }
        match exact {
            _ if spans.len() == exact => (self.lines, Source::Text),
            0 => (layout::into_lines(spans, |span| span.bbox), Source::Ocr),
            _ => (layout::into_lines(spans, |span| span.bbox), Source::Mixed),
        }
    }
}

pub(crate) fn read_text<'a>(page: &'a Page<'a>) -> PageText {
    let (width, height) = page.render_dimensions();
    let bounds = Rect::new(0.0, 0.0, f64::from(width), f64::from(height));
    let mut context = Context::new(
        page.initial_transform(true).to_kurbo(),
        bounds,
        &InterpreterCache::new(),
        page.xref(),
        InterpreterSettings::default(),
    );
    let mut collector = Collector { bounds, ..Collector::default() };
    interpret_page(page, &mut context, &mut collector);

    let Collector { mut level, turned, unmapped, pictures, has_shapes, .. } = collector;
    let characters = level.iter().filter(|glyph| !glyph.is_space()).count() + turned.len();
    let unreadable = unmapped * 10 > characters + unmapped
        || (has_shapes && pictures.is_empty() && characters < MIN_CHARACTERS);

    level_scripts(&mut level);
    let mut lines: Vec<_> = layout::into_lines(level, |glyph| glyph.bbox.map(|v| v as f32))
        .into_iter()
        .map(into_spans)
        .filter(|line| !line.is_empty())
        .collect();
    // Turned text has no place among the level lines: it goes last, in drawing order.
    if !turned.is_empty() {
        lines.push(vec![turned_span(&turned)]);
    }
    PageText { lines, pictures, unreadable }
}

struct PlacedGlyph {
    text: String,
    /// From a bit above the capitals to a bit below the baseline.
    bbox: [f64; 4],
    em: f64,
}

impl PlacedGlyph {
    fn is_space(&self) -> bool {
        self.text.trim().is_empty()
    }
}

fn union(a: [f32; 4], b: [f64; 4]) -> [f32; 4] {
    let b = b.map(|v| v as f32);
    [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
}

/// Moves superscripts and subscripts to the height of the character they follow,
/// so that "1st" stays in one line. Expects the glyphs in drawing order.
fn level_scripts(glyphs: &mut [PlacedGlyph]) {
    let mut base = 0;
    for i in 1..glyphs.len() {
        let (before, glyph) = (&glyphs[i - 1], &glyphs[i]);
        let em = glyphs[base].em;
        let touches = (glyph.bbox[0] - before.bbox[2]).abs() < em * WORD_GAP;
        let overlaps = glyph.bbox[1] < glyphs[base].bbox[3] && glyph.bbox[3] > glyphs[base].bbox[1];
        if touches && overlaps && glyph.em < em * 0.85 {
            let [_, y0, _, y1] = glyphs[base].bbox;
            glyphs[i].bbox[1] = y0;
            glyphs[i].bbox[3] = y1;
        } else {
            base = i;
        }
    }
}

fn into_spans(glyphs: Vec<PlacedGlyph>) -> Vec<Span> {
    let mut spans: Vec<Span> = vec![];
    let mut previous: Option<PlacedGlyph> = None;
    let mut after_space = false;
    for glyph in glyphs {
        if glyph.is_space() {
            after_space = true;
            continue;
        }
        let gap = previous.as_ref().map(|last| (glyph.bbox[0] - last.bbox[2]) / glyph.em.max(last.em));
        match (&previous, spans.last_mut()) {
            (Some(last), Some(_))
                if last.text == glyph.text
                    && (glyph.bbox[0] - last.bbox[0]).abs() < glyph.em * DUPLICATE_GAP =>
            {
                continue;
            }
            (_, Some(span)) if gap.is_some_and(|gap| gap < SPAN_GAP) => {
                let word_gap = if after_space { SPACE_GAP } else { WORD_GAP };
                if gap.is_some_and(|gap| gap > word_gap) {
                    span.text.push(' ');
                }
                span.text.push_str(&glyph.text);
                span.bbox = union(span.bbox, glyph.bbox);
            }
            _ => spans.push(Span {
                text: glyph.text.clone(),
                bbox: glyph.bbox.map(|v| v as f32),
                confidence: 1.0,
            }),
        }
        after_space = false;
        previous = Some(glyph);
    }
    spans
}

fn turned_span(glyphs: &[PlacedGlyph]) -> Span {
    let start = glyphs[0].bbox.map(|v| v as f32);
    Span {
        text: glyphs.iter().map(|glyph| glyph.text.as_str()).collect(),
        bbox: glyphs.iter().fold(start, |bbox, glyph| union(bbox, glyph.bbox)),
        confidence: 1.0,
    }
}

/// Takes the glyphs of a page and measures what else was drawn on it.
#[derive(Default)]
struct Collector {
    bounds: Rect,
    level: Vec<PlacedGlyph>,
    turned: Vec<PlacedGlyph>,
    unmapped: usize,
    pictures: Vec<[f32; 4]>,
    has_shapes: bool,
}

fn is_private(c: char) -> bool {
    c == '\u{fffd}' || ('\u{e000}'..='\u{f8ff}').contains(&c) || (c.is_control() && !c.is_whitespace())
}

impl<'a> Device<'a> for Collector {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, mode: &DrawMode) {
        // Invisible text is the OCR layer of another program, of unknown quality.
        if matches!(mode, DrawMode::Invisible) {
            return;
        }
        for placed in run.glyphs() {
            // Glyph space has 1000 units per em.
            let to_page = props.transform * placed.transform();
            let advance = match &**placed {
                Glyph::Outline(glyph) => glyph.advance_width(),
                Glyph::Type3(glyph) => glyph.advance_width(),
            };
            let origin = to_page * Point::ZERO;
            if !self.bounds.contains(origin) {
                continue;
            }
            let text = match placed.as_unicode() {
                Some(BfString::Char(c)) => c.to_string(),
                Some(BfString::String(s)) => s,
                None => String::new(),
            };
            if text.is_empty() || text.contains(is_private) {
                self.unmapped += 1;
                continue;
            }
            let end = to_page * Point::new(f64::from(advance.unwrap_or(500.0)), 0.0);
            let up = to_page * Point::new(0.0, 1000.0) - origin;
            let em = up.hypot();
            if em == 0.0 {
                continue;
            }
            let along = end - origin;
            if along.y.abs() <= along.x * 0.05 {
                let bbox = [origin.x, origin.y - em * 0.75, end.x, origin.y + em * 0.2];
                self.level.push(PlacedGlyph { text, bbox, em });
            } else {
                let far = end + up;
                let bbox = Rect::from_points(origin, far);
                let bbox = [bbox.x0, bbox.y0, bbox.x1, bbox.y1];
                self.turned.push(PlacedGlyph { text, bbox, em });
            }
        }
    }

    fn draw_image(&mut self, image: PdfImage<'a, '_>, props: ImageDrawProps<'a>) {
        let size = Rect::new(0.0, 0.0, f64::from(image.width()), f64::from(image.height()));
        let placed = props.transform.transform_rect_bbox(size).intersect(self.bounds);
        if placed.area() >= self.bounds.area() * MIN_PICTURE {
            self.pictures.push([placed.x0, placed.y0, placed.x1, placed.y1].map(|v| v as f32));
        }
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {
        self.has_shapes = true;
    }

    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}

/// Draws the page for OCR. Returns the pixels per point too.
pub(crate) fn rasterize<'a>(page: &'a Page<'a>) -> Result<(Image, f32), Error> {
    let (width, height) = page.render_dimensions();
    let side = width.max(height).max(1.0);
    let scale = (side * OCR_SCALE).clamp(MIN_OCR_SIDE, MAX_OCR_SIDE) / side;
    let pixmap = hayro::render(
        page,
        &RenderCache::new(),
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings { x_scale: scale, y_scale: scale, bg_color: WHITE },
    );
    let (width, height) = (usize::from(pixmap.width()), usize::from(pixmap.height()));
    let data = pixmap.data().iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    Ok((Image::from_rgb(width, height, data)?, scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn glyph(text: &str, x0: f64, x1: f64) -> PlacedGlyph {
        PlacedGlyph { text: text.to_string(), bbox: [x0, 0.0, x1, 10.0], em: 10.0 }
    }

    fn texts(glyphs: Vec<PlacedGlyph>) -> Vec<String> {
        into_spans(glyphs).into_iter().map(|span| span.text).collect()
    }

    #[test]
    fn spaces_lying_over_a_word_do_not_split_it() {
        let date = || vec![glyph("2", 0.0, 5.0), glyph(" ", 3.0, 5.5), glyph("3", 5.0, 10.0)];
        assert_eq!(texts(date()), ["23"]);
        let mut words = date();
        words.extend([glyph(" ", 10.0, 12.5), glyph("a", 12.0, 17.0)]);
        assert_eq!(texts(words), ["23 a"]);
    }

    #[test]
    fn gaps_separate_words_and_cells() {
        let at = |x: f64| vec![glyph("a", 0.0, 5.0), glyph("b", x, x + 5.0)];
        assert_eq!(texts(at(5.5)), ["ab"]);
        assert_eq!(texts(at(6.9)), ["a b"]);
        assert_eq!(texts(at(15.0)), ["a", "b"]);
    }

    #[test]
    fn bold_drawn_twice_is_read_once() {
        let digits = [("1", 0.0), ("1", 0.3), ("1", 5.0), ("1", 5.3)];
        assert_eq!(texts(digits.map(|(text, x)| glyph(text, x, x + 5.0)).into()), ["11"]);
    }

    #[test]
    fn superscripts_join_the_line_of_their_base() {
        let place = |text: &str, x: f64, y: f64, em: f64| PlacedGlyph {
            text: text.to_string(),
            bbox: [x, y - em * 0.75, x + em * 0.5, y + em * 0.2],
            em,
        };
        let mut glyphs = vec![
            place("1", 0.0, 10.0, 10.0),
            place("s", 5.0, 6.0, 6.0),
            place("t", 8.0, 6.0, 6.0),
            place("a", 14.0, 10.0, 10.0),
            // A small line right under it is not a subscript.
            place("z", 0.0, 18.0, 6.0),
        ];
        level_scripts(&mut glyphs);
        let lines = layout::into_lines(glyphs, |glyph| glyph.bbox.map(|v| v as f32));
        let lines: Vec<_> = lines.into_iter().map(texts).collect();
        assert_eq!(lines, [vec!["1st a"], vec!["z"]]);
    }
}
