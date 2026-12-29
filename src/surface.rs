//! Additional physical constraints on profiles. Coordinates are in the
//! untrimmed stock frame and use the same tick grid as part outlines.
use crate::geometry::{conflicts, ring, twice_area, within};
use crate::model::{Job, Mode, Point};
use crate::review::StockRule;

#[derive(Default, PartialEq, Eq)]
pub(crate) struct Surface {
    pub boundary: Vec<Point>,
    pub keepouts: Vec<Vec<Point>>,
    pub gross2: Option<i128>,
}
impl Surface {
    pub(crate) fn empty(&self) -> bool {
        self.boundary.is_empty() && self.keepouts.is_empty()
    }
}

impl Job {
    pub(crate) fn set_surface(&mut self, id: usize, rule: &StockRule) -> Result<(), String> {
        if rule.boundary.is_none() && rule.keepouts.is_empty() {
            return Ok(());
        }
        if self.mode != Mode::Profile || rule.keepouts.len() > 8 {
            return Err(
                "Only profiles support measured boundaries and up to eight keep-out zones.".into(),
            );
        }
        let physical = &mut self.stocks[id];
        let w = physical.w;
        let h = physical.h;
        let checked = |data: &Vec<[f64; 2]>| -> Result<Vec<Point>, String> {
            let mut pts = ring(data)?;
            if pts.iter().any(|&[x, y]| x < 0 || y < 0 || x > w || y > h) {
                return Err(format!("Contour outside stock {}.", rule.stock_id));
            }
            // The stored survey in the review input is unchanged. Geometry
            // and eligibility do not depend on winding or starting vertex.
            let first = pts.iter().enumerate().min_by_key(|p| p.1).unwrap().0;
            pts.rotate_left(first);
            if pts[1] > pts[pts.len() - 1] {
                pts[1..].reverse();
            }
            Ok(pts)
        };
        let mut surface = Surface::default();
        if let Some(vertices) = &rule.boundary {
            if !physical.remnant {
                return Err("A measured profile boundary requires remnant stock.".into());
            }
            let pts = checked(vertices)?;
            if !pts.iter().any(|p| p[0] == 0)
                || !pts.iter().any(|p| p[1] == 0)
                || !pts.iter().any(|p| p[0] == w)
                || !pts.iter().any(|p| p[1] == h)
            {
                return Err("Measure the full bounding dimensions from the remnant origin.".into());
            }
            surface.gross2 = Some(twice_area(&pts));
            surface.boundary = pts;
        }
        surface.keepouts = rule
            .keepouts
            .iter()
            .map(checked)
            .collect::<Result<_, _>>()?;
        surface.keepouts.sort_unstable();
        surface.keepouts.dedup();
        physical.surface = surface;
        Ok(())
    }
    pub(crate) fn physical_fit(&self, id: usize, points: &[Point]) -> bool {
        let surface = &self.stocks[id].surface;
        (surface.boundary.is_empty() || within(&surface.boundary, points, self.edge))
            && surface
                .keepouts
                .iter()
                .all(|zone| !conflicts(zone, points, self.gap))
    }
    pub(crate) fn gross2(&self, id: usize) -> i128 {
        self.stocks[id]
            .surface
            .gross2
            .unwrap_or_else(|| 2 * self.gross(id))
    }
    // Trim is directly known for rectangular blanks. On surveyed shapes
    // the clearance band remains part of the unused area, without guessing
    // the area of a possibly curved offset or an inventory disposition.
    pub(crate) fn trim2(&self, id: usize) -> i128 {
        if self.stocks[id].surface.boundary.is_empty() {
            self.gross2(id) - 2 * self.usable(id).area()
        } else {
            0
        }
    }
}
