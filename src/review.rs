//! Versioned planning evidence. The v1 answer remains a separate contract.
pub use crate::curves::{Approximation, Converted, CurveSpec};
use crate::model::{Job, Mode, Request};
use crate::output::{Bounds, Plan};
use crate::solver;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

pub const REVIEW_VERSION: u8 = 1;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Strategy {
    /// Replay the search policy recorded on the original request.
    Reference,
    #[default]
    Optimize,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Objective {
    #[default]
    Material,
    Value,
}

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Settings {
    pub strategy: Strategy,
    pub objective: Objective,
    pub currency: Option<String>,
    pub handling_micros: u64,
    pub credit_bps: u16,
    pub min_drop_length: f64,
    pub min_drop_width: f64,
    pub stock_rules: Vec<StockRule>,
    pub curves: Vec<CurveSpec>,
    pub clamp_end: f64,
    pub max_stages: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StockRule {
    pub stock_id: String,
    pub allowed_lines: Option<Vec<String>>,
    pub cost_micros: Option<u64>,
    pub boundary: Option<Vec<[f64; 2]>>,
    #[serde(default)]
    pub keepouts: Vec<Vec<[f64; 2]>>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReviewInput {
    pub review_version: u8,
    pub request: Request,
    #[serde(default)]
    pub settings: Settings,
}

#[derive(Debug, Serialize)]
pub struct Review {
    pub review_version: u8,
    pub plan_only: bool,
    pub plan_id: String,
    pub method: &'static str,
    pub gross_optimum_proven: bool,
    pub input: ReviewInput,
    pub plan: Plan,
    pub report: MaterialReport,
}

#[derive(Debug, Serialize)]
pub struct MaterialReport {
    pub approximation: Option<Approximation>,
    pub measure_unit: String,
    pub net_cost_micros: Option<String>,
    pub currency: Option<String>,
    pub orders: Vec<OrderUse>,
    pub stock: Vec<StockUse>,
}

#[derive(Debug, Serialize)]
pub struct OrderUse {
    pub order: String,
    pub requested: usize,
    pub placed: usize,
    pub missing: usize,
    pub net: String,
    pub stock: Vec<Allocation>,
    pub lines: Vec<LineUse>,
}

#[derive(Debug, Serialize)]
pub struct Allocation {
    pub stock_id: String,
    pub net: String,
    pub placed: usize,
}

#[derive(Debug, Serialize)]
pub struct LineUse {
    pub line: String,
    pub part: String,
    pub revision: String,
    pub requested: usize,
    pub placed: usize,
    pub missing: usize,
    pub net: String,
}

#[derive(Debug, Serialize)]
pub struct StockUse {
    pub stock_id: String,
    pub material: String,
    pub section: Option<String>,
    pub thickness: Option<crate::output::Distance>,
    pub kind: String,
    pub gross: String,
    pub net: String,
    pub unused: String,
    pub trim: Option<String>,
    pub saw_loss: Option<String>,
    pub cut_span: Option<String>,
    pub stages: Option<usize>,
    pub drops: Vec<DropCandidate>,
}

#[derive(Debug, Serialize)]
pub struct DropCandidate {
    pub reference: String,
    pub stock_id: String,
    pub after_step: usize,
    pub bounds: Bounds,
    pub measure: String,
    pub requires_measurement: bool,
    pub meets_minimum: bool,
}

// Both twice-thousandths and twice-millionths terminate in at most 7 places.
// No formatted v1 number is read back for arithmetic, even in the browser.
fn decimal(value: i128, denom: i128) -> String {
    debug_assert!(value >= 0 && 10_000_000 % denom == 0);
    let left = value / denom;
    let frac = value % denom * (10_000_000 / denom);
    if frac == 0 {
        left.to_string()
    } else {
        format!("{left}.{frac:07}").trim_end_matches('0').to_owned()
    }
}

impl Job {
    fn configure(&mut self, settings: &Settings) -> Result<(), String> {
        let clamp = crate::model::dimension(settings.clamp_end)?;
        if clamp < 0 || (clamp != 0 && self.mode != Mode::Linear) {
            return Err("Use a nonnegative end clamp allowance on linear stock only.".into());
        }
        if let Some(stages) = settings.max_stages {
            if self.mode != Mode::Panel || !(1..=512).contains(&stages) {
                return Err("Use 1 to 512 stages for a panel saw.".into());
            }
        }
        self.clamp_end = clamp;
        self.max_stages = settings.max_stages;
        let mut seen = std::collections::BTreeSet::new();
        for r in &settings.stock_rules {
            let id = self
                .request
                .stock
                .iter()
                .position(|s| s.id == r.stock_id)
                .ok_or_else(|| format!("Unknown physical stock ID {}.", r.stock_id))?;
            if !seen.insert(id) {
                return Err(format!("Repeated rule for stock {}.", r.stock_id));
            }
            if let Some(lines) = &r.allowed_lines {
                let mut mask = 0_u128;
                for line in lines {
                    let idx = self
                        .request
                        .parts
                        .iter()
                        .position(|p| p.id == *line)
                        .ok_or_else(|| format!("Unknown demand line {line}."))?;
                    if mask & (1 << idx) != 0 {
                        return Err(format!("Repeated eligible line {line}."));
                    }
                    mask |= 1 << idx;
                }
                self.stocks[id].allowed = mask;
            }
            self.stocks[id].value = r.cost_micros;
            self.set_surface(id, r)?;
        }
        self.set_economics(settings)
    }

    fn report(&self, raw: &solver::Plan, plan: &Plan, id: &str) -> Result<MaterialReport, String> {
        let denom = plan.summary.gross.denominator;
        let quantity = |v| decimal(v, denom);
        let saw = self.mode != Mode::Profile;
        let mut counts = vec![0usize; self.parts.len()];
        let mut orders: Vec<OrderUse> = Vec::new();
        let mut order_of = Vec::with_capacity(self.parts.len());
        for p in &self.request.parts {
            let idx = orders
                .iter()
                .position(|a| a.order == p.order)
                .unwrap_or_else(|| {
                    orders.push(OrderUse {
                        order: p.order.clone(),
                        requested: 0,
                        placed: 0,
                        missing: 0,
                        net: String::new(),
                        stock: vec![],
                        lines: vec![],
                    });
                    orders.len() - 1
                });
            order_of.push(idx);
        }
        let mut totals = vec![0i128; orders.len()];
        let mut stock = Vec::new();
        for (layout, (i, b)) in plan.layouts.iter().zip(
            raw.boards
                .iter()
                .enumerate()
                .filter(|(_, b)| !b.parts.is_empty()),
        ) {
            let mut by_order = vec![(0, 0i128); orders.len()];
            for p in &b.parts {
                counts[p.line] += 1;
                let idx = order_of[p.line];
                by_order[idx].0 += 1;
                by_order[idx].1 += self.parts[p.line].area2;
            }
            for (idx, (placed, amount)) in by_order.into_iter().enumerate() {
                if placed == 0 {
                    continue;
                }
                totals[idx] += amount;
                orders[idx].stock.push(Allocation {
                    stock_id: layout.stock_id.clone(),
                    net: quantity(amount),
                    placed,
                });
            }
            let span: i128 = b
                .cuts
                .iter()
                .map(|cut| {
                    i128::from(if cut.axis == 'x' {
                        cut.before.h
                    } else {
                        cut.before.w
                    })
                })
                .sum();
            let loss = 2 * span * self.kerf as i128;
            let gross = layout.gross.numerator;
            let trim = self.trim2(i);
            let net = layout.net.numerator;
            let mut drops = Vec::new();
            let tree = crate::saw::Tree::from_cuts(&b.cuts, self.kerf);
            let mut remaining = 0;
            for (leaf, (r, bounds)) in b.free.iter().zip(&layout.offcuts).enumerate() {
                let step = tree
                    .leaves
                    .get(r)
                    .ok_or("An offcut has no parent cut.")?
                    .step;
                remaining += 2 * r.area();
                drops.push(DropCandidate {
                    reference: format!("{id}/{i}/{leaf}"),
                    stock_id: layout.stock_id.clone(),
                    after_step: step,
                    bounds: *bounds,
                    measure: quantity(2 * r.area()),
                    requires_measurement: true,
                    meets_minimum: self.retained(r),
                });
            }
            if saw && gross != net + trim + loss + remaining {
                return Err("Saw accounting failed.".into());
            }
            stock.push(StockUse {
                stock_id: layout.stock_id.clone(),
                material: layout.material.clone(),
                section: layout.section.clone(),
                thickness: layout.thickness,
                kind: layout.kind.clone(),
                gross: quantity(gross),
                net: quantity(net),
                unused: quantity(gross - net),
                trim: self.stocks[i]
                    .surface
                    .boundary
                    .is_empty()
                    .then(|| quantity(trim)),
                stages: saw.then_some(tree.stages),
                saw_loss: saw.then(|| quantity(loss)),
                cut_span: (self.mode == Mode::Panel).then(|| decimal(span, 1000)),
                drops,
            });
        }
        if totals.iter().sum::<i128>() != plan.summary.net.numerator {
            return Err("Order balance failed.".into());
        }
        for (i, p) in self.request.parts.iter().enumerate() {
            let order = &mut orders[order_of[i]];
            let placed = counts[i];
            let requested = p.qty as usize;
            order.requested += requested;
            order.placed += placed;
            order.missing += requested - placed;
            order.lines.push(LineUse {
                line: p.id.clone(),
                part: p.part.clone(),
                revision: p.revision.clone(),
                requested,
                placed,
                missing: requested - placed,
                net: quantity(self.parts[i].area2 * placed as i128),
            });
        }
        for (o, n) in orders.iter_mut().zip(totals) {
            o.net = quantity(n)
        }
        Ok(MaterialReport {
            approximation: None,
            measure_unit: plan.summary.measure_unit.clone(),
            net_cost_micros: self.economics.currency.as_ref().map(|_| {
                raw.boards
                    .iter()
                    .enumerate()
                    .map(|(i, b)| self.cost(i, b))
                    .sum::<i128>()
                    .to_string()
            }),
            currency: self.economics.currency.clone(),
            orders,
            stock,
        })
    }
}

fn checked(input: &ReviewInput) -> Result<(Job, Option<Approximation>), String> {
    if input.review_version != REVIEW_VERSION {
        return Err("Unsupported review version.".into());
    }
    let (mut job, approximation) =
        crate::curves::checked(input.request.clone(), &input.settings.curves)?;
    job.configure(&input.settings)?;
    Ok((job, approximation))
}

/// Produce the report only from the audited internal solution.
pub fn prepare_review(input: ReviewInput) -> Result<Review, String> {
    let (job, approximation) = checked(&input)?;
    let selection = job.select(input.settings.strategy);
    let solution = selection.solution;
    job.audit(&solution)?;
    let plan = job.render(&solution);
    let bytes = serde_json::to_vec(&(&input, &plan)).map_err(|e| e.to_string())?;
    let plan_id = format!("{:x}", Sha256::digest(bytes));
    let mut report = job.report(&solution, &plan, &plan_id)?;
    report.approximation = approximation;
    // Excluding a smaller blank using a padded polygon is not a proof
    // that the original circular edges cannot use it.
    let exact_exterior = input
        .settings
        .curves
        .iter()
        .all(|curve| curve.outline.iter().all(|&b| b == 0.));
    Ok(Review {
        review_version: REVIEW_VERSION,
        plan_only: true,
        plan_id,
        method: selection.method,
        gross_optimum_proven: selection.optimal_gross && exact_exterior,
        input,
        plan,
        report,
    })
}

/// A content ID scopes references, but cannot establish freshness. Always derive
/// the expected evidence again from an independently supplied current snapshot.
pub fn review_against(saved: &Value, current: ReviewInput) -> Result<Review, String> {
    let checked = prepare_review(current)?;
    if !same(
        &serde_json::to_value(&checked).map_err(|e| e.to_string())?,
        saved,
    ) {
        return Err("Proposal or inputs changed. Withdraw the preview and replan.".into());
    }
    Ok(checked)
}

// JSON sent through JS loses the difference between 1200 and 1200.0.
// Allow this representation change only for a safe, exactly equal integer.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(n), Value::Number(m)) => {
            n == m
                || (n.is_f64() != m.is_f64()
                    && n.as_f64() == m.as_f64()
                    && n.as_f64()
                        .is_some_and(|x| x.abs() <= 9_007_199_254_740_991.))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|other| same(v, other)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(v, w)| same(v, w))
        }
        _ => a == b,
    }
}

fn run(input: &str, operation: impl FnOnce(ReviewInput) -> Result<String, String>) -> String {
    let result = if input.len() > 1_048_576 {
        Err("Job exceeds 1 MiB preview limit.".to_string())
    } else {
        serde_json::from_str::<ReviewInput>(input.trim_start_matches('\u{feff}'))
            .map_err(|e| e.to_string())
            .and_then(operation)
    };
    result.unwrap_or_else(|message|json!({"review_version":REVIEW_VERSION,"plan_only":true,"status":"invalid","error":message}).to_string())
}

/// Validate an edit without starting the search, allocating stock or emitting a plan.
pub fn validate_review_json(input: &str) -> String {
    run(input, |r| {
        let (_, approximation) = checked(&r)?;
        Ok(json!({"review_version":REVIEW_VERSION,"plan_only":true,"status":"valid","approximation":approximation}).to_string())
    })
}

pub fn review_json(input: &str) -> String {
    run(input, |r| {
        serde_json::to_string(&prepare_review(r)?).map_err(|e| e.to_string())
    })
}
