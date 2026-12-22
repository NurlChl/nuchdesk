//! Noticing that the screen changed without keeping or sending any picture:
//! a frame is one hash per small cell of the watched area.

use super::model::Rect;

/// Cell size in pixels.
pub const CELL: i32 = 16;

/// Up to this many cells (a blinking caret) do not count as movement.
pub const STILL_CELLS: usize = 6;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub region: Rect,
    cells: Vec<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Change {
    pub cells: usize,
    /// The box around every changed cell, in screen pixels.
    pub area: Rect,
}

fn cols(region: &Rect) -> usize {
    (region.w.max(0) as usize).div_ceil(CELL as usize)
}

impl Frame {
    /// `bgra` holds the region's rows from the top, 4 bytes per pixel.
    pub fn from_bgra(region: Rect, bgra: &[u8]) -> Frame {
        let (cols, rows) = (cols(&region), (region.h.max(0) as usize).div_ceil(CELL as usize));
        let mut cells = vec![0xcbf2_9ce4_8422_2325u64; cols * rows];
        for (y, row) in bgra.chunks_exact((region.w.max(1) * 4) as usize).enumerate() {
            let line = y / CELL as usize * cols;
            for (c, part) in row.chunks(CELL as usize * 4).enumerate() {
                let mut h = cells[line + c];
                for px in part.chunks_exact(4) {
                    // The fourth byte is unused by GDI and may hold anything.
                    h = (h ^ u32::from_le_bytes([px[0], px[1], px[2], 0]) as u64).wrapping_mul(0x0000_0100_0000_01b3);
                }
                cells[line + c] = h;
            }
        }
        Frame { region, cells }
    }

    /// What differs in `later`; None when nothing does.
    pub fn changed(&self, later: &Frame) -> Option<Change> {
        let r = later.region;
        if self.region != r {
            return Some(Change { cells: later.cells.len(), area: r });
        }
        let cols = cols(&r).max(1);
        let (mut n, mut x1, mut y1, mut x2, mut y2) = (0, i32::MAX, i32::MAX, 0, 0);
        for (i, (a, b)) in self.cells.iter().zip(&later.cells).enumerate() {
            if a != b {
                let (x, y) = ((i % cols) as i32, (i / cols) as i32);
                n += 1;
                (x1, y1, x2, y2) = (x1.min(x), y1.min(y), x2.max(x + 1), y2.max(y + 1));
            }
        }
        if n == 0 {
            return None;
        }
        let area = Rect { x: r.x + x1 * CELL, y: r.y + y1 * CELL, w: (x2 - x1) * CELL, h: (y2 - y1) * CELL };
        Some(Change { cells: n, area: area.intersect(&r)? })
    }
}

/// Whether going from one frame to the next is real movement.
pub fn moved(a: &Option<Frame>, b: &Option<Frame>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a.changed(b).is_some_and(|c| c.cells > STILL_CELLS),
        (None, None) => false,
        _ => true,
    }
}
