//! Text recognition with the OCR engine built into Windows. Nothing leaves the PC.

use super::capture::{black_out, grab};
use crate::core::model::Rect;
use crate::core::pixels::{Line, split_words};
use windows::Graphics::Imaging::{BitmapPixelFormat, SoftwareBitmap};
use windows::Media::Ocr::OcrEngine;
use windows::Storage::Streams::DataWriter;

pub fn read(region: Rect, blackout: &[Rect]) -> anyhow::Result<Vec<Line>> {
    let mut bgra = grab(region)?;
    black_out(&mut bgra, region, blackout);
    let gray: Vec<u8> = bgra.chunks_exact(4).map(|p| ((p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8) as u8).collect();
    let img = image::GrayImage::from_raw(region.w as u32, region.h as u32, gray).ok_or_else(|| anyhow::anyhow!("empty capture area"))?;

    // Screen text is small for the engine; twice the size reads far better.
    let max = OcrEngine::MaxImageDimension()?;
    let side = img.width().max(img.height());
    let scale = if side * 2 <= max { 2.0 } else { (max as f32 / side as f32).min(1.0) };
    let img = if scale == 1.0 {
        img
    } else {
        let (w, h) = ((img.width() as f32 * scale) as u32, (img.height() as f32 * scale) as u32);
        image::imageops::resize(&img, w.max(1), h.max(1), image::imageops::FilterType::Triangle)
    };

    let engine = OcrEngine::TryCreateFromUserProfileLanguages()
        .map_err(|_| anyhow::anyhow!("no OCR language is installed in Windows (Settings > Language)"))?;
    let data = DataWriter::new()?;
    data.WriteBytes(img.as_raw())?;
    let bitmap = SoftwareBitmap::CreateCopyFromBuffer(&data.DetachBuffer()?, BitmapPixelFormat::Gray8, img.width() as i32, img.height() as i32)?;
    let result = engine.RecognizeAsync(&bitmap)?.join()?;

    let mut out = Vec::new();
    for line in result.Lines()? {
        let mut words = Vec::new();
        for w in line.Words()? {
            let r = w.BoundingRect()?;
            let px = |v: f32| (v / scale).round() as i32;
            words.push(Line {
                text: w.Text()?.to_string_lossy(),
                rect: Rect { x: region.x + px(r.X), y: region.y + px(r.Y), w: px(r.Width), h: px(r.Height) },
            });
        }
        out.extend(split_words(words));
    }
    Ok(out)
}
