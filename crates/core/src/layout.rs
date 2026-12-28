//! Where the islands go: side by side, the whole row in the middle of the screen.

use crate::{rect, Rect};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Item<K> {
    pub kind: K,
    pub w: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Placed<K> {
    pub kind: K,
    pub x: f32,
    pub w: f32,
}

/// A row of islands, centred as a whole.
pub fn row<K: Clone>(items: &[Item<K>], width: f32, gap: f32) -> Vec<Placed<K>> {
    let total = items.iter().map(|i| i.w + gap).sum::<f32>() - gap;
    let mut x = ((width - total) / 2.0).round();
    let mut out = Vec::with_capacity(items.len());
    for i in items {
        out.push(Placed { kind: i.kind.clone(), x, w: i.w });
        x += i.w + gap;
    }
    out
}

/// One island of a row takes a different width and the others make room for it. `hold` says which
/// point of it stays where it was: 0 is the left edge, 1 the right one. Who no longer fits is left out.
pub fn grow<K: Clone + PartialEq>(row: &[Placed<K>], who: K, w: f32, hold: f32, width: f32, gap: f32, margin: f32) -> Vec<Placed<K>> {
    let Some(at) = row.iter().position(|p| p.kind == who) else { return row.to_vec() };
    let (old, last) = (&row[at], (width - margin - w).max(margin));
    let new = Placed { kind: old.kind.clone(), x: (old.x + (old.w - w) * hold).round().clamp(margin, last), w };
    let mut out = vec![new.clone()];
    let mut x = new.x;
    for p in row[..at].iter().rev() {
        x -= gap + p.w;
        if x < margin {
            break;
        }
        out.insert(0, Placed { kind: p.kind.clone(), x, w: p.w });
    }
    let mut x = new.x + new.w + gap;
    for p in &row[at + 1..] {
        if x + p.w > width - margin {
            break;
        }
        out.push(Placed { kind: p.kind.clone(), x, w: p.w });
        x += p.w + gap;
    }
    out
}

/// How many apps fit. With overflow one slot goes to the "more" button.
pub fn fit_apps(count: usize, slot: f32, pad: f32, room: f32) -> usize {
    let slots = ((room - pad) / slot).floor().max(1.0) as usize;
    if count <= slots {
        count
    } else {
        slots.saturating_sub(1)
    }
}

/// Where a dragged thing belongs, given the centres of all things in order (its own included).
/// A neighbour gives way only once the pointer passes its centre.
pub fn drop_index(centres: &[f32], from: usize, x: f32) -> usize {
    let mut i = from;
    while i + 1 < centres.len() && x > centres[i + 1] {
        i += 1;
    }
    while i > 0 && x < centres[i - 1] {
        i -= 1;
    }
    i
}

pub fn move_item<T>(v: &mut Vec<T>, from: usize, to: usize) {
    if from != to && from < v.len() && to < v.len() {
        let x = v.remove(from);
        v.insert(to, x);
    }
}

/// Where a window of that size goes when it is dropped at a point: around it, but never over the
/// edges of `work`, and no larger than that.
pub fn land(size: (f32, f32), at: (f32, f32), work: Rect) -> Rect {
    let (w, h) = (size.0.min(work.w), size.1.min(work.h));
    let within = |v: f32, a: f32, b: f32| v.clamp(a, b.max(a)).round();
    rect(within(at.0 - w / 2.0, work.x, work.right() - w), within(at.1 - h / 2.0, work.y, work.bottom() - h), w, h)
}

/// Magnetic snap zones when hauling a window preview or using tiling hotkeys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapZone {
    LeftHalf,
    RightHalf,
    TopHalf,
    BottomHalf,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
    Maximize,
    CenterFocus,
}

impl SnapZone {
    pub fn label(self) -> &'static str {
        match self {
            SnapZone::LeftHalf => "Left half",
            SnapZone::RightHalf => "Right half",
            SnapZone::TopHalf => "Top half",
            SnapZone::BottomHalf => "Bottom half",
            SnapZone::TopLeft => "Top left",
            SnapZone::TopRight => "Top right",
            SnapZone::BottomLeft => "Bottom left",
            SnapZone::BottomRight => "Bottom right",
            SnapZone::Maximize => "Maximize",
            SnapZone::CenterFocus => "Center focus",
        }
    }
}

/// Exact work-area rectangle for a given snap zone.
pub fn snap_rect(zone: SnapZone, work: Rect) -> Rect {
    let (hw, hh) = ((work.w / 2.0).round(), (work.h / 2.0).round());
    match zone {
        SnapZone::LeftHalf => rect(work.x, work.y, hw, work.h),
        SnapZone::RightHalf => rect(work.x + hw, work.y, work.w - hw, work.h),
        SnapZone::TopHalf => rect(work.x, work.y, work.w, hh),
        SnapZone::BottomHalf => rect(work.x, work.y + hh, work.w, work.h - hh),
        SnapZone::TopLeft => rect(work.x, work.y, hw, hh),
        SnapZone::TopRight => rect(work.x + hw, work.y, work.w - hw, hh),
        SnapZone::BottomLeft => rect(work.x, work.y + hh, hw, work.h - hh),
        SnapZone::BottomRight => rect(work.x + hw, work.y + hh, work.w - hw, work.h - hh),
        SnapZone::Maximize => work,
        SnapZone::CenterFocus => {
            let cw = (work.w * 0.68).round().max(640.0).min(work.w);
            let ch = (work.h * 0.84).round().max(480.0).min(work.h);
            work.center(cw, ch)
        }
    }
}

/// Detect whether pointer `at` is inside a magnetic edge/corner snap band of `work`.
pub fn snap_zone(at: (f32, f32), work: Rect) -> Option<(SnapZone, Rect)> {
    let edge = (work.w.min(work.h) * 0.045).clamp(32.0, 56.0);
    let corner = (work.w.min(work.h) * 0.14).clamp(96.0, 160.0);
    let dl = at.0 - work.x;
    let dr = work.right() - at.0;
    let dt = at.1 - work.y;
    let db = work.bottom() - at.1;
    if dl < -edge || dr < -edge || dt < -edge || db < -edge {
        return None;
    }
    let zone = if dt <= edge && dl <= corner || dl <= edge && dt <= corner {
        SnapZone::TopLeft
    } else if dt <= edge && dr <= corner || dr <= edge && dt <= corner {
        SnapZone::TopRight
    } else if db <= edge && dl <= corner || dl <= edge && db <= corner {
        SnapZone::BottomLeft
    } else if db <= edge && dr <= corner || dr <= edge && db <= corner {
        SnapZone::BottomRight
    } else if dt <= edge {
        SnapZone::Maximize
    } else if dl <= edge {
        SnapZone::LeftHalf
    } else if dr <= edge {
        SnapZone::RightHalf
    } else if db <= edge && (at.0 - work.cx()).abs() < work.w * 0.18 {
        SnapZone::CenterFocus
    } else {
        return None;
    };
    Some((zone, snap_rect(zone, work)))
}

/// Whether `now` lies inside the safe diagonal hover corridor from `from` toward `target`.
/// Prevents briefly crossing a neighbouring bar island from snapping the popover shut.
pub fn in_corridor(from: (f32, f32), now: (f32, f32), target: Rect) -> bool {
    let corners = [(target.x, target.y), (target.right(), target.y), (target.x, target.bottom()), (target.right(), target.bottom())];
    // Pick the two corners of `target` with widest angular spread from `from`.
    let (mut best_a, mut best_b, mut best_span) = (corners[0], corners[1], -1.0f32);
    for i in 0..corners.len() {
        for j in (i + 1)..corners.len() {
            let (ax, ay) = (corners[i].0 - from.0, corners[i].1 - from.1);
            let (bx, by) = (corners[j].0 - from.0, corners[j].1 - from.1);
            let denom = ax.hypot(ay) * bx.hypot(by);
            if denom < 1.0 {
                continue;
            }
            let cos = ((ax * bx + ay * by) / denom).clamp(-1.0, 1.0);
            let span = cos.acos();
            if span > best_span {
                (best_a, best_b, best_span) = (corners[i], corners[j], span);
            }
        }
    }
    point_in_triangle(now, from, best_a, best_b)
}

fn point_in_triangle(p: (f32, f32), a: (f32, f32), b: (f32, f32), c: (f32, f32)) -> bool {
    let cross = |u: (f32, f32), v: (f32, f32), w: (f32, f32)| (u.0 - w.0) * (v.1 - w.1) - (v.0 - w.0) * (u.1 - w.1);
    let d1 = cross(p, a, b);
    let d2 = cross(p, b, c);
    let d3 = cross(p, c, a);
    let neg = d1 < 0.0 || d2 < 0.0 || d3 < 0.0;
    let pos = d1 > 0.0 || d2 > 0.0 || d3 > 0.0;
    !(neg && pos)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_dropped_window_stays_on_its_screen() {
        let work = rect(-1920.0, 360.0, 1920.0, 1040.0);
        assert_eq!(land((800.0, 600.0), (-960.0, 880.0), work), rect(-1360.0, 580.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1919.0, 361.0), work), rect(-1920.0, 360.0, 800.0, 600.0));
        assert_eq!(land((800.0, 600.0), (-1.0, 1399.0), work), rect(-800.0, 800.0, 800.0, 600.0));
        assert_eq!(land((2560.0, 1400.0), (-5.0, 900.0), work), work);
    }
    fn it(k: char, w: f32) -> Item<char> {
        Item { kind: k, w }
    }
    fn even(p: &[Placed<char>]) -> bool {
        p.windows(2).all(|w| (w[1].x - w[0].x - w[0].w - 8.0).abs() < 1e-3)
    }
    #[test]
    fn the_row_is_centred_whatever_is_in_it() {
        for items in [vec![it('p', 230.0)], vec![it('s', 232.0), it('p', 230.0), it('a', 346.0), it('i', 96.0)], vec![it('p', 200.0), it('a', 300.0)]] {
            let p = row(&items, 1920.0, 8.0);
            let last = p.last().unwrap();
            assert!(even(&p) && p.len() == items.len(), "{p:?}");
            assert!((p[0].x - (1920.0 - last.x - last.w)).abs() <= 1.0, "{p:?}");
        }
    }
    #[test]
    fn neighbours_step_back_from_the_one_that_grows() {
        let r = row(&[it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1200.0, 8.0);
        let p = grow(&r, 'p', 400.0, 0.5, 1200.0, 8.0, 8.0);
        assert!(even(&p) && p.len() == 3);
        assert_eq!(p[1].x + 200.0, r[1].x + 100.0, "it stays over the same place");
        // The one at the end grows outwards and nobody has to move.
        let p = grow(&r, 's', 300.0, 1.0, 1200.0, 8.0, 8.0);
        assert_eq!((p[0].x + p[0].w, p[1], p[2]), (r[0].x + r[0].w, r[1], r[2]));
    }
    #[test]
    fn what_grows_stays_on_the_screen() {
        let r = row(&[it('w', 100.0), it('s', 200.0), it('p', 200.0), it('a', 300.0)], 1000.0, 8.0);
        let p = grow(&r, 's', 400.0, 1.0, 1000.0, 8.0, 8.0);
        assert_eq!(p[0], Placed { kind: 's', x: 8.0, w: 400.0 });
        assert!(even(&p) && p.last().unwrap().x + p.last().unwrap().w <= 992.0);
        assert_eq!(p.iter().map(|p| p.kind).collect::<String>(), "spa", "the outermost gives way");
    }
    #[test]
    fn overflow_keeps_room_for_more() {
        assert_eq!(fit_apps(5, 40.0, 10.0, 210.0), 5);
        assert_eq!(fit_apps(6, 40.0, 10.0, 210.0), 4);
        assert_eq!(fit_apps(3, 40.0, 10.0, 0.0), 0);
    }
    #[test]
    fn neighbours_wait_for_the_pointer() {
        let c = [20.0, 60.0, 100.0, 140.0];
        assert_eq!(drop_index(&c, 1, 95.0), 1);
        assert_eq!(drop_index(&c, 1, 101.0), 2);
        assert_eq!(drop_index(&c, 1, 500.0), 3);
        assert_eq!(drop_index(&c, 3, 19.0), 0);
        let mut v = vec![1, 2, 3, 4];
        move_item(&mut v, 0, 2);
        assert_eq!(v, [2, 3, 1, 4]);
    }
    #[test]
    fn magnetic_snap_zones_and_corridor() {
        let work = rect(0.0, 0.0, 1920.0, 1040.0);
        assert_eq!(snap_zone((10.0, 520.0), work).unwrap().0, SnapZone::LeftHalf);
        assert_eq!(snap_zone((1910.0, 520.0), work).unwrap().0, SnapZone::RightHalf);
        assert_eq!(snap_zone((960.0, 8.0), work).unwrap().0, SnapZone::Maximize);
        assert_eq!(snap_zone((10.0, 10.0), work).unwrap().0, SnapZone::TopLeft);
        assert_eq!(snap_zone((1910.0, 1030.0), work).unwrap().0, SnapZone::BottomRight);
        assert_eq!(snap_zone((960.0, 1032.0), work).unwrap().0, SnapZone::CenterFocus);
        assert!(snap_zone((960.0, 520.0), work).is_none());
        // Corridor check: point between bar anchor (500, 1000) and popup (400..700, 700..950)
        assert!(in_corridor((500.0, 1000.0), (540.0, 960.0), rect(400.0, 700.0, 300.0, 250.0)));
        assert!(!in_corridor((500.0, 1000.0), (100.0, 1000.0), rect(400.0, 700.0, 300.0, 250.0)));
    }
}
