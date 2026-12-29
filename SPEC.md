# Cutstock v1 planning contract

This document describes the original v1 interface and reference searches. For optimized placement, measured irregular stock, bulges, workholding, per-line eligibility, value ranking, scoped drops and full replay, use the separate [checked review contract](docs/review.md). A review contains a v1-shaped plan and extra evidence. Its selected arrangement may differ from the pinned reference answer.

The Rust [input types](src/model.rs), [output types](src/output.rs) and [sample pairs](CASES.md) travel with the implementation. Each request is a single process and unit. Different materials on the same job are allowed. A request never mixes bar lengths and sheet areas.

## Request

Use UTF-8 JSON. Unknown keys are rejected. Supply the complete snapshot in the following shape.

```json
{
  "version": 1,
  "job_id": "BAR-11",
  "process": "linear",
  "unit": "mm",
  "demand_revision": "WO-18",
  "stock_revision": "INV-42",
  "policy": {
    "edge": 0, "kerf": 3, "web": 0,
    "prefer_remnants": true, "search": "multi"
  },
  "stock": [
    {"id":"B","kind":"full","state":"available","material":"A36","section":"SHS 50x50x3","length":1000}
  ],
  "parts": [
    {"id":"A","order":"WO-331","part":"A","revision":"C","material":"A36","qty":1,"section":"SHS 50x50x3","length":500},
    {"id":"B","order":"WO-331","part":"B","revision":"C","material":"A36","qty":1,"section":"SHS 50x50x3","length":497}
  ]
}
```

See [the exact-fit response](expected/11-no-final-kerf.json), [an irregular request](examples/04-inner-corner/input.json) and [a saw request](examples/03-cabinet-panels/input.json).

| Value | Meaning |
| --- | --- |
| `version` | Integer 1. The engine version is separate. |
| `job_id`, `demand_revision`, `stock_revision` | Opaque references owned by the caller. Keep a copy of the entire request with the plan. |
| `unit` | Exactly `mm` or `in`. No implicit conversion. The section string is an identity key, never parsed as a measurement. |
| `process` | `laser`, `plasma` or `waterjet` for profiles, `linear` for bars, tubes and extrusions, or `panel` for rectangular saw stock. |
| `policy.edge` | Reserved uncut margin on every sheet edge or both ends of a bar. Set zero to use the full extent. Edge preparation is outside the cut sequence. |
| `policy.kerf` | Positive full kerf width. Saw cuts consume this width in the positive axis direction. |
| `policy.web` | Extra material between outside profile boundaries, added to kerf. Zero for both saw processes. |
| `policy.prefer_remnants` | Boolean. When enabled, prefer fewer new full pieces before comparing total opened stock in the final objective. |
| `policy.search` | `quick` for one greedy pass or `multi` for six candidate plans and, on small bar jobs, a bounded assignment search. |

Identifiers and strings are case sensitive, 1–80 characters without control characters or surrounding spaces. Preserve leading zeros. Stock IDs are unique within stock and line IDs within demand. A line can have many copies with the same part number. Each stock row is one physical piece. Stock uses `kind` of `full` or `remnant` and `state` of `available` or `held`. Only available stock can be opened.

Every part line has `id`, `order`, `part`, `revision`, `material` and positive integer `qty`. Both material and the second matching key in the table must match exactly after dimension normalization.

| Mode | Matching key in addition to material | Stock size | Part description |
| --- | --- | --- | --- |
| Linear | `section` including exact shape, dimensions and wall code | `length` | `length`, straight square-ended pieces |
| Panel | `thickness` | `length` × `width` | `length` × `width` and a nonempty subset of `[0,90]` in `angles` |
| Profile | `thickness` | `length` × `width` | `outline`, optional `holes` and a nonempty subset of `[0,90,180,270]` in `angles` |

### Coordinates, inputs and limits

- Origin is the lower-left corner of the untrimmed stock. Positive X follows length. Positive Y follows width. A bar starts at X = 0. Each orientation rotates the part counterclockwise about the source origin and translates its minimum X and Y to the placement origin. The same transform applies to its holes. Negative source coordinates are allowed.
- Dimensions use up to three decimal places in the job unit. The parser accepts a tolerance of 0.000001 of a scaled tick for floating-point representation. A tick is 0.001 mm or 0.001 in. The magnitude of each input coordinate or dimension cannot exceed 100,000. Sizes and thicknesses are positive. Edge and web are nonnegative. Geometry operates on integer ticks with widened products. Net area includes half-square-tick precision.
- `outline` is one simple closed ring of `[x,y]` vertices. The last edge closes automatically. A repeated starting point at the end is accepted. Each ring has 3–64 vertices after removing a closing duplicate. Supply at most eight simple, separate, strictly internal holes. Rings may run either direction. Zero area, retraced edges, touching or crossing rings and nested holes are rejected.
- Up to 64 stock rows and 1–128 demand lines. A job can request up to 512 saw pieces or 48 profile copies. Profile jobs also have a limit of 640 supplied outer vertices after expanding quantities, including repeated closing points. JSON input is capped at 1 MiB in the text interfaces. Large requests can block the synchronous preview. These limits are for the pilot.
- For saw lists the browser accepts UTF-8 CSV or tab-separated fields with headers as shown in the [tube](samples/tube-mm.csv) and [panel](samples/panels-mm.csv) examples. Columns may be reordered. Use a leading zero before a decimal point, a unit on every row and a vertical bar between allowed angles. One physical line per row. Quoted fields may contain commas or doubled quotes. Complete validation precedes replacement or append.
- The browser [DXF reader](web/dxf.js) accepts an ASCII model-space file for one part. The ENTITIES section must contain closed, straight `LWPOLYLINE` entities in the XY plane. It checks closed flags, counts, widths, extrusion and bulge fields. The largest contour becomes the outline and others become proposed holes. Layers do not authorize excluding any contour. Set `$INSUNITS` to 1 for inches or 4 for millimetres. A mismatched, missing or unsupported unit is refused. See [Autodesk's entity codes](https://help.autodesk.com/cloudhelp/2025/ENU/AutoCAD-DXF/files/GUID-748FC305-F3F2-4F74-825A-61F04D757A50.htm) and the [DXF units reference](https://ezdxf.readthedocs.io/en/stable/concepts/units.html). Curves, block inserts, open paths and multi-part drawings need a separate approved conversion.

## Three planning algorithms

**Irregular contours.** [profile.rs](src/profile.rs) first looks for clear bounding-box pockets. For each permitted rotation, the finer search aligns the moving contour's vertex coordinates with existing vertices, offsets by plus or minus the required gap, and checks both stock boundaries. It enumerates the resulting translations in row or column order. Inscribed rectangles between vertex heights allow whole intervals of conflicting positions to be skipped. A candidate that survives the filter is checked against the actual contours. [geometry.rs](src/geometry.rs) checks segment crossings, containment and Euclidean clearance using squared distances. Equality at the requested gap is accepted. An opening is excluded from the part's net area but reserved against other pieces. Edge trim is the requested distance from the stock boundary to the finished outline. It does not receive an extra automatic half-kerf.

The fine search has a deterministic allowance of four million work units per pass. The pocket fallback still runs if this allowance is exhausted. The candidate set can miss valid positions, especially along diagonal edges. Process choice alone does not set allowances, feeds, lead-ins or tool compensation.

**Bars, tubes and extrusions.** Allocate from the low end of a live interval. Exact end fits use no extra cut. A positive remainder must be at least one kerf. Exactly one kerf leaves no drop. For multi-pass jobs with at most 18 copies and 12 stock pieces, [solver.rs](src/solver.rs) additionally explores assignments of all copies in descending length order, skips symmetric states and stops at 40,000 nodes. It retains the best greedy plan if no better full assignment is found. It does not exhaustively optimize partial coverage.

**Panels.** [saw.rs](src/saw.rs) isolates one part at the near corner of a live rectangle. It considers both full-span split orders and each allowed orientation. The residual rectangles are the only available sites for further placements. This guarantees a sequence of straight guillotine cuts in the model. A 0° lock preserves length direction. A 90° lock requires a turn. There is no implicit change of grain direction, clamp allowance or saw-stage constraint.

### Candidate selection

Quick search starts with larger net areas or longer cuts. The other passes vary order by long dimension, short dimension, supplied order, bounding size and smaller area first. They vary stock size preference, row versus column placement and split priorities. Already open compatible stock is considered first. Request order is relevant to ties.

The final plan minimizes the following values in order. A later criterion never overrides an earlier one.

1. Number of unplaced copies.
2. Unplaced net length or area.
3. Full pieces opened when remnant preference is enabled.
4. Total stock pieces opened.
5. Gross stock length or area.
6. Number of saw cuts.
7. Sum of occupied bounding footprints for profiles, or the negative sum of the largest remaining drop per saw stock piece.

A better completion count can have worse yield. There is no deadline, price, order priority or cost-of-handling model. `search.budget_reached` records a limit in any pass. Neither an unplaced result nor an exhausted search proves infeasibility.

## Response

The native [typed API](src/lib.rs) returns a [Plan](src/output.rs) or a validation error. The JSON CLI returns `version`, `plan_only: true` and `status`. An `invalid` response carries `error` and no layout. An invalid request is a structured domain result. A process or file error has a nonzero exit. Check both the exit status and response. The WebAssembly bridge throws for oversized text input.

On success the plan echoes the job ID, both revisions, unit and process. It adds `engine`, `search` with passes, bar nodes and a budget flag, `summary`, `layouts` and `unplaced`.

- `complete` covers every copy. `partial` contains both placed and unplaced copies. `unplaced` means none fit in the chosen search.
- Each layout is one used stock ID with material, type, physical dimensions, placements, cuts, offcuts, gross, net and utilization. Each placement carries its line ID, one-based copy, part, revision, order, angle and bounds. Profile coordinates are already transformed into stock space. The SVG is a visual preview. Use the JSON for numeric data.
- A saw step counts from 1 within its stock. Its `before` is a currently live piece. Axis `x` splits the length and `y` splits the width. The kerf begins at the absolute coordinate `at` and ends at `at + kerf`. Step order is significant. The remaining leaves are either placed parts or candidate offcuts. Profile plans return empty cut and offcut lists.
- The summary uses gross opened stock as the denominator. Yield is `100 × net / gross` rounded to two decimals, or null with no stock used. `unused = gross − net`. For saw jobs `gross = net + trim + saw_loss + offcut_measure`. Profile unused area includes trim, holes, spacing and skeleton. It has no asserted recoverable value. Summary measures use the job unit for bars and its square for sheets. Combined area across thicknesses is neither mass nor material cost.
- Rust `Distance.0` exposes thousandths. `Measure` stores an exact numerator and denominator. JSON numbers are in user units. Use exact Rust measures before aggregating when rounding matters.

| Unplaced reason | Interpretation |
| --- | --- |
| `no_matching_stock` | No physical record has both matching keys, including an empty stock list. |
| `held_stock_only` | All matching stock is held. |
| `outside_usable_size` | No single available matching stock accepts that copy after trim, rotation and saw-tail rules. |
| `no_layout_found` | An individual fit exists on fresh stock, but this search could not place the copy in the running layout. |
| `search_limit` | Profile search reached its allowance and did not find a placement for the copy. |

[report.rs](src/report.rs) checks copy identity, stock compatibility, placement geometry, and replays the splitting sequence before returning a plan. [The independent checker](tests/inspect_layout.py) reconstructs geometry from the original data with a separate polygon library and reconciles material totals and saw leaves. See [CASES.md](CASES.md) for hand-checkable examples.
