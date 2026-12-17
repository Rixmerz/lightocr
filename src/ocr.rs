use rten::Model;
use rten_tensor::NdTensor;
use rten_tensor::prelude::*;

use crate::{Error, Image, Span, layout};

/// Longest side, in pixels, of the image the detector sees.
const DETECT_SIDE: f32 = 1280.0;
const MAX_UPSCALE: f32 = 1.5;
/// Both networks need sizes that are multiples of these.
const DETECT_STRIDE: f32 = 32.0;
const LINE_HEIGHT: usize = 48;
const MAX_LINE_WIDTH: usize = 3200;

const PIXEL_THRESHOLD: f32 = 0.25;
const REGION_THRESHOLD: f32 = 0.45;
const MIN_REGION_PIXELS: usize = 12;
/// The detector marks the core of the text; this grows it back to full height.
const UNCLIP: f32 = 1.6;

/// PP-OCR text detection and recognition (DB + CTC).
pub struct Ocr {
    detector: Model,
    recognizer: Model,
    characters: Vec<String>,
}

type Region = Vec<(f32, f32)>;

fn model(error: impl ToString) -> Error {
    Error::Model(error.to_string())
}

impl Ocr {
    /// `detector` and `recognizer` are ONNX files; `characters` has one entry per line.
    pub fn new(detector: Vec<u8>, recognizer: Vec<u8>, characters: &str) -> Result<Self, Error> {
        Ok(Self {
            detector: Model::load(detector).map_err(model)?,
            recognizer: Model::load(recognizer).map_err(model)?,
            characters: characters.lines().map(str::to_string).collect(),
        })
    }

    pub fn recognize(&self, image: &Image) -> Result<Vec<Vec<Span>>, Error> {
        let (width, height) = (image.width() as f32, image.height() as f32);
        let scale = (DETECT_SIDE / width.max(height)).min(MAX_UPSCALE);
        let fit = |side: f32| ((side * scale / DETECT_STRIDE).round().max(1.0) * DETECT_STRIDE) as usize;
        let (w, h) = (fit(width), fit(height));
        let to_image = (width / w as f32, height / h as f32);

        let regions = self.detect(image, w, h, to_image)?;
        let (sin, cos) = skew(&regions).sin_cos();
        let boxes = regions.iter().map(|region| upright_box(region, sin, cos)).collect();
        let mut lines = vec![];
        for line in layout::into_lines(boxes, |b: &[f32; 4]| *b) {
            let mut spans = vec![];
            for bbox in line {
                let map =
                    |u: f32, v: f32| ((u * cos - v * sin) * to_image.0, (u * sin + v * cos) * to_image.1);
                let (text, confidence) = self.read_line(image, bbox, to_image, map)?;
                if text.is_empty() {
                    continue;
                }
                let corners = [(0, 1), (2, 1), (0, 3), (2, 3)].map(|(x, y)| map(bbox[x], bbox[y]));
                let mut bbox = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
                for (x, y) in corners {
                    let (x, y) = (x.clamp(0.0, width), y.clamp(0.0, height));
                    bbox = [bbox[0].min(x), bbox[1].min(y), bbox[2].max(x), bbox[3].max(y)];
                }
                spans.push(Span { text, bbox, confidence });
            }
            if !spans.is_empty() {
                lines.push(spans);
            }
        }
        Ok(lines)
    }

    /// Connected regions of the detector's probability map, in its own pixels.
    fn detect(&self, image: &Image, w: usize, h: usize, to_image: (f32, f32)) -> Result<Vec<Region>, Error> {
        // The models were trained with BGR input.
        const MEAN: [f32; 3] = [0.406, 0.456, 0.485];
        const STD: [f32; 3] = [0.225, 0.224, 0.229];
        let mut input = NdTensor::<f32, 4>::zeros([1, 3, h, w]);
        for c in 0..3 {
            for y in 0..h {
                let sy = (y as f32 + 0.5) * to_image.1 - 0.5;
                for x in 0..w {
                    let sx = (x as f32 + 0.5) * to_image.0 - 0.5;
                    input[[0, c, y, x]] = (image.sample(sx, sy, 2 - c) / 255.0 - MEAN[c]) / STD[c];
                }
            }
        }
        let map: NdTensor<f32, 4> = self
            .detector
            .run_one(input.view().into(), None)
            .map_err(model)?
            .try_into()
            .map_err(|_| model("unexpected detector output"))?;
        if map.shape() != [1, 1, h, w] {
            return Err(model("unexpected detector output size"));
        }

        let mut seen = vec![false; w * h];
        let mut regions = vec![];
        for start in 0..w * h {
            if seen[start] || map[[0, 0, start / w, start % w]] < PIXEL_THRESHOLD {
                continue;
            }
            seen[start] = true;
            let mut pending = vec![start];
            let mut region = vec![];
            let mut sum = 0.0;
            while let Some(at) = pending.pop() {
                let (x, y) = (at % w, at / w);
                region.push((x as f32, y as f32));
                sum += map[[0, 0, y, x]];
                for ny in y.saturating_sub(1)..(y + 2).min(h) {
                    for nx in x.saturating_sub(1)..(x + 2).min(w) {
                        let next = ny * w + nx;
                        if !seen[next] && map[[0, 0, ny, nx]] >= PIXEL_THRESHOLD {
                            seen[next] = true;
                            pending.push(next);
                        }
                    }
                }
            }
            if region.len() >= MIN_REGION_PIXELS && sum / region.len() as f32 > REGION_THRESHOLD {
                regions.push(region);
            }
        }
        Ok(regions)
    }

    fn read_line(
        &self,
        image: &Image,
        bbox: [f32; 4],
        to_image: (f32, f32),
        map: impl Fn(f32, f32) -> (f32, f32),
    ) -> Result<(String, f32), Error> {
        let (bw, bh) = (bbox[2] - bbox[0], bbox[3] - bbox[1]);
        let ratio = (bw * to_image.0) / (bh * to_image.1);
        let width =
            ((LINE_HEIGHT as f32 * ratio / 8.0).ceil() as usize * 8).clamp(LINE_HEIGHT, MAX_LINE_WIDTH);
        let mut input = NdTensor::<f32, 4>::zeros([1, 3, LINE_HEIGHT, width]);
        for y in 0..LINE_HEIGHT {
            let v = bbox[1] + bh * (y as f32 + 0.5) / LINE_HEIGHT as f32;
            for x in 0..width {
                let (sx, sy) = map(bbox[0] + bw * (x as f32 + 0.5) / width as f32, v);
                for c in 0..3 {
                    input[[0, c, y, x]] = image.sample(sx, sy, 2 - c) / 127.5 - 1.0;
                }
            }
        }
        let scores: NdTensor<f32, 3> = self
            .recognizer
            .run_one(input.view().into(), None)
            .map_err(model)?
            .try_into()
            .map_err(|_| model("unexpected recognizer output"))?;
        let [_, steps, classes] = scores.shape();
        let best = (0..steps).map(|step| {
            (0..classes)
                .map(|class| (class, scores[[0, step, class]]))
                .max_by(|a, b| a.1.total_cmp(&b.1))
                .unwrap_or((0, 0.0))
        });
        Ok(self.decode(best))
    }

    /// CTC: repeated classes are one character and class 0 separates them.
    fn decode(&self, best: impl Iterator<Item = (usize, f32)>) -> (String, f32) {
        let mut text = String::new();
        let (mut sum, mut count, mut previous) = (0.0, 0, 0);
        for (class, score) in best {
            if class != previous && class != 0 {
                // The class after the last character is the space.
                text.push_str(self.characters.get(class - 1).map_or(" ", String::as_str));
                sum += score;
                count += 1;
            }
            previous = class;
        }
        (text.trim().to_string(), if count == 0 { 0.0 } else { sum / count as f32 })
    }
}

/// Angle of the page: the median over elongated regions, weighted by size.
fn skew(regions: &[Region]) -> f32 {
    let mut angles: Vec<(f32, usize)> = regions
        .iter()
        .filter_map(|region| {
            let n = region.len() as f32;
            let mx = region.iter().map(|p| p.0).sum::<f32>() / n;
            let my = region.iter().map(|p| p.1).sum::<f32>() / n;
            let (mut xx, mut yy, mut xy) = (0.0, 0.0, 0.0);
            for (x, y) in region {
                let (dx, dy) = (x - mx, y - my);
                xx += dx * dx;
                yy += dy * dy;
                xy += dx * dy;
            }
            (xx > yy * 60.0).then(|| (0.5 * (2.0 * xy).atan2(xx - yy), region.len()))
        })
        .collect();
    angles.sort_by(|a, b| a.0.total_cmp(&b.0));
    let total: usize = angles.iter().map(|angle| angle.1).sum();
    let mut seen = 0;
    for (angle, weight) in angles {
        seen += weight;
        if seen * 2 >= total {
            return angle;
        }
    }
    0.0
}

/// Bounding box in axes turned by the page's angle, grown to cover the whole text.
fn upright_box(region: &Region, sin: f32, cos: f32) -> [f32; 4] {
    let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
    for (x, y) in region {
        let (u, v) = (x * cos + y * sin, y * cos - x * sin);
        b = [b[0].min(u), b[1].min(v), b[2].max(u + 1.0), b[3].max(v + 1.0)];
    }
    let (w, h) = (b[2] - b[0], b[3] - b[1]);
    let grow = w * h * UNCLIP / (2.0 * (w + h));
    [b[0] - grow, b[1] - grow, b[2] + grow, b[3] + grow]
}
