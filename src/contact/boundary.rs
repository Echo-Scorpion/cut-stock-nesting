//! Exact origin bounds for a part inside a convex surveyed remnant.
//! For a concave boundary use its hull only as a necessary bound. Every
//! candidate still passes the physical test against the original contour.
use super::orient;
use crate::geometry::edges;
use crate::model::Point;

// A plane [a,b,c] requires a*x + b*y >= c for the placement origin.
pub(super) struct Window {
    planes: Vec<[i128; 3]>,
    pub low: i64,
    pub high: i64,
}

fn restrict(bounds: &mut (i128, i128), a: i128, c: i128) {
    // Intersect a*t >= c with the current closed integer interval.
    if a > 0 {
        bounds.0 = bounds.0.max(-(-c).div_euclid(a));
    } else if a < 0 {
        bounds.1 = bounds.1.min((-c).div_euclid(-a));
    } else if c > 0 {
        *bounds = (1, 0);
    }
}

// For each integer y, x and -x each have an upper bound (m*y+k)/d.
// Between successive changes of the active bounds, the number of lattice
// positions is one plus the two floors. Summing that count lets us jump to
// a legal row without walking millions of ticks through a thin diagonal.
#[derive(Clone, Copy)]
struct Line {
    m: i128,
    k: i128,
    d: i128,
}

impl Line {
    fn numerator(self, y: i128) -> i128 {
        self.m * y + self.k
    }

    fn floors(self, start: i128, mut count: i128) -> i128 {
        let (mut a, mut b, mut d) = (self.m, self.numerator(start), self.d);
        let mut sum = 0;
        loop {
            // Remove all integral multiples before exchanging axes. The
            // Euclidean quotient also handles negative slopes and origins.
            sum += a.div_euclid(d) * count * (count - 1) / 2 + b.div_euclid(d) * count;
            a = a.rem_euclid(d);
            b = b.rem_euclid(d);
            let top = a * count + b;
            if top < d {
                return sum;
            }
            count = top / d;
            b = top % d;
            std::mem::swap(&mut a, &mut d);
        }
    }
}

impl Window {
    pub fn new(
        boundary: &[Point],
        outline: &[Point],
        edge: i64,
        flip: bool,
        lo: Point,
        hi: Point,
    ) -> Option<Self> {
        if boundary.is_empty() {
            return None;
        }
        // The monotone chain has a fixed positive winding. Even for a
        // notched remnant it retains the supporting slopes of its envelope.
        let boundary = super::hull(boundary.to_vec());
        let mut planes = vec![[1, 0, i128::from(lo[0])], [-1, 0, -i128::from(hi[0])]];
        for ([x, y], [u, v]) in edges(&boundary) {
            let normal = [y - v, u - x];
            let [a, b] = normal.map(i128::from);
            let slack = |[px, py]: Point| a * i128::from(px - x) + b * i128::from(py - y);
            // A normal distance has an integer numerator. Round the required
            // numerator up, preserving equality even on Pythagorean slopes.
            let squared = (a * a + b * b) * i128::from(edge).pow(2);
            let root = squared.isqrt();
            let trim = root + i128::from(root * root != squared);
            let limit = trim - outline.iter().copied().map(slack).min()?;
            let [a, b] = orient(normal, flip).map(i128::from);
            planes.push([a, b, limit]);
        }
        // Eliminate x. Each lower bound on x must not exceed any upper
        // bound. Project first over the reals, then round candidate rows.
        let mut heights = (i128::from(lo[1]), i128::from(hi[1]));
        for &[a, b, c] in &planes {
            if a == 0 {
                restrict(&mut heights, b, c);
            } else if a > 0 {
                for &[d, e, f] in &planes {
                    if d < 0 {
                        restrict(&mut heights, a * e - d * b, a * f - d * c);
                    }
                }
            }
        }
        if heights.0 > heights.1 {
            return Some(Self {
                planes,
                low: 1,
                high: 0,
            });
        }
        Some(Self {
            planes,
            low: heights.0 as i64,
            high: heights.1 as i64,
        })
    }

    // The bounding box contributes one finite limit on each side.
    fn active(&self, y: i128, side: i128, last: &mut i128) -> Line {
        let lines = || {
            self.planes
                .iter()
                .copied()
                .filter(|p| p[0] * side > 0)
                .map(|[a, b, c]| Line {
                    m: b,
                    k: -c,
                    d: a.abs(),
                })
        };
        let best = lines()
            .min_by(|u, v| {
                (u.numerator(y) * v.d)
                    .cmp(&(v.numerator(y) * u.d))
                    .then_with(|| (u.m * v.d).cmp(&(v.m * u.d)))
            })
            .expect("bounding box restricts both sides");
        for other in lines() {
            let rise = best.m * other.d - other.m * best.d;
            if rise > 0 {
                *last = (*last).min((other.k * best.d - best.k * other.d).div_euclid(rise));
            }
        }
        best
    }

    pub fn next_row(&self, start: i64) -> Option<i64> {
        let mut y = i128::from(start.max(self.low));
        let high = i128::from(self.high);
        while y <= high {
            if self.row(y as i64).is_some() {
                return Some(y as i64);
            }
            let mut last = high;
            let left = self.active(y, 1, &mut last);
            let right = self.active(y, -1, &mut last);
            debug_assert!(last >= y);
            // Real feasibility is guaranteed between low and high. A
            // fraction of a tick may nevertheless contain no integer x.
            let count = |n| n + left.floors(y, n) + right.floors(y, n);
            if count(last - y + 1) > 0 {
                let (mut lo, mut hi) = (y, last);
                while lo < hi {
                    let mid = lo + (hi - lo) / 2;
                    if count(mid - y + 1) > 0 {
                        hi = mid;
                    } else {
                        lo = mid + 1;
                    }
                }
                debug_assert!(self.row(lo as i64).is_some());
                return Some(lo as i64);
            }
            y = last + 1;
        }
        None
    }

    pub fn row(&self, y: i64) -> Option<(i64, i64)> {
        let mut bounds = (i128::MIN, i128::MAX);
        for &[a, b, c] in &self.planes {
            restrict(&mut bounds, a, c - b * i128::from(y));
            if bounds.0 > bounds.1 {
                return None;
            }
        }
        Some((bounds.0 as i64, bounds.1 as i64))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{shifted, within};

    #[test]
    fn summed_limits_match_each_tick_including_negative_slopes() {
        for m in -8..=8 {
            for k in -10..=10 {
                for d in 1..=9 {
                    let line = Line { m, k, d };
                    for start in [-11, 0, 13] {
                        for n in 0..=12 {
                            let exact = (start..start + n)
                                .map(|i| (m * i + k).div_euclid(d))
                                .sum::<i128>();
                            assert_eq!(line.floors(start, n), exact);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn long_thin_lattice_strip_finds_only_the_exact_tangent_rows() {
        let contour = [[0, 0], [20000, 13000], [20000, 26951], [0, 13951]];
        let shape = [[0, 0], [7024, 0], [7024, 7000], [0, 7000]];
        let window =
            Window::new(&contour, &shape, 1000, false, [1000, 1000], [11976, 18951]).unwrap();
        let mut count = 0;
        let mut y = window.low;
        while let Some(row) = window.next_row(y) {
            let (a, b) = window.row(row).unwrap();
            assert_eq!(a, b);
            count += 1;
            y = row + 1;
        }
        assert_eq!(count, 548);
    }

    #[test]
    fn convex_origin_windows_match_each_integral_translation() {
        let triangle = [[0, 0], [7, 0], [3, 5]];
        let angled = [[0, 0], [6, 0], [6, 1], [2, 1], [2, 3], [0, 3]];
        let boundaries = [
            vec![[0, 0], [32, 6], [0, 24]],
            vec![[16, 0], [32, 12], [16, 24], [0, 12]],
            vec![[0, 0], [0, 12], [16, 24], [32, 24], [32, 0]],
        ];
        for ring in boundaries {
            for shape in [triangle.as_slice(), angled.as_slice()] {
                for gap in [0, 1, 3, 5] {
                    for flip in [false, true] {
                        let hi = orient([32, 24], flip);
                        let window = Window::new(&ring, shape, gap, flip, [0, 0], hi).unwrap();
                        for y in 0..=hi[1] {
                            assert_eq!(
                                window.next_row(y),
                                (y..=hi[1]).find(|&r| window.row(r).is_some())
                            );
                            for x in 0..=hi[0] {
                                let [u, v] = orient([x, y], flip);
                                let expected = within(&ring, &shifted(shape, u, v), gap);
                                let fits = (window.low..=window.high).contains(&y)
                                    && window.row(y).is_some_and(|(a, b)| (a..=b).contains(&x));
                                assert_eq!(fits, expected, "({u},{v}) gap {gap} on {ring:?}");
                            }
                        }
                    }
                }
            }
        }
    }
}
