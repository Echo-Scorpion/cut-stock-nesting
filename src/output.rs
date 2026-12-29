//! Typed planning results. Geometry stays integral in Rust. JSON dimensions and
//! material measures are projected into the request unit for interchange.
use crate::model::SCALE;
use serde::{Serialize, Serializer};

/// A coordinate or length in thousandths of the job unit.
#[derive(Debug, Clone, Copy, Eq, PartialEq, Ord, PartialOrd)]
pub struct Distance(pub i64);
impl Distance {
    pub fn in_units(self) -> f64 {
        self.0 as f64 / SCALE as f64
    }
}
impl Serialize for Distance {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.0 % SCALE == 0 {
            s.serialize_i64(self.0 / SCALE)
        } else {
            s.serialize_f64(self.in_units())
        }
    }
}

/// Exact fraction of a length or area unit. An area can contain half a square tick.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub struct Measure {
    pub numerator: i128,
    pub denominator: i128,
}
impl Measure {
    pub fn in_units(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
}
impl Serialize for Measure {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        if self.numerator % self.denominator == 0 {
            s.serialize_i128(self.numerator / self.denominator)
        } else {
            s.serialize_f64(self.in_units())
        }
    }
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Complete,
    Partial,
    Unplaced,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    NoMatchingStock,
    HeldStockOnly,
    RestrictedStock,
    OutsideUsableSize,
    NoLayoutFound,
    SearchLimit,
}

#[derive(Debug, Clone, Serialize)]
pub struct Demand {
    pub line: String,
    /// One-based within this line.
    pub copy: u32,
    pub part: String,
    pub order: String,
    pub revision: String,
}
#[derive(Debug, Clone, Serialize)]
pub struct Unplaced {
    #[serde(flatten)]
    pub demand: Demand,
    pub reason: Reason,
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Bounds {
    pub x: Distance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<Distance>,
    pub length: Distance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Distance>,
}
pub type Ring = Vec<[Distance; 2]>;

#[derive(Debug, Clone, Serialize)]
pub struct Placement {
    #[serde(flatten)]
    pub demand: Demand,
    pub bounds: Bounds,
    /// Counterclockwise quarter turn in degrees.
    pub angle: i32,
    /// Coordinates already transformed to the physical sheet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub outline: Option<Ring>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holes: Option<Vec<Ring>>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Cut {
    pub step: usize,
    /// 'x' consumes a vertical strip. 'y' consumes a horizontal strip.
    pub axis: char,
    pub at: Distance,
    pub kerf: Distance,
    pub before: Bounds,
}
#[derive(Debug, Clone, Serialize)]
pub struct Layout {
    pub stock_id: String,
    pub kind: String,
    pub material: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub thickness: Option<Distance>,
    pub length: Distance,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<Distance>,
    pub placements: Vec<Placement>,
    pub cuts: Vec<Cut>,
    pub offcuts: Vec<Bounds>,
    pub gross: Measure,
    pub net: Measure,
    pub utilization_pct: Option<f64>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Summary {
    pub requested: usize,
    pub placed: usize,
    pub unplaced: usize,
    pub stock_used: usize,
    pub full_used: usize,
    pub remnants_used: usize,
    pub measure_unit: String,
    pub gross: Measure,
    pub net: Measure,
    pub unused: Measure,
    pub trim: Measure,
    pub utilization_pct: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cuts: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub saw_loss: Option<Measure>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub offcut_measure: Option<Measure>,
}
#[derive(Debug, Clone, Serialize)]
pub struct Search {
    pub passes: usize,
    pub bar_nodes: usize,
    pub budget_reached: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct Plan {
    pub version: u8,
    pub engine: &'static str,
    pub plan_only: bool,
    pub job_id: String,
    pub demand_revision: String,
    pub stock_revision: String,
    pub process: String,
    pub unit: String,
    pub status: Status,
    pub search: Search,
    pub summary: Summary,
    pub layouts: Vec<Layout>,
    pub unplaced: Vec<Unplaced>,
}
