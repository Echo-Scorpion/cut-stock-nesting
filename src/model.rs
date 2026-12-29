use crate::geometry::profiles;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub(crate) type Point = [i64; 2];
pub const SCALE: i64 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    Linear,
    Panel,
    Profile,
}

#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub version: u8,
    pub job_id: String,
    pub demand_revision: String,
    pub stock_revision: String,
    pub process: String,
    pub unit: String,
    pub policy: Policy,
    pub stock: Vec<StockRow>,
    pub parts: Vec<PartRow>,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct Policy {
    pub edge: f64,
    pub kerf: f64,
    pub web: f64,
    pub prefer_remnants: bool,
    pub search: String,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct StockRow {
    pub id: String,
    pub kind: String,
    pub state: String,
    pub material: String,
    pub section: Option<String>,
    pub thickness: Option<f64>,
    pub length: f64,
    pub width: Option<f64>,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub struct PartRow {
    pub id: String,
    pub order: String,
    pub part: String,
    pub revision: String,
    pub material: String,
    pub section: Option<String>,
    pub thickness: Option<f64>,
    pub qty: u32,
    pub length: Option<f64>,
    pub width: Option<f64>,
    #[serde(default)]
    pub angles: Vec<i32>,
    #[serde(default)]
    pub outline: Vec<[f64; 2]>,
    #[serde(default)]
    pub holes: Vec<Vec<[f64; 2]>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Key {
    pub material: String,
    pub thickness: i64,
    pub section: String,
}
#[derive(Debug)]
pub(crate) struct Shape {
    pub angle: i32,
    pub w: i64,
    pub h: i64,
    pub outer: Vec<Point>,
    pub holes: Vec<Vec<Point>>,
}
pub(crate) struct Part {
    pub key: Key,
    pub shapes: Vec<Shape>,
    pub area2: i128,
}
#[derive(PartialEq, Eq)]
pub(crate) struct Stock {
    pub key: Key,
    pub w: i64,
    pub h: i64,
    pub remnant: bool,
    pub available: bool,
    pub allowed: u128,
    pub value: Option<u64>,
    pub surface: crate::surface::Surface,
}
pub(crate) struct Job {
    pub request: Request,
    pub mode: Mode,
    pub edge: i64,
    pub kerf: i64,
    pub gap: i64,
    pub stocks: Vec<Stock>,
    pub parts: Vec<Part>,
    pub copies: usize,
    pub clamp_end: i64,
    pub max_stages: Option<usize>,
    pub economics: crate::engine::Economics,
}
pub(crate) fn dimension(value: f64) -> Result<i64, String> {
    let raw = value * (SCALE as f64);
    if !value.is_finite() || value.abs() > 100_000.0 || (raw - raw.round()).abs() > 0.000_001 {
        return Err(
            "Use finite dimensions within ±100000 with at most three decimal places.".into(),
        );
    }
    Ok(raw.round() as i64)
}
fn positive(value: Option<f64>, label: &str) -> Result<i64, String> {
    let n = dimension(value.ok_or_else(|| format!("Missing {label}."))?)?;
    if n <= 0 {
        return Err(format!("{label} must be positive."));
    }
    Ok(n)
}
fn text(s: &str, name: &str) -> Result<(), String> {
    if s.is_empty() || s.trim() != s || s.chars().count() > 80 || s.chars().any(|c| c.is_control())
    {
        Err(format!(
            "{name} must be 1–80 visible characters without surrounding spaces."
        ))
    } else {
        Ok(())
    }
}
fn stock_key(
    mode: Mode,
    material: &str,
    section: &Option<String>,
    thickness: Option<f64>,
) -> Result<Key, String> {
    text(material, "Material")?;
    let (section, thickness) = if mode == Mode::Linear {
        if thickness.is_some() {
            return Err(
                "Use a section code for linear stock, including the wall specification.".into(),
            );
        }
        let section = section.as_deref().ok_or("Missing section code.")?;
        text(section, "Section")?;
        (section.to_owned(), 0)
    } else {
        if section.is_some() {
            return Err("Use thickness for a sheet or panel.".into());
        }
        (String::new(), positive(thickness, "thickness")?)
    };
    Ok(Key {
        material: material.to_owned(),
        section,
        thickness,
    })
}
fn shapes(p: &PartRow, mode: Mode) -> Result<(Vec<Shape>, i128), String> {
    let mut angles = p.angles.clone();
    if mode == Mode::Linear {
        if !angles.is_empty() {
            return Err("A bar cut has no rotation list.".into());
        }
        angles.push(0);
    }
    angles.sort_unstable();
    let valid: &[i32] = match mode {
        Mode::Linear => &[0],
        Mode::Panel => &[0, 90],
        Mode::Profile => &[0, 90, 180, 270],
    };
    if angles.is_empty()
        || angles.len() > valid.len()
        || angles.windows(2).any(|w| w[0] == w[1])
        || !angles.iter().all(|v| valid.contains(v))
    {
        return Err(format!("Provide unique allowed angles from {valid:?}."));
    }
    if mode == Mode::Profile {
        if p.length.is_some() || p.width.is_some() {
            return Err("Profiles use an outline, without rectangle dimensions.".into());
        }
        return profiles(&p.outline, &p.holes, &angles);
    }
    if !p.outline.is_empty() || !p.holes.is_empty() {
        return Err("Saw parts use dimensions only.".into());
    }
    let w = positive(p.length, "part length")?;
    let h = if mode == Mode::Linear {
        if p.width.is_some() {
            return Err("Linear demand uses length only.".into());
        }
        1
    } else {
        positive(p.width, "part width")?
    };
    let variants = angles
        .into_iter()
        .map(|angle| {
            let (w, h) = if angle == 90 { (h, w) } else { (w, h) };
            Shape {
                angle,
                w,
                h,
                outer: vec![],
                holes: vec![],
            }
        })
        .collect();
    Ok((variants, 2 * w as i128 * h as i128))
}
impl Job {
    pub fn checked(request: Request) -> Result<Self, String> {
        if request.version != 1 {
            return Err("Expected request version 1.".into());
        }
        for (s, label) in [
            (&request.job_id, "Job"),
            (&request.demand_revision, "Demand revision"),
            (&request.stock_revision, "Stock revision"),
        ] {
            text(s, label)?;
        }
        let mode = match request.process.as_str() {
            "linear" => Mode::Linear,
            "panel" => Mode::Panel,
            "plasma" | "laser" | "waterjet" => Mode::Profile,
            _ => return Err("Process must be laser, plasma, waterjet, linear or panel.".into()),
        };
        if !matches!(request.unit.as_str(), "mm" | "in") {
            return Err("Set one explicit job unit, mm or in.".into());
        }
        let rule = &request.policy;
        let edge = dimension(rule.edge)?;
        let kerf = dimension(rule.kerf)?;
        let web = dimension(rule.web)?;
        if edge < 0 || web < 0 || kerf <= 0 {
            return Err("Kerf must be positive. Edge and web must be nonnegative.".into());
        }
        if mode != Mode::Profile && web != 0 {
            return Err("Web is a profile allowance. Use zero for saw cutting.".into());
        }
        if !matches!(rule.search.as_str(), "quick" | "multi") {
            return Err("Choose quick or multi search.".into());
        }
        if request.stock.len() > 64 || request.parts.is_empty() || request.parts.len() > 128 {
            return Err("Use up to 64 stock pieces and 1–128 demand lines.".into());
        }
        let mut ids = BTreeSet::new();
        let mut stocks = Vec::new();
        for s in &request.stock {
            text(&s.id, "Stock ID")?;
            if !ids.insert(&s.id) {
                return Err(format!("Repeated stock ID {}.", s.id));
            }
            if !matches!(s.kind.as_str(), "full" | "remnant")
                || !matches!(s.state.as_str(), "available" | "held")
            {
                return Err(format!(
                    "{} needs a kind (full or remnant) and state (available or held).",
                    s.id
                ));
            }
            let key = stock_key(mode, &s.material, &s.section, s.thickness)?;
            let w = positive(Some(s.length), "stock length")?;
            let h = if mode == Mode::Linear {
                if s.width.is_some() {
                    return Err("Linear stock uses length only.".into());
                }
                1
            } else {
                positive(s.width, "stock width")?
            };
            stocks.push(Stock {
                key,
                w,
                h,
                remnant: s.kind == "remnant",
                available: s.state == "available",
                allowed: u128::MAX,
                value: None,
                surface: Default::default(),
            });
        }
        let mut part_ids = BTreeSet::new();
        let mut parts = Vec::new();
        let mut copies = 0;
        let mut vertices = 0;
        for p in &request.parts {
            for (s, label) in [
                (&p.id, "Line"),
                (&p.part, "Part"),
                (&p.order, "Order"),
                (&p.revision, "Revision"),
            ] {
                text(s, label)?;
            }
            if !part_ids.insert(&p.id) {
                return Err(format!("Repeated line ID {}.", p.id));
            }
            if !(1..=512).contains(&p.qty) {
                return Err(format!("{} needs an integer quantity from 1 to 512.", p.id));
            }
            copies += p.qty as usize;
            if mode == Mode::Profile {
                vertices += p.qty as usize * p.outline.len();
                if copies > 48 || vertices > 640 {
                    return Err("Profile pilot limit is 48 copies and 640 outer vertices after expanding quantities.".into());
                }
            }
            if copies > 512 {
                return Err("Saw pilot limit is 512 copies.".into());
            }
            let key = stock_key(mode, &p.material, &p.section, p.thickness)?;
            let (shapes, area2) = shapes(p, mode).map_err(|e| format!("Line {}. {e}", p.id))?;
            parts.push(Part { key, shapes, area2 });
        }
        Ok(Self {
            request,
            mode,
            edge,
            kerf,
            gap: kerf + web,
            stocks,
            parts,
            copies,
            clamp_end: 0,
            max_stages: None,
            economics: Default::default(),
        })
    }
}
