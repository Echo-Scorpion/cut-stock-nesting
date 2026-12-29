//! Necessary conditions on physical plate sets. A set that survives these
//! tests is a search target, not permission to place a part. The optimistic
//! cost of the surviving sets is also a lower bound for a complete order.
use crate::{geometry::twice_area, model::Job, solver::Plan};

#[derive(Clone, Copy, PartialOrd, Ord, PartialEq, Eq, Default)]
pub(super) struct Cost {
    money: i128,
    full: usize,
    gross: i128,
    count: usize,
}

pub(super) struct Catalog {
    pub targets: Vec<(Cost, u64)>,
    exhaustive: bool,
}

impl Cost {
    pub fn relevant(self, incumbent: Option<Self>) -> bool {
        incumbent.is_none_or(|c| self < c || self.gross < c.gross)
    }
    fn add(&mut self, job: &Job, id: usize) {
        let s = &job.stocks[id];
        if job.economics.value_first {
            self.money += i128::from(s.value.unwrap_or(0)) + i128::from(job.economics.handling);
        } else if job.request.policy.prefer_remnants && !s.remnant {
            self.full += 1;
        }
        self.gross += job.gross2(id);
        self.count += 1;
    }

    pub fn of(job: &Job, plan: &Plan) -> Option<Self> {
        if !plan.missing.is_empty() {
            return None;
        }
        let mut cost = Cost::default();
        for (i, board) in plan.boards.iter().enumerate() {
            if !board.parts.is_empty() {
                cost.add(job, i);
            }
        }
        Some(cost)
    }
}

struct Plate {
    id: usize,
    previous: u64,
    max_copies: usize,
    lines: u64,
    area: i128,
    expanded: i128,
}

// A rectangular outer contour reserves the entire footprint, including
// openings. For a common lower bound a x b on every allowed orientation,
// enlarge these rectangles by a square whose diagonal is at most the gap.
// Partition lower-left origins into cells of that enlarged size. Two in
// the same cell would overlap, so the number of cells bounds the count.
// If all projections already touch along one axis, a whole kerf plus web
// must separate parts along the other. Never use this for nonrectangles.
fn rectangle_capacity(w: i64, h: i64, a: i64, b: i64, gap: i64) -> usize {
    let count = |span: i64, part: i64, pad: i64| (span + pad) / (part + pad);
    let side = gap * 707 / 1000;
    let cap = if h <= 2 * b && gap > 0 {
        count(w, a, gap)
    } else if w <= 2 * a && gap > 0 {
        count(h, b, gap)
    } else {
        count(w, a, side) * count(h, b, side)
    };
    cap.min(48) as usize
}

impl Catalog {
    pub fn new(job: &Job) -> Self {
        // Add an axis-aligned square whose diagonal is at most the gap.
        // These expanded outlines can touch but never overlap in area.
        // Every horizontal slice of a connected part gains at least one
        // side length; vertical expansion then spans its enlarged width.
        // The same expansion is applied to the containing rectangle.
        let side = i128::from(job.gap) * 707 / 1000;
        let expansion = |w: i64, h: i64| 2 * side * (i128::from(w + h) + side);
        let mut area = 0;
        let mut expanded = 0;
        let mut rectangles = Vec::with_capacity(job.parts.len());
        for (p, row) in job.parts.iter().zip(&job.request.parts) {
            let shape = &p.shapes[0];
            // Cutouts cannot host other parts. Count the entire outer ring.
            let outer = twice_area(&shape.outer);
            rectangles.push(outer == 2 * i128::from(shape.w) * i128::from(shape.h));
            area += outer * i128::from(row.qty);
            expanded += (outer + expansion(shape.w, shape.h)) * i128::from(row.qty);
        }
        let mut plates: Vec<Plate> = vec![];
        for i in 0..job.stocks.len() {
            let u = job.usable(i);
            let mut lines = 0;
            let mut all_rectangles = true;
            let (mut a, mut b) = (u.w, u.h);
            for (line, part) in job.parts.iter().enumerate() {
                if !job.allows(i, line) {
                    continue;
                }
                for shape in part.shapes.iter().filter(|s| u.fits(s)) {
                    lines |= 1u64 << line;
                    all_rectangles &= rectangles[line];
                    a = a.min(shape.w);
                    b = b.min(shape.h);
                }
            }
            if lines != 0 {
                // Stock equality includes physical geometry, prices, held
                // state and line eligibility. IDs stay in the request. Any
                // k interchangeable plates can use the first k distinct IDs.
                let previous = plates
                    .iter()
                    .rposition(|p| job.stocks[p.id] == job.stocks[i])
                    .map_or(0, |p| 1u64 << p);
                plates.push(Plate {
                    id: i,
                    previous,
                    max_copies: if all_rectangles {
                        rectangle_capacity(u.w, u.h, a, b, job.gap)
                    } else {
                        job.copies
                    },
                    lines,
                    area: job.gross2(i).min(2 * u.area()),
                    expanded: 2 * u.area() + expansion(u.w, u.h),
                });
            }
        }
        let all = (1u64 << job.parts.len()) - 1; // profile orders have at most 48 copies
        let mut targets = vec![];
        // Enumerate small sets first. A new plate is canonical only if its
        // preceding interchangeable ID is already present. A truncated list
        // is useful for search but cannot certify a global lower bound.
        let mut masks = vec![0u64];
        let mut start = 0;
        let mut exhaustive = true;
        'counts: for _ in 0..job.copies {
            let end = masks.len();
            if start == end {
                break;
            }
            for j in start..end {
                let mask = masks[j];
                let next = u64::BITS as usize - mask.leading_zeros() as usize;
                for (i, p) in plates.iter().enumerate().skip(next) {
                    if p.previous != 0 && p.previous & mask == 0 {
                        continue;
                    }
                    if masks.len() >= 4096 {
                        exhaustive = false;
                        break 'counts;
                    }
                    masks.push(mask | (1 << i));
                }
            }
            start = end;
        }
        for mut bits in masks.into_iter().skip(1) {
            let mut mask = 0;
            let mut cost = Cost::default();
            let mut available = 0;
            let mut capacity = 0;
            let mut extended = 0;
            let mut max_copies = 0;
            while bits != 0 {
                let p = &plates[bits.trailing_zeros() as usize];
                bits &= bits - 1;
                mask |= 1u64 << p.id;
                cost.add(job, p.id);
                available |= p.lines;
                capacity += p.area;
                extended += p.expanded;
                max_copies += p.max_copies;
            }
            if available == all
                && area <= capacity
                && expanded <= extended
                && max_copies >= job.copies
            {
                targets.push((cost, mask));
            }
        }
        targets.sort_unstable();
        Self {
            targets,
            exhaustive,
        }
    }

    pub fn truncated(&self, limit: usize, incumbent: Option<Cost>) -> bool {
        // Dominated sets beyond the trial count cannot improve policy cost
        // or the gross bound. An incomplete enumeration is always uncertain.
        !self.exhaustive
            || self
                .targets
                .iter()
                .skip(limit)
                .any(|(cost, _)| cost.relevant(incumbent))
    }

    pub fn cheapest(&self, cost: Option<Cost>) -> bool {
        self.exhaustive && cost.is_some() && cost == self.targets.first().map(|p| p.0)
    }

    pub fn proven(&self, cost: Option<Cost>) -> bool {
        self.exhaustive
            && cost.is_some_and(|c| self.targets.iter().map(|t| t.0.gross).min() == Some(c.gross))
    }
}
