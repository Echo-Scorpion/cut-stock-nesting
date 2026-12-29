use crate::model::Shape;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rect {
    pub x: i64,
    pub y: i64,
    pub w: i64,
    pub h: i64,
}
impl Rect {
    pub fn area(self) -> i128 {
        self.w as i128 * self.h as i128
    }
    pub fn fits(self, p: &Shape) -> bool {
        p.w <= self.w && p.h <= self.h
    }
    pub fn can_cut(self, p: &Shape, kerf: i64) -> bool {
        self.fits(p)
            && (self.w == p.w || self.w - p.w >= kerf)
            && (self.h == p.h || self.h - p.h >= kerf)
    }
}
#[derive(Debug, Clone, Copy)]
pub struct Cut {
    pub before: Rect,
    pub axis: char,
    pub at: i64,
}
#[derive(Debug, Clone)]
pub struct Split {
    pub drops: Vec<Rect>,
    pub cuts: Vec<Cut>,
}

/// Split the current near corner off one live rectangle. A full-length fit needs no cut.
pub fn split(mut r: Rect, p: &Shape, kerf: i64, y_first: bool) -> Option<Split> {
    if !r.can_cut(p, kerf) {
        return None;
    }
    let mut drops = Vec::new();
    let mut cuts = Vec::new();
    for across_y in [y_first, !y_first] {
        let before = r;
        if across_y && r.h != p.h {
            let at = r.y + p.h;
            let leftover = r.h - p.h - kerf;
            cuts.push(Cut {
                before,
                axis: 'y',
                at,
            });
            if leftover > 0 {
                drops.push(Rect {
                    y: at + kerf,
                    h: leftover,
                    ..r
                });
            }
            r.h = p.h;
        } else if !across_y && r.w != p.w {
            let at = r.x + p.w;
            let leftover = r.w - p.w - kerf;
            cuts.push(Cut {
                before,
                axis: 'x',
                at,
            });
            if leftover > 0 {
                drops.push(Rect {
                    x: at + kerf,
                    w: leftover,
                    ..r
                });
            }
            r.w = p.w;
        }
    }
    Some(Split { drops, cuts })
}

/// Index live leaves by their creating cut and by the last group of parallel cuts.
/// Staging follows each branch of the saw tree, even when sibling cuts interleave.
#[derive(Clone, Copy, Default)]
pub struct Branch {
    pub axis: char,
    pub stages: usize,
    pub step: usize,
}
impl Branch {
    fn next(self, axis: char, step: usize) -> Self {
        Self {
            axis,
            step,
            stages: self.stages + usize::from(self.axis != axis),
        }
    }
    pub fn permits(self, next: &[Cut], limit: usize) -> bool {
        next.iter().fold(self, |b, c| b.next(c.axis, 0)).stages <= limit
    }
}

#[derive(Default)]
pub struct Tree {
    pub leaves: std::collections::BTreeMap<Rect, Branch>,
    pub stages: usize,
}
impl Tree {
    pub fn from_cuts(cuts: &[Cut], kerf: i64) -> Self {
        let mut tree = Self::default();
        for (idx, cut) in cuts.iter().enumerate() {
            let parent = tree.leaves.remove(&cut.before).unwrap_or_default();
            let branch = parent.next(cut.axis, idx + 1);
            tree.stages = tree.stages.max(branch.stages);
            let mut a = cut.before;
            let mut b = a;
            if cut.axis == 'x' {
                a.w = cut.at - a.x;
                b.x = cut.at + kerf;
                b.w -= a.w + kerf;
            } else {
                a.h = cut.at - a.y;
                b.y = cut.at + kerf;
                b.h -= a.h + kerf;
            }
            tree.leaves.insert(a, branch);
            if b.area() > 0 {
                tree.leaves.insert(b, branch);
            }
        }
        tree
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_area_conserved_on_both_axes() {
        for w in 1..=19 {
            for h in 1..=12 {
                for k in 1..=3 {
                    for y in [true, false] {
                        let r = Rect {
                            x: 6,
                            y: 6,
                            w: 19,
                            h: 12,
                        };
                        let p = Shape {
                            w,
                            h,
                            angle: 0,
                            holes: vec![],
                            outer: vec![],
                        };
                        if let Some(s) = split(r, &p, k, y) {
                            let rest: i128 = s.drops.iter().map(|v| v.area()).sum();
                            let waste: i128 = s
                                .cuts
                                .iter()
                                .map(|c| {
                                    if c.axis == 'x' {
                                        c.before.h * k
                                    } else {
                                        c.before.w * k
                                    }
                                })
                                .map(i128::from)
                                .sum();
                            assert_eq!(rest + waste + (w * h) as i128, r.area());
                        } else {
                            assert!(w < 19 && w + k > 19 || h < 12 && h + k > 12);
                        }
                    }
                }
            }
        }
    }
}
