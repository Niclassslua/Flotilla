//! Shrinks pictures before they travel: a full-size one could exceed a frame.

use std::io::Cursor;

use base64::{Engine, engine::general_purpose::STANDARD};
use flotilla_core::transcript::{DownsampledImage, ImageDownsampler};
use image::{DynamicImage, ImageFormat, ImageReader, Limits, codecs::jpeg::JpegEncoder};

const MAXIMUM_EDGE: u32 = 1600;

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    reader.decode().ok()
}

fn shrink(image: DynamicImage, edge: u32) -> DynamicImage {
    if image.width().max(image.height()) > edge { image.thumbnail(edge, edge) } else { image }
}

/// Phone marks are about 20pt, so 96px covers @3x.
pub fn project_icon(bytes: &[u8]) -> Option<Vec<u8>> {
    let mut output = Cursor::new(Vec::new());
    shrink(decode(bytes)?, 96).write_to(&mut output, ImageFormat::Png).ok()?;
    Some(output.into_inner())
}

pub struct PhoneImages;

impl ImageDownsampler for PhoneImages {
    fn downsample_file(&self, path: String) -> Option<DownsampledImage> {
        self.downsample_data(std::fs::read(path).ok()?)
    }

    fn downsample_data(&self, bytes: Vec<u8>) -> Option<DownsampledImage> {
        let image = shrink(decode(&bytes)?, MAXIMUM_EDGE).to_rgb8();
        let mut jpeg = Vec::new();
        image.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 60)).ok()?;
        Some(DownsampledImage { mime_type: "image/jpeg".into(), base64: STANDARD.encode(jpeg) })
    }
}
