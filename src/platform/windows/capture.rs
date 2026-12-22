//! Screen capture with GDI, scaled down and encoded as JPEG.

use crate::core::model::Rect;
use crate::core::shot::scaled_size;
use windows::Win32::Graphics::Gdi::*;

/// The screen's pixels in `region`: rows from the top, 4 bytes (BGRX) per pixel.
pub fn grab(region: Rect) -> anyhow::Result<Vec<u8>> {
    let (w, h) = (region.w, region.h);
    anyhow::ensure!(w > 0 && h > 0, "empty capture area");
    let mut bgra = vec![0u8; (w * h * 4) as usize];
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let ok = BitBlt(mem, 0, 0, w, h, Some(screen), region.x, region.y, SRCCOPY | CAPTUREBLT);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down rows
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let rows = GetDIBits(mem, bmp, 0, h as u32, Some(bgra.as_mut_ptr() as *mut _), &mut info, DIB_RGB_COLORS);
        SelectObject(mem, old);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        ok?;
        anyhow::ensure!(rows == h, "screen capture failed");
    }
    Ok(bgra)
}

/// Paint `areas` (screen coordinates) black in pixels from `grab(region)`.
pub fn black_out(bgra: &mut [u8], region: Rect, areas: &[Rect]) {
    for r in areas.iter().filter_map(|r| r.intersect(&region)) {
        for y in (r.y - region.y)..(r.y - region.y + r.h) {
            let from = ((y * region.w + r.x - region.x) * 4) as usize;
            bgra[from..from + (r.w * 4) as usize].fill(0);
        }
    }
}

pub fn capture(region: Rect, blackout: &[Rect], max_width: u32, quality: u8) -> anyhow::Result<Vec<u8>> {
    let mut bgra = grab(region)?;
    black_out(&mut bgra, region, blackout);
    let (w, h) = (region.w, region.h);
    let rgb = image::RgbImage::from_raw(w as u32, h as u32, bgra.chunks_exact(4).flat_map(|p| [p[2], p[1], p[0]]).collect())
        .ok_or_else(|| anyhow::anyhow!("empty capture area"))?;
    let (sw, sh) = scaled_size(w as u32, h as u32, max_width);
    let img = if (sw, sh) == (w as u32, h as u32) {
        rgb
    } else {
        image::imageops::resize(&rgb, sw, sh, image::imageops::FilterType::Triangle)
    };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality.clamp(1, 100)).encode_image(&img)?;
    Ok(out)
}
