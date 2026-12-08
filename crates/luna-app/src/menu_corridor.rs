//! Hover corridor & safe-triangle helper for cascaded menus so moving diagonally or across
//! the gap from a parent row into an open submenu never closes or flickers prematurely.

#[derive(Clone, Copy)]
pub(in crate::app) struct CascadeRects {
    pub surf_x: f32,
    pub surf_y: f32,
    pub main_local: (f32, f32, f32, f32),
    pub sub_local: (f32, f32, f32, f32),
    pub row_y_local: (f32, f32),
}

fn in_rect_tuple(pt: (f32, f32), r: (f32, f32, f32, f32)) -> bool {
    pt.0 >= r.0 && pt.0 < r.0 + r.2 && pt.1 >= r.1 && pt.1 < r.1 + r.3
}

fn cross(o: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
}

fn in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let (d1, d2, d3) = (cross(p, a, b), cross(p, b, c), cross(p, c, a));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

pub(in crate::app) fn should_keep_cascade_sub(
    pt: (f32, f32),
    prev_pt: Option<(f32, f32)>,
    r: CascadeRects,
) -> bool {
    let main_r = (
        r.surf_x + r.main_local.0,
        r.surf_y + r.main_local.1,
        r.main_local.2,
        r.main_local.3,
    );
    let sub_r = (
        r.surf_x + r.sub_local.0,
        r.surf_y + r.sub_local.1,
        r.sub_local.2,
        r.sub_local.3,
    );
    if in_rect_tuple(pt, sub_r) {
        return true;
    }
    let sub_on_right = sub_r.0 >= main_r.0 + main_r.2 * 0.5;
    let (bx0, bx1) = if sub_on_right {
        (main_r.0 + main_r.2 - 2.0, sub_r.0 + 2.0)
    } else {
        (sub_r.0 + sub_r.2 - 2.0, main_r.0 + 2.0)
    };
    let by0 = (main_r.1 + r.row_y_local.0).min(sub_r.1) - 4.0;
    let by1 = (main_r.1 + r.row_y_local.1).max(sub_r.1 + sub_r.3) + 4.0;
    if pt.0 >= bx0 && pt.0 <= bx1 && pt.1 >= by0 && pt.1 <= by1 {
        return true;
    }
    if let Some(prev) = prev_pt {
        let moving_toward = if sub_on_right {
            pt.0 > prev.0
        } else {
            pt.0 < prev.0
        };
        if moving_toward && in_rect_tuple(pt, main_r) {
            let near_x = if sub_on_right {
                sub_r.0
            } else {
                sub_r.0 + sub_r.2
            };
            if in_triangle(
                pt,
                prev,
                (near_x, sub_r.1 - 8.0),
                (near_x, sub_r.1 + sub_r.3 + 8.0),
            ) {
                return true;
            }
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::{should_keep_cascade_sub, CascadeRects};

    #[test]
    fn keeps_submenu_open_across_gap_padding_and_safe_triangle() {
        let cr = CascadeRects {
            surf_x: 100.0,
            surf_y: 100.0,
            main_local: (0.0, 0.0, 200.0, 320.0),
            sub_local: (202.0, 80.0, 160.0, 210.0),
            row_y_local: (84.0, 116.0),
        };
        assert!(should_keep_cascade_sub(
            (301.0, 200.0),
            Some((290.0, 200.0)),
            cr
        ));
        assert!(should_keep_cascade_sub(
            (310.0, 182.0),
            Some((301.0, 195.0)),
            cr
        ));
        assert!(should_keep_cascade_sub(
            (260.0, 235.0),
            Some((240.0, 200.0)),
            cr
        ));
        assert!(!should_keep_cascade_sub(
            (240.0, 235.0),
            Some((240.0, 200.0)),
            cr
        ));
    }
}
