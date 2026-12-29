//! One ranking and audit boundary for native, offline and ERP requests.
use crate::{
    model::{Job, Mode},
    review::{Objective, Strategy},
    solver::{Board, Plan},
};

#[derive(Clone, Default)]
pub(crate) struct Economics {
    pub currency: Option<String>,
    pub handling: u64,
    pub credit_bps: u16,
    pub min_length: i64,
    pub min_width: i64,
    pub value_first: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Score {
    short: usize,
    short_measure: i128,
    value: i128,
    fresh: usize,
    gross: i128,
    opened: usize,
    cuts: usize,
    travel: i128,
    negative_drop: i128,
}

impl Score {
    // Ranking key for a retained positive bar tail. Remove quantities
    // common to every source count at the same total. A uniform offset on
    // cuts and travel keeps the key nonnegative for unsigned cut counts.
    pub(crate) fn retained_prefix(
        mut self,
        count: usize,
        maximum: usize,
        step: i64,
        credit: i128,
    ) -> Self {
        self.value -= credit;
        self.cuts += maximum - count;
        self.travel += (maximum - count) as i128;
        self.negative_drop -= count as i128 * i128::from(step);
        self
    }

    pub(crate) fn saw(short: usize, short_measure: i128, cuts: usize) -> Self {
        Self {
            short,
            short_measure,
            cuts,
            travel: cuts as i128,
            ..Self::default()
        }
    }
}
impl std::ops::Add for Score {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self {
            short: self.short + rhs.short,
            short_measure: self.short_measure + rhs.short_measure,
            value: self.value + rhs.value,
            fresh: self.fresh + rhs.fresh,
            gross: self.gross + rhs.gross,
            opened: self.opened + rhs.opened,
            cuts: self.cuts + rhs.cuts,
            travel: self.travel + rhs.travel,
            negative_drop: self.negative_drop + rhs.negative_drop,
        }
    }
}

pub(crate) struct Selection {
    pub solution: Plan,
    pub method: &'static str,
    pub optimal_gross: bool,
}

impl Job {
    pub(crate) fn stock_priority(&self, id: usize) -> (bool, u64, i128, usize) {
        let s = &self.stocks[id];
        (
            self.request.policy.prefer_remnants && !self.economics.value_first && !s.remnant,
            if self.economics.value_first {
                s.value.unwrap_or(0)
            } else {
                0
            },
            self.gross2(id),
            id,
        )
    }
    pub(crate) fn retained(&self, r: &crate::saw::Rect) -> bool {
        r.w >= self.economics.min_length && r.h >= self.economics.min_width
    }
    pub(crate) fn cost(&self, id: usize, b: &Board) -> i128 {
        if b.parts.is_empty() {
            return 0;
        }
        let retained = if self.economics.credit_bps > 0 {
            b.free
                .iter()
                .filter(|r| self.retained(r))
                .map(|r| r.area())
                .sum()
        } else {
            0
        };
        self.cost_after_credit(id, retained)
    }
    fn cost_after_credit(&self, id: usize, retained: i128) -> i128 {
        let price = i128::from(self.stocks[id].value.unwrap_or(0));
        let credit = if retained > 0 && self.economics.credit_bps > 0 {
            price * retained * i128::from(self.economics.credit_bps) / (self.gross(id) * 10000)
        } else {
            0
        };
        price + i128::from(self.economics.handling) - credit
    }
    // Each bar leaves at most one tail. Score that tail directly without
    // allocating a temporary tree of saw operations for a discarded branch.
    pub(crate) fn rank_bar(&self, id: usize, tail: i64, cuts: usize) -> Score {
        debug_assert!(self.mode == Mode::Linear);
        let mut rank = Score::saw(0, 0, cuts);
        rank.opened = 1;
        rank.gross = self.gross2(id);
        let retained = if tail >= self.economics.min_length {
            i128::from(tail)
        } else {
            0
        };
        rank.negative_drop = -retained;
        if self.economics.value_first {
            rank.value = self.cost_after_credit(id, retained);
        } else {
            rank.fresh =
                usize::from(self.request.policy.prefer_remnants && !self.stocks[id].remnant);
        }
        rank
    }
    pub(crate) fn rank(&self, p: &Plan) -> Score {
        let mut k = Score {
            short: p.missing.len(),
            short_measure: p.missing.iter().map(|m| self.parts[m.line].area2).sum(),
            value: 0,
            fresh: 0,
            gross: 0,
            opened: 0,
            cuts: 0,
            travel: 0,
            negative_drop: 0,
        };
        for (id, b) in p
            .boards
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.parts.is_empty())
        {
            if self.economics.value_first {
                k.value += self.cost(id, b)
            } else if self.request.policy.prefer_remnants && !self.stocks[id].remnant {
                k.fresh += 1
            }
            k.gross += self.gross2(id);
            k.opened += 1;
            k.cuts += b.cuts.len();
            if self.mode == Mode::Profile {
                let x = b
                    .parts
                    .iter()
                    .map(|p| p.rect.x + p.rect.w)
                    .max()
                    .unwrap_or(0)
                    - self.edge;
                let y = b
                    .parts
                    .iter()
                    .map(|p| p.rect.y + p.rect.h)
                    .max()
                    .unwrap_or(0)
                    - self.edge;
                k.travel += i128::from(x) * i128::from(y);
            } else {
                k.travel += b
                    .cuts
                    .iter()
                    .map(|c| {
                        i128::from(if c.axis == 'x' {
                            c.before.h
                        } else {
                            c.before.w
                        })
                    })
                    .sum::<i128>();
                k.negative_drop -= b
                    .free
                    .iter()
                    .filter(|r| self.retained(r))
                    .map(|r| r.area())
                    .max()
                    .unwrap_or(0);
            }
        }
        k
    }

    // Necessary capacity and at least one real piece. Count each stock once.
    // This proof does not depend on the search heuristic or on rounded percentages.
    pub(crate) fn at_floor(&self, p: &Plan) -> bool {
        if !p.missing.is_empty() {
            return false;
        }
        let opened = p.boards.iter().filter(|b| !b.parts.is_empty()).count();
        let mut sizes: Vec<_> = self
            .stocks
            .iter()
            .enumerate()
            .filter(|(_, s)| s.available && s.allowed != 0)
            .map(|(i, _)| self.gross2(i))
            .collect();
        sizes.sort_unstable();
        if opened == 0 || opened > sizes.len() {
            return false;
        }
        let total: i128 = self
            .parts
            .iter()
            .zip(&self.request.parts)
            .map(|(p, r)| p.area2 * i128::from(r.qty))
            .sum();
        let cap: i128 = sizes.iter().rev().take(opened - 1).sum();
        let gross: i128 = p
            .boards
            .iter()
            .enumerate()
            .filter(|(_, b)| !b.parts.is_empty())
            .map(|(i, _)| self.gross2(i))
            .sum();
        cap < total && sizes.iter().take(opened).sum::<i128>() == gross
    }

    pub(crate) fn select(&self, strategy: Strategy) -> Selection {
        let (solution, method, proof) = match (strategy, self.mode) {
            (Strategy::Reference, _) => (self.solve(), "reference", false),
            (_, Mode::Panel) => self.panel_search(),
            (_, Mode::Linear) => self.linear_search(),
            (_, Mode::Profile) => self.profiles_search(),
        };
        let optimal_gross = proof || self.at_floor(&solution);
        Selection {
            solution,
            method,
            optimal_gross,
        }
    }
    pub(crate) fn set_economics(&mut self, s: &crate::review::Settings) -> Result<(), String> {
        let money = s.objective == Objective::Value;
        let supplied = self.stocks.iter().any(|v| v.value.is_some());
        if money || supplied || s.handling_micros > 0 || s.credit_bps > 0 || s.currency.is_some() {
            let currency = s
                .currency
                .as_ref()
                .ok_or("Stock values require a currency code.")?;
            if currency.len() != 3 || !currency.bytes().all(|c| c.is_ascii_uppercase()) {
                return Err("Use a three-letter uppercase currency code.".into());
            }
            for (stock, row) in self.stocks.iter().zip(&self.request.stock) {
                if stock.available && stock.value.is_none() {
                    return Err(format!("Enter the value of stock {}.", row.id));
                }
                if stock.value.is_some_and(|v| v > 9_007_199_254_740_991) {
                    return Err("Stock prices must be safe whole micro-units.".into());
                }
            }
        }
        if s.credit_bps > 10000
            || (s.credit_bps > 0 && self.mode == Mode::Profile)
            || s.handling_micros > 9_007_199_254_740_991
        {
            return Err(
                "Use safe whole handling costs and 0–10000 basis points of saw drop credit.".into(),
            );
        }
        let min_length = crate::model::dimension(s.min_drop_length)?;
        let min_width = crate::model::dimension(s.min_drop_width)?;
        if min_length < 0
            || min_width < 0
            || (self.mode == Mode::Linear && min_width != 0)
            || (self.mode == Mode::Profile && (min_length != 0 || min_width != 0))
        {
            return Err("Invalid saw drop dimensions.".into());
        }
        if money && s.strategy == Strategy::Reference {
            return Err("Value ranking requires the optimized search.".into());
        }
        self.economics = Economics {
            currency: s.currency.clone(),
            handling: s.handling_micros,
            credit_bps: s.credit_bps,
            min_length,
            min_width,
            value_first: money,
        };
        Ok(())
    }
}
