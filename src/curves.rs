//! Explicit, bounded circular-arc conversion before the shared tick geometry.
//! A bulge belongs to the outgoing edge and is tan(signed sweep / 4).
use crate::geometry::{boundaries, ring};
use crate::model::{dimension, Job, Point, Request, SCALE};
use crate::output::Distance;
use num_bigint::{BigInt, Sign};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurveSpec {
    pub line: String,
    pub tolerance: f64,
    pub outline: Vec<f64>,
    #[serde(default)]
    pub holes: Vec<Vec<f64>>,
}

#[derive(Debug, Serialize)]
pub struct Approximation {
    pub max_error: Distance,
    pub required_gap: Distance,
    pub required_edge: Distance,
    pub contours: Vec<Converted>,
}

#[derive(Debug, Serialize)]
pub struct Converted {
    pub line: String,
    pub outline: Vec<[f64; 2]>,
    pub holes: Vec<Vec<[f64; 2]>>,
}

fn snap(x: f64) -> Result<f64, String> {
    // Resolve sub-microtick noise at half-tick ties consistently on native
    // and wasm. The safety budget includes more than this bias.
    let n = (x + 0.500001).floor() / SCALE as f64;
    dimension(n)?;
    Ok(n)
}

// Invert about the common endpoint O. An arc from O to A becomes
// a ray from A / |A|² in the direction of the tangent at O. The same
// formula covers a line (bulge zero). Test the rays exactly before a
// tolerance can erase a second crossing very close to the endpoint.
fn ray([x, y]: Point, bulge: f64) -> [BigInt; 2] {
    if bulge == 0. {
        return [x.into(), y.into()];
    }
    // Write the finite wire value as the dyadic p / 2^shift. Scaling the
    // direction by a positive denominator leaves all incidence tests exact.
    let bits = bulge.abs().to_bits();
    let exponent = (bits >> 52) as i32;
    let significand = (bits & ((1 << 52) - 1)) | (u64::from(exponent != 0) << 52);
    let power = exponent.max(1) - 1075;
    let shift = (-power).max(0) as usize;
    let sign = if bulge < 0. { -1 } else { 1 };
    let p = BigInt::from(sign * significand as i64) << power.max(0) as usize;
    let c = (BigInt::from(1) << (2 * shift)) - &p * &p;
    let s = p << (shift + 1);
    [&c * x + &s * y, &c * y - &s * x]
}

fn adjacent_cross(a: Point, u: f64, b: Point, v: f64) -> bool {
    let [ax, ay] = ray(a, u);
    let [bx, by] = ray(b, v);
    let squared = |[x, y]: Point| i128::from(x) * i128::from(x) + i128::from(y) * i128::from(y);
    let delta = |k: usize| i128::from(b[k]) * squared(a) - i128::from(a[k]) * squared(b);
    let (dx, dy) = (delta(0), delta(1));
    let det = (&ax * &by - &ay * &bx).sign();
    let t = (&by * dx - &bx * dy).sign();
    let s = (&ay * dx - &ax * dy).sign();
    if det == Sign::NoSign {
        // Parallel distinct rays never meet. Collinear rays are disjoint
        // only if their directions oppose and both point outwards.
        return s == Sign::NoSign
            && ((&ax * &bx + &ay * &by).sign() != Sign::Minus
                || (&ax * dx + &ay * dy).sign() != Sign::Minus);
    }
    (s == Sign::NoSign || s == det) && (t == Sign::NoSign || t == det)
}

fn adjacent_edges(points: &[Point], bulges: &[f64]) -> Result<(), String> {
    let n = points.len();
    let overlap = if n == 2 {
        // A two-arc ring shares both endpoints. Its arcs overlap precisely
        // when reversing one produces the other.
        bulges[0] == -bulges[1]
    } else {
        (0..n).any(|i| {
            let prev = (i + n - 1) % n;
            let from = |p: Point| [p[0] - points[i][0], p[1] - points[i][1]];
            let (u, v) = (-bulges[prev], bulges[i]);
            (u != 0. || v != 0.)
                && adjacent_cross(from(points[prev]), u, from(points[(i + 1) % n]), v)
        })
    };
    if overlap {
        return Err("Adjacent contour edges cross or overlap beyond their shared vertex.".into());
    }
    Ok(())
}

fn convert(data: &[[f64; 2]], bulges: &[f64], tolerance: i64) -> Result<Vec<[f64; 2]>, String> {
    let mut n = data.len();
    if n > 1 && data[0] == data[n - 1] {
        n -= 1;
    }
    if !(2..=64).contains(&n) || n != bulges.len() {
        return Err("Supply one outgoing bulge per distinct vertex, up to 64.".into());
    }
    let ticks = data[..n]
        .iter()
        .map(|&[x, y]| Ok([dimension(x)?, dimension(y)?]))
        .collect::<Result<Vec<Point>, String>>()?;
    let mut vertices = Vec::new();
    let mut source_edges = Vec::new();
    for (i, &b) in bulges.iter().enumerate() {
        let [x, y] = ticks[i];
        let [u, v] = ticks[(i + 1) % n];
        if (x, y) == (u, v) || !b.is_finite() {
            return Err("Use distinct arc endpoints and finite bulges.".into());
        }
        let dx = (u - x) as f64;
        let dy = (v - y) as f64;
        let chord = dx.hypot(dy);
        vertices.push(data[i]);
        source_edges.push(i);
        // The height of a sub-semicircular arc above its exact chord is
        // |b| * chord / 2. This also avoids a division by a tiny bulge.
        if b == 0. || (b.abs() < 1. && b.abs() * chord / 2. + 0.001 < tolerance as f64) {
            continue;
        }
        let sweep = 4. * b.atan();
        let radius = chord * (b.abs() + 1. / b.abs()) / 4.;
        let offset = (1. / b - b) / 4.;
        // Sagitta plus the maximum two-coordinate snap error (sqrt(0.5)
        // ticks) bounds deviation along the entire arc, not just vertices.
        let count = (2..=64)
            .find(|&m| {
                let a = sweep.abs() / (4. * m as f64);
                a <= std::f64::consts::FRAC_PI_4
                    && 2. * radius * a.sin().powi(2) + 0.708 < tolerance as f64
            })
            .ok_or("Arc tolerance requires more than 64 vertices.")?;
        if source_edges.len() + count - 1 + n - i - 1 > 64 {
            return Err("Arc tolerance requires more than 64 vertices.".into());
        }
        // Rotate about the circle center, using cos(a)-1 = -2 sin²(a/2)
        // to keep shallow curves accurate without subtracting large radii.
        let rx = -dx / 2. + dy * offset;
        let ry = -dy / 2. - dx * offset;
        for k in 1..count {
            let a = sweep * k as f64 / count as f64;
            let c = -2. * (a / 2.).sin().powi(2);
            let s = a.sin();
            vertices.push([
                snap(x as f64 + c * rx - s * ry)?,
                snap(y as f64 + s * rx + c * ry)?,
            ]);
            source_edges.push(i);
        }
    }
    adjacent_edges(&ticks, bulges)?;
    let polygon = ring(&vertices)?;
    if polygon.len() != vertices.len() {
        return Err("Arc rounding collapsed a contour edge.".into());
    }
    // A chord substitution must not hide a crossing between unrelated
    // features. Disallow overlapping uncertainty bands on disjoint edges.
    for (i, &a) in source_edges.iter().enumerate() {
        for (j, &b) in source_edges.iter().enumerate().skip(i + 1) {
            if a == b || a + 1 == b || (a == 0 && b + 1 == n) {
                continue;
            }
            let gap = tolerance * (i64::from(bulges[a] != 0.) + i64::from(bulges[b] != 0.));
            if gap > 0
                && boundaries(
                    &[polygon[i], polygon[(i + 1) % polygon.len()]],
                    &[polygon[j], polygon[(j + 1) % polygon.len()]],
                    gap + 1,
                )
            {
                return Err("Arc tolerance cannot separate these contour edges.".into());
            }
        }
    }
    Ok(vertices)
}

pub(crate) fn checked(
    mut request: Request,
    curves: &[CurveSpec],
) -> Result<(Job, Option<Approximation>), String> {
    if curves.is_empty() {
        return Job::checked(request).map(|j| (j, None));
    }
    if !matches!(request.process.as_str(), "laser" | "plasma" | "waterjet") || curves.len() > 48 {
        return Err("Only profile lines support circular arcs.".into());
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut max_error = 0;
    let mut outside_error = 0;
    let mut contours = Vec::new();
    for curve in curves {
        let tolerance = dimension(curve.tolerance)?;
        if tolerance <= 0 || !seen.insert(&curve.line) {
            return Err("Give each curved line one positive tolerance.".into());
        }
        let p = request
            .parts
            .iter_mut()
            .find(|p| p.id == curve.line)
            .ok_or_else(|| format!("Unknown curve line {}.", curve.line))?;
        if p.holes.len() > 8
            || p.holes.len() != curve.holes.len()
            || !curve
                .outline
                .iter()
                .chain(curve.holes.iter().flatten())
                .any(|&b| b != 0.)
        {
            return Err("Provide matching bulges for the outline and all openings, including at least one arc.".into());
        }
        p.outline = convert(&p.outline, &curve.outline, tolerance)?;
        let mut rings = vec![ring(&p.outline)?];
        for (h, bulges) in p.holes.iter_mut().zip(&curve.holes) {
            *h = convert(h, bulges, tolerance)?;
            let pts = ring(h)?;
            if rings
                .iter()
                .any(|other| boundaries(other, &pts, 2 * tolerance + 1))
            {
                return Err("Arc tolerance cannot separate these openings.".into());
            }
            rings.push(pts);
        }
        max_error = max_error.max(tolerance);
        if curve.outline.iter().any(|&b| b != 0.) {
            outside_error = outside_error.max(tolerance);
        }
        contours.push(Converted {
            line: p.id.clone(),
            outline: p.outline.clone(),
            holes: p.holes.clone(),
        });
    }
    let mut job = Job::checked(request)?;
    // Openings are reserved. Only uncertainty in an exterior contour
    // can change the space needed between parts or at a stock boundary.
    job.edge += outside_error;
    job.gap += 2 * outside_error;
    let report = Approximation {
        max_error: Distance(max_error),
        required_edge: Distance(job.edge),
        required_gap: Distance(job.gap),
        contours,
    };
    Ok((job, Some(report)))
}
