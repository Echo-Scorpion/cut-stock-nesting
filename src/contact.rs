//! Polygon contact search. Each convex component of A - B, expanded by the
//! requested separation, excludes an interval of translations at each height.
//! Exact tick intervals preserve legal tangencies. The geometry predicates
//! recheck each accepted placement, and the common audit replays the plan.
use crate::{
    geometry::{conflicts, edges, shifted, twice_area},
    model::{Job, Point, Shape},
    saw::Rect,
    solver::{Missing, Placed, Plan},
};
use std::collections::BTreeMap;
mod boundary;
mod pairs;
mod repair;
mod support;

fn cross(a: Point, b: Point, c: Point) -> i64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn hull(mut v: Vec<Point>) -> Vec<Point> {
    v.sort_unstable();
    v.dedup();
    let mut h = Vec::with_capacity(2 * v.len());
    for rev in [false, true] {
        let start = h.len();
        for i in 0..v.len() {
            let p = if rev { v[v.len() - i - 1] } else { v[i] };
            while h.len() >= start + 2 && cross(h[h.len() - 2], h[h.len() - 1], p) <= 0 {
                h.pop();
            }
            h.push(p);
        }
        h.pop();
    }
    h
}
fn decompose(ring: &[Point]) -> Vec<Vec<Point>> {
    let mut pts = ring.to_vec();
    let signed: i128 = edges(ring)
        .map(|([x, y], [a, b])| i128::from(x) * i128::from(b) - i128::from(y) * i128::from(a))
        .sum();
    if signed < 0 {
        pts.reverse()
    }
    let mut pieces = vec![];
    while pts.len() > 3 {
        let n = pts.len();
        let corners = |i: usize| (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        if (0..n).all(|i| {
            let (a, b, c) = corners(i);
            cross(a, b, c) >= 0
        }) {
            break;
        }
        let Some(i) = (0..n).find(|&i| {
            let (a, b, c) = corners(i);
            cross(a, b, c) > 0
                && pts.iter().all(|&p| {
                    p == a
                        || p == b
                        || p == c
                        || cross(a, b, p) < 0
                        || cross(b, c, p) < 0
                        || cross(c, a, p) < 0
                })
        }) else {
            // A conservative hull may miss an opportunity. It never authorizes a collision.
            return vec![hull(ring.to_vec())];
        };
        let (a, b, c) = corners(i);
        pieces.push(vec![a, b, c]);
        pts.remove(i);
    }
    pieces.push(pts);
    // Adjacent ears with a convex union share a single swept interval.
    for i in (1..pieces.len()).rev() {
        for j in 0..i {
            if pieces[i].iter().filter(|p| pieces[j].contains(p)).count() < 2 {
                continue;
            }
            let h = hull(pieces[i].iter().chain(&pieces[j]).copied().collect());
            if twice_area(&h) == twice_area(&pieces[i]) + twice_area(&pieces[j]) {
                pieces[j] = h;
                pieces.swap_remove(i);
                break;
            }
        }
    }
    pieces
}

#[derive(Clone, Copy)]
struct Edge {
    from_y: i64,
    to_y: i64,
    dx: i64,
    dy: i64,
    base: i64,
}

impl Edge {
    // The hull is counterclockwise. For integer tick (X,Y), a strict
    // distance below gap on the outward side of the supporting line means
    // dy*X < dy*x + dx*(Y-y) + gap*sqrt(dx²+dy²). Precompute the largest
    // integer strictly below the radical. Equality is a legal tangent.
    fn offset([x, y]: Point, [u, v]: Point, gap: i64) -> Option<Self> {
        let (dx, dy) = (u - x, v - y);
        // Horizontal supports are at the extreme rows.
        if dy == 0 {
            return None;
        }
        if dx == 0 {
            return Some(Self {
                from_y: y.min(v),
                to_y: y.max(v),
                dx,
                dy,
                base: x + dy.signum() * (gap - 1),
            });
        }
        // Lengths and separations are bounded by the checked dimensions.
        // The squared products require i128, all linear terms fit i64.
        let norm = i128::from(dx).pow(2) + i128::from(dy).pow(2);
        let threshold = (i128::from(gap).pow(2) * norm - 1).isqrt() as i64;
        let base = dy * x - dx * y + threshold;

        // Project the two endpoints onto y after the normal shift
        // -dx*gap/sqrt(norm), rounding inwards to the first and last row.
        let square = (i128::from(dx) * i128::from(gap)).pow(2);
        let floor = (square / norm).isqrt();
        let ceil = floor + i128::from(floor * floor * norm != square);
        let (start, end) = if dx > 0 {
            (-floor, -ceil)
        } else {
            (ceil, floor)
        };
        Some(Self {
            from_y: y.min(v) + start as i64,
            to_y: y.max(v) + end as i64,
            dx,
            dy,
            base,
        })
    }
}
struct Zone {
    ring: Vec<Point>,
    sides: Vec<Edge>,
    min_y: i64,
    max_y: i64,
    radius: i64,
}
impl Zone {
    fn new(a: &[Point], b: &[Point], gap: i64) -> Self {
        let ring = hull(
            a.iter()
                .flat_map(|p| b.iter().map(move |q| [p[0] - q[0], p[1] - q[1]]))
                .collect(),
        );
        let min_y = ring.iter().map(|p| p[1]).min().unwrap() - gap;
        let max_y = ring.iter().map(|p| p[1]).max().unwrap() + gap;
        debug_assert!(gap > 0);
        let sides = edges(&ring)
            .filter_map(|(p, q)| Edge::offset(p, q, gap))
            .collect();
        Self {
            ring,
            sides,
            min_y,
            max_y,
            radius: gap,
        }
    }
    /// Strictly forbidden integer translations. The endpoints at exactly
    /// the requested gap remain legal, including along a slanted edge.
    #[inline]
    fn span(&self, dy: i64) -> Option<(i64, i64)> {
        if dy <= self.min_y || dy >= self.max_y {
            return None;
        }
        let mut low = i64::MAX;
        let mut high = i64::MIN;
        for e in &self.sides {
            if dy < e.from_y || dy > e.to_y {
                continue;
            }
            if e.dx == 0 {
                if e.dy > 0 {
                    high = high.max(e.base);
                } else {
                    low = low.min(e.base);
                }
            } else {
                let n = e.base + e.dx * dy;
                if e.dy > 0 {
                    high = high.max(n.div_euclid(e.dy));
                } else {
                    low = low.min(-n.div_euclid(-e.dy));
                }
            }
        }
        for &[vx, vy] in &self.ring {
            let a = (dy - vy).abs();
            if a < self.radius {
                // Open disc. Subtracting one squared tick excludes exact
                // clearance without discarding any strictly interior tick.
                let d = if a == 0 {
                    self.radius - 1
                } else {
                    (self.radius * self.radius - a * a - 1).isqrt()
                };
                low = low.min(vx - d);
                high = high.max(vx + d);
            }
        }
        (low <= high).then_some((low, high))
    }
}

type Key = (usize, usize);
struct Sweep {
    first: usize,
    zones: Vec<Zone>,
    levels: Vec<i64>,
}

// A translation changes only the relative scan height. Keep a bounded
// per-job table so repeated sweeps do not recompute tangent circles.
// A collision evicts one entry and can never substitute another span.
#[derive(Clone, Copy)]
struct CachedRow {
    zone: usize,
    height: i64,
    span: Option<(i64, i64)>,
}

#[derive(Default)]
struct Rows(Vec<CachedRow>);

impl Rows {
    fn span(&mut self, id: usize, z: &Zone, y: i64) -> Option<(i64, i64)> {
        if y <= z.min_y || y >= z.max_y {
            return None;
        }
        if self.0.is_empty() {
            return z.span(y);
        }
        let index =
            ((y as u64).wrapping_mul(0x9e3779b97f4a7c15) >> 52) as usize ^ ((id * 37) & 4095);
        let entry = &mut self.0[index];
        if entry.zone != id || entry.height != y {
            *entry = CachedRow {
                zone: id,
                height: y,
                span: z.span(y),
            };
        }
        entry.span
    }

    fn enable(&mut self) {
        self.0.resize(
            4096,
            CachedRow {
                zone: usize::MAX,
                height: 0,
                span: None,
            },
        );
    }
}

struct Contacts {
    convex: BTreeMap<Key, Vec<Vec<Point>>>,
    pairs: BTreeMap<(Key, Key), Sweep>,
    rows: Rows,
    work: usize,
    limited: bool,
}
fn orient(p: Point, flip: bool) -> Point {
    if flip {
        [p[1], p[0]]
    } else {
        p
    }
}
impl Contacts {
    fn new(job: &Job, flip: bool) -> Self {
        let mut convex = BTreeMap::new();
        for (i, p) in job.parts.iter().enumerate() {
            for (v, s) in p.shapes.iter().enumerate() {
                let pts: Vec<_> = s.outer.iter().map(|&p| orient(p, flip)).collect();
                convex.insert((i, v), decompose(&pts));
            }
        }
        Self {
            convex,
            pairs: BTreeMap::new(),
            rows: Rows::default(),
            work: 0,
            limited: false,
        }
    }
    fn pair(&mut self, a: Key, b: Key, gap: i64) {
        if self.limited || self.pairs.contains_key(&(a, b)) {
            return;
        }
        let n = self.convex[&a].len() * self.convex[&b].len();
        self.work += n * 50;
        if n > 256 || self.work > 2_500_000 || self.pairs.len() >= 2048 {
            self.limited = true;
            return;
        }
        let mut zones = vec![];
        for u in &self.convex[&a] {
            for v in &self.convex[&b] {
                zones.push(Zone::new(u, v, gap));
            }
        }
        let mut levels = vec![];
        for z in &zones {
            levels.extend([z.min_y, z.max_y]);
            for &[_, y] in &z.ring {
                levels.extend([y - gap, y + gap]);
            }
        }
        levels.sort_unstable();
        levels.dedup();
        // Pair construction above limits every sweep to 256 zones.
        let first = self.pairs.len() * 256;
        self.pairs.insert(
            (a, b),
            Sweep {
                first,
                zones,
                levels,
            },
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ends {
    Near,
    Far,
    Both,
}

fn opposing(
    cache: &mut Contacts,
    job: &Job,
    item: Key,
    sheet: usize,
    fixed: &[Placed],
    flip: bool,
) -> [Option<Rect>; 2] {
    if job.stocks[sheet].surface.empty() {
        scan(cache, job, item, sheet, fixed, flip, Ends::Both)
    } else {
        // Surveyed edges and workholding add direction-specific probes.
        [false, true].map(|right| proposal(cache, job, item, sheet, fixed, flip, right))
    }
}

fn proposal(
    cache: &mut Contacts,
    job: &Job,
    item: Key,
    sheet: usize,
    fixed: &[Placed],
    flip: bool,
    right: bool,
) -> Option<Rect> {
    let end = if right { Ends::Far } else { Ends::Near };
    scan(cache, job, item, sheet, fixed, flip, end)[0]
}

// Replace a union of closed, forbidden tick intervals by its complement
// inside the usable span. The free intervals are disjoint, so reversing
// them finds the far end even when exclusion zones contain one another.
fn free_intervals(ranges: &mut Vec<(i64, i64)>, mut first: i64, last: i64) {
    ranges.sort_unstable();
    let mut count = 0;
    for i in 0..ranges.len() {
        let (lo, hi) = ranges[i];
        if first < lo {
            ranges[count] = (first, (lo - 1).min(last));
            count += 1;
        }
        first = first.max(hi + 1);
        if first > last {
            break;
        }
    }
    ranges.truncate(count);
    if first <= last {
        ranges.push((first, last));
    }
}

// Cache a pair in local coordinates. The same forbidden intervals are used
// for every occurrence and every sheet, translated by the fixed placement.
fn scan(
    cache: &mut Contacts,
    job: &Job,
    item: Key,
    sheet: usize,
    fixed: &[Placed],
    flip: bool,
    ends: Ends,
) -> [Option<Rect>; 2] {
    let mut found = [None; 2];
    let right = ends == Ends::Far;
    let count = if ends == Ends::Both { 2 } else { 1 };
    let shape = &job.parts[item.0].shapes[item.1];
    let area = job.usable(sheet);
    if !area.fits(shape) || cache.limited {
        return found;
    }
    let [x0, y0] = orient([area.x, area.y], flip);
    let [xmax, ymax] = orient([area.x + area.w - shape.w, area.y + area.h - shape.h], flip);
    let gap = job.gap;
    let mut levels = vec![y0, ymax];
    let mut anchors = vec![];
    let surface = &job.stocks[sheet].surface;
    if fixed.is_empty() && surface.empty() {
        for (side, candidate) in found[..count].iter_mut().enumerate() {
            let [x, y] = orient([if right || side == 1 { xmax } else { x0 }, y0], flip);
            *candidate = Some(Rect {
                x,
                y,
                w: shape.w,
                h: shape.h,
            });
        }
        return found;
    }
    let window = boundary::Window::new(
        &surface.boundary,
        &shape.outer,
        job.edge,
        flip,
        [x0, y0],
        [xmax, ymax],
    );
    let (low, high) = window.as_ref().map_or((y0, ymax), |w| (w.low, w.high));
    if low > high {
        return found;
    }
    if !surface.empty() {
        // Integer origins near a projected vertex may straddle a very thin
        // slice. Sample both sides and the central row before exact replay.
        levels.extend([
            low,
            low + 1,
            (low + high) / 2,
            (low + high + 1) / 2,
            high - 1,
            high,
        ]);
        anchors.extend([(xmax - x0) / 2, (xmax - x0 + 1) / 2]);
    }
    for (vertices, margin) in std::iter::once((&surface.boundary, job.edge))
        .chain(surface.keepouts.iter().map(|v| (v, gap)))
    {
        for &p in vertices {
            let [a, b] = orient(p, flip);
            for &q in &shape.outer {
                let [u, v] = orient(q, flip);
                for d in [-margin, 0, margin] {
                    let x = a - u + d;
                    if (x0..=xmax).contains(&x) {
                        anchors.push(if right { xmax - x } else { x - x0 });
                    }
                    levels.push(b - v + d);
                }
            }
        }
    }
    anchors.sort_unstable();
    anchors.dedup();
    for q in fixed {
        cache.pair((q.line, q.variant), item, gap);
        if cache.limited {
            return found;
        }
    }
    if cache.work > 5000 && cache.rows.0.is_empty() {
        cache.rows.enable();
    }
    let mut zones = Vec::with_capacity(fixed.len());
    let mh = orient([shape.w, shape.h], flip)[1];
    for p in fixed {
        let [a, b] = orient([p.rect.x, p.rect.y], flip);
        let h = orient([p.rect.w, p.rect.h], flip)[1];
        levels.extend([b, b + h + gap, b - mh - gap, b + h - mh]);
        let sweep = &cache.pairs[&((p.line, p.variant), item)];
        levels.extend(sweep.levels.iter().map(|v| b + v));
        for (i, z) in sweep.zones.iter().enumerate() {
            zones.push((a, b, sweep.first + i, z));
        }
    }
    levels.retain(|&v| v >= low && v <= high);
    levels.sort_unstable();
    levels.dedup();
    if let Some(w) = &window {
        // Project contact events to the next row containing an integer
        // origin. Empty convex strips are rejected without a tick scan.
        let Some(first) = w.next_row(low) else {
            return found;
        };
        if levels.len() <= 128 {
            let mut next = first;
            levels.retain_mut(|y| {
                if *y > next {
                    let Some(row) = w.next_row(*y) else {
                        return false;
                    };
                    next = row;
                }
                *y = next;
                true
            });
            levels.dedup();
        } else if let Err(i) = levels.binary_search(&first) {
            levels.insert(i, first);
        }
    }
    let mut ranges = Vec::with_capacity(zones.len() + 1);
    'height: for y in levels {
        cache.work += zones.len() + 1;
        if cache.work > 2_500_000 {
            cache.limited = true;
            return found;
        }
        let (first, last) = if let Some(w) = &window {
            let Some((min_x, max_x)) = w.row(y) else {
                continue;
            };
            if right {
                (xmax - max_x, xmax - min_x)
            } else {
                (min_x - x0, max_x - x0)
            }
        } else {
            (0, xmax - x0)
        };
        ranges.clear();
        for &(a, b, id, z) in &zones {
            if let Some((lo, hi)) = cache.rows.span(id, z, y - b) {
                if a + lo <= x0 && a + hi >= xmax {
                    continue 'height;
                }
                if a + lo > xmax || a + hi < x0 {
                    continue;
                }
                if right {
                    ranges.push((xmax - a - hi, xmax - a - lo))
                } else {
                    ranges.push((a + lo - x0, a + hi - x0))
                }
            }
        }
        free_intervals(&mut ranges, first, last);
        for (side, slot) in found[..count].iter_mut().enumerate() {
            if slot.is_some() {
                continue;
            }
            let reverse = side == 1;
            'gap: for i in 0..ranges.len() {
                let (start, stop) = if reverse {
                    let (lo, hi) = ranges[ranges.len() - 1 - i];
                    (xmax - x0 - hi, xmax - x0 - lo)
                } else {
                    ranges[i]
                };
                // A tangent can round a tick outwards. Retry one tick in,
                // then check surveyed anchors before moving to another gap.
                let inner = anchors.partition_point(|&p| p <= start + 1);
                let more = anchors[inner..].iter().copied().take_while(|&p| p <= stop);
                for offset in (start..=(start + 1).min(stop)).chain(more) {
                    cache.work += 1 + shape.outer.len()
                        * (surface.boundary.len()
                            + surface.keepouts.iter().map(Vec::len).sum::<usize>());
                    if cache.work > 2_500_000 {
                        cache.limited = true;
                        return found;
                    }
                    let a = if right || reverse {
                        xmax - offset
                    } else {
                        x0 + offset
                    };
                    let [x, y] = orient([a, y], flip);
                    let spot = Rect {
                        x,
                        y,
                        w: shape.w,
                        h: shape.h,
                    };
                    if job.clear(shape, spot, fixed, sheet) {
                        *slot = Some(spot);
                        break 'gap;
                    }
                }
            }
        }
        if found[..count].iter().all(Option::is_some) {
            break;
        }
    }
    found
}

impl Job {
    fn clear(&self, shape: &Shape, r: Rect, fixed: &[Placed], sheet: usize) -> bool {
        let mut pts = None;
        if !self.stocks[sheet].surface.empty() {
            let points = shifted(&shape.outer, r.x, r.y);
            if !self.physical_fit(sheet, &points) {
                return false;
            }
            pts = Some(points);
        }
        fixed.iter().all(|p| {
            let q = p.rect;
            r.x + r.w + self.gap <= q.x
                || q.x + q.w + self.gap <= r.x
                || r.y + r.h + self.gap <= q.y
                || q.y + q.h + self.gap <= r.y
                || !conflicts(
                    &p.ring,
                    pts.get_or_insert_with(|| shifted(&shape.outer, r.x, r.y)),
                    self.gap,
                )
        })
    }
    fn contact_pass(
        &self,
        cache: &mut Contacts,
        order: &[(usize, u32)],
        flip: bool,
        right: bool,
        style: u8,
        mask: u64,
    ) -> Plan {
        let mut trial = self.blank();
        let mut candidates = Vec::with_capacity(self.stocks.len());
        for &(line, copy) in order {
            candidates.clear();
            candidates.extend(
                (0..self.stocks.len()).filter(|&i| mask & (1 << i) != 0 && self.allows(i, line)),
            );
            candidates.sort_by_key(|&i| (trial.boards[i].parts.is_empty(), self.stock_priority(i)));
            let mut placed = false;
            for &i in &candidates {
                let row = &trial.boards[i].parts;
                let usable = self.usable(i);
                let mut best = None;
                let mut best_key = None;
                for (v, s) in self.parts[line].shapes.iter().enumerate() {
                    if let Some(r) = proposal(cache, self, (line, v), i, row, flip, right) {
                        let [a, b] = orient([r.x - usable.x, r.y - usable.y], flip);
                        let [w, h] = orient([r.w, r.h], flip);
                        let space = orient([usable.w, usable.h], flip)[0];
                        let a = if right { space - w - a } else { a };
                        let key = match style {
                            0 => (b + h, a, b, w, s.angle),
                            1 => (b, a, b + h, w, s.angle),
                            2 => (b + h, a + w, b, a, s.angle),
                            3 => (b, a, -h, w, s.angle),
                            _ => (b + h, a, b, w, -s.angle),
                        };
                        if best_key.is_none_or(|old| key < old) {
                            best_key = Some(key);
                            best = Some((r, v));
                        }
                    }
                }
                if let Some((rect, v)) = best {
                    trial.boards[i].parts.push(Placed {
                        line,
                        copy,
                        variant: v,
                        rect,
                        ring: shifted(&self.parts[line].shapes[v].outer, rect.x, rect.y),
                    });
                    placed = true;
                    break;
                }
                if trial.boards[i].parts.is_empty() && candidates.len() > 1 && cache.limited {
                    break;
                }
            }
            if !placed {
                trial.missing.push(Missing {
                    line,
                    copy,
                    reason: self.reason(line, cache.limited),
                })
            }
        }
        trial.limited = cache.limited;
        trial.missing.sort_by_key(|m| (m.line, m.copy));
        trial
    }

    // Uniform grids need no contact map. Compare occupied footprints before
    // stopping at the stock bound. A grid says nothing about the feasibility
    // of other rotations or a smaller sheet, so keep the normal fallback.
    fn rectangular_grid(&self, catalog: &crate::stocksets::Catalog) -> Option<Plan> {
        if self.parts.len() != 1 || self.copies < 2 {
            return None;
        }
        let shapes = &self.parts[0].shapes;
        let first = &shapes[0];
        if twice_area(&first.outer) != 2 * i128::from(first.w) * i128::from(first.h) {
            return None;
        }
        let &(cost, _) = catalog.targets.first()?;
        if !catalog.cheapest(Some(cost)) || !catalog.proven(Some(cost)) {
            return None;
        }
        let n = self.copies as i64;
        let mut best = None;
        for &(price, mask) in &catalog.targets {
            if price != cost {
                break;
            }
            if mask.count_ones() != 1 {
                continue;
            }
            let id = mask.trailing_zeros() as usize;
            if !self.stocks[id].surface.empty() || !self.allows(id, 0) {
                continue;
            }
            let u = self.usable(id);
            for (variant, shape) in shapes.iter().enumerate() {
                for cols in 1..=n {
                    let rows = (n + cols - 1) / cols;
                    let w = cols * (shape.w + self.gap) - self.gap;
                    let h = rows * (shape.h + self.gap) - self.gap;
                    if w <= u.w && h <= u.h {
                        let key = (i128::from(w) * i128::from(h), id, variant, cols);
                        if best.is_none_or(|other| key < other) {
                            best = Some(key);
                        }
                    }
                }
            }
        }
        let (_, id, variant, cols) = best?;
        let u = self.usable(id);
        let shape = &shapes[variant];
        let mut plan = self.blank();
        plan.passes = 1;
        for i in 0..n {
            let x = u.x + i % cols * (shape.w + self.gap);
            let y = u.y + i / cols * (shape.h + self.gap);
            plan.boards[id].parts.push(Placed {
                line: 0,
                copy: i as u32 + 1,
                variant,
                rect: Rect {
                    x,
                    y,
                    w: shape.w,
                    h: shape.h,
                },
                ring: shifted(&shape.outer, x, y),
            });
        }
        Some(plan)
    }

    pub(crate) fn profiles_search(&self) -> (Plan, &'static str, bool) {
        use crate::stocksets::{Catalog, Cost};
        let mut catalog = Catalog::new(self);
        if let Some(grid) = self.rectangular_grid(&catalog) {
            return (grid, "rectangular_grid", true);
        }
        let mut caches = [None, None];
        let mut best: Option<Plan> = None;
        let mut best_cost = None;
        let mut best_rank = None;
        let mut passes = 0;
        let mut method = "contact_search";
        let mut limited = false;
        let scans = [
            (6, true, false, 3),
            (0, true, false, 0),
            (0, false, false, 0),
            (1, true, false, 0),
            (3, true, false, 0),
            (2, false, false, 2),
            (3, false, false, 1),
            (4, true, false, 3),
            (1, true, true, 1),
            (2, true, false, 4),
            (0, true, true, 2),
            (0, false, true, 3),
            (5, false, false, 0),
        ];
        let orders: Vec<_> = (0..7).map(|pass| self.order(pass)).collect();
        // Try complete physical sets in policy order before opening the
        // first attractive remnant. Always allow the unrestricted fallback.
        let all = self
            .stocks
            .iter()
            .enumerate()
            .filter(|(_, s)| s.available)
            .fold(0u64, |mask, (i, _)| mask | (1 << i));
        let limit = if self.copies <= 12 { 8 } else { 3 };
        let targets = catalog
            .targets
            .iter()
            .take(limit)
            .filter(|(_, mask)| *mask != all)
            .map(|&(cost, mask)| (Some(cost), mask))
            .chain(std::iter::once((None, all)));
        'sets: for (cost, mask) in targets {
            if let (Some(goal), Some(incumbent)) = (cost, best_cost) {
                if goal >= incumbent {
                    continue;
                }
            }
            let trials = if cost.is_none() || self.copies <= 8 {
                scans.len()
            } else {
                6
            };
            for &(order, flip, right, style) in scans.iter().take(trials) {
                let cache = caches[flip as usize].get_or_insert_with(|| Contacts::new(self, flip));
                if cache.limited {
                    continue;
                }
                let candidate = self.contact_pass(cache, &orders[order], flip, right, style, mask);
                limited |= candidate.limited;
                passes += 1;
                let rank = self.rank(&candidate);
                if best_rank.as_ref().is_none_or(|previous| rank < *previous) {
                    best_rank = Some(rank);
                    best_cost = Cost::of(self, &candidate);
                    best = Some(candidate);
                    if catalog.cheapest(best_cost) {
                        break 'sets;
                    }
                }
                if cost.is_some() && best_cost.is_some_and(|c| Some(c) <= cost) {
                    break;
                }
            }
        }
        let mut best = best.expect("at least one profile pass");
        let mut repairs = 0;
        if !catalog.cheapest(best_cost) || !catalog.proven(best_cost) {
            let (additional, nodes, capped) =
                repair::repair(self, &mut caches, &mut catalog, best_cost);
            limited |= capped || caches.iter().flatten().any(|c| c.limited);
            repairs = nodes;
            if let Some(candidate) = additional {
                best_cost = Cost::of(self, &candidate);
                best = candidate;
                method = "contact_repair";
                passes += 1;
            }
        }
        if !catalog.cheapest(best_cost) {
            let previous = self.solve();
            limited |= previous.limited;
            passes += previous.passes;
            if self.rank(&previous) < self.rank(&best) {
                best = previous;
                best_cost = Cost::of(self, &best);
                method = "reference";
            }
        }
        limited |= catalog.truncated(limit, best_cost);
        best.nodes += repairs;
        best.passes = passes;
        best.limited = limited;
        if limited {
            for missing in &mut best.missing {
                missing.reason = self.reason(missing.line, true);
            }
        }
        (best, method, catalog.proven(best_cost))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn free_ticks_match_nested_and_overlapping_forbidden_intervals() {
        let intervals: Vec<_> = (-2..=7)
            .flat_map(|lo| (lo..=7).map(move |hi| (lo, hi)))
            .collect();
        for &a in &intervals {
            for &b in &intervals {
                let mut ranges = vec![a, b];
                let expected: Vec<_> = (0..=5)
                    .filter(|&v| !ranges.iter().any(|&(lo, hi)| lo <= v && v <= hi))
                    .collect();
                free_intervals(&mut ranges, 0, 5);
                let actual: Vec<_> = ranges.iter().flat_map(|&(lo, hi)| lo..=hi).collect();
                assert_eq!(actual, expected, "{a:?} {b:?}");
            }
        }
    }

    #[test]
    fn long_sloped_edge_keeps_the_only_exact_clearance_tick() {
        let a = [[0, 0], [1_535_120, 2478], [0, 2478]];
        let b = [[0, 0], [296_120, 0], [296_120, 10_000_000], [0, 10_000_000]];
        let gap = 1000;
        let dy = -9_999_000;
        let zone = Zone::new(&a, &b, gap);
        assert!(conflicts(&a, &shifted(&b, 1_238_999, dy), gap));
        assert!(!conflicts(&a, &shifted(&b, 1_239_000, dy), gap));
        assert_eq!(zone.span(dy).unwrap().1, 1_238_999);
        let swapped = Zone::new(&b, &a, gap);
        assert_eq!(swapped.span(-dy).unwrap().0, -1_238_999);
    }

    #[test]
    fn extreme_spans_match_exact_distance_at_each_endpoint() {
        let big = 200_000_000;
        let a = [[0, 0], [big, 1], [big - 1, big], [0, big - 5]];
        let b = [[0, 0], [big, 3], [1, big]];
        // The last gap includes twice the maximum outside curve error.
        for gap in [1, 2001, 100_000_000, big, 2 * big] {
            let z = Zone::new(&a, &b, gap);
            let reverse = Zone::new(&b, &a, gap);
            let mut levels = vec![0, z.min_y + 1, z.max_y - 1];
            for side in &z.sides {
                for y in [side.from_y, side.to_y] {
                    levels.extend([y - 1, y, y + 1]);
                }
            }
            for y in levels {
                let span = z.span(y);
                assert_eq!(span, reverse.span(-y).map(|(l, r)| (-r, -l)));
                if let Some((lo, hi)) = span {
                    for x in [lo - 1, lo, hi, hi + 1] {
                        assert_eq!(
                            (lo..=hi).contains(&x),
                            conflicts(&a, &shifted(&b, x, y), gap),
                            "{gap} {x} {y}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn circle_just_below_a_tick_is_still_forbidden() {
        // At this radius the first tick inside an arc and a legal tangent
        // can be much closer than one millionth of a tick in projection.
        let square = [[0, 0], [17, 0], [17, 17], [0, 17]];
        let gap = 50_000_001;
        let z = Zone::new(&square, &square, gap);
        for dy in [0, 17, 18, 19, 999, 10_017, 18_400, 41_300_000, gap + 16] {
            let (lo, hi) = z.span(dy).unwrap();
            for x in [lo - 1, lo, hi, hi + 1] {
                assert_eq!(
                    (lo..=hi).contains(&x),
                    conflicts(&square, &shifted(&square, x, dy), gap),
                    "{dy} {x}"
                );
            }
        }
    }

    #[test]
    fn contact_spans_match_exact_polygons_on_both_axes() {
        let figures: &[&[Point]] = &[
            &[[0, 0], [9, 2], [8, 7], [1, 4]],
            &[[0, 0], [4, 8], [1, 10]],
            &[[0, 3], [7, 0], [11, 6], [4, 9]],
            &[[0, 0], [6, 0], [6, 4], [0, 4]],
        ];
        for &a in figures {
            for &b in figures {
                for gap in [1, 2, 5] {
                    let zone = Zone::new(a, b, gap);
                    for y in -16..=16 {
                        let span = zone.span(y);
                        for x in -17..=17 {
                            let hit = span.is_some_and(|(lo, hi)| lo <= x && x <= hi);
                            assert_eq!(
                                hit,
                                conflicts(a, &shifted(b, x, y), gap),
                                "{a:?} {b:?} gap {gap} at {x} {y}"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn diagonal_contact_offsets_do_not_exclude_exact_fits() {
        let a = [[0, 0], [24, 0], [0, 18]];
        let b = [[24, 18], [0, 18], [24, 0]];
        let z = Zone::new(&a, &b, 5);
        for dy in -24..26 {
            for dx in -31..31 {
                let inside = z.span(dy).is_some_and(|(lo, hi)| dx >= lo && dx <= hi);
                assert_eq!(
                    inside,
                    conflicts(&a, &shifted(&b, dx, dy), 5),
                    "at {dx} {dy}"
                );
            }
        }
    }
    #[test]
    fn reused_rows_distinguish_shapes_at_equal_heights_and_eviction() {
        let a = [[0, 0], [6, 0], [6, 4], [0, 4]];
        let b = [[0, 0], [11, 0], [0, 11]];
        let maps = [Zone::new(&a, &b, 3), Zone::new(&b, &a, 3)];
        let mut rows = Rows::default();
        rows.enable();
        for n in 0..3 {
            for y in -14..15 {
                for id in [0, 1, 4096, 0] {
                    let zone = &maps[usize::from(id == 4096 || id == 1)];
                    assert_eq!(rows.span(id, zone, y), zone.span(y), "round {n}, {id}, {y}");
                }
            }
        }
    }
    #[test]
    fn an_inner_corner_really_is_empty() {
        let l = [[0, 0], [15, 0], [15, 4], [6, 4], [6, 20], [0, 20]];
        let pieces = decompose(&l);
        assert_eq!(
            pieces.iter().map(|p| twice_area(p)).sum::<i128>(),
            twice_area(&l)
        );
        assert_eq!(pieces.len(), 2);
    }
}
