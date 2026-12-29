//! Lengths are stored in thousandths of the job unit. All contact tests are integral.
use crate::model::{dimension, Point, Shape};

pub fn twice_area(ring: &[Point]) -> i128 {
    edges(ring)
        .map(|([x, y], [a, b])| x as i128 * b as i128 - y as i128 * a as i128)
        .sum::<i128>()
        .abs()
}

pub fn edges(ring: &[Point]) -> impl Iterator<Item = (Point, Point)> + '_ {
    ring.iter()
        .copied()
        .zip(ring.iter().copied().cycle().skip(1))
}

fn cross([x, y]: Point, [u, v]: Point, [a, b]: Point) -> i128 {
    (u - x) as i128 * (b - y) as i128 - (v - y) as i128 * (a - x) as i128
}
fn dot([x, y]: Point, [u, v]: Point, [a, b]: Point) -> i128 {
    (u - x) as i128 * (a - x) as i128 + (v - y) as i128 * (b - y) as i128
}
fn on_line(a: Point, b: Point, p: Point) -> bool {
    cross(a, b, p) == 0 && dot(p, a, b) <= 0
}
fn touch(a: Point, b: Point, c: Point, d: Point) -> bool {
    let (x, y, z, w) = (
        cross(a, b, c),
        cross(a, b, d),
        cross(c, d, a),
        cross(c, d, b),
    );
    if x == 0 && on_line(a, b, c)
        || y == 0 && on_line(a, b, d)
        || z == 0 && on_line(c, d, a)
        || w == 0 && on_line(c, d, b)
    {
        return true;
    }
    x.signum() * y.signum() < 0 && z.signum() * w.signum() < 0
}
fn close(p: Point, a: Point, b: Point, limit2: i128) -> bool {
    let projection = dot(a, b, p);
    let length2 = dot(a, b, b);
    if projection <= 0 {
        return dot(a, p, p) < limit2;
    }
    if projection >= length2 {
        return dot(b, p, p) < limit2;
    }
    let area = cross(a, b, p);
    area * area < limit2 * length2
}
fn contains(ring: &[Point], p: Point) -> bool {
    let mut inside = false;
    for (a, b) in edges(ring) {
        if on_line(a, b, p) {
            return true;
        }
        if (a[1] > p[1]) != (b[1] > p[1]) && (cross(a, b, p) > 0) == (b[1] > a[1]) {
            inside = !inside;
        }
    }
    inside
}
pub(crate) fn in_offset(ring: &[Point], p: Point, gap: i64) -> bool {
    let limit = i128::from(gap) * i128::from(gap);
    contains(ring, p) || edges(ring).any(|(a, b)| close(p, a, b, limit))
}
// Projection on either axis gives a lower bound on segment separation.
// With no required gap, shared endpoints must still reach the touch test.
#[inline]
fn separated(p: Point, q: Point, u: Point, v: Point, gap: i64) -> bool {
    let reach = gap.max(1) - 1;
    p[0].max(q[0]) + reach < u[0].min(v[0])
        || u[0].max(v[0]) + reach < p[0].min(q[0])
        || p[1].max(q[1]) + reach < u[1].min(v[1])
        || u[1].max(v[1]) + reach < p[1].min(q[1])
}

pub(crate) fn boundaries(a: &[Point], b: &[Point], gap: i64) -> bool {
    let d2 = gap as i128 * gap as i128;
    for (p, q) in edges(a) {
        for (u, v) in edges(b) {
            // Rings are closed. Each endpoint is the start of its next
            // segment, so these two tests visit every vertex-edge pair.
            if separated(p, q, u, v, gap) {
                continue;
            }
            if touch(p, q, u, v) || (gap > 0 && (close(p, u, v, d2) || close(u, p, q, d2))) {
                return true;
            }
        }
    }
    false
}
/// A part's holes stay unavailable to other parts, even when the other part fits.
pub fn conflicts(a: &[Point], b: &[Point], gap: i64) -> bool {
    boundaries(a, b, gap) || contains(a, b[0]) || contains(b, a[0])
}
/// Closed polygon containment. A vertex-only check would miss an edge
/// spanning a notch. Subdivide at collinear and grazing stock vertices and
/// use doubled coordinates to check exact midpoints, even on one-tick edges.
pub(crate) fn within(boundary: &[Point], part: &[Point], edge: i64) -> bool {
    if edge > 0 {
        return contains(boundary, part[0]) && !boundaries(boundary, part, edge);
    }
    if !part.iter().all(|&p| contains(boundary, p)) {
        return false;
    }
    let doubled: Vec<_> = boundary.iter().map(|&[x, y]| [x * 2, y * 2]).collect();
    let mut split = Vec::with_capacity(boundary.len() + 2);
    for (a, b) in edges(part) {
        split.clear();
        split.extend([a, b]);
        for (p, q) in edges(boundary) {
            if cross(a, b, p).signum() * cross(a, b, q).signum() < 0
                && cross(p, q, a).signum() * cross(p, q, b).signum() < 0
            {
                return false;
            }
            if p != a && p != b && on_line(a, b, p) {
                split.push(p);
            }
        }
        split.sort_unstable();
        for pair in split.windows(2) {
            if !contains(&doubled, [pair[0][0] + pair[1][0], pair[0][1] + pair[1][1]]) {
                return false;
            }
        }
    }
    true
}

pub(crate) fn ring(data: &[[f64; 2]]) -> Result<Vec<Point>, String> {
    if !(3..=65).contains(&data.len()) {
        return Err("Use 3 to 64 vertices in each contour.".into());
    }
    let mut v: Vec<_> = data
        .iter()
        .map(|[x, y]| Ok([dimension(*x)?, dimension(*y)?]))
        .collect::<Result<_, String>>()?;
    if v.first() == v.last() {
        v.pop();
    }
    let n = v.len();
    if !(3..=64).contains(&n) || twice_area(&v) == 0 {
        return Err("A contour must enclose area with 3 to 64 vertices.".into());
    }
    for (i, (a, b)) in edges(&v).enumerate() {
        let c = v[(i + 2) % n];
        if a == b || (cross(a, b, c) == 0 && dot(b, a, c) > 0) {
            return Err("A contour has an empty or retraced edge.".into());
        }
        for (j, (p, q)) in edges(&v).enumerate().skip(i + 2) {
            if !(i == 0 && j == n - 1) && touch(a, b, p, q) {
                return Err("A contour crosses or touches itself.".into());
            }
        }
    }
    Ok(v)
}
fn turn(p: Point, angle: i32) -> Point {
    let [x, y] = p;
    match angle {
        90 => [-y, x],
        180 => [-x, -y],
        270 => [y, -x],
        _ => [x, y],
    }
}
pub fn profiles(
    outer: &[[f64; 2]],
    inner: &[Vec<[f64; 2]>],
    angles: &[i32],
) -> Result<(Vec<Shape>, i128), String> {
    let original = ring(outer)?;
    if inner.len() > 8 {
        return Err("At most 8 holes are supported per part.".into());
    }
    let mut holes: Vec<Vec<Point>> = Vec::new();
    let mut area2 = twice_area(&original);
    for pts in inner {
        let h = ring(pts)?;
        if !contains(&original, h[0])
            || boundaries(&original, &h, 0)
            || holes.iter().any(|k| conflicts(&h, k, 0))
        {
            return Err(
                "Every hole must be strictly inside the outer ring and separate from other holes."
                    .into(),
            );
        }
        area2 -= twice_area(&h);
        holes.push(h);
    }
    let mut orientations = Vec::new();
    for &angle in angles {
        let points: Vec<Point> = original.iter().map(|&p| turn(p, angle)).collect();
        let xmin = points.iter().map(|p| p[0]).min().unwrap();
        let ymin = points.iter().map(|p| p[1]).min().unwrap();
        let normalize = |p: Point| [p[0] - xmin, p[1] - ymin];
        let x = points.iter().map(|p| p[0]).max().unwrap() - xmin;
        let y = points.iter().map(|p| p[1]).max().unwrap() - ymin;
        orientations.push(Shape {
            angle,
            w: x,
            h: y,
            outer: points.into_iter().map(normalize).collect(),
            holes: holes
                .iter()
                .map(|h| h.iter().map(|&p| normalize(turn(p, angle))).collect())
                .collect(),
        });
    }
    Ok((orientations, area2))
}

pub fn shifted(pts: &[Point], x: i64, y: i64) -> Vec<Point> {
    pts.iter().map(|p| [p[0] + x, p[1] + y]).collect()
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn touching_a_concave_stock_corner_does_not_authorize_a_bridge() {
        let stock = [
            [0, 0],
            [9, 0],
            [9, 8],
            [6, 8],
            [6, 3],
            [3, 3],
            [3, 8],
            [0, 8],
        ];
        assert!(within(&stock, &[[0, 0], [9, 0], [9, 3], [0, 3]], 0));
        assert!(!within(&stock, &[[0, 0], [9, 0], [9, 8], [0, 8]], 0));
        assert!(within(&stock, &[[1, 1], [8, 1], [8, 2], [1, 2]], 1));
        assert!(!within(&stock, &[[1, 1], [8, 1], [8, 3], [1, 3]], 1));
    }
    #[test]
    fn exact_segment_filter_keeps_contact_and_excludes_legal_tangencies() {
        let segment = ([0, 0], [3, 5]);
        for (x, gap, separate) in [(3, 0, false), (4, 0, true), (5, 3, false), (6, 3, true)] {
            let other = ([x, 5], [x + 2, 4]);
            assert_eq!(
                separated(segment.0, segment.1, other.0, other.1, gap),
                separate
            );
            assert_eq!(
                separated(other.1, other.0, segment.1, segment.0, gap),
                separate
            );
        }
    }

    #[test]
    fn filtered_boundaries_match_all_endpoint_tests() {
        fn raw(a: &[Point], b: &[Point], gap: i64) -> bool {
            let d = i128::from(gap).pow(2);
            edges(a).any(|(p, q)| {
                edges(b).any(|(u, v)| {
                    touch(p, q, u, v)
                        || close(p, u, v, d)
                        || close(q, u, v, d)
                        || close(u, p, q, d)
                        || close(v, p, q, d)
                })
            })
        }
        let shapes: &[&[Point]] = &[
            &[[0, 0], [6, 0], [6, 1], [1, 1], [1, 8], [0, 8]],
            &[[1, 0], [6, 3], [0, 8]],
            &[[0, 0], [7, 0], [7, 4], [0, 4]],
        ];
        for &a in shapes {
            for &b in shapes {
                for x in -9..=9 {
                    for y in -9..=9 {
                        let other = shifted(b, x, y);
                        for gap in [0, 1, 2, 4] {
                            assert_eq!(
                                boundaries(a, &other, gap),
                                raw(a, &other, gap),
                                "{a:?} {other:?} gap {gap}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn diagonal_clearance() {
        let p = [[0, 0], [12, 0], [0, 12]];
        let a = [[12, 12], [0, 12], [12, 0]];
        assert!(conflicts(&p, &shifted(&a, 1, 1), 2));
        assert!(!conflicts(&p, &shifted(&a, 2, 2), 2));
    }
    #[test]
    fn containment_in_either_direction() {
        let a = [[0, 0], [20, 0], [20, 20], [0, 20]];
        let b = [[2, 2], [4, 2], [2, 4]];
        assert!(conflicts(&a, &b, 1) && conflicts(&b, &a, 1));
    }
    #[test]
    fn exact_clearance_is_legal() {
        let a = [[0, 0], [4, 0], [4, 4], [0, 4]];
        assert!(!conflicts(&a, &shifted(&a, 7, 0), 3));
        assert!(conflicts(&a, &shifted(&a, 6, 0), 3));
    }
    #[test]
    fn self_intersection_nonzero_area() {
        assert!(ring(&[[0., 0.], [20., 9.], [3., 9.], [10., 0.]]).is_err());
    }
}
