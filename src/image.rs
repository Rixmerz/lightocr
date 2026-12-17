use std::io::Cursor;

use crate::{Error, MAX_PIXELS};

/// RGB, 8 bits per channel.
pub struct Image {
    width: usize,
    height: usize,
    data: Vec<u8>,
}

fn invalid(error: impl ToString) -> Error {
    Error::InvalidImage(error.to_string())
}

fn check_size(width: usize, height: usize) -> Result<(), Error> {
    match width.checked_mul(height) {
        Some(0) => Err(invalid("it has no pixels")),
        Some(pixels) if pixels <= MAX_PIXELS => Ok(()),
        _ => Err(Error::TooLarge),
    }
}

impl Image {
    pub fn from_rgb(width: usize, height: usize, data: Vec<u8>) -> Result<Self, Error> {
        check_size(width, height)?;
        if data.len() != width * height * 3 {
            return Err(invalid("the buffer does not match the size"));
        }
        Ok(Self { width, height, data })
    }

    pub fn width(&self) -> usize {
        self.width
    }

    pub fn height(&self) -> usize {
        self.height
    }

    pub(crate) fn from_png(bytes: &[u8]) -> Result<Self, Error> {
        let mut decoder = png::Decoder::new(Cursor::new(bytes));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().map_err(|error| match error {
            // On 32 bits the decoder rejects the size before it can be checked here.
            png::DecodingError::LimitsExceeded => Error::TooLarge,
            error => invalid(error),
        })?;
        let (width, height) = (reader.info().width as usize, reader.info().height as usize);
        check_size(width, height)?;
        let mut data = vec![0; reader.output_buffer_size()];
        let frame = reader.next_frame(&mut data).map_err(invalid)?;
        data.truncate(frame.buffer_size());
        // Transparent pixels are paper, not whatever color lies under them.
        let over_white =
            |color: u8, alpha: u8| 255 - ((255 - u32::from(color)) * u32::from(alpha) / 255) as u8;
        let data = match frame.color_type.samples() {
            1 => data.iter().flat_map(|&gray| [gray; 3]).collect(),
            2 => data.chunks_exact(2).flat_map(|p| [over_white(p[0], p[1]); 3]).collect(),
            3 => data,
            _ => data
                .chunks_exact(4)
                .flat_map(|p| [0, 1, 2].map(|channel| over_white(p[channel], p[3])))
                .collect(),
        };
        Self::from_rgb(width, height, data)
    }

    pub(crate) fn from_jpeg(bytes: &[u8]) -> Result<Self, Error> {
        use jpeg_decoder::PixelFormat;
        let mut decoder = jpeg_decoder::Decoder::new(bytes);
        decoder.read_info().map_err(invalid)?;
        let info = decoder.info().ok_or_else(|| invalid("no header"))?;
        let (width, height) = (usize::from(info.width), usize::from(info.height));
        check_size(width, height)?;
        let data = decoder.decode().map_err(invalid)?;
        let orientation = decoder.exif_data().and_then(exif_orientation).unwrap_or(1);
        let data = match info.pixel_format {
            PixelFormat::RGB24 => data,
            PixelFormat::L8 => data.iter().flat_map(|&gray| [gray; 3]).collect(),
            PixelFormat::L16 => data.chunks_exact(2).flat_map(|p| [p[0].max(p[1]); 3]).collect(),
            PixelFormat::CMYK32 => data
                .chunks_exact(4)
                .flat_map(|p| [0, 1, 2].map(|i| (u16::from(p[i]) * u16::from(p[3]) / 255) as u8))
                .collect(),
        };
        Ok(Self::from_rgb(width, height, data)?.oriented(orientation))
    }

    /// Turns the image upright. Phones store the photo as the sensor saw it.
    fn oriented(self, orientation: u16) -> Self {
        if !(2..=8).contains(&orientation) {
            return self;
        }
        let (w, h) = (self.width, self.height);
        let (width, height) = if orientation >= 5 { (h, w) } else { (w, h) };
        let mut data = Vec::with_capacity(self.data.len());
        for y in 0..height {
            for x in 0..width {
                let (sx, sy) = match orientation {
                    2 => (w - 1 - x, y),
                    3 => (w - 1 - x, h - 1 - y),
                    4 => (x, h - 1 - y),
                    5 => (y, x),
                    6 => (y, h - 1 - x),
                    7 => (w - 1 - y, h - 1 - x),
                    _ => (w - 1 - y, x),
                };
                let at = (sy * w + sx) * 3;
                data.extend_from_slice(&self.data[at..at + 3]);
            }
        }
        Self { width, height, data }
    }

    /// Bilinear sample of one channel; coordinates outside are clamped.
    pub(crate) fn sample(&self, x: f32, y: f32, channel: usize) -> f32 {
        let x = x.clamp(0.0, (self.width - 1) as f32);
        let y = y.clamp(0.0, (self.height - 1) as f32);
        let (x0, y0) = (x as usize, y as usize);
        let (x1, y1) = ((x0 + 1).min(self.width - 1), (y0 + 1).min(self.height - 1));
        let (fx, fy) = (x - x0 as f32, y - y0 as f32);
        let at = |x: usize, y: usize| f32::from(self.data[(y * self.width + x) * 3 + channel]);
        let top = at(x0, y0) * (1.0 - fx) + at(x1, y0) * fx;
        let bottom = at(x0, y1) * (1.0 - fx) + at(x1, y1) * fx;
        top * (1.0 - fy) + bottom * fy
    }
}

/// The orientation tag (0x0112) of the first directory of an EXIF block.
fn exif_orientation(exif: &[u8]) -> Option<u16> {
    let exif = exif.strip_prefix(b"Exif\0\0").unwrap_or(exif);
    let little = match exif.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let u16_at = |at: usize| {
        let bytes = exif.get(at..at + 2)?.try_into().ok()?;
        Some(if little { u16::from_le_bytes(bytes) } else { u16::from_be_bytes(bytes) })
    };
    let bytes = exif.get(4..8)?.try_into().ok()?;
    let start = if little { u32::from_le_bytes(bytes) } else { u32::from_be_bytes(bytes) };
    let start = usize::try_from(start).ok().filter(|&start| start < exif.len())?;
    (0..usize::from(u16_at(start)?))
        .map(|entry| start + 2 + entry * 12)
        .find(|&at| u16_at(at) == Some(0x0112))
        .and_then(|at| u16_at(at + 8))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exif(little: bool, orientation: u16) -> Vec<u8> {
        let two = |v: u16| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let four = |v: u32| if little { v.to_le_bytes() } else { v.to_be_bytes() };
        let mut out = if little { b"II".to_vec() } else { b"MM".to_vec() };
        out.extend(two(42));
        out.extend(four(8));
        out.extend(two(1));
        out.extend(two(0x0112));
        out.extend(two(3));
        out.extend(four(1));
        out.extend(two(orientation));
        out.extend(two(0));
        out
    }

    #[test]
    fn reads_exif_orientation_in_both_byte_orders() {
        assert_eq!(exif_orientation(&exif(true, 6)), Some(6));
        assert_eq!(exif_orientation(&exif(false, 8)), Some(8));
        assert_eq!(exif_orientation(b"II*\0\xff\xff\xff\xff"), None);
        assert_eq!(exif_orientation(b""), None);
    }

    #[test]
    fn turns_a_photo_upright() {
        let pixels = |image: &Image| image.data.iter().step_by(3).copied().collect::<Vec<_>>();
        let image = |orientation| {
            let data = [1, 2, 3, 4, 5, 6].iter().flat_map(|&v| [v; 3]).collect();
            Image::from_rgb(3, 2, data).unwrap().oriented(orientation)
        };
        assert_eq!(pixels(&image(3)), [6, 5, 4, 3, 2, 1]);
        let turned = image(6);
        assert_eq!((turned.width, turned.height), (2, 3));
        assert_eq!(pixels(&turned), [4, 1, 5, 2, 6, 3]);
        assert_eq!(pixels(&image(8)), [3, 6, 2, 5, 1, 4]);
    }

    #[test]
    fn rejects_huge_and_empty_images() {
        assert_eq!(check_size(100_000, 100_000), Err(Error::TooLarge));
        assert_eq!(check_size(usize::MAX, 2), Err(Error::TooLarge));
        assert!(check_size(0, 10).is_err());
    }
}
