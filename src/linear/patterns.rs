//! Cut two repeated lengths together. Give each copy one kerf in the
//! capacity calculation. A flush bar returns exactly one of those kerfs.
//! All actual cuts and copy IDs still come from the ordinary saw replay.
use super::{capacity, Job, Matching, Plan, UNASSIGNED};

type Counts = [usize; 2];

#[derive(Clone, Copy)]
struct Runs {
    count: Counts,
    step: [i64; 2],
}

// The long counts on flush bars form an arithmetic progression. Every
// aggregate count in the corresponding progression is attainable: share
// its extra steps as evenly as possible. Length forces the short count.
fn distribute(options: &[Counts], bars: usize, longs: usize) -> Option<Vec<Counts>> {
    debug_assert!(bars > 0);
    let low = options.first()?[0];
    let high = options.last()?[0];
    let stride = options.get(1).map_or(1, |p| p[0] - low);
    let extra = longs.checked_sub(low * bars)?;
    if longs > high * bars || !extra.is_multiple_of(stride) {
        return None;
    }
    let steps = extra / stride;
    let index = steps / bars;
    let higher = steps % bars;
    let mut plan = Vec::with_capacity(bars + 1);
    for i in 0..bars {
        plan.push(options[index + usize::from(i < higher)]);
    }
    Some(plan)
}

impl Runs {
    fn short_capacity(self, usable: i64, kerf: i64, longs: usize) -> u32 {
        let left = (usable - longs as i64 * self.step[0]).max(0);
        capacity(left, self.step[1] - kerf, kerf)
    }

    // A necessary bound, never a certificate without a physical witness.
    // No bar holds more than floor(capacity / shorter) pieces. At each
    // total, the spare length bounds how many longer pieces can replace
    // shorter ones. This is exactly the order of the two shortfall keys.
    fn best_counts(self, available: usize, capacity: i64) -> Option<Self> {
        let [long, short] = self.step;
        if long <= short || capacity <= 0 {
            return None;
        }
        let supply = capacity * available as i64;
        let slots = (capacity / short) * available as i64;
        let upper = slots.min((self.count[0] + self.count[1]) as i64);
        for total in (1..=upper).rev() {
            let spare = supply - total * short;
            // Limit in i64 before conversion on wasm32.
            let x = (spare / (long - short))
                .min(total)
                .min(self.count[0] as i64) as usize;
            let y = total as usize - x;
            if y <= self.count[1] {
                return Some(Self {
                    count: [x, y],
                    ..self
                });
            }
        }
        None
    }

    // A fixed occupied length has an arithmetic progression of possible
    // first-line counts. Nonnegativity and demand caps only trim its ends.
    fn solutions(&self, occupied: i64) -> impl Iterator<Item = Counts> + '_ {
        (0..=self.count[0]).filter_map(move |x| {
            let left = occupied - x as i64 * self.step[0];
            if left < 0 || left % self.step[1] != 0 {
                return None;
            }
            let y = left / self.step[1];
            (y <= self.count[1] as i64).then_some([x, y as usize])
        })
    }

    // Use the fewest bars allowed by total length, with at most one
    // nonflush bar. A negative result says nothing about feasibility.
    fn flush_plan(&self, available: usize, usable: i64, kerf: i64) -> Option<(Vec<Counts>, i64)> {
        let capacity = usable + kerf;
        let total = self.count[0] as i64 * self.step[0] + self.count[1] as i64 * self.step[1];
        if capacity <= 0 || total > available as i64 * capacity {
            return None;
        }
        let full = ((total - 1) / capacity) as usize;
        let end = total - full as i64 * capacity;
        if end > usable && end != capacity {
            return None;
        }
        let tail = (usable - end).max(0);
        if full == 0 {
            return Some((vec![self.count], tail));
        }

        let options: Vec<_> = self.solutions(capacity).collect();
        for last in self.solutions(end) {
            let target = self.count[0] - last[0];
            if let Some(mut plan) = distribute(&options, full, target) {
                plan.push(last);
                return Some((plan, tail));
            }
        }
        None
    }

    // Row n, column x is the most short pieces possible alongside exactly
    // x longs on at most n bars. Every lower short count is attainable by
    // removing pieces, even from a flush bar. Columns are contiguous for
    // the same reason. The demand caps keep the table small.
    fn several_tails(
        self,
        available: usize,
        usable: i64,
        kerf: i64,
        upper: Counts,
    ) -> (Vec<Counts>, usize) {
        let [want_x, want_y] = self.count;
        let max_x = want_x.min(capacity(usable, self.step[0] - kerf, kerf) as usize);
        let caps: Vec<_> = (0..=max_x)
            .map(|i| want_y.min(self.short_capacity(usable, kerf, i) as usize))
            .collect();
        let mut rows = vec![vec![0usize]];
        let mut nodes = 0;
        for _ in 0..available {
            let before = rows.last().unwrap();
            let mut row = vec![0; (before.len() + max_x).min(want_x + 1)];
            for (i, &cap) in caps.iter().enumerate() {
                for (slot, &prior) in row[i..].iter_mut().zip(before) {
                    *slot = (*slot).max(want_y.min(prior + cap));
                    nodes += 1;
                }
            }
            let done = row.get(upper[0]).is_some_and(|&y| y >= upper[1]);
            rows.push(row);
            if done {
                break;
            }
        }

        let (mut x, mut y) = rows
            .last()
            .unwrap()
            .iter()
            .copied()
            .enumerate()
            .max_by_key(|&(x, y)| (x + y, x))
            .unwrap();
        let fits = |n: usize, x: usize, y: usize| rows[n].get(x).is_some_and(|&cap| y <= cap);
        let opened = (1..rows.len()).find(|&n| fits(n, x, y)).unwrap();

        // Each flush bar saves exactly one cut. Try aggregates in order
        // of decreasing savings, retaining a witness for the remainder.
        let target = Self {
            count: [x, y],
            ..self
        };
        let size = usable + kerf;
        let options: Vec<_> = target.solutions(size).collect();
        let mut patterns = Vec::new();
        if !options.is_empty() {
            'flush: for n in (1..=opened).rev() {
                for [a, b] in target.solutions(n as i64 * size) {
                    if !fits(opened - n, x - a, y - b) {
                        continue;
                    }
                    if let Some(full) = distribute(&options, n, a) {
                        patterns = full;
                        x -= a;
                        y -= b;
                        break 'flush;
                    }
                }
            }
        }
        // Taking extra shorts here can only ease the remaining demand.
        // Minimal bar count rules out empty bars during reconstruction.
        for n in (0..opened - patterns.len()).rev() {
            let i = (0..=max_x.min(x))
                .rev()
                .find(|&i| fits(n, x - i, y.saturating_sub(caps[i])))
                .expect("reachable bar counts");
            let j = y.min(caps[i]);
            debug_assert!(i + j > 0);
            patterns.push([i, j]);
            x -= i;
            y -= j;
        }
        debug_assert_eq!([x, y], [0, 0]);
        (patterns, nodes)
    }
}

impl Job {
    // A restriction can strand a long rail while leaving short slots on
    // another bar. Try adding the missing longs where they displace the
    // fewest possible shorts, then rematch every short. This is only a
    // candidate: the original plan may still rank higher.
    fn refill_bars(
        &self,
        runs: Runs,
        parts: &[(usize, u32)],
        bars: &[usize],
        assignment: &mut [usize],
        usable: i64,
    ) {
        let (longs, shorts) = assignment.split_at_mut(runs.count[0]);
        let mut counts = vec![0; self.stocks.len()];
        for &id in longs.iter().filter(|&&id| id != UNASSIGNED) {
            counts[id] += 1;
        }
        let max = capacity(usable, runs.step[0] - self.kerf, self.kerf) as usize;
        let slots = |n| runs.short_capacity(usable, self.kerf, n);
        for (slot, &(line, _)) in longs.iter_mut().zip(parts) {
            if *slot != UNASSIGNED {
                continue;
            }
            if let Some(&id) = bars
                .iter()
                .filter(|&&id| counts[id] < max && self.allows(id, line))
                .min_by_key(|&&id| slots(counts[id]) - slots(counts[id] + 1))
            {
                counts[id] += 1;
                *slot = id;
            }
        }
        let free = counts.into_iter().map(slots).collect();
        Matching::assign(self, &parts[runs.count[0]..], bars, free, shorts);
    }

    pub(super) fn paired_bars(
        &self,
        parts: &[(usize, u32)],
        sheets: &[usize],
        lengths: &[i64],
    ) -> Option<(Plan, bool)> {
        let first = *sheets.first()?;
        let usable = lengths[first];
        if sheets
            .iter()
            .any(|&id| lengths[id] != usable || self.gross(id) != self.gross(first))
        {
            return None;
        }
        // order(0) sorts linear pieces by decreasing length. First solve
        // the relaxation in which all stock can serve both lengths.
        let length = |&(line, _): &(usize, u32)| self.parts[line].shapes[0].w;
        let a = length(&parts[0]);
        let split = parts.iter().position(|p| length(p) != a)?;
        let b = length(&parts[split]);
        if parts[split..].iter().any(|p| length(p) != b) {
            return None;
        }
        let runs = Runs {
            count: [split, parts.len() - split],
            step: [a + self.kerf, b + self.kerf],
        };
        let target = runs.best_counts(sheets.len(), usable + self.kerf)?;
        let (patterns, nodes, ranked) =
            if let Some((patterns, tail)) = target.flush_plan(sheets.len(), usable, self.kerf) {
                (patterns, 0, self.exact_tail_credit(tail))
            } else {
                let (patterns, nodes) =
                    runs.several_tails(sheets.len(), usable, self.kerf, target.count);
                // At fixed counts, opened bars and cuts, total tail is
                // fixed. A threshold can change how much is retained.
                // Per-bar price rounding can change the preferred split.
                let mut total = 0;
                let mut discarded = false;
                for &[x, y] in &patterns {
                    let tail = (usable - x as i64 * runs.step[0] - y as i64 * runs.step[1]).max(0);
                    total += tail;
                    discarded |= tail > 0 && tail < self.economics.min_length;
                }
                let ranked = (!self.economics.value_first || self.economics.credit_bps == 0)
                    && (!discarded || total < self.economics.min_length);
                (patterns, nodes, ranked)
            };
        let mut assignment = vec![UNASSIGNED; parts.len()];
        let bars = &sheets[..patterns.len()];
        let (mut left, mut right) = (0, split);
        for (&id, [x, y]) in bars.iter().zip(patterns) {
            assignment[left..left + x].fill(id);
            assignment[right..right + y].fill(id);
            left += x;
            right += y;
        }
        // Realize each length independently on its exact physical slots.
        // Filling every slot proves the relaxed bound is attainable under
        // these permissions. A vacancy leaves a candidate for comparison.
        let mut filled = true;
        for range in [0..split, split..parts.len()] {
            let run = &parts[range.clone()];
            let slots = &mut assignment[range];
            if run
                .iter()
                .zip(slots.iter())
                .all(|(&(line, _), &id)| id == UNASSIGNED || self.allows(id, line))
            {
                continue;
            }
            let mut free = vec![0; self.stocks.len()];
            let mut need = 0;
            for &id in slots.iter().filter(|&&id| id != UNASSIGNED) {
                free[id] += 1;
                need += 1;
            }
            filled &= Matching::assign(self, run, bars, free, slots) == need;
        }
        let mut plan = self.bars_plan(parts, &assignment);
        if !filled {
            self.refill_bars(runs, parts, bars, &mut assignment, usable);
            let repaired = self.bars_plan(parts, &assignment);
            if self.rank(&repaired) < self.rank(&plan) {
                plan = repaired;
            }
            plan.passes += 1;
        }
        plan.nodes = nodes;
        Some((plan, ranked && filled))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Enumerate every legal last bar, preserving both exact quantities
    // rather than compressing the short count into one capacity per row.
    fn check_splits(a: i64, b: i64, usable: i64, kerf: i64) {
        let cuts = |x: usize, y: usize| {
            if x + y == 0 {
                return None;
            }
            let separating = x + y - 1;
            let end = usable - x as i64 * a - y as i64 * b - separating as i64 * kerf;
            (end == 0 || end >= kerf).then_some(separating + usize::from(end > 0))
        };
        let mut costs = [[(usize::MAX, 0); 5]; 5];
        costs[0][0] = (0, 0);
        for x in 0..=4 {
            for y in 0..=4 {
                for i in 0..=x {
                    for j in 0..=y {
                        let Some(extra) = cuts(i, j) else { continue };
                        let (bars, used) = costs[x - i][y - j];
                        if bars < 3 {
                            costs[x][y] = costs[x][y].min((bars + 1, used + extra));
                        }
                    }
                }
                if x == 0 || y == 0 {
                    continue;
                }
                let runs = Runs {
                    count: [x, y],
                    step: [a + kerf, b + kerf],
                };
                for available in 1..=3 {
                    let rank = |i: usize, j: usize, n, c| (x + y - i - j, x - i, n, c);
                    let mut expected = rank(0, 0, 0, 0);
                    for (i, row) in costs.iter().take(x + 1).enumerate() {
                        for (j, &(n, c)) in row.iter().take(y + 1).enumerate() {
                            if n <= available {
                                expected = expected.min(rank(i, j, n, c));
                            }
                        }
                    }
                    if expected.2 == 0 {
                        continue;
                    }
                    let upper = runs.best_counts(available, usable + kerf).unwrap();
                    let (bars, _) = runs.several_tails(available, usable, kerf, upper.count);
                    let (mut longs, mut shorts, mut count) = (0, 0, 0);
                    for &[i, j] in &bars {
                        longs += i;
                        shorts += j;
                        count += cuts(i, j).expect("a physical bar with legal cuts");
                    }
                    assert!(longs <= x && shorts <= y);
                    assert_eq!(
                        rank(longs, shorts, bars.len(), count),
                        expected,
                        "{x}*{a}, {y}*{b}, {available} bars of {usable}, kerf {kerf}"
                    );
                }
            }
        }
    }

    #[test]
    fn two_length_shortfalls_bar_counts_and_cuts_match_every_small_split() {
        for kerf in 1..=3 {
            for a in 2..=6 {
                for b in 1..a {
                    for usable in 1..=16 {
                        check_splits(a, b, usable, kerf);
                    }
                }
            }
        }
    }

    // Enumerate small bar allocations without the progression or total-length
    // bound. The final bar is allowed a full kerf and a tail.
    fn feasible(runs: Runs, usable: i64, kerf: i64, bars: usize) -> bool {
        let [a, b] = runs.step;
        let [x, y] = runs.count;
        if bars == 1 {
            let left =
                usable - x as i64 * (a - kerf) - y as i64 * (b - kerf) - (x + y - 1) as i64 * kerf;
            return left == 0 || left >= kerf;
        }
        for i in 0..=x {
            for j in 0..=y {
                if i + j == 0 || i + j == x + y {
                    continue;
                }
                let length =
                    i as i64 * (a - kerf) + j as i64 * (b - kerf) + (i + j - 1) as i64 * kerf;
                if length == usable
                    && feasible(
                        Runs {
                            count: [x - i, y - j],
                            ..runs
                        },
                        usable,
                        kerf,
                        bars - 1,
                    )
                {
                    return true;
                }
            }
        }
        false
    }

    #[test]
    fn mixtures_match_independent_integer_splits_with_a_single_tail() {
        for kerf in 0..=2 {
            for a in 2..=6 {
                for b in 1..a {
                    for usable in 1..=15 {
                        for x in 1..=5 {
                            for y in 1..=5 {
                                let runs = Runs {
                                    count: [x, y],
                                    step: [a + kerf, b + kerf],
                                };
                                let expected = (1..=3).find(|&n| feasible(runs, usable, kerf, n));
                                let witness = runs.flush_plan(3, usable, kerf);
                                assert_eq!(
                                    witness.as_ref().map(|(v, _)| v.len()),
                                    expected,
                                    "{x}*{a} + {y}*{b} on {usable} with kerf {kerf}"
                                );
                                let Some((bars, tail)) = witness else {
                                    continue;
                                };
                                let mut totals = [0, 0];
                                for (i, &[u, v]) in bars.iter().enumerate() {
                                    assert!(u + v > 0);
                                    totals[0] += u;
                                    totals[1] += v;
                                    let length =
                                        u as i64 * a + v as i64 * b + (u + v - 1) as i64 * kerf;
                                    if i + 1 == bars.len() && length != usable {
                                        assert_eq!(length + kerf + tail, usable);
                                    } else {
                                        assert_eq!(length, usable);
                                        if i + 1 == bars.len() {
                                            assert_eq!(tail, 0);
                                        }
                                    }
                                }
                                assert_eq!(totals, [x, y]);
                            }
                        }
                    }
                }
            }
        }
    }
}
