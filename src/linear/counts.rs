//! Dynamic programming for orders with equal lengths and eligibility.
//! Compare allocations for one new physical bar at each demand count.
use super::{Job, Score};
use std::{cmp::Reverse, collections::VecDeque};

// A bar supplies an unbroken range of counts. Compare the marginal score
// at each count using exact addition. This covers the retained-tail cutoff,
// the cut saved by a flush end, and rounded credit without assuming any
// particular price formula. Short rows use direct enumeration.
fn linear_runs(scores: &[Score]) -> Vec<(usize, usize)> {
    let mut runs = vec![];
    let mut start = 0;
    while start < scores.len() {
        if runs.len() == 4 {
            return vec![];
        }
        let mut end = (start + 2).min(scores.len());
        while end < scores.len()
            && scores[end - 2] + scores[end] == scores[end - 1] + scores[end - 1]
        {
            end += 1;
        }
        // Scores are zero indexed, quantities start at one.
        runs.push((start + 1, end));
        start = end;
    }
    runs
}

// Descending source counts prevent opening the same physical bar twice.
// Equal assignments retain unused stock first, then prefer fewer new pieces
// from this stock ID by keeping the largest old count.
fn enumerate_counts(
    best: &mut [Option<Score>],
    choices: &mut [u16],
    reachable: usize,
    increments: &[Score],
) -> usize {
    let n = best.len() - 1;
    let mut nodes = 0;
    for start in (0..=reachable).rev() {
        let Some(prefix) = best[start] else { continue };
        for (k, &more) in increments.iter().take(n - start).enumerate() {
            let end = start + k + 1;
            let candidate = prefix + more;
            nodes += 1;
            if best[end].is_none_or(|old| candidate < old) {
                best[end] = Some(candidate);
                choices[end] = (k + 1) as u16;
            }
        }
    }
    nodes
}

pub(super) fn advance(
    job: &Job,
    id: usize,
    best: &mut [Option<Score>],
    choices: &mut [u16],
    reachable: usize,
    increments: &[Score],
) -> usize {
    if reachable < 8 || increments.len() < 24 {
        return enumerate_counts(best, choices, reachable, increments);
    }
    let before: Vec<_> = best[..=reachable]
        .iter()
        .map(|x| x.expect("each prefix up to capacity is reachable"))
        .collect();
    let mut row = Row {
        before: &before,
        increments,
        best,
        choices,
        nodes: 0,
    };
    let mut runs = linear_runs(increments);
    let mut retained = 0;
    if runs.is_empty() {
        // Only the positive, retained tails incur fractional credits.
        let step = job.parts[0].shapes[0].w + job.kerf;
        let free = (job.usable(id).w - job.economics.min_length.max(1)).max(0);
        retained = usize::min((free / step) as usize, increments.len());
        runs = linear_runs(&increments[retained..]);
        if !job.economics.value_first
            || job.economics.credit_bps == 0
            || retained == 0
            || (runs.is_empty() && retained < increments.len())
        {
            return enumerate_counts(row.best, row.choices, reachable, increments);
        }
        row.rounded(job, id, retained, step);
    }
    for (lo, hi) in runs {
        row.affine(lo + retained, hi + retained);
    }
    row.nodes
}

struct Row<'a> {
    before: &'a [Score],
    increments: &'a [Score],
    best: &'a mut [Option<Score>],
    choices: &'a mut [u16],
    nodes: usize,
}

impl Row<'_> {
    fn consider(&mut self, total: usize, start: usize) {
        let take = (total - start) as u16;
        let candidate = self.before[start] + self.increments[total - start - 1];
        self.nodes += 1;
        if self.best[total].is_none_or(|old| (candidate, take) < (old, self.choices[total])) {
            self.best[total] = Some(candidate);
            self.choices[total] = take;
        }
    }

    // Within a constant-difference run the order between two source counts
    // cannot change as the total grows. Keep only candidates that can still
    // win in this sliding interval. Equal scores prefer the larger prefix.
    fn affine(&mut self, lo: usize, hi: usize) {
        let reachable = self.before.len() - 1;
        let mut queue = VecDeque::<usize>::with_capacity(reachable + 1);
        for total in lo..=usize::min(self.best.len() - 1, reachable + hi) {
            while queue.front().is_some_and(|&k| k + hi < total) {
                queue.pop_front();
            }
            let start = total - lo;
            if start <= reachable {
                let score = self.before[start] + self.increments[lo - 1];
                self.nodes += 1;
                while let Some(&k) = queue.back() {
                    self.nodes += 1;
                    if self.before[k] + self.increments[total - k - 1] < score {
                        break;
                    }
                    queue.pop_back();
                }
                queue.push_back(start);
            }
            let k = *queue
                .front()
                .expect("quantity interval overlaps the prior row");
            self.consider(total, k);
        }
    }

    // For t total pieces and k from earlier bars, this bar leaves
    // U - step * (t-k). Its credit in micro-units is floor((A(t)+B(k))/D).
    // Splitting B(k) into quotient and remainder leaves only one carry
    // bit at each t. On either side of D - (A(t) mod D) the same prefix
    // ranking works. Re-score both winners using the ordinary exact rule.
    fn rounded(&mut self, job: &Job, id: usize, max_count: usize, step: i64) {
        let rate = i128::from(job.stocks[id].value.unwrap_or_default())
            * i128::from(job.economics.credit_bps);
        let denominator = job.gross(id) * 10000;
        let quantity = rate * i128::from(step);
        let base = rate * i128::from(job.usable(id).w);
        let end = self.before.len();
        let mut keys = Vec::with_capacity(end);
        let mut order = Vec::with_capacity(end);
        for (k, &prefix) in self.before.iter().enumerate() {
            let b = quantity * k as i128;
            keys.push((
                prefix.retained_prefix(k, end - 1, step, b / denominator),
                Reverse(k),
            ));
            order.push((b % denominator, k));
        }
        order.sort_unstable();
        let mut rank = vec![0; end];
        for (i, &(_, k)) in order.iter().enumerate() {
            rank[k] = i;
        }
        let mut index = CreditIndex::new(keys);
        for total in 1..=usize::min(self.best.len() - 1, end - 1 + max_count) {
            if total > max_count {
                index.set(rank[total - max_count - 1], CreditIndex::EMPTY);
            }
            if total <= end {
                index.set(rank[total - 1], total - 1);
            }
            // The common term may be negative once t exceeds the bar's
            // capacity. Euclidean remainder still yields the correct carry.
            let a = base - quantity * total as i128;
            let threshold = denominator - a.rem_euclid(denominator);
            let pivot = order.partition_point(|&(r, _)| r < threshold);
            for range in [0..pivot, pivot..end] {
                if let Some(k) = index.minimum(range) {
                    self.consider(total, k);
                }
            }
        }
        self.nodes += index.comparisons;
    }
}

// Source indices are ordered by the fractional part of the credit.
// Each leaf is either inactive or the corresponding source count.
// Internal nodes keep the cheapest active source for that range.
struct CreditIndex {
    keys: Vec<(Score, Reverse<usize>)>,
    tree: Vec<usize>,
    comparisons: usize,
}

impl CreditIndex {
    const EMPTY: usize = usize::MAX;
    fn new(keys: Vec<(Score, Reverse<usize>)>) -> Self {
        let tree = vec![Self::EMPTY; 2 * keys.len()];
        Self {
            keys,
            tree,
            comparisons: 0,
        }
    }

    fn better(&mut self, a: usize, b: usize) -> usize {
        if a == Self::EMPTY {
            return b;
        }
        if b == Self::EMPTY {
            return a;
        }
        self.comparisons += 1;
        if self.keys[a] <= self.keys[b] {
            a
        } else {
            b
        }
    }

    fn set(&mut self, index: usize, source: usize) {
        let mut i = self.keys.len() + index;
        self.tree[i] = source;
        while i > 1 {
            i /= 2;
            let best = self.better(self.tree[2 * i], self.tree[2 * i + 1]);
            if self.tree[i] == best {
                break;
            }
            self.tree[i] = best;
        }
    }

    fn minimum(&mut self, range: std::ops::Range<usize>) -> Option<usize> {
        let mut lo = self.keys.len() + range.start;
        let mut hi = self.keys.len() + range.end;
        let mut best = Self::EMPTY;
        while lo < hi {
            if lo % 2 == 1 {
                best = self.better(best, self.tree[lo]);
                lo += 1;
            }
            if hi % 2 == 1 {
                hi -= 1;
                best = self.better(best, self.tree[hi]);
            }
            lo /= 2;
            hi /= 2;
        }
        (best != Self::EMPTY).then_some(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn optimized_rows_match_every_count_and_physical_predecessor() {
        // Include exact ends, partial kerfs, marginal credits, identical
        // bars, ties after integer rounding, and non-power-of-two windows.
        let mut job=Job::checked(serde_json::from_value(json!({
            "version":1,"job_id":"WINDOW","process":"linear","unit":"mm",
            "stock_revision":"S1","demand_revision":"D1",
            "policy":{"edge":0,"kerf":0.003,"web":0,"search":"multi","prefer_remnants":true},
            "stock":[{"id":"B","kind":"full","state":"available","material":"M","section":"S","length":1}],
            "parts":[{"id":"L","order":"O","part":"Spacer","revision":"A","qty":119,"material":"M","section":"S","length":0.017}]
        })).unwrap()).unwrap();
        let step = job.kerf + job.parts[0].shapes[0].w;
        let n = job.copies;
        let mut fractional = 0;
        for (trial, price) in [0_u64, 1, 53, 137, 9359267, 9_007_199_254_740_991]
            .into_iter()
            .enumerate()
        {
            for (min, bps) in [
                (0, 0),
                (0, 10000),
                (1, 5001),
                (41, 9999),
                (540, 10000),
                (2400, 999),
            ] {
                job.economics.credit_bps = bps;
                job.economics.value_first = trial != 0;
                job.economics.min_length = min;
                job.economics.handling = trial as u64;
                job.stocks[0].value = Some(price);
                let mut best = vec![None; n + 1];
                best[0] = Some(Score::default());
                let mut reach = 0;
                for width in [699, 699, 1137, 1200, 1181, 2064, 4020] {
                    job.stocks[0].w = width;
                    let mut scores = vec![];
                    for q in 1..=n {
                        let spare = width + job.kerf - step * q as i64;
                        if spare < 0 || (spare > 0 && spare < job.kerf) {
                            break;
                        }
                        scores.push(job.rank_bar(
                            0,
                            (spare - job.kerf).max(0),
                            q - usize::from(spare == 0),
                        ));
                    }
                    fractional += usize::from(reach >= 8 && linear_runs(&scores).is_empty());
                    let mut want = best.clone();
                    let mut expected = vec![0; n + 1];
                    let mut choices = expected.clone();
                    enumerate_counts(&mut want, &mut expected, reach, &scores);
                    advance(&job, 0, &mut best, &mut choices, reach, &scores);
                    assert_eq!(choices, expected, "{price} {min} {bps} {width}");
                    assert_eq!(best, want, "{price} {min} {bps} {width}");
                    reach = n.min(reach + scores.len());
                }
            }
        }
        assert!(fractional > 20);
    }
}
