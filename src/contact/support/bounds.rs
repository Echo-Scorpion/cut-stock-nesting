//! Exact lower bounds for relative origins on each axis. Entry (i,j) says
//! position[j] - position[i] >= lower[i][j]. The last row is a fixed origin.
use super::{Link, Plane, Work, MAX_COPIES};
use crate::model::Point;

const N: usize = MAX_COPIES + 1;
const ZERO: usize = MAX_COPIES;
const ROUNDS: usize = 16;
const STATES_PER_TUPLE: usize = 64;

#[derive(Clone)]
pub(super) struct Bounds {
    lower: [[[i64; N]; N]; 2],
}

impl Bounds {
    pub(super) fn new(slack: &[Point]) -> Self {
        let mut lower = [[[0; N]; N]; 2];
        for (i, size) in slack.iter().enumerate() {
            for axis in 0..2 {
                lower[axis][i].fill(-size[axis]);
                lower[axis][i][i] = 0;
            }
        }
        Self { lower }
    }

    pub(super) fn position(&self, i: usize) -> Point {
        [self.lower[0][ZERO][i], self.lower[1][ZERO][i]]
    }

    fn range(&self, axis: usize, i: usize, j: usize) -> Interval {
        Interval {
            lo: self.lower[axis][i][j],
            hi: -self.lower[axis][j][i],
        }
    }

    // The matrix is already transitively closed. An improved path must
    // contain this new edge. Traversing it twice cannot improve a bound
    // unless a positive cycle exists, rejected by the reverse bound.
    pub(super) fn raise(&mut self, axis: usize, i: usize, j: usize, k: i64) -> Option<bool> {
        let matrix = &mut self.lower[axis];
        if k <= matrix[i][j] {
            return Some(false);
        }
        if k > -matrix[j][i] {
            return None;
        }
        let tail = matrix[j];
        for row in matrix {
            let via = row[i] + k;
            if via > row[j] {
                for (value, &distance) in row.iter_mut().zip(&tail) {
                    *value = (*value).max(via + distance);
                }
            }
        }
        Some(true)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Interval {
    lo: i64,
    hi: i64,
}

impl Interval {
    fn extreme(self, n: i64) -> i64 {
        n * if n >= 0 { self.hi } else { self.lo }
    }

    // Solve n*x >= -margin using the best available value on the other
    // axis. Signed Euclidean division handles negative translations.
    fn project(self, n: i64, margin: i64) -> Self {
        if n > 0 {
            Self {
                lo: self.lo.max(-margin.div_euclid(n)),
                ..self
            }
        } else if n < 0 {
            Self {
                hi: self.hi.min(margin.div_euclid(-n)),
                ..self
            }
        } else {
            self
        }
    }
}

// On one axis a separating plane supports a prefix or suffix of the
// translation interval. Keep their union, including any gap between them.
#[derive(Clone, Copy)]
struct Support {
    lo: i64,
    hi: i64,
    left: i64,
    right: i64,
}

impl Support {
    const EMPTY: Self = Self {
        lo: i64::MAX,
        hi: i64::MIN,
        left: i64::MIN,
        right: i64::MAX,
    };

    fn include(&mut self, n: i64, span: Interval) {
        self.lo = self.lo.min(span.lo);
        self.hi = self.hi.max(span.hi);
        if n <= 0 {
            self.left = self.left.max(span.hi);
        }
        if n >= 0 {
            self.right = self.right.min(span.lo);
        }
    }
}

enum Requirement {
    Met,
    Pending([Support; 2]),
}

fn project(planes: &[Plane], limits: [Interval; 2], work: &mut Work) -> Option<Requirement> {
    let [x, y] = limits;
    let mut union = [Support::EMPTY; 2];
    for &Plane {
        normal: [a, b],
        rhs,
    } in planes
    {
        work.checks = work.checks.checked_sub(1)?;
        let mx = x.extreme(a);
        let my = y.extreme(b);
        if mx + my < rhs {
            continue;
        }
        if -x.extreme(-a) - y.extreme(-b) >= rhs {
            return Some(Requirement::Met);
        }
        union[0].include(a, x.project(a, my - rhs));
        union[1].include(b, y.project(b, mx - rhs));
    }
    (union[0].lo <= union[0].hi).then_some(Requirement::Pending(union))
}

struct Split {
    axis: usize,
    i: usize,
    j: usize,
    left: i64,
    right: i64,
    span: i64,
}

enum Step {
    Done,
    Branch(Split),
}

struct State {
    bounds: Bounds,
    live: u128,
}

impl State {
    fn propagate(&mut self, links: &[Link<'_>], work: &mut Work) -> Option<Step> {
        for _ in 0..ROUNDS {
            let mut changed = false;
            let mut gap: Option<Split> = None;
            let mut widest: Option<Split> = None;
            let mut active = self.live;
            while active != 0 {
                let k = active.trailing_zeros() as usize;
                active &= active - 1;
                let Link { i, j, planes } = links[k];
                let limits = [0, 1].map(|a| self.bounds.range(a, i, j));
                let Requirement::Pending(union) = project(planes, limits, work)? else {
                    self.live &= !(1_u128 << k);
                    continue;
                };
                // Projected intervals are necessary but do not guarantee
                // the coupled inequality. Only a fully met plane retires it.
                for (axis, opt) in union.into_iter().enumerate() {
                    changed |= self.bounds.raise(axis, i, j, opt.lo)?;
                    changed |= self.bounds.raise(axis, j, i, -opt.hi)?;
                    if changed {
                        continue; // choose only after a stable round
                    }
                    let Interval { lo, hi } = limits[axis];
                    let span = hi - lo + 1;
                    let (left, right) = (opt.left, opt.right);
                    if left >= lo && right <= hi && right - left > 1 {
                        if gap
                            .as_ref()
                            .is_none_or(|g| (right - left) * g.span > (g.right - g.left) * span)
                        {
                            gap = Some(Split {
                                axis,
                                i,
                                j,
                                left,
                                right,
                                span,
                            });
                        }
                    } else if span > 1 && widest.as_ref().is_none_or(|w| span > w.span) {
                        let mid = (lo + hi).div_euclid(2);
                        widest = Some(Split {
                            axis,
                            i,
                            j,
                            left: mid,
                            right: mid + 1,
                            span,
                        });
                    }
                }
            }
            if self.live == 0 {
                return Some(Step::Done);
            }
            if !changed {
                return gap.or(widest).map(Step::Branch);
            }
        }
        None // inconclusive, never a proof
    }
}

pub(super) fn locate(bounds: Bounds, links: &[Link<'_>], work: &mut Work) -> Option<Bounds> {
    // 28 pairs times at most four fragment pairs. Keep the DFS frontier on
    // the heap, including on wasm32. Do not clone the planes on each branch.
    if links.len() > 112 {
        return None;
    }
    let mut todo = vec![State {
        bounds,
        live: (1_u128 << links.len()) - 1,
    }];
    for _ in 0..STATES_PER_TUPLE {
        if work.checks == 0 || work.states == 0 {
            break;
        }
        let mut state = todo.pop()?;
        work.states -= 1;
        let split = match state.propagate(links, work) {
            None => continue,
            Some(Step::Done) => return Some(state.bounds),
            Some(Step::Branch(split)) => split,
        };
        let Split {
            axis,
            i,
            j,
            left,
            right,
            ..
        } = split;
        let mut high = state.bounds.clone();
        if high.raise(axis, i, j, right) == Some(true) {
            todo.push(State {
                bounds: high,
                live: state.live,
            });
        }
        if state.bounds.raise(axis, j, i, -left) == Some(true) {
            todo.push(state);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn closure_tightens_both_ends_and_rejects_only_positive_cycles() {
        let mut bounds = Bounds::new(&[[10, 9]; 3]);
        assert_eq!(bounds.raise(0, 0, 1, 4), Some(true));
        assert_eq!(bounds.raise(0, 1, 2, 6), Some(true));
        assert_eq!(bounds.position(0), [0, 0]);
        assert_eq!(bounds.position(1), [4, 0]);
        assert_eq!(bounds.position(2), [10, 0]);
        assert_eq!(bounds.raise(0, 2, 0, -10), Some(false));
        assert_eq!(bounds.raise(0, 2, 0, -9), None);
        assert_eq!(bounds.range(1, 2, 0), Interval { lo: -9, hi: 9 });
        assert_eq!(bounds.range(0, 0, 2), Interval { lo: 10, hi: 10 });
    }

    #[test]
    fn projections_alone_cannot_place_the_coupled_diagonal() {
        let bounds = Bounds::new(&[[0, 0], [2, 2]]);
        let planes = [Plane {
            normal: [1, 1],
            rhs: 3,
        }];
        let links = [Link {
            i: 0,
            j: 1,
            planes: &planes,
        }];
        let mut short = Work {
            states: 1,
            checks: 100,
        };
        assert!(locate(bounds.clone(), &links, &mut short).is_none());
        let mut capped = Work {
            states: 128,
            checks: 1,
        };
        assert!(locate(bounds.clone(), &links, &mut capped).is_none());
        assert_eq!(capped.checks, 0);
        let mut work = Work::LIMIT;
        let answer = locate(bounds, &links, &mut work).unwrap();
        let [x, y] = answer.position(1);
        assert!(x + y >= 3 && x <= 2 && y <= 2);
    }

    #[test]
    fn signed_disjunctions_match_a_small_independent_tick_enumeration() {
        // Include both signs, unequal coefficients, an axis and a coupled
        // second requirement. All relative translations in [-2,2]^2 exist.
        for a in -5..=7 {
            for b in -5..=7 {
                let one = [
                    Plane {
                        normal: [-2, 3],
                        rhs: a,
                    },
                    Plane {
                        normal: [1, 0],
                        rhs: 2,
                    },
                ];
                let two = [Plane {
                    normal: [3, -2],
                    rhs: b,
                }];
                let links = [
                    Link {
                        i: 0,
                        j: 1,
                        planes: &one,
                    },
                    Link {
                        i: 0,
                        j: 1,
                        planes: &two,
                    },
                ];
                let valid = |x: i64, y: i64| (-2 * x + 3 * y >= a || x >= 2) && 3 * x - 2 * y >= b;
                let possible = (-2..=2).any(|x| (-2..=2).any(|y| valid(x, y)));
                let mut work = Work::LIMIT;
                let result = locate(Bounds::new(&[[2, 2]; 2]), &links, &mut work);
                assert_eq!(result.is_some(), possible, "a={a} b={b}");
                if let Some(solution) = result {
                    let [x, y] = solution.position(0);
                    let [u, v] = solution.position(1);
                    assert!(valid(u - x, v - y));
                }
            }
        }
    }
}
