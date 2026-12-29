use crate::output::Reason;
use crate::{
    geometry::shifted,
    model::{Job, Mode, Point},
    profile::{self, Budget},
    saw::{self, Cut, Rect, Split},
};
use std::{cmp::Reverse, collections::BTreeSet};

#[derive(Clone, Debug)]
pub struct Placed {
    pub line: usize,
    pub copy: u32,
    pub variant: usize,
    pub rect: Rect,
    pub ring: Vec<Point>,
}
#[derive(Clone, Debug, Default)]
pub struct Board {
    pub parts: Vec<Placed>,
    pub cuts: Vec<Cut>,
    pub free: Vec<Rect>,
}
#[derive(Clone, Debug)]
pub struct Missing {
    pub line: usize,
    pub copy: u32,
    pub reason: Reason,
}
#[derive(Clone, Debug)]
pub struct Plan {
    pub boards: Vec<Board>,
    pub missing: Vec<Missing>,
    pub limited: bool,
    pub passes: usize,
    pub nodes: usize,
}
struct Choice {
    sheet: usize,
    variant: usize,
    rect: Rect,
    split: Option<(usize, Split)>,
}
impl Job {
    pub fn usable(&self, id: usize) -> Rect {
        let s = &self.stocks[id];
        let margin = if self.mode == Mode::Linear {
            0
        } else {
            self.edge
        };
        Rect {
            x: self.edge,
            y: margin,
            w: (s.w - 2 * self.edge - self.clamp_end).max(0),
            h: (s.h - 2 * margin).max(0),
        }
    }
    pub fn gross(&self, id: usize) -> i128 {
        let s = &self.stocks[id];
        s.w as i128 * s.h as i128
    }
    pub(crate) fn allows(&self, sheet: usize, line: usize) -> bool {
        let s = &self.stocks[sheet];
        s.available && s.key == self.parts[line].key && s.allowed & (1 << line) != 0
    }
    pub(crate) fn blank(&self) -> Plan {
        let boards = (0..self.stocks.len())
            .map(|id| {
                let mut b = Board::default();
                if self.mode != Mode::Profile && self.usable(id).area() > 0 {
                    b.free.push(self.usable(id));
                }
                b
            })
            .collect();
        Plan {
            boards,
            missing: vec![],
            limited: false,
            passes: 1,
            nodes: 0,
        }
    }
    pub(crate) fn order(&self, pass: usize) -> Vec<(usize, u32)> {
        let mut lines: Vec<_> = (0..self.parts.len()).collect();
        lines.sort_by_key(|&id| {
            let part = &self.parts[id];
            let a = &part.shapes[0];
            let l = a.w.max(a.h) as i128;
            let s = a.w.min(a.h) as i128;
            let key = match pass {
                0 => (part.area2, l),
                1 => (l, s),
                2 => (s, l),
                3 => (0, 0),
                4 => (l * s, part.area2),
                // Seat the hardest diagonal interfaces first. Long oblique
                // edges need a matching neighbour to avoid wedge-shaped voids.
                6 => {
                    let diagonal = crate::geometry::edges(&a.outer)
                        .filter_map(|(p, q)| {
                            let u = i128::from(p[0] - q[0]);
                            let v = i128::from(p[1] - q[1]);
                            (u != 0 && v != 0).then_some(u * u + v * v)
                        })
                        .max()
                        .unwrap_or(0);
                    (diagonal, l)
                }
                _ => (-part.area2, l),
            };
            Reverse(key)
        });
        lines
            .into_iter()
            .flat_map(|i| (1..=self.request.parts[i].qty).map(move |c| (i, c)))
            .collect()
    }
    pub(crate) fn reason(&self, line: usize, limited: bool) -> Reason {
        let p = &self.parts[line];
        let mut seen = false;
        let mut usable = false;
        let mut protected = false;
        for (i, stock) in self.stocks.iter().enumerate() {
            if p.key != stock.key {
                continue;
            }
            seen = true;
            if !stock.available {
                continue;
            }
            if stock.allowed & (1 << line) == 0 {
                protected = true;
                continue;
            }
            usable = true;
            if p.shapes.iter().any(|s| {
                if self.mode == Mode::Profile {
                    self.usable(i).fits(s)
                } else {
                    self.usable(i).can_cut(s, self.kerf)
                }
            }) {
                return if limited {
                    Reason::SearchLimit
                } else {
                    Reason::NoLayoutFound
                };
            }
        }
        if !seen {
            Reason::NoMatchingStock
        } else if !usable && protected {
            Reason::RestrictedStock
        } else if !usable {
            Reason::HeldStockOnly
        } else {
            Reason::OutsideUsableSize
        }
    }
    fn find(&self, plan: &Plan, line: usize, pass: usize, budget: &mut Budget) -> Option<Choice> {
        let part = &self.parts[line];
        let mut best = None;
        let mut rank = None;
        let prefer = self.request.policy.prefer_remnants;
        let mut candidates: Vec<_> = self
            .stocks
            .iter()
            .enumerate()
            .filter(|(i, _)| self.allows(*i, line))
            .map(|(i, _)| i)
            .collect();
        candidates.sort_by_key(|&i| {
            (
                plan.boards[i].parts.is_empty(),
                prefer && !self.stocks[i].remnant,
                self.gross(i),
                i,
            )
        });
        for sheet in candidates {
            let b = &plan.boards[sheet];
            let unopened = b.parts.is_empty();
            let full = prefer && !self.stocks[sheet].remnant;
            let initial = if pass == 1 || pass == 4 {
                -(self.gross(sheet))
            } else {
                self.gross(sheet)
            };
            let priority = (unopened, full, if unopened { initial } else { 0 });
            if rank
                .as_ref()
                .is_some_and(|(k, _, _, _, _, _)| *k < priority)
            {
                continue;
            }
            let tree = self
                .max_stages
                .map(|limit| (limit, saw::Tree::from_cuts(&b.cuts, self.kerf)));
            for (variant, shape) in part.shapes.iter().enumerate() {
                if self.mode == Mode::Profile {
                    let bounds = self.usable(sheet);
                    if let Some(r) = profile::place(
                        shape,
                        &b.parts,
                        bounds,
                        self.gap,
                        pass == 1 || pass == 4,
                        budget,
                    ) {
                        if !self.stocks[sheet].surface.empty()
                            && !self.physical_fit(sheet, &shifted(&shape.outer, r.x, r.y))
                        {
                            continue;
                        }
                        let a = if pass == 1 || pass == 4 {
                            r.x + shape.w
                        } else {
                            r.y + shape.h
                        };
                        let z = if pass == 1 || pass == 4 {
                            r.y + shape.h
                        } else {
                            r.x + shape.w
                        };
                        let key = (
                            priority,
                            a as i128,
                            z as i128,
                            r.y as i128,
                            r.x as i128,
                            shape.angle,
                        );
                        if rank.is_none_or(|old| key < old) {
                            best = Some(Choice {
                                sheet,
                                variant,
                                rect: r,
                                split: None,
                            });
                            rank = Some(key);
                        }
                    }
                    continue;
                }
                for (k, &region) in b.free.iter().enumerate() {
                    if !region.can_cut(shape, self.kerf) {
                        continue;
                    }
                    for y_first in [false, true] {
                        if y_first && self.mode == Mode::Linear {
                            continue;
                        }
                        let Some(split) = saw::split(region, shape, self.kerf, y_first) else {
                            continue;
                        };
                        if let Some((limit, tree)) = &tree {
                            let branch = tree.leaves.get(&region).copied().unwrap_or_default();
                            if !branch.permits(&split.cuts, *limit) {
                                continue;
                            }
                        }
                        let biggest = split.drops.iter().map(|r| r.area()).max().unwrap_or(0);
                        let waste = region.area() - shape.w as i128 * shape.h as i128;
                        let short = (region.w - shape.w).min(region.h - shape.h) as i128;
                        let (a, z) = if pass == 2 || pass == 4 {
                            (short, waste)
                        } else {
                            (waste, short)
                        };
                        let split_rule = match pass {
                            1 => i128::from(!y_first),
                            2 => i128::from(y_first),
                            _ => -biggest,
                        };
                        let key = (
                            priority,
                            a,
                            z,
                            split.cuts.len() as i128,
                            split_rule,
                            shape.angle,
                        );
                        if rank.is_none_or(|old| key < old) {
                            let rect = Rect {
                                w: shape.w,
                                h: shape.h,
                                ..region
                            };
                            best = Some(Choice {
                                sheet,
                                variant,
                                rect,
                                split: Some((k, split)),
                            });
                            rank = Some(key);
                        }
                    }
                }
            }
        }
        best
    }
    fn commit(&self, b: &mut Board, line: usize, copy: u32, c: Choice) {
        let shape = &self.parts[line].shapes[c.variant];
        if let Some((slot, split)) = c.split {
            b.free.remove(slot);
            b.cuts.extend(split.cuts);
            b.free.extend(split.drops);
        }
        b.parts.push(Placed {
            line,
            copy,
            variant: c.variant,
            rect: c.rect,
            ring: shifted(&shape.outer, c.rect.x, c.rect.y),
        });
    }
    fn greedy(&self, pass: usize) -> Plan {
        let mut plan = self.blank();
        let mut budget = Budget::new();
        for (line, copy) in self.order(pass) {
            match self.find(&plan, line, pass, &mut budget) {
                Some(c) => self.commit(&mut plan.boards[c.sheet], line, copy, c),
                None => plan.missing.push(Missing {
                    line,
                    copy,
                    reason: self.reason(line, budget.limited),
                }),
            }
        }
        plan.limited = budget.limited;
        plan
    }
    /// Smaller tuples are preferred. Keep every tie reproducible.
    fn score(&self, plan: &Plan) -> (usize, i128, usize, usize, i128, usize, i128) {
        let mut fresh = 0;
        let mut used = 0;
        let mut gross = 0;
        let mut cuts = 0;
        let mut footprint = 0;
        for (i, b) in plan
            .boards
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.parts.is_empty())
        {
            used += 1;
            if self.request.policy.prefer_remnants && !self.stocks[i].remnant {
                fresh += 1;
            }
            gross += self.gross(i);
            cuts += b.cuts.len();
            if self.mode == Mode::Profile {
                let w = b.parts.iter().map(|p| p.rect.x + p.rect.w).max().unwrap() - self.edge;
                let h = b.parts.iter().map(|p| p.rect.y + p.rect.h).max().unwrap() - self.edge;
                footprint += w as i128 * h as i128;
            } else {
                footprint -= b.free.iter().map(|r| r.area()).max().unwrap_or(0);
            }
        }
        (
            plan.missing.len(),
            plan.missing.iter().map(|u| self.parts[u.line].area2).sum(),
            fresh,
            used,
            gross,
            cuts,
            footprint,
        )
    }
    /// Keep the greedy incumbent. Search complete assignments only on small bar lists.
    fn bar_search(
        &self,
        order: &[(usize, u32)],
        trial: &mut Plan,
        best: &mut Plan,
        nodes: &mut usize,
    ) {
        if *nodes >= 40000 {
            return;
        }
        *nodes += 1;
        if order.is_empty() {
            if self.score(trial) < self.score(best) {
                *best = trial.clone();
            }
            return;
        }
        let mut equivalents = BTreeSet::new();
        let (line, copy) = order[0];
        let part = &self.parts[line];
        let shape = &part.shapes[0];
        for (i, s) in self.stocks.iter().enumerate() {
            if !self.allows(i, line) {
                continue;
            }
            let board = &trial.boards[i];
            let Some(r) = board.free.first().copied() else {
                continue;
            };
            if !equivalents.insert((s.w, s.remnant, r.w, s.allowed, s.value)) {
                continue;
            }
            let Some(split) = saw::split(r, shape, self.kerf, false) else {
                continue;
            };
            let previous = board.clone();
            self.commit(
                &mut trial.boards[i],
                line,
                copy,
                Choice {
                    sheet: i,
                    variant: 0,
                    rect: Rect { w: shape.w, ..r },
                    split: Some((0, split)),
                },
            );
            let current = self.score(trial);
            let incumbent = self.score(best);
            if incumbent.0 > 0
                || (current.2, current.3, current.4) <= (incumbent.2, incumbent.3, incumbent.4)
            {
                self.bar_search(&order[1..], trial, best, nodes);
            }
            trial.boards[i] = previous;
            if *nodes >= 40000 {
                return;
            }
        }
    }
    pub fn solve(&self) -> Plan {
        let mut best = self.greedy(0);
        let mut limited = best.limited;
        let mut nodes = 0;
        if self.request.policy.search == "multi" {
            for pass in 1..6 {
                let other = self.greedy(pass);
                limited |= other.limited;
                if self.score(&other) < self.score(&best) {
                    best = other;
                }
            }
            if self.mode == Mode::Linear && self.copies <= 18 && self.stocks.len() <= 12 {
                self.bar_search(&self.order(0), &mut self.blank(), &mut best, &mut nodes);
                limited |= nodes >= 40000;
            }
            best.passes = 6;
        }
        best.nodes = nodes;
        best.limited = limited;
        best.missing.sort_by_key(|r| (r.line, r.copy));
        best
    }
}
