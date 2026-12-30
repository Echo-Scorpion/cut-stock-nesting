//! Optional witness for one physically eligible plate. Convex fragments
//! can separate along different normals. A finite set of directions is
//! sufficient for some packings, never necessary for all of them.
//! Failure, missing directions and all caps leave ordinary repair untouched.
use super::{edges, shifted, Contacts, Job, Key, Placed, Plan, Point, Rect};
use crate::stocksets::{Catalog, Cost};
use std::cmp::Reverse;
use std::collections::{btree_map::Entry, BTreeMap};

mod bounds;
#[cfg(test)]
mod tests;
use bounds::{locate, Bounds};

const MAX_COPIES: usize = 8;
const TUPLES: usize = 16;
const GROUPS: usize = 128;

struct Work {
    states: usize,
    checks: usize,
}

impl Work {
    const LIMIT: Self = Self {
        states: 128,
        checks: 32_768,
    };
}

pub(super) fn target(job: &Job, catalog: &Catalog, cutoff: Option<Cost>) -> Option<(Cost, usize)> {
    let &(cost, mask) = catalog.targets.first()?;
    if !(2..=MAX_COPIES).contains(&job.copies)
        || mask.count_ones() != 1
        || cutoff.is_some_and(|c| cost >= c)
        || !catalog.cheapest(Some(cost))
        || !catalog.proven(Some(cost))
    {
        return None;
    }
    let id = mask.trailing_zeros() as usize;
    if !job.stocks[id].surface.empty() || !(0..job.parts.len()).all(|line| job.allows(id, line)) {
        return None;
    }
    Some((cost, id))
}

#[derive(Clone, Copy)]
struct Plane {
    normal: Point,
    rhs: i64,
}

#[derive(Clone, Copy)]
struct Link<'a> {
    i: usize,
    j: usize,
    planes: &'a [Plane],
}

fn gcd(mut a: i64, mut b: i64) -> i64 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a
}

fn directions(a: &[Point], b: &[Point], gap: i64) -> Vec<Plane> {
    let mut normals = vec![
        [1, 0],
        [0, 1],
        [-1, 0],
        [0, -1],
        [1, 1],
        [1, -1],
        [-1, 1],
        [-1, -1],
    ];
    for ([x, y], [u, v]) in edges(a).chain(edges(b)) {
        let (dx, dy) = (u - x, v - y);
        if dx == 0 || dy == 0 || dx.abs() == dy.abs() {
            continue;
        }
        let g = gcd(dx.abs(), dy.abs());
        let n = [dy / g, -dx / g];
        if !normals.contains(&n) {
            normals.extend([n, [-n[0], -n[1]]]);
        }
    }
    normals
        .into_iter()
        .map(|normal| {
            let [nx, ny] = normal;
            let dot = |p: &Point| nx * p[0] + ny * p[1];
            // Both fragments fit a checked rectangular sheet. Coordinates
            // and primitive normal components are <= 10^8 ticks in magnitude.
            // Round the projected Euclidean gap UP, preserving exact tangency.
            let norm = i128::from(nx).pow(2) + i128::from(ny).pow(2);
            let pad = (i128::from(gap).pow(2) * norm - 1).isqrt() as i64 + 1;
            let rhs = a.iter().map(dot).max().unwrap() - b.iter().map(dot).min().unwrap() + pad;
            Plane { normal, rhs }
        })
        .collect()
}

#[derive(Default)]
struct Table {
    constraints: BTreeMap<(Key, Key), Vec<Vec<Plane>>>,
    groups: usize,
}

impl Table {
    fn links<'a>(&'a mut self, cache: &Contacts, keys: &[Key], gap: i64) -> Option<Vec<Link<'a>>> {
        let pairs = || (0..keys.len()).flat_map(|i| (i + 1..keys.len()).map(move |j| (i, j)));
        for (i, j) in pairs() {
            let (a, b) = (keys[i], keys[j]);
            if let Entry::Vacant(entry) = self.constraints.entry((a, b)) {
                let mut groups = vec![];
                for p in &cache.convex[&a] {
                    for q in &cache.convex[&b] {
                        self.groups += 1;
                        if self.groups > GROUPS {
                            return None;
                        }
                        groups.push(directions(p, q, gap));
                    }
                }
                entry.insert(groups);
            }
        }
        let mut links = Vec::new();
        for (i, j) in pairs() {
            for planes in &self.constraints[&(keys[i], keys[j])] {
                links.push(Link { i, j, planes });
            }
        }
        Some(links)
    }
}

struct Rotations {
    // Copies of a line are consecutive, ordered by orientation index.
    order: Vec<(usize, u32)>,
    choices: Vec<Vec<Key>>,
    index: [usize; MAX_COPIES],
}

impl Rotations {
    fn new(job: &Job, cache: &Contacts, u: Rect) -> Option<Self> {
        let mut choices = vec![];
        for (line, part) in job.parts.iter().enumerate() {
            let mut items = vec![];
            for (variant, shape) in part.shapes.iter().enumerate().filter(|(_, s)| u.fits(s)) {
                let key = (line, variant);
                let pieces = cache.convex.get(&key)?;
                if shape.outer.len() > 8
                    || !(1..=2).contains(&pieces.len())
                    || pieces.iter().any(|p| !(3..=8).contains(&p.len()))
                {
                    return None;
                }
                items.push(key);
            }
            if items.is_empty() {
                return None;
            }
            choices.push(items);
        }
        let shape = |(l, v): Key| &job.parts[l].shapes[v];
        let size = |k: Key| [shape(k).w, shape(k).h];
        let large = |k, axis: usize| 2 * size(k)[axis] > [u.w, u.h][axis];
        // Prefer the narrow cross-section and opposite heavy ends when
        // locked orientations already constrain more than half an axis.
        let locked: Vec<_> = choices
            .iter()
            .filter(|c| c.len() == 1)
            .map(|c| c[0])
            .collect();
        let balance: i64 = locked
            .iter()
            .map(|&k| i64::from(large(k, 1)) - i64::from(large(k, 0)))
            .sum();
        let axis = usize::from(balance >= 0);
        let skew = |k: Key| {
            if !large(k, axis) {
                return 0_i64;
            }
            let span = size(k)[axis];
            cache.convex[&k]
                .iter()
                .flatten()
                .map(|p| 2 * p[axis] - span)
                .sum::<i64>()
                .signum()
        };
        let bias = locked.iter().copied().map(skew).sum::<i64>().signum();
        for items in &mut choices {
            items.sort_unstable_by_key(|&k| {
                let width = if balance == 0 { 0 } else { size(k)[1 - axis] };
                (width, bias * skew(k), shape(k).angle)
            });
        }
        let mut lines: Vec<usize> = (0..choices.len()).collect();
        lines.sort_unstable_by_key(|&line| {
            let s = shape(choices[line][0]);
            (choices[line].len(), Reverse(s.w.max(s.h)), line)
        });
        let order = lines
            .into_iter()
            .flat_map(|line| (1..=job.request.parts[line].qty).map(move |copy| (line, copy)))
            .collect();
        Some(Self {
            order,
            choices,
            index: [0; MAX_COPIES],
        })
    }

    fn keys(&self) -> Vec<Key> {
        self.order
            .iter()
            .enumerate()
            .map(|(i, &(line, _))| self.choices[line][self.index[i]])
            .collect()
    }

    fn next(&mut self) -> bool {
        for (i, &(line, _)) in self.order.iter().enumerate().rev() {
            if self.index[i] + 1 == self.choices[line].len() {
                continue;
            }
            self.index[i] += 1;
            for j in i + 1..self.order.len() {
                self.index[j] = if self.order[j].0 == line {
                    self.index[i]
                } else {
                    0
                };
            }
            return true;
        }
        false
    }
}

pub(super) fn propose(job: &Job, cache: &Contacts, cost: Cost, id: usize) -> Option<Plan> {
    let u = job.usable(id);
    if job.gap <= 0 || job.copies > MAX_COPIES || !job.stocks[id].surface.empty() {
        return None;
    }
    let mut rotations = Rotations::new(job, cache, u)?;
    let mut table = Table::default();
    let mut work = Work::LIMIT;
    for _ in 0..TUPLES {
        let keys = rotations.keys();
        let slack: Vec<_> = keys
            .iter()
            .map(|&(l, v)| {
                let s = &job.parts[l].shapes[v];
                [u.w - s.w, u.h - s.h]
            })
            .collect();
        let mut start = Bounds::new(&slack);
        for (i, pair) in keys.windows(2).enumerate() {
            if pair[0] == pair[1] {
                start.raise(0, i, i + 1, 0)?;
            }
        }
        let links = table.links(cache, &keys, job.gap)?;
        if let Some(solution) = locate(start, &links, &mut work) {
            let mut plan = job.blank();
            for (i, &(line, variant)) in keys.iter().enumerate() {
                let copy = rotations.order[i].1;
                let s = &job.parts[line].shapes[variant];
                let [dx, dy] = solution.position(i);
                let (x, y) = (u.x + dx, u.y + dy);
                plan.boards[id].parts.push(Placed {
                    line,
                    copy,
                    variant,
                    rect: Rect {
                        x,
                        y,
                        w: s.w,
                        h: s.h,
                    },
                    ring: shifted(&s.outer, x, y),
                });
            }
            // The full audit operates on the original rings, permissions,
            // physical stock and demand. No projection can authorize a plan.
            if Cost::of(job, &plan) == Some(cost) && job.audit(&plan).is_ok() {
                return Some(plan);
            }
            return None;
        }
        if work.states == 0 || work.checks == 0 || !rotations.next() {
            break;
        }
    }
    None
}
