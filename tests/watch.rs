use nuchdesk::core::model::Rect;
use nuchdesk::core::watch::{CELL, Frame};

const R: Rect = Rect { x: 100, y: 50, w: 64, h: 40 };

fn pixels(r: Rect, paint: &[(i32, i32)]) -> Vec<u8> {
    let mut b = vec![255u8; (r.w * r.h * 4) as usize];
    for (x, y) in paint {
        b[((y * r.w + x) * 4) as usize] = 0;
    }
    b
}

#[test]
fn same_pixels_are_no_change() {
    let a = Frame::from_bgra(R, &pixels(R, &[]));
    assert!(a.changed(&a.clone()).is_none());
}

#[test]
fn one_pixel_marks_its_cell_in_screen_coordinates() {
    let a = Frame::from_bgra(R, &pixels(R, &[]));
    let b = Frame::from_bgra(R, &pixels(R, &[(20, 3)]));
    let c = a.changed(&b).unwrap();
    assert_eq!(c.cells, 1);
    assert_eq!(c.area, Rect { x: 100 + CELL, y: 50, w: CELL, h: CELL });
}

#[test]
fn far_apart_changes_share_one_box_clipped_to_the_region() {
    let a = Frame::from_bgra(R, &pixels(R, &[]));
    let b = Frame::from_bgra(R, &pixels(R, &[(0, 0), (63, 39)]));
    let c = a.changed(&b).unwrap();
    assert_eq!((c.cells, c.area), (2, R));
}

#[test]
fn another_region_is_all_new() {
    let a = Frame::from_bgra(R, &pixels(R, &[]));
    let r2 = Rect { x: 0, ..R };
    let c = a.changed(&Frame::from_bgra(r2, &pixels(r2, &[]))).unwrap();
    assert_eq!((c.cells, c.area), (12, r2));
}
