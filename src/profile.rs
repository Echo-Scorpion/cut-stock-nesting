use crate::geometry::{conflicts, shifted};
use crate::model::Shape;
use crate::saw::Rect;
use crate::solver::Placed;
use std::collections::BTreeSet;

pub struct Budget {
    left: usize,
    pub limited: bool,
}
impl Budget {
    pub fn new() -> Self {
        Self {
            left: 4_000_000,
            limited: false,
        }
    }
    fn spend(&mut self, n: usize) -> bool {
        if self.left < n {
            self.limited = true;
            self.left = 0;
            return false;
        }
        self.left -= n;
        true
    }
}

fn offsets(
    axis: usize,
    shape: &Shape,
    parts: &[Placed],
    gap: i64,
    low: i64,
    high: i64,
) -> BTreeSet<i64> {
    let mut set = BTreeSet::from([low, high]);
    let local: BTreeSet<_> = shape.outer.iter().map(|p| p[axis]).collect();
    let fixed: BTreeSet<_> = parts
        .iter()
        .flat_map(|p| p.ring.iter().map(|q| q[axis]))
        .collect();
    for anchor in fixed {
        for coord in &local {
            let x = anchor - *coord;
            for v in [x, x - gap, x + gap] {
                if v >= low && v <= high {
                    set.insert(v);
                }
            }
        }
    }
    set
}
// For each strip between consecutive vertex heights, the crossing edges are
// linear and ordered. Round inward at both ends to obtain rectangles strictly
// within a polygon's closed material envelope. These can only reject positions.
fn strips(ring: &[crate::model::Point], columns: bool) -> Vec<Rect> {
    let points: Vec<_> = ring
        .iter()
        .map(|&[x, y]| if columns { [y, x] } else { [x, y] })
        .collect();
    let mut ys: Vec<_> = points.iter().map(|p| p[1]).collect();
    ys.sort_unstable();
    ys.dedup();
    let mut boxes = vec![];
    for band in ys.windows(2) {
        let [a, b] = [band[0], band[1]];
        let mut crossing = vec![];
        for (mut p, mut q) in crate::geometry::edges(&points) {
            if p[1] > q[1] {
                std::mem::swap(&mut p, &mut q);
            }
            if q[1] > p[1] && p[1] <= a && q[1] >= b {
                crossing.push((p, q));
            }
        }
        // Rational points at the middle of the band determine edge order.
        crossing.sort_by(|(p, q), (s, t)| {
            let mid = |u: [i64; 2], v: [i64; 2]| {
                let h = (v[1] - u[1]) as i128;
                (
                    2 * u[0] as i128 * h + (a + b - 2 * u[1]) as i128 * (v[0] - u[0]) as i128,
                    h,
                )
            };
            let (x, y) = mid(*p, *q);
            let (u, v) = mid(*s, *t);
            (x * v).cmp(&(u * y))
        });
        for pair in crossing.chunks_exact(2) {
            let x_at = |(p, q): ([i64; 2], [i64; 2]), y: i64, ceil: bool| {
                let den = q[1] - p[1];
                let num = (y - p[1]) * (q[0] - p[0]);
                p[0] + if ceil {
                    -(-num).div_euclid(den)
                } else {
                    num.div_euclid(den)
                }
            };
            let count = if pair.iter().all(|(p, q)| p[0] == q[0]) {
                1
            } else {
                4
            };
            for i in 0..count {
                let lo = a + (b - a) * i / count;
                let hi = a + (b - a) * (i + 1) / count;
                let left = x_at(pair[0], lo, true).max(x_at(pair[0], hi, true));
                let right = x_at(pair[1], lo, false).min(x_at(pair[1], hi, false));
                if left < right && lo < hi {
                    boxes.push(Rect {
                        x: left,
                        y: lo,
                        w: right - left,
                        h: hi - lo,
                    });
                }
            }
        }
    }
    boxes.sort_by_key(|r| std::cmp::Reverse(r.area()));
    boxes.truncate(8);
    boxes
}

// An inexpensive fallback checks all bounding-box pockets first. Even an exhausted
// fine-search budget cannot prevent a later item using an obvious clear shelf.
fn pocket(shape: &Shape, parts: &[Placed], sheet: Rect, gap: i64, cols: bool) -> Option<Rect> {
    let mut xs = BTreeSet::from([sheet.x]);
    let mut ys = BTreeSet::from([sheet.y]);
    for p in parts {
        xs.insert(p.rect.x + p.rect.w + gap);
        ys.insert(p.rect.y + p.rect.h + gap);
    }
    let (a, b) = if cols { (xs, ys) } else { (ys, xs) };
    for i in a {
        for &j in &b {
            let (x, y) = if cols { (i, j) } else { (j, i) };
            if x + shape.w > sheet.x + sheet.w || y + shape.h > sheet.y + sheet.h {
                continue;
            }
            if parts.iter().all(|p| {
                let q = p.rect;
                x + shape.w + gap <= q.x
                    || q.x + q.w + gap <= x
                    || y + shape.h + gap <= q.y
                    || q.y + q.h + gap <= y
            }) {
                return Some(Rect {
                    x,
                    y,
                    w: shape.w,
                    h: shape.h,
                });
            }
        }
    }
    None
}

pub fn place(
    shape: &Shape,
    parts: &[Placed],
    sheet: Rect,
    gap: i64,
    columns: bool,
    budget: &mut Budget,
) -> Option<Rect> {
    if !sheet.fits(shape) {
        return None;
    }
    let fallback = pocket(shape, parts, sheet, gap, columns);
    if parts.is_empty() || budget.limited {
        return fallback;
    }
    if !budget.spend(shape.outer.len() * parts.iter().map(|p| p.ring.len()).sum::<usize>()) {
        return fallback;
    }
    let xs = offsets(0, shape, parts, gap, sheet.x, sheet.x + sheet.w - shape.w);
    let ys = offsets(1, shape, parts, gap, sheet.y, sheet.y + sheet.h - shape.h);
    let (major, minor) = if columns { (xs, ys) } else { (ys, xs) };
    let fixed: Vec<_> = parts
        .iter()
        .flat_map(|p| strips(&p.ring, columns))
        .collect();
    let mobile = strips(&shape.outer, columns);
    let stop = fallback.map(|r| if columns { (r.x, r.y) } else { (r.y, r.x) });
    let mut blocked = Vec::new();
    for a in major {
        if stop.is_some_and(|v| a > v.0) {
            return fallback;
        }
        if !budget.spend(1 + (mobile.len() * fixed.len() + minor.len()) / 8) {
            return fallback;
        }
        blocked.clear();
        // Any horizontal offset strictly inside a forbidden interval cannot
        // maintain the minimum web. Touching the endpoints is still tested.
        for u in &mobile {
            for v in &fixed {
                let dy = (a + u.y - v.y - v.h).max(v.y - a - u.y - u.h);
                if dy >= gap {
                    continue;
                }
                let clearance = if dy <= 0 { gap } else { 0 };
                blocked.push((v.x - u.x - u.w - clearance, v.x + v.w - u.x + clearance));
            }
        }
        blocked.sort_unstable();
        let mut at = 0;
        let mut end = i64::MIN;
        'next: for &b in &minor {
            if stop.is_some_and(|v| (a, b) >= v) {
                return fallback;
            }
            while at < blocked.len() && blocked[at].0 < b {
                end = end.max(blocked[at].1);
                at += 1;
            }
            if b < end {
                continue;
            }
            if !budget.spend(1 + parts.len()) {
                return fallback;
            }
            let (x, y) = if columns { (a, b) } else { (b, a) };
            let mut translated = None;
            for p in parts {
                let q = p.rect;
                if x + shape.w + gap <= q.x
                    || q.x + q.w + gap <= x
                    || y + shape.h + gap <= q.y
                    || q.y + q.h + gap <= y
                {
                    continue;
                }
                if !budget.spend(shape.outer.len() * p.ring.len()) {
                    return fallback;
                }
                let ring = translated.get_or_insert_with(|| shifted(&shape.outer, x, y));
                if conflicts(ring, &p.ring, gap) {
                    continue 'next;
                }
            }
            return Some(Rect {
                x,
                y,
                w: shape.w,
                h: shape.h,
            });
        }
    }
    fallback
}
