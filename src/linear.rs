//! Cut lists are searched using residual lengths. A branch spends one full
//! kerf unless its last part touches the usable end. Saw evidence is materialized
//! on improvements, instead of copying the board and all its cuts at every node.
use crate::engine::Score;
use crate::saw::Rect;
use crate::{
    model::Job,
    saw,
    solver::{Missing, Placed, Plan},
};

mod counts;
mod patterns;

const UNASSIGNED: usize = usize::MAX;
const LIMIT: usize = 100_000;
struct Assignment<'a> {
    job: &'a Job,
    parts: Vec<(usize, u32)>,
    sheets: Vec<usize>,
    lengths: Vec<i64>,
    left: Vec<i64>,
    assignment: Vec<usize>,
    best: Plan,
    best_score: Score,
    nodes: usize,
    allow_gross_prune: bool,
    least_full_gross: i128,
}

fn tail(free: i64, length: i64, kerf: i64) -> Option<i64> {
    let spare = free - length;
    if spare == 0 {
        Some(0)
    } else if spare >= kerf {
        Some(spare - kerf)
    } else {
        None
    }
}

impl Job {
    fn opened_length(&self, plan: &Plan) -> i128 {
        plan.boards
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.parts.is_empty())
            .map(|(i, _)| self.gross(i))
            .sum()
    }

    fn bars_plan(&self, parts: &[(usize, u32)], assignment: &[usize]) -> Plan {
        let mut plan = self.blank();
        for (&(line, copy), &sheet) in parts.iter().zip(assignment) {
            if sheet == UNASSIGNED {
                plan.missing.push(Missing {
                    line,
                    copy,
                    reason: self.reason(line, false),
                });
                continue;
            }
            let b = &mut plan.boards[sheet];
            let shape = &self.parts[line].shapes[0];
            let free = b.free.pop().expect("residual length");
            let split = saw::split(free, shape, self.kerf, false).expect("legal bar tail");
            b.parts.push(Placed {
                line,
                copy,
                variant: 0,
                rect: Rect { w: shape.w, ..free },
                ring: vec![],
            });
            b.free = split.drops;
            b.cuts.extend(split.cuts);
        }
        plan.missing.sort_by_key(|m| (m.line, m.copy));
        plan
    }

    // With the fewest possible bars and maximum flush endings, any e
    // extra bars leave at most e * usable + our last tail in total. Even
    // assigning credit to the highest prices first can refund at most
    // those e prices plus our last credit. Individually rounded-down
    // credits cannot exceed this bound. A positive uncredited last tail
    // can break the argument, so allow full search in that case.
    fn exact_tail_credit(&self, tail: i64) -> bool {
        !self.economics.value_first
            || self.economics.credit_bps == 0
            || tail == 0
            || tail >= self.economics.min_length
    }

    // The eligible bars are already in policy order. When filling one
    // leaves no drop, use the cheapest prefix and concentrate unused slots
    // on the last bar. This also maximizes the number of flush endings.
    fn uniform_bars(
        &self,
        parts: &[(usize, u32)],
        sheets: &[usize],
        lengths: &[i64],
        length: i64,
    ) -> Option<(Plan, bool)> {
        let &first = sheets.first()?;
        let usable = lengths[first];
        let gross = self.gross(first);
        if sheets
            .iter()
            .any(|&i| lengths[i] != usable || self.gross(i) != gross)
        {
            return None;
        }
        let slots = capacity(usable, length, self.kerf) as usize;
        let step = length + self.kerf;
        let full = slots as i64 * step;
        if slots == 0 || (full != usable && full != usable + self.kerf) {
            return None;
        }
        let complete = parts.len().div_ceil(slots) <= sheets.len();
        let last = parts.len() % slots;
        if complete && last > 0 && !self.exact_tail_credit(usable - last as i64 * step) {
            return None;
        }
        let assignment: Vec<_> = (0..parts.len())
            .map(|i| sheets.get(i / slots).copied().unwrap_or(UNASSIGNED))
            .collect();
        let mut plan = self.bars_plan(parts, &assignment);
        plan.passes = 1;
        Some((plan, complete))
    }

    // All copies in a run have the same length and exactly the same
    // eligible stock. At each quantity retain the best ranked allocation.
    // A second scalar table computes the true gross minimum even when price
    // or remnant preference asks us to pick a different solution.
    fn bar_counts(
        &self,
        parts: &[(usize, u32)],
        sheets: &[usize],
        lengths: &[i64],
    ) -> (Plan, &'static str, bool) {
        let n = parts.len();
        let length = self.parts[parts[0].0].shapes[0].w;
        // When the smallest preferred bar can take the entire run, adding
        // more stock cannot improve material ranking. A value objective
        // with retained credit still needs the full search.
        if let Some(&first) = sheets.first() {
            if !self.economics.value_first
                && capacity(lengths[first], length, self.kerf) as usize >= n
                // A preferred remnant may be longer than a full bar. In
                // that case the independent gross table still has work.
                && sheets.iter().all(|&id| self.gross(id) >= self.gross(first))
            {
                let mut plan = self.bars_plan(parts, &vec![first; n]);
                plan.passes = 1;
                return (plan, "bar_counts", true);
            }
        }
        if let Some((plan, complete)) = self.uniform_bars(parts, sheets, lengths, length) {
            return (plan, "bar_counts", complete);
        }
        let mut chosen = vec![vec![0u16; n + 1]; sheets.len()];
        let mut best = vec![None; n + 1];
        let mut minimum = vec![i128::MAX; n + 1];
        best[0] = Some(Score::default());
        minimum[0] = 0;
        let mut reachable = 0;
        let mut nodes = 0;
        for (row, &id) in sheets.iter().enumerate() {
            // From the near end, consume exactly one kerf when the tail is
            // nonempty. A shorter positive tail makes the next cut illegal.
            let mut increments = vec![];
            let mut rest = lengths[id];
            for count in 1..=n {
                let Some(next) = tail(rest, length, self.kerf) else {
                    break;
                };
                let cuts = count - usize::from(rest == length);
                increments.push(self.rank_bar(id, next, cuts));
                rest = next;
            }
            let gross = self.gross(id);
            nodes += counts::advance(
                self,
                id,
                &mut best,
                &mut chosen[row],
                reachable,
                &increments,
            );
            // A source producing fewer pieces cannot need more gross
            // stock. Drop copies from the tail to obtain any smaller count.
            // For the independent gross floor, using the new bar at maximum
            // capacity thus dominates any smaller positive contribution.
            reachable = n.min(reachable + increments.len());
            for end in (1..=reachable).rev() {
                let start = end.saturating_sub(increments.len());
                minimum[end] = minimum[end].min(minimum[start] + gross);
            }
        }
        let mut assignment = vec![UNASSIGNED; n];
        let mut count = reachable;
        for (row, &id) in sheets.iter().enumerate().rev() {
            let used = chosen[row][count] as usize;
            assignment[count - used..count].fill(id);
            count -= used;
        }
        debug_assert_eq!(count, 0);
        let mut plan = self.bars_plan(parts, &assignment);
        plan.passes = 1;
        plan.nodes = nodes;
        let proven = reachable == n && minimum[n] == self.opened_length(&plan);
        (plan, "bar_counts", proven)
    }
}

// One node per demand line and one capacity per physical bar. Copies
// sharing a length use the same space, even when they have different
// owners, sections or reservations. Reverse an earlier assignment along
// an augmenting path before declaring a shortfall.
struct Matching {
    choices: Vec<Vec<usize>>,
    free: Vec<u32>,
    used: Vec<Vec<u32>>,
    occupants: Vec<u128>,
}

impl Matching {
    // A capacity is a physical quota on a particular bar. Pieces in one
    // call have the same length, but can have different orders, revisions
    // and eligibility. Every line is present in full, in copy order.
    fn assign(
        job: &Job,
        parts: &[(usize, u32)],
        bars: &[usize],
        free: Vec<u32>,
        assignment: &mut [usize],
    ) -> usize {
        let mut flow = Self {
            free,
            used: vec![vec![0; job.parts.len()]; job.stocks.len()],
            choices: vec![vec![]; job.parts.len()],
            occupants: vec![0; job.stocks.len()],
        };
        let mut lines: Vec<_> = parts
            .iter()
            .filter_map(|&(line, copy)| (copy == 1).then_some(line))
            .collect();
        for &line in &lines {
            flow.choices[line].extend(bars.iter().copied().filter(|&id| job.allows(id, line)));
        }
        lines.sort_by_key(|&line| flow.choices[line].len());
        let mut placed = 0;
        for line in lines {
            let mut left = job.request.parts[line].qty;
            while left > 0 {
                let qty = flow.augment(line, left, &mut 0, &mut 0);
                if qty == 0 {
                    break;
                }
                left -= qty;
                placed += qty as usize;
            }
        }
        assignment.fill(UNASSIGNED);
        let mut k = 0;
        while k < parts.len() {
            let line = parts[k].0;
            let end = k + job.request.parts[line].qty as usize;
            for &id in bars {
                let n = flow.used[id][line] as usize;
                assignment[k..k + n].fill(id);
                k += n;
            }
            k = end;
        }
        placed
    }

    fn augment(&mut self, line: usize, want: u32, seen: &mut u128, bars: &mut u64) -> u32 {
        *seen |= 1u128 << line;
        for &id in &self.choices[line] {
            if self.free[id] == 0 {
                continue;
            }
            let qty = want.min(self.free[id]);
            self.free[id] -= qty;
            self.used[id][line] += qty;
            self.occupants[id] |= 1u128 << line;
            return qty;
        }
        for i in 0..self.choices[line].len() {
            let id = self.choices[line][i];
            let bit = 1u64 << id;
            if *bars & bit != 0 {
                continue;
            }
            *bars |= bit;
            while self.occupants[id] & !*seen != 0 {
                let other = (self.occupants[id] & !*seen).trailing_zeros() as usize;
                let moved = self.augment(other, want.min(self.used[id][other]), seen, bars);
                if moved == 0 {
                    continue;
                }
                self.used[id][other] -= moved;
                if self.used[id][other] == 0 {
                    self.occupants[id] &= !(1u128 << other);
                }
                self.used[id][line] += moved;
                self.occupants[id] |= 1u128 << line;
                return moved;
            }
        }
        0
    }
}

fn capacity(free: i64, length: i64, kerf: i64) -> u32 {
    let mut q = (free + kerf) / (length + kerf);
    // q pieces require q-1 separating cuts, then either no tail or a full
    // final cut. A positive remainder below one kerf invalidates just q.
    let rest = free + kerf - q * (length + kerf);
    if q > 0 && rest != 0 && rest < kerf {
        q -= 1;
    }
    q as u32
}

impl Assignment<'_> {
    fn allocate_slots(&self, by_rate: bool) -> Plan {
        let length = self.job.parts[0].shapes[0].w;
        let free: Vec<_> = self
            .lengths
            .iter()
            .map(|&len| capacity(len, length, self.job.kerf))
            .collect();
        let mut bars = self.sheets.clone();
        if by_rate {
            let cost = |id: usize| {
                let b = &self.job.stocks[id];
                if self.job.economics.value_first {
                    i128::from(b.value.unwrap_or_default())
                        + i128::from(self.job.economics.handling)
                } else {
                    self.job.gross(id)
                }
            };
            let fresh = |id: usize| self.job.stock_priority(id).0;
            let slots = |id: usize| i128::from(free[id]).min(self.parts.len() as i128);
            bars.sort_by(|&a, &b| {
                fresh(a)
                    .cmp(&fresh(b))
                    .then_with(|| (cost(a) * slots(b)).cmp(&(cost(b) * slots(a))))
                    .then_with(|| slots(b).cmp(&slots(a)))
            });
        }
        let mut assignment = vec![UNASSIGNED; self.parts.len()];
        Matching::assign(self.job, &self.parts, &bars, free, &mut assignment);
        self.job.bars_plan(&self.parts, &assignment)
    }
    fn accept(&mut self, missing: usize, gross: i128, lost: i128, cuts: usize) {
        if missing == 0 {
            self.least_full_gross = self.least_full_gross.min(gross);
        }
        let mut rank = Score::saw(missing, lost, cuts);
        for &id in &self.sheets {
            if self.left[id] != self.lengths[id] {
                rank = rank + self.job.rank_bar(id, self.left[id], 0);
            }
        }
        if rank < self.best_score {
            let candidate = self.job.bars_plan(&self.parts, &self.assignment);
            debug_assert_eq!(rank, self.job.rank(&candidate));
            self.best_score = rank;
            self.best = candidate;
        }
    }

    fn visit(
        &mut self,
        k: usize,
        missing: usize,
        gross: i128,
        lost: i128,
        cuts: usize,
        start: usize,
    ) {
        if self.nodes >= LIMIT
            || missing > self.best.missing.len()
            || (self.allow_gross_prune && gross > self.least_full_gross)
        {
            return;
        }
        self.nodes += 1;
        if k == self.parts.len() {
            self.accept(missing, gross, lost, cuts);
            return;
        }
        let line = self.parts[k].0;
        let length = self.job.parts[line].shapes[0].w;
        // Copies of one line occur together. Sort their stock assignments
        // and put omissions last. Permuting their copy numbers adds no fit.
        let repeats = self.parts.get(k + 1).is_some_and(|p| p.0 == line);
        for pos in start..self.sheets.len() {
            let i = self.sheets[pos];
            if !self.job.allows(i, line) {
                continue;
            }
            let old = self.left[i];
            let Some(next) = tail(old, length, self.job.kerf) else {
                continue;
            };
            let s = &self.job.stocks[i];
            // Equal remaining lengths alone cannot erase protected reservations.
            if self.sheets[start..pos].iter().any(|&j| {
                let p = &self.job.stocks[j];
                self.left[j] == old
                    && s.w == p.w
                    && s.key == p.key
                    && s.remnant == p.remnant
                    && s.allowed == p.allowed
                    && s.value == p.value
            }) {
                continue;
            }
            let total = if old == self.lengths[i] {
                gross + self.job.gross(i)
            } else {
                gross
            };
            self.left[i] = next;
            self.assignment[k] = i;
            self.visit(
                k + 1,
                missing,
                total,
                lost,
                cuts + usize::from(old != length),
                if repeats { pos } else { 0 },
            );
            self.left[i] = old;
            if self.nodes >= LIMIT {
                return;
            }
        }
        if missing < self.best.missing.len() {
            self.assignment[k] = UNASSIGNED;
            self.visit(
                k + 1,
                missing + 1,
                gross,
                lost + self.job.parts[line].area2,
                cuts,
                if repeats { self.sheets.len() } else { 0 },
            );
        }
    }
}

impl Job {
    pub(crate) fn linear_search(&self) -> (Plan, &'static str, bool) {
        let parts = self.order(0);
        let lengths: Vec<_> = (0..self.stocks.len()).map(|i| self.usable(i).w).collect();
        let mut sheets: Vec<_> = (0..self.stocks.len())
            .filter(|&id| {
                self.parts.iter().enumerate().any(|(line, p)| {
                    self.allows(id, line) && tail(lengths[id], p.shapes[0].w, self.kerf).is_some()
                })
            })
            .collect();
        sheets.sort_by_key(|&i| self.stock_priority(i));
        let common_length = self
            .parts
            .iter()
            .all(|p| p.shapes[0].w == self.parts[0].shapes[0].w);
        if self.copies > 1
            && common_length
            && sheets
                .iter()
                .all(|&s| (0..self.parts.len()).all(|line| self.allows(s, line)))
        {
            return self.bar_counts(&parts, &sheets, &lengths);
        }
        let patterns = if common_length {
            None
        } else {
            match self.paired_bars(&parts, &sheets, &lengths) {
                Some((plan, true)) => {
                    let complete = plan.missing.is_empty();
                    return (plan, "bar_patterns", complete);
                }
                Some((plan, false)) => Some(plan),
                None => None,
            }
        };
        let mut left = lengths.clone();
        let mut assignment = vec![UNASSIGNED; parts.len()];
        let mut gross = 0i128;
        for (k, &(line, _)) in parts.iter().enumerate() {
            let len = self.parts[line].shapes[0].w;
            let chosen = sheets
                .iter()
                .copied()
                .filter(|&i| self.allows(i, line))
                .filter_map(|i| tail(left[i], len, self.kerf).map(|rest| (i, rest)))
                .min_by_key(|&(i, rest)| {
                    let (new, cost, _, _) = self.stock_priority(i);
                    (left[i] == lengths[i], new, cost, rest, i)
                });
            if let Some((i, rest)) = chosen {
                if left[i] == lengths[i] {
                    gross += self.gross(i)
                }
                left[i] = rest;
                assignment[k] = i;
            }
        }
        let best = self.bars_plan(&parts, &assignment);
        let best_score = self.rank(&best);
        let mut search = Assignment {
            job: self,
            parts,
            sheets,
            lengths: lengths.clone(),
            left: lengths,
            assignment,
            best,
            best_score,
            nodes: 0,
            allow_gross_prune: !self.economics.value_first
                && (!self.request.policy.prefer_remnants || self.stocks.iter().all(|s| s.remnant)),
            least_full_gross: i128::MAX,
        };

        if search.best.missing.is_empty() {
            search.least_full_gross = gross;
        }
        let exact = search.parts.len() <= 64 && search.sheets.len() <= 16;
        let mut method = "residual_fit";
        if exact {
            search.visit(0, 0, 0, 0, 0, 0);
            method = "residual_search";
        }
        let exhausted = !exact || search.nodes >= LIMIT;
        let mut passes = 1;
        // A two-length witness proves the minimum gross for a complete
        // order even when rounded prices or retained drops need comparison.
        // Do not charge table transitions to the residual search budget.
        let compare_drops = patterns.is_some();
        let mut gross_floor = None;
        if let Some(mut candidate) = patterns {
            passes += candidate.passes;
            search.nodes += std::mem::take(&mut candidate.nodes);
            if candidate.missing.is_empty() {
                gross_floor = Some(self.opened_length(&candidate));
            }
            let score = self.rank(&candidate);
            if score < search.best_score {
                method = "bar_patterns";
                search.best_score = score;
                search.best = candidate;
            }
        }
        if exhausted && common_length {
            // Maximize the number of legal copies even beyond the exact
            // cost search's budget. Matching does not certify minimum cost.
            for by_rate in [false, true] {
                let candidate = search.allocate_slots(by_rate);
                let score = self.rank(&candidate);
                passes += 1;
                if score < search.best_score {
                    method = "bar_matching";
                    search.best_score = score;
                    search.best = candidate;
                }
            }
        }
        // A gross floor does not settle price or the number of full bars.
        if exhausted
            && (compare_drops
                || self.economics.value_first
                || self.request.policy.prefer_remnants
                || !self.at_floor(&search.best))
        {
            let reference = self.solve();
            passes += reference.passes;
            if self.rank(&reference) < search.best_score {
                search.best = reference;
                method = "reference";
            }
        }
        let mut best = search.best;
        best.passes = passes;
        best.nodes += search.nodes;
        best.limited |= exhausted;
        if !exhausted {
            gross_floor = Some(search.least_full_gross);
        }
        let optimum = best.missing.is_empty()
            && gross_floor.is_some_and(|floor| self.opened_length(&best) == floor);
        (best, method, optimum)
    }
}
