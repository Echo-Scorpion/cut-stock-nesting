use crate::output::{
    self, Bounds, Cut, Demand, Distance, Layout, Measure, Placement, Ring, Search, Status, Summary,
    Unplaced,
};
use crate::{
    geometry::{conflicts, shifted},
    model::{Job, Mode, Point, SCALE},
    saw::Rect,
    solver::Plan,
};
use std::collections::BTreeSet;
fn points(p: &[Point]) -> Ring {
    p.iter().map(|a| [Distance(a[0]), Distance(a[1])]).collect()
}
fn utilization(net: i128, gross: i128) -> Option<f64> {
    (gross > 0).then(|| ((net * 10000 + gross / 2) / gross) as f64 / 100.0)
}
impl Job {
    /// Check instance identity, material matches and geometry before returning any layout.
    /// For saw plans replay the cuts against a separate collection of live rectangles.
    pub fn audit(&self, plan: &Plan) -> Result<(), String> {
        let mut required: BTreeSet<_> = self
            .request
            .parts
            .iter()
            .enumerate()
            .flat_map(|(i, p)| (1..=p.qty).map(move |q| (i, q)))
            .collect();
        for (i, b) in plan.boards.iter().enumerate() {
            if b.parts.is_empty() {
                continue;
            }
            let s = &self.stocks[i];
            let usable = self.usable(i);
            if !s.available {
                return Err("Held stock selected".into());
            }
            if self
                .max_stages
                .is_some_and(|max| crate::saw::Tree::from_cuts(&b.cuts, self.kerf).stages > max)
            {
                return Err("Saw stage limit exceeded.".into());
            }
            let mut cells = vec![usable];
            for cut in &b.cuts {
                let r = cut.before;
                let k = cells
                    .iter()
                    .position(|v| *v == r)
                    .ok_or("Invalid saw sequence")?;
                cells.swap_remove(k);
                let (first, rest) = match cut.axis {
                    'x' => (
                        Rect {
                            w: cut.at - r.x,
                            ..r
                        },
                        Rect {
                            x: cut.at + self.kerf,
                            w: r.x + r.w - cut.at - self.kerf,
                            ..r
                        },
                    ),
                    'y' => (
                        Rect {
                            h: cut.at - r.y,
                            ..r
                        },
                        Rect {
                            y: cut.at + self.kerf,
                            h: r.y + r.h - cut.at - self.kerf,
                            ..r
                        },
                    ),
                    _ => return Err("Bad cut direction".into()),
                };
                if first.w <= 0 || first.h <= 0 || rest.w < 0 || rest.h < 0 {
                    return Err("Invalid saw loss".into());
                }
                cells.push(first);
                if rest.area() > 0 {
                    cells.push(rest);
                }
            }
            for (k, p) in b.parts.iter().enumerate() {
                if !required.remove(&(p.line, p.copy)) || !self.allows(i, p.line) {
                    return Err("Wrong or repeated demand".into());
                }
                let shape = &self.parts[p.line].shapes[p.variant];
                let r = p.rect;
                if r.w != shape.w
                    || r.h != shape.h
                    || r.x < usable.x
                    || r.y < usable.y
                    || r.x + r.w > usable.x + usable.w
                    || r.y + r.h > usable.y + usable.h
                {
                    return Err("Outside trimmed stock".into());
                }
                if self.mode == Mode::Profile {
                    if p.ring != shifted(&shape.outer, r.x, r.y)
                        || !self.physical_fit(i, &p.ring)
                        || b.parts[..k]
                            .iter()
                            .any(|q| conflicts(&q.ring, &p.ring, self.gap))
                    {
                        return Err("Profile clearance error".into());
                    }
                } else {
                    let at = cells
                        .iter()
                        .position(|&s| s == r)
                        .ok_or("Missing cut part")?;
                    cells.swap_remove(at);
                }
            }
            if self.mode != Mode::Profile {
                for r in &b.free {
                    let slot = cells
                        .iter()
                        .position(|v| v == r)
                        .ok_or("Inconsistent offcut")?;
                    cells.swap_remove(slot);
                }
                if !cells.is_empty() {
                    return Err("Unaccounted saw pieces".into());
                }
            }
        }
        for m in &plan.missing {
            if !required.remove(&(m.line, m.copy)) {
                return Err("Invalid deferred quantity".into());
            }
        }
        if !required.is_empty() {
            return Err("Lost demand".into());
        }
        Ok(())
    }
    fn rect(&self, r: Rect) -> Bounds {
        let sheet = self.mode != Mode::Linear;
        Bounds {
            x: Distance(r.x),
            y: sheet.then_some(Distance(r.y)),
            length: Distance(r.w),
            width: sheet.then_some(Distance(r.h)),
        }
    }
    fn measure(&self, twice: i128) -> Measure {
        let unit = SCALE as i128;
        Measure {
            numerator: twice,
            denominator: if self.mode == Mode::Linear {
                2 * unit
            } else {
                2 * unit * unit
            },
        }
    }
    fn instance(&self, line: usize, copy: u32) -> Demand {
        let p = &self.request.parts[line];
        Demand {
            line: p.id.clone(),
            order: p.order.clone(),
            part: p.part.clone(),
            revision: p.revision.clone(),
            copy,
        }
    }
    pub fn render(&self, plan: &Plan) -> output::Plan {
        let request = &self.request;
        let sheet = self.mode != Mode::Linear;
        let saw = self.mode != Mode::Profile;
        let mut layouts = Vec::new();
        let (mut cuts, mut used, mut net, mut full, mut saw_loss, mut trim, mut rest) =
            (0, 0, 0, 0, 0, 0, 0);
        for (i, b) in plan.boards.iter().enumerate() {
            if b.parts.is_empty() {
                continue;
            }
            let s = &self.stocks[i];
            let stock = &request.stock[i];
            if !s.remnant {
                full += 1;
            }
            let gross = self.gross2(i);
            used += gross;
            trim += self.trim2(i);
            let mut area = 0;
            let placements = b
                .parts
                .iter()
                .map(|p| {
                    let part = &self.parts[p.line];
                    let r = p.rect;
                    let shape = &part.shapes[p.variant];
                    area += part.area2;
                    Placement {
                        demand: self.instance(p.line, p.copy),
                        angle: shape.angle,
                        bounds: self.rect(r),
                        outline: (!saw).then(|| points(&p.ring)),
                        holes: (!saw).then(|| {
                            shape
                                .holes
                                .iter()
                                .map(|h| points(&shifted(h, r.x, r.y)))
                                .collect()
                        }),
                    }
                })
                .collect();
            net += area;
            let sequence = b
                .cuts
                .iter()
                .enumerate()
                .map(|(n, c)| {
                    let span = if c.axis == 'x' {
                        c.before.h
                    } else {
                        c.before.w
                    };
                    saw_loss += 2 * span as i128 * self.kerf as i128;
                    Cut {
                        step: n + 1,
                        axis: c.axis,
                        at: Distance(c.at),
                        before: self.rect(c.before),
                        kerf: Distance(self.kerf),
                    }
                })
                .collect();
            cuts += b.cuts.len();
            let offcuts = b
                .free
                .iter()
                .map(|&v| {
                    rest += 2 * v.area();
                    self.rect(v)
                })
                .collect();
            layouts.push(Layout {
                stock_id: stock.id.clone(),
                kind: stock.kind.clone(),
                material: stock.material.clone(),
                length: Distance(s.w),
                section: stock.section.clone(),
                width: sheet.then_some(Distance(s.h)),
                thickness: sheet.then_some(Distance(s.key.thickness)),
                placements,
                cuts: sequence,
                offcuts,
                gross: self.measure(gross),
                net: self.measure(area),
                utilization_pct: utilization(area, gross),
            });
        }
        let unplaced: Vec<_> = plan
            .missing
            .iter()
            .map(|m| Unplaced {
                demand: self.instance(m.line, m.copy),
                reason: m.reason,
            })
            .collect();
        let measure_unit = if sheet {
            format!("{}²", request.unit)
        } else {
            request.unit.clone()
        };
        let status = if unplaced.is_empty() {
            Status::Complete
        } else if layouts.is_empty() {
            Status::Unplaced
        } else {
            Status::Partial
        };
        let summary = Summary {
            requested: self.copies,
            placed: self.copies - unplaced.len(),
            unplaced: unplaced.len(),
            stock_used: layouts.len(),
            full_used: full,
            remnants_used: layouts.len() - full,
            measure_unit,
            gross: self.measure(used),
            net: self.measure(net),
            unused: self.measure(used - net),
            trim: self.measure(trim),
            utilization_pct: utilization(net, used),
            cuts: saw.then_some(cuts),
            saw_loss: saw.then(|| self.measure(saw_loss)),
            offcut_measure: saw.then(|| self.measure(rest)),
        };
        output::Plan {
            version: 1,
            engine: env!("CARGO_PKG_VERSION"),
            plan_only: true,
            job_id: request.job_id.clone(),
            stock_revision: request.stock_revision.clone(),
            demand_revision: request.demand_revision.clone(),
            unit: request.unit.clone(),
            process: request.process.clone(),
            status,
            summary,
            search: Search {
                passes: plan.passes,
                bar_nodes: if self.mode == Mode::Linear {
                    plan.nodes
                } else {
                    0
                },
                budget_reached: plan.limited,
            },
            layouts,
            unplaced,
        }
    }
}
