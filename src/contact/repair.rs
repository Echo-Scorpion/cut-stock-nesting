//! Restricted assignment and backtracking for hard, small profile orders.
//! A failed greedy plate choice need not imply a shortfall. Partition copies
//! across the candidate physical plates, then reuse each tested group across
//! assignments. A failed attempt is never an infeasibility certificate.
use super::{proposal, Contacts};
use crate::{
    geometry::{edges, shifted, twice_area},
    model::Job,
    saw::Rect,
    solver::{Placed, Plan},
    stocksets::{Catalog, Cost},
};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const MAX_NODES: usize = 1800;
const MAX_PARTITIONS: usize = 3072;
const PLATES: usize = 3;
type Groups = [u16; PLATES];

struct CopyInfo {
    line: usize,
    copy: u32,
    inflated: i128,
    weight: i128,
    fits: u64,
    banned: [u16; 64],
}

struct Partition<'a> {
    copies: &'a [CopyInfo],
    plates: Vec<usize>,
    capacity: [i128; PLATES],
    available: [i128; PLATES],
    weight: [i128; PLATES],
    groups: Groups,
    choices: Vec<(i128, Groups)>,
    truncated: bool,
}

impl Partition<'_> {
    fn visit(&mut self, k: usize, previous: usize) {
        if self.choices.len() >= MAX_PARTITIONS {
            self.truncated = true;
            return;
        }
        let count = self.plates.len();
        let empty = self.groups[..count]
            .iter()
            .filter(|&&group| group == 0)
            .count();
        if self.copies.len() - k < empty {
            return;
        }
        if k == self.copies.len() {
            // Try loads with balanced material and bounding-box pressure first.
            let peak = (0..count)
                .map(|i| self.weight[i] * 10000 / self.capacity[i])
                .max()
                .unwrap();
            self.choices.push((peak, self.groups));
            return;
        }
        let item = &self.copies[k];
        let start = if k > 0 && self.copies[k - 1].line == item.line {
            previous
        } else {
            0
        };
        for slot in start..count {
            let plate = self.plates[slot];
            if item.fits & (1 << plate) == 0
                || item.inflated > self.available[slot]
                || item.banned[plate] & self.groups[slot] != 0
            {
                continue;
            }
            self.groups[slot] |= 1 << k;
            self.available[slot] -= item.inflated;
            self.weight[slot] += item.weight;
            self.visit(k + 1, slot);
            self.weight[slot] -= item.weight;
            self.available[slot] += item.inflated;
            self.groups[slot] ^= 1 << k;
        }
    }
}

type Move = (usize, i64, usize, Rect);
const MAX_MOVE_LISTS: usize = 1024;
type Occupants = Vec<(usize, usize, i64, i64)>;

fn occupants(parts: &[Placed]) -> Occupants {
    let mut fixed: Vec<_> = parts
        .iter()
        .map(|p| (p.line, p.variant, p.rect.x, p.rect.y))
        .collect();
    fixed.sort_unstable();
    fixed
}

#[derive(PartialEq, Eq, PartialOrd, Ord)]
struct MoveKey {
    sheet: usize,
    line: usize,
    pair: bool,
    fixed: Occupants,
}

struct Search<'a> {
    job: &'a Job,
    copies: &'a [CopyInfo],
    caches: &'a mut [Option<Contacts>; 2],
    nodes: usize,
    limit: usize,
    tall_first: bool,
    moves: BTreeMap<MoveKey, Vec<Move>>,
    // Heuristic failures may skip duplicate work within this job only.
    // They never rule a sheet out of the material bound.
    exhausted: BTreeSet<(usize, u16, Occupants)>,
}

// Copies on the same line have identical geometry and eligibility. Cache
// their multiplicity, then restore each physical copy from the chosen group.
fn canonical(copies: &[CopyInfo], mut mask: u16) -> u16 {
    let mut out = 0;
    while mask != 0 {
        let mut i = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        while i > 0 && copies[i - 1].line == copies[i].line && out & (1 << (i - 1)) == 0 {
            i -= 1;
        }
        out |= 1 << i;
    }
    out
}

fn restore(copies: &[CopyInfo], mut group: u16, placed: &[Placed]) -> Vec<Placed> {
    let mut parts = placed.to_vec();
    for p in &mut parts {
        let i = (0..copies.len())
            .find(|&i| group & (1 << i) != 0 && p.line == copies[i].line)
            .expect("group has the same line quantities as its pattern");
        group ^= 1 << i;
        p.copy = copies[i].copy;
    }
    debug_assert_eq!(group, 0);
    parts
}

impl Search<'_> {
    // Scan from the long straight side of a part first. Slanted neighbours
    // can use the remaining channel instead of inheriting a triangular void.
    fn columns(&mut self, sheet: usize, mut group: u16, parts: &mut Vec<Placed>) -> bool {
        let left = self.job.usable(sheet).x;
        while group != 0 {
            let item = &self.copies[group.trailing_zeros() as usize];
            group &= group - 1;
            let line = item.line;
            let variants = &self.job.parts[line].shapes;
            let next = variants
                .iter()
                .enumerate()
                .filter_map(|(v, shape)| {
                    // A sloping edge can touch between vertex events. A row
                    // sweep recovers the left tangent missed by a column scan.
                    let mut scan = |flip: bool| {
                        let cache = self.caches[usize::from(flip)]
                            .get_or_insert_with(|| Contacts::new(self.job, flip));
                        proposal(cache, self.job, (line, v), sheet, parts, flip, false)
                    };
                    let first = scan(true);
                    let rect = if first.is_some_and(|r| r.x == left) {
                        first
                    } else {
                        first
                            .into_iter()
                            .chain(scan(false))
                            .min_by_key(|r| (r.x, r.y))
                    }?;
                    let side: i64 = edges(&shape.outer)
                        .filter(|(a, b)| a[0] == 0 && b[0] == 0)
                        .map(|(a, b)| (a[1] - b[1]).abs())
                        .sum();
                    Some(((rect.x + rect.w, rect.y, -side, v), rect))
                })
                .min_by_key(|x| x.0);
            let Some(((_, _, _, variant), rect)) = next else {
                return false;
            };
            parts.push(Placed {
                line,
                copy: item.copy,
                variant,
                rect,
                ring: shifted(&variants[variant].outer, rect.x, rect.y),
            });
        }
        true
    }

    // Repeated groups, iterative deepening, and different part orders
    // revisit the same occupied geometry. A candidate depends only on
    // the sheet, fixed geometry, next line, and extra two-piece corners.
    // Keep copy numbers and the traversal order outside the cache.
    fn positions(&mut self, sheet: usize, line: usize, parts: &[Placed], pair: bool) -> Vec<Move> {
        let key = MoveKey {
            sheet,
            line,
            pair,
            fixed: occupants(parts),
        };
        if let Some(moves) = self.moves.get(&key) {
            return moves.clone();
        }
        let u = self.job.usable(sheet);
        let mut moves = vec![];
        for (variant, shape) in self.job.parts[line].shapes.iter().enumerate() {
            if !u.fits(shape) {
                continue;
            }
            let mut spots = vec![];
            if parts.is_empty() && self.job.stocks[sheet].surface.empty() {
                // Extra corners for a pair are considered below.
                spots.push(Rect {
                    x: u.x,
                    y: u.y,
                    w: shape.w,
                    h: shape.h,
                });
            } else {
                let mut candidates = [None; 4];
                for flip in [false, true] {
                    let axis = usize::from(flip);
                    let cache =
                        self.caches[axis].get_or_insert_with(|| Contacts::new(self.job, flip));
                    let [near, far] =
                        super::opposing(cache, self.job, (line, variant), sheet, parts, flip);
                    candidates[axis] = near;
                    candidates[axis + 2] = far;
                }
                // Keep the original branch order: both near corners first.
                for rect in candidates.into_iter().flatten() {
                    if !spots.contains(&rect) {
                        spots.push(rect);
                    }
                }
            }
            // A pair permitted to turn in just one direction can need
            // opposite corners along the other diagonal.
            if pair {
                for (x, y) in [
                    (u.x + u.w - shape.w, u.y),
                    (u.x, u.y + u.h - shape.h),
                    (u.x + u.w - shape.w, u.y + u.h - shape.h),
                ] {
                    let corner = Rect {
                        x,
                        y,
                        w: shape.w,
                        h: shape.h,
                    };
                    if !spots.contains(&corner) && self.job.clear(shape, corner, parts, sheet) {
                        spots.push(corner)
                    }
                }
            }
            // Reserve the opposite corner when a second inside corner
            // must leave room for a third part between the two legs.
            if !parts.is_empty() {
                let far = Rect {
                    x: u.x + u.w - shape.w,
                    y: u.y + u.h - shape.h,
                    w: shape.w,
                    h: shape.h,
                };
                if !spots.contains(&far) && self.job.clear(shape, far, parts, sheet) {
                    spots.push(far)
                }
            }
            for (i, rect) in spots.into_iter().enumerate() {
                let measure = (rect.x + rect.w - u.x) * (rect.y + rect.h - u.y);
                moves.push((i, measure, variant, rect));
            }
        }
        if self.moves.len() < MAX_MOVE_LISTS && !self.caches.iter().flatten().any(|c| c.limited) {
            self.moves.insert(key, moves.clone());
        }
        moves
    }

    fn pack(&mut self, sheet: usize, remaining: u16, parts: &mut Vec<Placed>) -> bool {
        if remaining == 0 {
            return true;
        }
        if self.nodes >= self.limit {
            return false;
        }
        let state = (sheet, canonical(self.copies, remaining), occupants(parts));
        if self.exhausted.contains(&state) {
            return false;
        }
        self.nodes += 1;
        let u = self.job.usable(sheet);
        let mut options = remaining;
        let mut lead = if parts.is_empty() && self.tall_first {
            (0..self.copies.len())
                .filter(|i| remaining & (1 << i) != 0)
                .min_by_key(|&i| {
                    self.job.parts[self.copies[i].line]
                        .shapes
                        .iter()
                        .filter(|s| u.fits(s))
                        .map(|s| u.h - s.h)
                        .min()
                })
        } else {
            None
        };
        let mut seen = 0u64;
        while options != 0 {
            let k = lead
                .take()
                .unwrap_or_else(|| options.trailing_zeros() as usize);
            options ^= 1 << k;
            let line = self.copies[k].line;
            let copy = self.copies[k].copy;
            if seen & (1 << line) != 0 {
                continue;
            }
            seen |= 1 << line;
            let mut moves = self.positions(
                sheet,
                line,
                parts,
                parts.is_empty() && remaining.count_ones() == 2,
            );
            if self.tall_first {
                // Try a different branch order in the deeper pass. Committing
                // to the tightest second part can close an entire channel.
                moves.sort_unstable_by_key(|&(i, m, v, r)| (v, m, i, r));
            } else {
                moves.sort_unstable()
            }
            for (_, _, variant, rect) in moves {
                let shape = &self.job.parts[line].shapes[variant];
                parts.push(Placed {
                    line,
                    copy,
                    variant,
                    rect,
                    ring: shifted(&shape.outer, rect.x, rect.y),
                });
                if self.pack(sheet, remaining ^ (1 << k), parts) {
                    return true;
                }
                parts.pop();
                if self.nodes >= self.limit {
                    return false;
                }
            }
        }
        // A truncated branch must be retried on the next deeper pass.
        // Every entry corresponds to a visited node, bounded by MAX_NODES.
        if self.nodes < self.limit && !self.caches.iter().flatten().any(|c| c.limited) {
            self.exhausted.insert(state);
        }
        false
    }
}

pub(super) fn repair(
    job: &Job,
    caches: &mut [Option<Contacts>; 2],
    catalog: &mut Catalog,
    cutoff: Option<Cost>,
) -> (Option<Plan>, usize, bool) {
    repair_with(job, caches, catalog, cutoff, 12, super::support::propose)
}

// A short first pass can be forced by a unit test to observe an actual
// probe miss and the continuation of the same search with a deeper budget.
pub(super) fn repair_with(
    job: &Job,
    caches: &mut [Option<Contacts>; 2],
    catalog: &mut Catalog,
    cutoff: Option<Cost>,
    shallow: usize,
    mut probe: impl FnMut(&Job, &Contacts, Cost, usize) -> Option<Plan>,
) -> (Option<Plan>, usize, bool) {
    let consider = |cost: Cost| cost.relevant(cutoff);
    if !catalog.targets.iter().any(|&(c, _)| consider(c)) {
        return (None, 0, false);
    }
    if job.copies > 12 {
        return (None, 0, true);
    }
    let side = i128::from(job.gap) * 707 / 1000;
    let mut copies: Vec<_> = job
        .order(4)
        .into_iter()
        .map(|(line, copy)| {
            let part = &job.parts[line];
            let s = &part.shapes[0];
            let outer = twice_area(&s.outer);
            let expanded = 2 * side * (i128::from(s.w + s.h) + side);
            let fits = (0..job.stocks.len())
                .filter(|&i| {
                    job.allows(i, line) && part.shapes.iter().any(|shape| job.usable(i).fits(shape))
                })
                .fold(0u64, |mask, i| mask | (1 << i));
            CopyInfo {
                line,
                copy,
                inflated: outer + expanded,
                weight: outer + expanded + i128::from(s.w) * i128::from(s.h),
                fits,
                banned: [0; 64],
            }
        })
        .collect();
    let mut limited = catalog.targets.iter().skip(8).any(|&(c, _)| consider(c));
    let used = catalog
        .targets
        .iter()
        .take(8)
        .filter(|(c, m)| consider(*c) && m.count_ones() as usize <= PLATES)
        .fold(0u64, |v, (_, m)| v | m);
    let mut exclusions = BTreeMap::new();
    for i in 1..copies.len() {
        for j in 0..i {
            let mut both = copies[i].fits & copies[j].fits & used;
            while both != 0 {
                let id = both.trailing_zeros() as usize;
                both &= both - 1;
                let a = copies[i].line;
                let b = copies[j].line;
                let blocked = *exclusions.entry((id, a, b)).or_insert_with(|| {
                    let cache = caches[0].get_or_insert_with(|| Contacts::new(job, false));
                    super::pairs::excluded(job, cache, id, a, b)
                });
                if blocked {
                    copies[i].banned[id] |= 1 << j;
                }
            }
        }
    }
    let mut search = Search {
        job,
        copies: &copies,
        caches,
        nodes: 0,
        limit: 0,
        tall_first: false,
        moves: BTreeMap::new(),
        exhausted: BTreeSet::new(),
    };
    let mut found: BTreeMap<(usize, u16), Vec<Placed>> = BTreeMap::new();
    let mut tried = BTreeMap::new();
    let mut best = None;
    let mut goal = cutoff;
    let mut partitions = vec![];
    let mut impossible = vec![];
    for &(cost, mask) in catalog.targets.iter().take(8) {
        if !consider(cost) {
            continue;
        }
        if mask.count_ones() as usize > PLATES {
            limited = true;
            continue;
        }
        let plates: Vec<_> = (0..job.stocks.len())
            .filter(|i| mask & (1 << i) != 0)
            .collect();
        let mut capacity = [0; PLATES];
        for (i, &id) in plates.iter().enumerate() {
            let u = job.usable(id);
            capacity[i] = 2 * (i128::from(u.w) + side) * (i128::from(u.h) + side);
        }
        let mut part = Partition {
            copies: &copies,
            plates,
            capacity,
            available: capacity,
            weight: [0; PLATES],
            groups: [0; PLATES],
            choices: vec![],
            truncated: false,
        };
        part.visit(0, 0);
        limited |= part.truncated;
        if part.choices.is_empty() {
            // No assignment satisfies even the necessary conditions.
            impossible.push(mask);
            continue;
        }
        if cutoff.is_some_and(|c| cost >= c) {
            continue;
        }
        part.choices.sort_unstable();
        partitions.push((cost, part));
    }

    // Require a joint floor in the unpruned catalog. The optional witness
    // must never promote a target or remove a fallback assignment.
    let single = super::support::target(job, catalog, cutoff);
    catalog.targets.retain(|(_, m)| !impossible.contains(m));
    if cutoff.is_none() {
        // First repair the shortfall on the least constrained assignment.
        partitions.sort_by_key(|(_, p)| std::cmp::Reverse(p.plates.len()));
    }
    // Iterative deepening prevents one hard arrangement from spending
    // all the work before a cheaper or easier assignment gets a try.
    let mut column_trials = 0;
    // During the deep pass, divide remaining visits over all physical
    // sets still capable of improving the answer. A cheaper but infeasible
    // pair must not use the entire budget before the next stock set starts.
    // Give back unused visits in a final sweep over interrupted groups.
    let mut interrupted = false;
    for (budget, share) in [
        (0, false),
        (shallow, false),
        (64, false),
        (384, true),
        (384, false),
    ] {
        if budget == 64 {
            // Keep the cheap column and shallow passes ahead of this probe.
            // A miss has no effect on caches, node allowances or dominance.
            if let Some((cost, id)) = single.filter(|&(cost, id)| {
                goal.is_none_or(|g| cost < g) && !impossible.contains(&(1_u64 << id))
            }) {
                if let Some(witness) = search.caches[0]
                    .as_ref()
                    .and_then(|cache| probe(job, cache, cost, id))
                {
                    return (
                        Some(witness),
                        search.nodes,
                        limited || search.nodes >= MAX_NODES,
                    );
                }
            }
        }
        if budget == 384 && !share && !interrupted {
            break;
        }
        for (position, (cost, allocation)) in partitions.iter().enumerate() {
            if goal.is_some_and(|g| *cost >= g) || (budget == 0 && allocation.plates.len() == 1) {
                continue;
            }
            let stop = if share {
                let active = partitions[position..]
                    .iter()
                    .filter(|(c, _)| goal.is_none_or(|g| *c < g))
                    .count();
                search.nodes + (MAX_NODES - search.nodes).div_ceil(active)
            } else {
                MAX_NODES
            };
            let limit = if budget == 0 { 768 } else { 96 };
            limited |= allocation.choices.len() > limit;
            'partition: for &(_, groups) in allocation.choices.iter().take(limit) {
                let mut order: Vec<_> = allocation
                    .plates
                    .iter()
                    .copied()
                    .zip(groups)
                    .map(|(id, group)| ((id, canonical(&copies, group)), group))
                    .collect();
                if order.iter().any(|(key, _)| {
                    !found.contains_key(key) && tried.get(key).is_some_and(|&v| v >= budget)
                }) {
                    continue;
                }
                order.sort_by_key(|&(_, mask)| mask.count_ones());
                for &(key @ (id, group), _) in &order {
                    if found.contains_key(&key) {
                        continue;
                    }
                    let mut parts = vec![];
                    if budget == 0 {
                        if column_trials >= 256 {
                            limited = true;
                            break 'partition;
                        }
                        column_trials += 1;
                        if search.columns(id, group, &mut parts) {
                            found.insert(key, parts);
                        } else {
                            tried.insert(key, 0);
                            continue 'partition;
                        }
                        continue;
                    }
                    if search.nodes >= MAX_NODES {
                        return (best, search.nodes, true);
                    }
                    if search.nodes >= stop {
                        interrupted = true;
                        break 'partition;
                    }
                    let allowance = budget.min(stop - search.nodes);
                    search.limit = search.nodes + allowance;
                    search.tall_first = budget >= 384 && allocation.plates.len() == 1;
                    if search.pack(id, group, &mut parts) {
                        found.insert(key, parts);
                    } else {
                        let completed = search.nodes < search.limit;
                        interrupted |= !completed && allowance < budget;
                        limited |= !completed && allowance == 384;
                        let spent = if completed { usize::MAX } else { allowance };
                        let previous = tried.entry(key).or_insert(0);
                        *previous = (*previous).max(spent);
                        continue 'partition;
                    }
                }
                let mut plan = job.blank();
                for (key, group) in order {
                    plan.boards[key.0].parts = restore(&copies, group, &found[&key]);
                }
                best = Some(plan);
                goal = Some(*cost);
                break;
            }
        }
    }
    (best, search.nodes, limited || search.nodes >= MAX_NODES)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn copy(line: usize, copy: u32) -> CopyInfo {
        CopyInfo {
            line,
            copy,
            weight: 0,
            inflated: 0,
            fits: 1,
            banned: [0; 64],
        }
    }

    #[test]
    fn patterns_use_counts_but_plans_recover_the_original_copies() {
        let items = [copy(0, 1), copy(0, 2), copy(0, 3), copy(1, 1), copy(1, 2)];
        for mask in 1u16..(1 << items.len()) {
            let key = canonical(&items, mask);
            assert_eq!(canonical(&items, key), key);
            let pattern: Vec<_> = items
                .iter()
                .enumerate()
                .rev()
                .filter(|(i, _)| key & (1 << i) != 0)
                .map(|(_, c)| Placed {
                    line: c.line,
                    copy: c.copy,
                    variant: 0,
                    rect: Rect {
                        x: 0,
                        y: 0,
                        w: 1,
                        h: 1,
                    },
                    ring: vec![],
                })
                .collect();
            let mut actual: Vec<_> = restore(&items, mask, &pattern)
                .iter()
                .map(|p| (p.line, p.copy))
                .collect();
            actual.sort_unstable();
            let want: Vec<_> = items
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .map(|(_, c)| (c.line, c.copy))
                .collect();
            assert_eq!(actual, want);
        }
    }

    #[test]
    fn placement_cache_uses_geometry_but_restores_the_current_copy() {
        let items = [copy(0, 1), copy(0, 2), copy(1, 1)];
        let mut caches = [None, None];
        let job = slope();
        let mut search = Search {
            job: &job,
            copies: &items,
            caches: &mut caches,
            nodes: 0,
            limit: 1,
            tall_first: false,
            moves: BTreeMap::new(),
            exhausted: BTreeSet::new(),
        };
        let mut parts = vec![];
        assert!(search.columns(0, 7, &mut parts));
        parts.pop();
        let before = search.positions(0, 1, &parts, false);
        let cost = search.caches.each_ref().map(|m| m.as_ref().map(|c| c.work));
        parts.reverse();
        for p in &mut parts {
            p.copy = 3 - p.copy;
        }
        assert_eq!(search.positions(0, 1, &parts, false), before);
        assert_eq!(
            search.caches.each_ref().map(|m| m.as_ref().map(|c| c.work)),
            cost
        );
        assert_eq!(search.moves.len(), 1);
        parts[0].rect.x += 1;
        for v in &mut parts[0].ring {
            v[0] += 1;
        }
        search.positions(0, 1, &parts, false);
        assert_eq!(search.moves.len(), 2);
        assert_eq!(search.positions(0, 0, &[], false).len(), 4);
        assert_eq!(search.positions(0, 0, &[], true).len(), 16);
    }

    #[test]
    fn retry_interrupted_groups_and_cache_only_finished_branches() {
        // Two tabs fit the sheet. A third tab cannot fit any of the
        // candidate positions, regardless of which two copies went first.
        let job = slope();
        let items = [copy(1, 1), copy(1, 2), copy(1, 3), copy(1, 4)];
        let mut caches = [None, None];
        let mut search = Search {
            job: &job,
            copies: &items,
            caches: &mut caches,
            nodes: 0,
            limit: 1,
            tall_first: false,
            moves: BTreeMap::new(),
            exhausted: BTreeSet::new(),
        };
        let mut parts = vec![];
        assert!(!search.pack(0, 7, &mut parts));
        assert!(search.exhausted.is_empty());
        assert!(parts.is_empty());
        search.limit = MAX_NODES;
        assert!(!search.pack(0, 7, &mut parts));
        let visited = search.nodes;
        assert!(visited > 1);
        assert!(parts.is_empty());
        search.tall_first = true;
        assert!(!search.pack(0, 14, &mut parts));
        assert_eq!(search.nodes, visited);
        assert!(search.pack(0, 12, &mut parts));
        assert_eq!(parts.iter().map(|p| p.copy).collect::<Vec<_>>(), vec![3, 4]);
    }

    #[test]
    fn opposite_sweeps_reuse_the_same_rows_without_losing_a_contact() {
        let job = slope();
        let items = [copy(0, 1), copy(0, 2), copy(1, 1)];
        let mut caches = [None, None];
        let mut search = Search {
            job: &job,
            copies: &items,
            caches: &mut caches,
            nodes: 0,
            limit: MAX_NODES,
            tall_first: false,
            moves: BTreeMap::new(),
            exhausted: BTreeSet::new(),
        };
        let mut parts = vec![];
        assert!(search.columns(0, 7, &mut parts));
        for flip in [false, true] {
            let mut separate = Contacts::new(&job, flip);
            let mut combined = Contacts::new(&job, flip);
            let mut successes = 0;
            for len in 1..=parts.len() {
                for (line, part) in job.parts.iter().enumerate() {
                    for variant in 0..part.shapes.len() {
                        let item = (line, variant);
                        let expected = [false, true].map(|right| {
                            proposal(&mut separate, &job, item, 0, &parts[..len], flip, right)
                        });
                        let actual = super::super::opposing(
                            &mut combined,
                            &job,
                            item,
                            0,
                            &parts[..len],
                            flip,
                        );
                        assert_eq!(actual, expected, "{flip} {len} {item:?}");
                        successes += actual.iter().flatten().count();
                    }
                }
            }
            assert!(successes > 0);
            assert!(
                combined.work < separate.work,
                "{} vs {}",
                combined.work,
                separate.work
            );
        }
    }

    fn slope() -> Job {
        // Two opposing 31 x 49 triangles need only 36.917 across, even
        // though no vertex is at the second triangle's leftmost origin.
        Job::checked(serde_json::from_value(json!({
            "version":1,"job_id":"SLOPE","process":"plasma","unit":"mm",
            "stock_revision":"S1","demand_revision":"D1",
            "policy":{"edge":0,"kerf":3,"web":2,"search":"multi","prefer_remnants":false},
            "stock":[{"id":"S","kind":"full","state":"available","material":"A","thickness":1,"length":71,"width":55}],
            "parts":[{"id":"T","order":"O","part":"Triangle","revision":"A","qty":2,"material":"A","thickness":1,
                         "angles":[0,90,180,270],"outline":[[0,0],[49,0],[0,31]]},
                     {"id":"R","order":"O","part":"Tab","revision":"A","qty":1,"material":"A","thickness":1,
                         "angles":[0],"outline":[[0,0],[29,0],[29,26],[0,26]]}]
        })).unwrap()).unwrap()
    }

    #[test]
    fn exhausted_contact_cache_does_not_build_more_hulls() {
        let job = slope();
        let mut cache = Contacts::new(&job, false);
        cache.limited = true;
        cache.pair((0, 0), (1, 0), job.gap);
        assert_eq!(cache.work, 0);
        assert!(cache.pairs.is_empty());
    }

    #[test]
    fn sloped_pair_leaves_a_narrow_column_after_exact_gap() {
        let job = slope();
        let copies = [copy(0, 1), copy(0, 2), copy(1, 1)];
        let mut caches = [None, None];
        let mut search = Search {
            job: &job,
            copies: &copies,
            caches: &mut caches,
            nodes: 0,
            limit: 1,
            tall_first: false,
            moves: BTreeMap::new(),
            exhausted: BTreeSet::new(),
        };
        let mut plan = job.blank();
        assert!(search.columns(0, 7, &mut plan.boards[0].parts));
        job.audit(&plan).unwrap();
    }
}
