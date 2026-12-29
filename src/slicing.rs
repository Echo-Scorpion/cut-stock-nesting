//! Small guillotine orders. A pattern represents *all* blanks it can consume.
//! Each dimension is either fixed or any size at/above a minimum. A waste
//! cut turns a fixed size into a flexible one at the cost of one kerf.
//! Joining two patterns sums the split dimension and intersects the other.
//! Retaining a covering pattern with no more cuts is safe in any parent.
//! Travel and largest drop are tie breakers only, never certified optima.
use crate::{
    model::Job,
    saw::{Cut, Rect},
    solver::{Board, Missing, Placed, Plan},
};
use std::cmp::Reverse;

const MAX_WORK: usize = 1_200_000;
const MAX_GROUPS: usize = 1536;
const MAX_PIECES: usize = 12;

#[derive(Clone, Copy, Default)]
struct Ref {
    group: usize,
    index: usize,
}

#[derive(Clone, Copy)]
enum Recipe {
    Part(usize, usize),
    Split(usize, Ref, Ref),
}

#[derive(Clone, Copy)]
struct Pattern {
    size: [i64; 2],
    flex: [bool; 2],
    cuts: u8,
    // Additional stages given the parent's cutting axis.
    stages: [u8; 2],
    // Travel at minimum size, and extra travel per tick of flexibility.
    travel: i64,
    slope: [u8; 2],
    recipe: Recipe,
    padding: u8,
}

fn prepend(axis: usize, child: u8, limit: Option<usize>) -> Option<[u8; 2]> {
    let mut result = [0; 2];
    if let Some(max) = limit {
        if usize::from(child) >= max {
            return None;
        }
        result[axis] = child;
        result[1 - axis] = child + 1;
    }
    Some(result)
}

impl Pattern {
    fn contains(&self, size: [i64; 2]) -> bool {
        (0..2).all(|i| self.size[i] == size[i] || self.flex[i] && self.size[i] < size[i])
    }

    fn spans(&self, size: [i64; 2]) -> i64 {
        self.travel
            + (size[0] - self.size[0]) * i64::from(self.slope[0])
            + (size[1] - self.size[1]) * i64::from(self.slope[1])
    }

    fn dominates(&self, other: &Self, job: &Job) -> bool {
        if self.cuts > other.cuts {
            return false;
        }
        let mut cuts = self.cuts;
        for d in 0..2 {
            if self.stages[d] > other.stages[d] || self.size[d] > other.size[d] {
                return false;
            }
            if self.flex[d] || (self.size[d] == other.size[d] && !other.flex[d]) {
                continue;
            }
            // A deferred trim can cover this entire interval only when
            // its smallest size has room for one complete waste cut.
            if job.max_stages.is_some() || self.size[d] + job.kerf > other.size[d] {
                return false;
            }
            cuts += 1;
        }
        cuts <= other.cuts
            && (cuts < other.cuts
                || self.size != other.size
                || self.spans(other.size) <= other.travel)
    }

    fn pad(mut self, axis: usize, job: &Job) -> Option<Self> {
        // Padding a side already elastic cannot improve feasibility or cuts.
        if self.flex[axis] {
            return None;
        }
        self.stages = prepend(axis, self.stages[axis], job.max_stages)?;
        self.size[axis] += job.kerf;
        self.flex[axis] = true;
        self.cuts += 1;
        self.travel += self.size[1 - axis];
        self.slope[1 - axis] += 1;
        self.slope[axis] = 0;
        self.padding = self.padding * 3 + axis as u8 + 1;
        Some(self)
    }

    fn extend_left(&self, other: &Self, axis: usize) -> bool {
        self.flex[axis] && (!other.flex[axis] || self.slope[axis] < other.slope[axis])
    }

    // A fixed blank may be enlarged by at least one kerf. With no stage
    // limit, delay that waste cut until two children must share a span.
    // Extra space along the split axis can be removed at the parent for
    // the same one cut. When both child spans are fixed and unequal, trim
    // the smaller one. If their difference is under one kerf, both need
    // room for a trim. With a stage limit keep explicit pad orders instead.
    fn pair(
        mut self,
        mut other: Self,
        axis: usize,
        left: Ref,
        right: Ref,
        job: &Job,
    ) -> Option<Self> {
        let d = 1 - axis;
        if job.max_stages.is_none() && self.size[d] != other.size[d] {
            let (smaller, larger) = if self.size[d] < other.size[d] {
                (&mut self, &mut other)
            } else {
                (&mut other, &mut self)
            };
            if !smaller.flex[d] {
                *smaller = smaller.pad(d, job)?;
                if smaller.size[d] > larger.size[d] && !larger.flex[d] {
                    *larger = larger.pad(d, job)?;
                }
            }
        }
        self.join(&other, axis, left, right, job)
    }

    fn fit_blank(mut self, dim: [i64; 2], job: &Job) -> Option<Self> {
        if job.max_stages.is_none() {
            if !self.flex[0] && !self.flex[1] && dim[0] > self.size[0] && dim[1] > self.size[1] {
                let trim_x_first = self.pad(1, job)?.pad(0, job)?;
                if !trim_x_first.contains(dim) {
                    return None;
                }
                let trim_y_first = self.pad(0, job)?.pad(1, job)?;
                return Some(if trim_x_first.spans(dim) < trim_y_first.spans(dim) {
                    trim_x_first
                } else {
                    trim_y_first
                });
            }
            for (axis, &size) in dim.iter().enumerate() {
                if size > self.size[axis] && !self.flex[axis] {
                    self = self.pad(axis, job)?;
                }
            }
        }
        self.contains(dim).then_some(self)
    }

    fn join(&self, other: &Self, axis: usize, left: Ref, right: Ref, job: &Job) -> Option<Self> {
        let across = 1 - axis;
        let height = self.size[across].max(other.size[across]);
        if (!self.flex[across] && height != self.size[across])
            || (!other.flex[across] && height != other.size[across])
        {
            return None;
        }
        let length = self.size[axis] + job.kerf + other.size[axis];
        let stages = prepend(
            axis,
            self.stages[axis].max(other.stages[axis]),
            job.max_stages,
        )?;
        let mut size = [height; 2];
        size[axis] = length;
        let mut flex = [self.flex[across] && other.flex[across]; 2];
        flex[axis] = self.flex[axis] || other.flex[axis];
        let mut slope = [1 + self.slope[across] + other.slope[across]; 2];
        slope[axis] = if self.extend_left(other, axis) {
            self.slope[axis]
        } else {
            other.slope[axis]
        };
        let travel = height
            + self.travel
            + other.travel
            + i64::from(self.slope[across]) * (height - self.size[across])
            + i64::from(other.slope[across]) * (height - other.size[across]);
        Some(Self {
            size,
            flex,
            stages,
            cuts: self.cuts + other.cuts + 1,
            travel,
            slope,
            recipe: Recipe::Split(axis, left, right),
            padding: 0,
        })
    }
}

// Mixed radix group indices add exactly when the two sets of requested
// copies are disjoint. Packed 5-bit counters test that in one operation.
// Each line has at most 12 copies, so sums cannot carry between lanes.
const HIGH: u64 = 0x0842_1084_2108_4210;
const LOW: u64 = (HIGH >> 4) * 15;
#[derive(Default)]
struct Group {
    counters: u64,
    fits: u64,
    count: usize,
    area: i128,
    patterns: Vec<Pattern>,
}

impl Group {
    fn covers(&self, g: &Self) -> bool {
        ((LOW - self.counters) + g.counters) & HIGH == 0
    }

    fn add(&mut self, p: Pattern, max: [i64; 2], job: &Job) -> bool {
        if p.size[0] > max[0]
            || p.size[1] > max[1]
            || self.patterns.iter().any(|q| q.dominates(&p, job))
        {
            return false;
        }
        self.patterns.retain(|q| !p.dominates(q, job));
        self.patterns.push(p);
        true
    }

    fn save(&mut self, p: Pattern, max: [i64; 2], job: &Job) {
        if !self.add(p, max, job) || job.max_stages.is_none() {
            return;
        }
        for axis in 0..2 {
            if let Some(first) = p.pad(axis, job) {
                if !self.add(first, max, job) {
                    continue;
                }
                if let Some(both) = first.pad(1 - axis, job) {
                    self.add(both, max, job);
                }
            }
        }
    }
}

// Only when a complete one-sheet incumbent already minimizes fresh
// stock and gross material. Any other competitive layout must also fit
// on one sheet. Each remaining part is separated from this subtree by
// at least one complete kerf along one axis. The area after adding one
// kerf to each extent is conserved by every split, even a kerf-only cut.
fn room_for_rest(job: &Job, group: &mut Group, max: [i64; 2]) {
    let k = job.kerf;
    let augmented = |[w, h]: [i64; 2]| i128::from(w + k) * i128::from(h + k);
    let mut area = augmented(max);
    let mut limits = Vec::with_capacity(job.parts.len());
    for (line, part) in job.parts.iter().enumerate() {
        let count = (group.counters >> (5 * line)) & 31;
        let outside = i128::from(job.request.parts[line].qty) - i128::from(count);
        if outside == 0 {
            continue;
        }
        let first = &part.shapes[0];
        area -= outside * augmented([first.w, first.h]);
        let w = part.shapes.iter().map(|s| s.w).min().unwrap();
        let h = part.shapes.iter().map(|s| s.h).min().unwrap();
        limits.push([max[0] - w - k, max[1] - h - k]);
    }
    group.patterns.retain(|p| {
        augmented(p.size) <= area
            && limits
                .iter()
                .all(|&[w, h]| p.size[0] <= w || p.size[1] <= h)
    });
}

fn generate(job: &Job, work: &mut usize, whole: bool) -> Option<Vec<Group>> {
    let n = job
        .request
        .parts
        .iter()
        .map(|r| r.qty as usize + 1)
        .product::<usize>();
    if n > MAX_GROUPS {
        return None;
    }
    let mut groups = Vec::with_capacity(n);
    groups.push(Group::default());
    let allowed: Vec<u64> = (0..job.parts.len())
        .map(|line| {
            (0..job.stocks.len())
                .filter(|&i| job.allows(i, line))
                .fold(0u64, |m, i| m | (1 << i))
        })
        .collect();
    for id in 1..n {
        let mut rest = id;
        let mut group = Group {
            fits: u64::MAX,
            ..Group::default()
        };
        let mut single = 0;
        for (line, row) in job.request.parts.iter().enumerate() {
            let radix = row.qty as usize + 1;
            let count = rest % radix;
            rest /= radix;
            if count != 0 {
                single = line;
                group.count += count;
                group.area += count as i128 * job.parts[line].area2;
                group.counters |= (count as u64) << (5 * line);
                group.fits &= allowed[line];
            }
        }
        let mut max = [0, 0];
        for stock in 0..job.stocks.len() {
            if group.fits & (1 << stock) == 0 {
                continue;
            }
            let sheet = job.usable(stock);
            if group.area > 2 * sheet.area() {
                group.fits &= !(1 << stock);
                continue;
            }
            max = [sheet.w.max(max[0]), sheet.h.max(max[1])];
        }
        if group.fits != 0 {
            if group.count == 1 {
                for (i, shape) in job.parts[single].shapes.iter().enumerate() {
                    group.save(
                        Pattern {
                            size: [shape.w, shape.h],
                            flex: [false; 2],
                            cuts: 0,
                            stages: [0; 2],
                            travel: 0,
                            slope: [0; 2],
                            recipe: Recipe::Part(single, i),
                            padding: 0,
                        },
                        max,
                        job,
                    );
                }
            } else {
                for a in 1..=id / 2 {
                    if !group.covers(&groups[a]) {
                        continue;
                    }
                    let b = id - a;
                    let lefts = &groups[a].patterns;
                    let rights = &groups[b].patterns;
                    *work += lefts.len() * rights.len();
                    if *work > MAX_WORK {
                        return None;
                    }
                    for (i, left) in lefts.iter().enumerate() {
                        for (j, right) in rights.iter().enumerate() {
                            if a == b && j < i {
                                continue;
                            }
                            for (axis, &limit) in max.iter().enumerate() {
                                // Both children and a complete kerf must fit the
                                // same blank before any alignment trim can help.
                                if left.size[axis] + right.size[axis] + job.kerf > limit {
                                    continue;
                                }
                                if let Some(p) = left.pair(
                                    *right,
                                    axis,
                                    Ref { group: a, index: i },
                                    Ref { group: b, index: j },
                                    job,
                                ) {
                                    group.save(p, max, job);
                                }
                            }
                        }
                    }
                }
            }
        }
        if whole && !group.patterns.is_empty() {
            room_for_rest(job, &mut group, max);
        }
        groups.push(group);
    }
    Some(groups)
}

fn cut(board: &mut Board, rect: Rect, axis: usize, len: i64, kerf: i64) -> (Rect, Rect) {
    let mut near = rect;
    let mut far = rect;
    let at = if axis == 0 {
        near.w = len;
        far.w -= len + kerf;
        far.x += len + kerf;
        rect.x + len
    } else {
        near.h = len;
        far.h -= len + kerf;
        far.y += len + kerf;
        rect.y + len
    };
    debug_assert!(far.w >= 0 && far.h >= 0);
    board.cuts.push(Cut {
        before: rect,
        axis: if axis == 0 { 'x' } else { 'y' },
        at,
    });
    (near, far)
}

fn unpack(
    r: Ref,
    groups: &[Group],
    mut rect: Rect,
    board: &mut Board,
    copies: &mut [u32],
    job: &Job,
) {
    let kerf = job.kerf;
    let p = groups[r.group].patterns[r.index]
        .fit_blank([rect.w, rect.h], job)
        .expect("assigned slicing envelope");
    let mut padding = p.padding;
    while padding > 0 {
        let axis = (padding % 3 - 1) as usize;
        let (near, far) = cut(board, rect, axis, p.size[axis] - kerf, kerf);
        rect = near;
        if far.area() > 0 {
            board.free.push(far)
        }
        padding /= 3;
    }
    match p.recipe {
        Recipe::Part(line, variant) => {
            copies[line] += 1;
            board.parts.push(Placed {
                line,
                copy: copies[line],
                variant,
                rect,
                ring: vec![],
            });
        }
        Recipe::Split(axis, left, right) => {
            let align = |r: Ref| {
                let child = groups[r.group].patterns[r.index];
                let mut span = [rect.w, rect.h];
                span[axis] = child.size[axis];
                child.fit_blank(span, job).expect("child slicing envelope")
            };
            let a = align(left);
            let b = align(right);
            let length = if a.extend_left(&b, axis) {
                [rect.w, rect.h][axis] - kerf - b.size[axis]
            } else {
                a.size[axis]
            };
            let (first, second) = cut(board, rect, axis, length, kerf);
            unpack(left, groups, first, board, copies, job);
            unpack(right, groups, second, board, copies, job);
        }
    }
}

#[derive(Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Cost {
    value: i128,
    fresh: usize,
    gross: i128,
    opened: usize,
    cuts: usize,
    travel: i64,
}

#[derive(Clone, Copy, Default)]
struct Entry {
    preferred: Cost,
    // Keep an independent gross bound even if monetary value or remnant
    // preference overrides it. A preference is never a proof of minimum area.
    min_gross: i128,
}

impl Job {
    pub(crate) fn slicing(&self, whole: bool) -> Option<(Plan, bool)> {
        if self.copies > MAX_PIECES {
            return None;
        }
        let mut work = 0;
        let groups = generate(self, &mut work, whole)?;
        let first = if whole { groups.len() - 1 } else { 1 };
        let eligible = groups[first..]
            .iter()
            .filter(|g| !g.patterns.is_empty())
            .fold(0u64, |m, g| m | g.fits);
        let mut reach = vec![None; groups.len()];
        reach[0] = Some(Entry::default());
        let mut trace = Vec::with_capacity(self.stocks.len());
        let value = self.economics.value_first;
        for (id, stock) in self.stocks.iter().enumerate() {
            if eligible & (1u64 << id) == 0 {
                continue;
            }
            let blank = self.usable(id);
            let dim = [blank.w, blank.h];
            let mut choices = vec![Ref::default(); groups.len()];
            let mut next = reach.clone();
            let price = if value {
                i128::from(stock.value.unwrap_or(0)) + i128::from(self.economics.handling)
            } else {
                0
            };
            let fresh =
                usize::from(!value && self.request.policy.prefer_remnants && !stock.remnant);
            let gross = self.gross2(id);
            for (g, group) in groups.iter().enumerate().skip(first) {
                if group.fits & (1 << id) == 0 {
                    continue;
                }
                let Some((index, p)) = group
                    .patterns
                    .iter()
                    .enumerate()
                    .filter_map(|(i, p)| p.fit_blank(dim, self).map(|pattern| (i, pattern)))
                    .min_by_key(|(_, p)| (p.cuts, p.spans(dim)))
                else {
                    continue;
                };
                for (prev, entry) in reach[..groups.len() - g].iter().enumerate() {
                    let Some(entry) = entry else { continue };
                    let sum = g + prev;
                    if groups[sum].counters != group.counters + groups[prev].counters {
                        continue;
                    }
                    let c = entry.preferred;
                    let candidate = Cost {
                        value: c.value + price,
                        fresh: c.fresh + fresh,
                        gross: c.gross + gross,
                        opened: c.opened + 1,
                        cuts: c.cuts + usize::from(p.cuts),
                        travel: c.travel + p.spans(dim),
                    };
                    let least = entry.min_gross + gross;
                    if let Some(current) = next[sum].as_mut() {
                        current.min_gross = current.min_gross.min(least);
                        if current.preferred <= candidate {
                            continue;
                        }
                        current.preferred = candidate;
                    } else {
                        next[sum] = Some(Entry {
                            preferred: candidate,
                            min_gross: least,
                        });
                    }
                    choices[sum] = Ref { group: g, index };
                }
            }
            trace.push((id, choices));
            reach = next;
        }
        let (mut goal, entry) = reach
            .iter()
            .enumerate()
            .filter_map(|(i, a)| a.map(|e| (i, e)))
            .min_by_key(|(i, e)| {
                (
                    Reverse(groups[*i].count),
                    Reverse(groups[*i].area),
                    e.preferred,
                )
            })?;
        let optimal = goal == groups.len() - 1 && entry.min_gross == entry.preferred.gross;
        let mut plan = self.blank();
        plan.nodes = work;
        let mut copies = vec![0; self.parts.len()];
        for (id, choices) in trace.into_iter().rev() {
            let r = choices[goal];
            if r.group == 0 {
                continue;
            }
            let board = &mut plan.boards[id];
            board.free.clear();
            unpack(r, &groups, self.usable(id), board, &mut copies, self);
            goal -= r.group;
        }
        debug_assert_eq!(goal, 0);
        for (line, n) in copies.into_iter().enumerate() {
            for copy in n + 1..=self.request.parts[line].qty {
                plan.missing.push(Missing {
                    line,
                    copy,
                    reason: self.reason(line, false),
                });
            }
        }
        Some((plan, optimal))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_delayed_trim_must_cover_the_domain_and_afford_the_full_kerf() {
        let input =
            serde_json::from_str(include_str!("../examples/03-cabinet-panels/input.json")).unwrap();
        let mut job = Job::checked(input).unwrap();
        job.kerf = 2;
        let mut group = Group::default();
        let sample = Pattern {
            size: [7, 5],
            flex: [false, false],
            cuts: 0,
            stages: [0, 0],
            travel: 0,
            slope: [0, 0],
            recipe: Recipe::Part(0, 0),
            padding: 0,
        };
        group.save(sample, [20, 20], &job);
        group.save(
            Pattern {
                size: [9, 7],
                cuts: 3,
                ..sample
            },
            [20, 20],
            &job,
        );
        assert_eq!(group.patterns.len(), 1);
        group.save(
            Pattern {
                size: [8, 7],
                cuts: 3,
                ..sample
            },
            [20, 20],
            &job,
        );
        assert_eq!(group.patterns.len(), 2);
        group.save(
            Pattern {
                size: [10, 8],
                cuts: 1,
                ..sample
            },
            [20, 20],
            &job,
        );
        assert_eq!(group.patterns.len(), 3);
    }

    #[test]
    fn a_single_demand_defers_waste_strips_until_the_blank_is_known() {
        let request =
            serde_json::from_str(include_str!("../examples/03-cabinet-panels/input.json")).unwrap();
        let job = Job::checked(request).unwrap();
        let mut work = 0;
        let groups = generate(&job, &mut work, false).unwrap();
        // No stage limit. The side is a single locked rectangle, so none
        // of its three padded variants needs to enter a pairwise join.
        assert_eq!(groups[1].patterns.len(), 1, "{work} pattern pairs tried");
        println!("{work} cabinet pattern pairs with trims deferred");
        let mut whole_work = 0;
        let complete = generate(&job, &mut whole_work, true).unwrap();
        assert!(
            whole_work < work,
            "full-sheet search retained every impossible subgroup"
        );
        assert!(!complete.last().unwrap().patterns.is_empty());
        println!("{whole_work} pattern pairs with a one-sheet incumbent");
    }
}
