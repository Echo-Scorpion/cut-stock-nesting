//! Group pieces into parallel strips before breaking each strip down.
//! The strip order and the individual cross cuts are separately replayable.
use crate::model::{Job, Shape};
use crate::saw::{self, Cut, Rect, Tree};
use crate::solver::{Missing, Placed, Plan};
use std::cmp::Reverse;

struct Strip {
    board: usize,
    rect: Rect,
    occupied: i64,
    pieces: Vec<(usize, u32, usize)>,
}
fn dims(s: &Shape, vertical: bool) -> (i64, i64) {
    if vertical {
        (s.w, s.h)
    } else {
        (s.h, s.w)
    }
}
fn size(s: Rect, vertical: bool) -> (i64, i64) {
    if vertical {
        (s.w, s.h)
    } else {
        (s.h, s.w)
    }
}
fn fits(d: i64, required: i64, kerf: i64) -> bool {
    d == required || d >= required + kerf
}

impl Job {
    fn strips(&self, vertical: bool, orient: &[usize]) -> Option<Plan> {
        let mut plan = self.blank();
        let mut lines: Vec<_> = (0..self.parts.len()).collect();
        lines.sort_by_key(|&line| Reverse(dims(&self.parts[line].shapes[orient[line]], vertical)));
        let mut strips: Vec<Strip> = vec![];
        for line in lines {
            let variant = orient[line];
            let item = &self.parts[line].shapes[variant];
            let (across, along) = dims(item, vertical);
            for copy in 1..=self.request.parts[line].qty {
                let reuse = strips
                    .iter()
                    .enumerate()
                    .filter(|(_, s)| {
                        let (a, b) = size(s.rect, vertical);
                        self.allows(s.board, line)
                            && fits(a, across, self.kerf)
                            && fits(b - s.occupied, along, self.kerf)
                    })
                    .min_by_key(|(_, s)| {
                        let (a, b) = size(s.rect, vertical);
                        (a - across, b - s.occupied - along)
                    })
                    .map(|(i, _)| i);
                let target = match reuse {
                    Some(index) => index,
                    None => {
                        let sheet = plan
                            .boards
                            .iter()
                            .enumerate()
                            .filter(|(i, b)| {
                                self.allows(*i, line)
                                    && b.free.first().is_some_and(|r| r.can_cut(item, self.kerf))
                            })
                            .min_by_key(|(i, b)| {
                                (
                                    b.cuts.is_empty() && !strips.iter().any(|s| s.board == *i),
                                    self.stock_priority(*i),
                                )
                            })
                            .map(|(i, _)| i);
                        let Some(sheet) = sheet else {
                            plan.missing.push(Missing {
                                line,
                                copy,
                                reason: self.reason(line, false),
                            });
                            continue;
                        };
                        let b = &mut plan.boards[sheet];
                        let mut rect = b.free.pop()?;
                        let mut rest = rect;
                        if size(rect, vertical).0 != across {
                            let cut = Cut {
                                before: rect,
                                axis: if vertical { 'x' } else { 'y' },
                                at: if vertical {
                                    rect.x + across
                                } else {
                                    rect.y + across
                                },
                            };
                            if vertical {
                                rect.w = across;
                                rest.x = cut.at + self.kerf;
                                rest.w -= across + self.kerf;
                            } else {
                                rect.h = across;
                                rest.y = cut.at + self.kerf;
                                rest.h -= across + self.kerf;
                            }
                            b.cuts.push(cut);
                            if rest.area() > 0 {
                                b.free.push(rest);
                            }
                        }
                        strips.push(Strip {
                            board: sheet,
                            rect,
                            occupied: 0,
                            pieces: vec![],
                        });
                        strips.len() - 1
                    }
                };
                let strip = &mut strips[target];
                strip.occupied += along + self.kerf;
                strip.pieces.push((line, copy, variant));
            }
        }
        // Complete all rips before the cross cuts. The order of the final
        // two cuts can save travel when an extra stage is allowed.
        for strip in strips {
            let b = &mut plan.boards[strip.board];
            let mut region = strip.rect;
            for (idx, &(line, copy, variant)) in strip.pieces.iter().enumerate() {
                let item = &self.parts[line].shapes[variant];
                let last = idx + 1 == strip.pieces.len();
                let mut split = saw::split(region, item, self.kerf, vertical)?;
                if last && split.cuts.len() == 2 && self.max_stages.is_none_or(|n| n >= 4) {
                    let other = saw::split(region, item, self.kerf, !vertical)?;
                    let length = |s: &saw::Split| {
                        s.cuts
                            .iter()
                            .map(|c| {
                                if c.axis == 'x' {
                                    c.before.h
                                } else {
                                    c.before.w
                                }
                            })
                            .sum::<i64>()
                    };
                    if length(&other) < length(&split) {
                        split = other;
                    }
                }
                b.parts.push(Placed {
                    line,
                    copy,
                    variant,
                    rect: Rect {
                        w: item.w,
                        h: item.h,
                        ..region
                    },
                    ring: vec![],
                });
                b.cuts.extend(split.cuts);
                if !last {
                    if split.drops.is_empty() {
                        return None;
                    }
                    region = split.drops.remove(0);
                }
                b.free.extend(split.drops);
            }
        }
        if let Some(limit) = self.max_stages {
            if plan
                .boards
                .iter()
                .any(|b| Tree::from_cuts(&b.cuts, self.kerf).stages > limit)
            {
                return None;
            }
        }
        plan.missing.sort_by_key(|m| (m.line, m.copy));
        Some(plan)
    }
    pub(crate) fn panel_search(&self) -> (Plan, &'static str, bool) {
        let mut best = self.solve();
        let mut rank = self.rank(&best);
        let mut method = "reference";
        let mut attempts = best.passes;
        let free: Vec<_> = self
            .parts
            .iter()
            .enumerate()
            .filter(|(_, p)| p.shapes.len() == 2 && p.shapes[0].w != p.shapes[0].h)
            .map(|(i, _)| i)
            .collect();
        // Explore independent quarter turns for modest line lists. On large
        // orders bound the number of passes independently of the input length.
        let bits = free.len().min(if self.copies <= 32 {
            7
        } else if self.copies <= 96 {
            4
        } else {
            2
        });
        let mut orient = vec![0; self.parts.len()];
        for mask in 0..(1 << bits) {
            for (i, &line) in free.iter().enumerate() {
                orient[line] = (mask >> (i % bits)) & 1
            }
            for vertical in [true, false] {
                attempts += 1;
                if let Some(candidate) = self.strips(vertical, &orient) {
                    let score = self.rank(&candidate);
                    if score < rank {
                        rank = score;
                        best = candidate;
                        method = "grouped_strips";
                    }
                }
            }
        }
        let mut proof = false;
        // Pattern dominance does not model retained-drop credit. Skip
        // this method for that objective without reporting a search cap.
        let applicable = !self.economics.value_first || self.economics.credit_bps == 0;
        let opened: Vec<_> = best
            .boards
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.parts.is_empty())
            .collect();
        let whole = opened.len() == 1
            && !self.economics.value_first
            && self.at_floor(&best)
            && (!self.request.policy.prefer_remnants
                || self.stocks[opened[0].0].remnant
                || self.stocks.iter().all(|s| !s.available || !s.remnant));
        let slicing = applicable.then(|| self.slicing(whole)).flatten();
        if let Some((candidate, optimal)) = slicing {
            attempts += 1;
            if self.rank(&candidate) < rank {
                best = candidate;
                method = "slicing_patterns";
                proof = optimal;
            } else {
                let gross = |p: &Plan| {
                    p.boards
                        .iter()
                        .enumerate()
                        .filter(|(_, b)| !b.parts.is_empty())
                        .map(|(i, _)| self.gross2(i))
                        .sum::<i128>()
                };
                proof = optimal && best.missing.is_empty() && gross(&best) == gross(&candidate);
                best.nodes += candidate.nodes;
            }
        } else if applicable {
            best.limited = true;
        }
        best.limited |= bits < free.len();
        best.passes = attempts;
        (best, method, proof)
    }
}
