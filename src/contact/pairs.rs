//! Exact necessary pair test. A relative translation lies in the Cartesian
//! product of two intervals. If one open forbidden convex region contains
//! all four corners, it also contains the rectangle. For concave parts a
//! few subdivisions can establish a cover by several convex regions.
use super::{Contacts, Key, Zone};
use crate::{
    geometry::{in_offset, twice_area},
    model::{Job, Point},
};

fn covered(zones: &[Zone], lo: Point, hi: Point, depth: u8, gap: i64) -> bool {
    let corners = [lo, [hi[0], lo[1]], [lo[0], hi[1]], hi];
    let mut union = 0;
    for z in zones {
        let mut mask = 0;
        for (i, &p) in corners.iter().enumerate() {
            if in_offset(&z.ring, p, gap) {
                mask |= 1 << i
            }
        }
        if mask == 15 {
            return true;
        }
        union |= mask;
    }
    if union != 15 || depth == 0 {
        return false;
    }
    let axis = usize::from(hi[1] - lo[1] > hi[0] - lo[0]);
    if hi[axis] == lo[axis] {
        return false;
    }
    let mid = lo[axis] + (hi[axis] - lo[axis]) / 2;
    let mut first = hi;
    let mut second = lo;
    first[axis] = mid;
    second[axis] = mid + 1;
    covered(zones, lo, first, depth - 1, gap) && covered(zones, second, hi, depth - 1, gap)
}

fn exact(job: &Job, cache: &Contacts, k: Key) -> bool {
    let original = &job.parts[k.0].shapes[k.1].outer;
    // A hull fallback is conservative for proposing positions, but cannot
    // prove an exclusion if the decomposition filled an inside corner.
    original.len() <= 12
        && cache.convex[&k].iter().map(|v| twice_area(v)).sum::<i128>() == twice_area(original)
}

pub(super) fn excluded(job: &Job, cache: &mut Contacts, id: usize, a: usize, b: usize) -> bool {
    let area = job.usable(id);
    for (va, s) in job.parts[a].shapes.iter().enumerate() {
        if !area.fits(s) {
            continue;
        }
        for (vb, t) in job.parts[b].shapes.iter().enumerate() {
            if !area.fits(t) {
                continue;
            }
            if s.w + t.w + job.gap <= area.w || s.h + t.h + job.gap <= area.h {
                return false;
            }
            let ka = (a, va);
            let kb = (b, vb);
            if !exact(job, cache, ka) || !exact(job, cache, kb) {
                return false;
            }
            cache.pair(ka, kb, job.gap);
            if cache.limited
                || !covered(
                    &cache.pairs[&(ka, kb)].zones,
                    [s.w - area.w, s.h - area.h],
                    [area.w - t.w, area.h - t.h],
                    4,
                    job.gap,
                )
            {
                return false;
            }
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn an_exact_clearance_is_still_an_option() {
        let square = [[0, 0], [5, 0], [5, 5], [0, 5]];
        let zones = [Zone::new(&square, &square, 2)];
        assert!(covered(&zones, [-6, -3], [6, 3], 4, 2));
        assert!(!covered(&zones, [-6, -3], [7, 3], 4, 2));
    }

    #[test]
    fn opposite_corners_are_not_a_certificate_for_a_union() {
        let dot = [[0, 0], [1, 0], [0, 1]];
        let zones = [
            Zone::new(&dot, &dot, 1),
            Zone::new(&[[9, 0], [10, 0], [9, 1]], &dot, 1),
        ];
        assert!(!covered(&zones, [0, 0], [9, 0], 4, 1));
    }
}
