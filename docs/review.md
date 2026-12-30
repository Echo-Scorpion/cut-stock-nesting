# Checked planning and material balances

The [v1 request and plan](../SPEC.md) still run through `plan`. Use `prepare_review` or `--review` for a proposed layout with physical eligibility, alternative searches, order balances and independent-file replay. This interface accepts the same request inside a separate object. The version of each is 1.

For a visual walkthrough, [compare three fictional layouts](examples.md) in the offline app. Each example includes the input, expected result and steps to reproduce the screenshot.

## Start with a tube bundle

From the project root, make a review input using fictional example 02. Keep terminal redirection out of this example so JSON stays UTF-8 on Windows too.

```powershell
cargo build --locked --release --bin nest-plan
python -B -c "import json,pathlib; f=pathlib.Path('examples/02-tube-bundle/input.json'); p=dict(review_version=1,request=json.loads(f.read_bytes()),settings=dict(strategy='optimize')); pathlib.Path('target/tube.json').write_bytes(json.dumps(p).encode())"
target/release/nest-plan.exe --validate target/tube.json
target/release/nest-plan.exe --review target/tube.json
```

On Linux or macOS use `target/release/nest-plan`. The CLI accepts a file, a directory containing `input.json` or standard input (`-`). The validation operation checks the full job and constraints before searching. In a process that stays open, send one JSON object per line to `--review-lines`. Use `--lines` for v1 plans. Each line produces a separate flushed response. Do not send a multiline pretty-printed object to either stream. A valid process exit can still include a job-level error. Inspect the decoded result.

For the six requested lengths, one bar cannot cover 11,982 mm of parts. The two-bar solution opens 12,000 mm, sets aside 6 mm for trim and uses 12 mm in four saw cuts. WO-331 contributes 8,391 mm, WO-332 contributes 3,591 mm. Shared loss belongs to the physical bar. Charging it in full to each order would double-count it.

## In a Rust caller

```rust
use cutstock::review::{prepare_review, review_against, Review, ReviewInput};

fn recalculate(current: ReviewInput, prior: Option<&serde_json::Value>)
    -> Result<Review, String>
{
    match prior {
        Some(saved) => review_against(saved, current),
        None => prepare_review(current),
    }
}
```

Keep an independent source for `current`. The replay comparison includes the normalized request, settings, full plan, every order, cut and offcut. A supplied identifier alone never verifies a revision. In a browser or Node worker, [loadCutstock](../web/bridge.js) exposes `review(input)`, `reviewText(json)`, `validateText(json)` and the original plan operations. [The worker wrapper](../web/worker.js) terminates a superseded search and ignores late replies. Native integrators requiring hard cancellation can isolate a bounded request in a child process and discard it on cancellation. The synchronous library call has no external interrupt hook.

## Request fields

| Field | Meaning |
| --- | --- |
| `review_version` | Integer 1 |
| `request` | The complete [v1 request](../SPEC.md), including demand revision, stock revision, explicit orientations, per-copy quantities and physical stock identities |
| `settings` | Optional object described below. Unknown fields and repeated stock or curve rules are rejected. |

The browser's **Save job** creates an input file. **Export plan → Checked proposal JSON** saves the complete response. Open the latter to recompute the embedded input. To compare to another snapshot, choose **Check source file** or select both files together with **Open job**. A raw v1 source uses the default review settings. A proposal with extra allowances or a value objective needs the corresponding settings in the independent source. A match means the supplied files agree. A file cannot verify a live reservation or determine whether the host has published a later revision.

### Search and priorities

| Setting | Default | Behavior |
| --- | --- | --- |
| `strategy` | `"optimize"` | Select among the applicable pattern, contact and assignment searches. `"reference"` uses `request.policy.search` for the original Quick or Multi-pass path. |
| `objective` | `"material"` | Minimize missing copies, then missing measure. For material ranking, honor `prefer_remnants` by minimizing opened full stock first if requested. Then prefer smaller gross measure and fewer pieces. `"value"` puts net estimated stock cost before gross and requires optimization. |
| `clamp_end` | 0 | Extra unusable length at the far end of each bar. This is additional to both ordinary end allowances. |
| `max_stages` | absent | Panel saw limit from 1 to 512. The first cut along a branch starts stage one. Changing axes increments that branch's stage. The maximum root-to-leaf count applies. |
| `stock_rules` | `[]` | Per-piece eligibility, value and physical surveys. |
| `curves` | `[]` | Per-line arc definitions with an explicit positive approximation tolerance. |

On ties the engine considers the number of cuts and travel or occupied bounding area. For saws it also considers the largest retained drop on each opened piece. A result can use less fresh stock and still open more area. **Gross first** is a separate comparison with remnant preference off. It changes the comparison input. A host must authorize the applicable policy before using any alternative.

When both proposals cover every copy, the comparison can show the stock difference directly. For example, opening a 3,800 mm full bar instead of a 6,000 mm remnant uses 2,200 mm less gross length and one extra full bar. This comparison uses the exact decimal gross measures in the stock records. A shortfall takes priority over any material difference.

### What the selected method means

| `method` | How it searches | Limits to keep in mind |
| --- | --- | --- |
| `bar_counts` | Use a direct allocation on equal bars when filling each bar leaves no tail and the credit bound holds. Otherwise compare allocations by copy count and track minimum gross separately. | A short positive remainder below one kerf is illegal. Exact end fits need no saw cut. |
| `bar_patterns` | Combine two lengths on equal bars, then match each copy to an eligible physical slot. Compare the number of bars and the end cuts, including layouts with several offcuts. | If restrictions prevent a full match or if prices or retention thresholds can change the ranking, the planner also compares other searches. |
| `residual_search` | Assign copies to eligible bar tails, tracking cuts and remaining length. | The exact phase visits at most 100,000 nodes, with up to 64 copies and 16 relevant bars. |
| `residual_fit` or `bar_matching` | Start from a feasible assignment. Equal lengths with different line restrictions can also use a capacity matching search. | Matching can improve coverage without proving a minimum cost. |
| `grouped_strips` or `slicing_patterns` | Try rows and columns, then build cut trees for small jobs. A pattern tracks possible sizes, kerf, stages, cuts and travel. | Slicing considers up to 12 copies, 1,536 count combinations and 1.2 million pattern pairs. It skips price ranking with retained-drop credit. |
| `rectangular_grid` | Try each allowed orientation and column count for one repeated rectangular profile on an unobstructed sheet. | The selected sheet attains both the policy and gross bounds. The footprint is the smallest among the uniform grids tested. Other arrangements may be more compact. |
| `contact_search` or `contact_repair` | Test contact positions for the original contours, consider eligible physical sheet sets, then try local repairs. | Selected contacts and stock sets are bounded. An unsuccessful placement does not prove that the piece cannot fit. |
| `reference` | Original Quick or Multi-pass answer, requested explicitly or retained when it ranks ahead of the new candidates. | Inspect `input.settings.strategy` to distinguish the two uses. |

The method names the selected plan. `plan.search.budget_reached` describes search limits separately. A limit can be reached even when an independent lower bound already proves minimum gross. For examples, see the [bar policy comparison](bars.png) and [cabinet cut replay](panels.png).

For long runs of equal bar lengths, the [count search](../src/linear/counts.rs) reuses earlier comparisons where each additional piece changes the score by a fixed amount. It checks a rounded drop credit on each physical bar. In a 27-piece example with two 245 mm bars, 9 mm pieces, 1 mm kerf and a 5 mm retention threshold, the two tails in a 19 + 8 split measure 55 and 165 mm. At 9 micro-units per bar and full credit, rounding down gives credits of 2 and 6. The net cost is 10 micro-units. A 24 + 3 split costs 11. The [bar checker](../tests/linear_oracle.py) independently enumerates allocations and compares the resulting prices.

The [paired rail example](../samples/paired-rails.json) shows why sorting parts by length can miss a complete job. The [pattern search](../src/linear/patterns.rs) counts each length with one kerf and allows one kerf back on a flush bar. When several bars need offcuts, it records how many short pieces still fit for each count of long pieces. It then replays the cuts with each copy’s original line and order.

To try this, change the fictional example’s quantities to 23 long rails and 76 short ones. Each bar has 999 mm available after trim and clamping. On 23 bars, one 399 mm rail and two 299 mm rails fit exactly with two 1 mm cuts. The remaining 30 shorts use ten bars, each with three cuts and a 99 mm offcut. All 99 rails fit with 76 cuts. Increasing the short order to 80 leaves copies 77–80 unplaced. Even four of the shorter rails would exceed one bar.

The planner rounds credit on each physical offcut. With one retained tail, value ranking can put it on the most expensive selected bar. A credit threshold can change the decision. For example, two 2 mm parts on 8 mm bars with 1 mm kerf leave one 2 mm tail or two 5 mm tails. With a 5 mm minimum, full credit and a price of 8 micro-units per bar, using two costs 6 micro-units instead of 8.

For profiles, a reported search limit can come from sheet selection, a limit on assigning copies to sheets or a cap on trying placements for one group. A partial plan retains a reason for every missing copy. A sheet rejected due to material, reservation, hold or dimensions keeps its specific reason. A failed contact search alone never removes a sheet from a lower-bound proof.

### Physical stock, use restrictions and costs

Each stock rule names exactly one `stock_id` in the request. Omitting `allowed_lines` permits otherwise eligible lines. An empty array permits none. Any supplied list may contain each demand line ID once. A list cannot release held stock or override a mismatch in grade, section or thickness.

A measured profile remnant may supply `boundary` as a simple ring in the untrimmed stock frame. Its extents must span the measured length and width from zero. Up to eight `keepouts` may constrain a plate. The engine applies edge clearance to the boundary and the profile gap to keep-outs. The measured polygon determines gross area. A keep-out reserves space without reducing gross. For a measured boundary the exact order report leaves `trim` null because the area of a curved inward offset is unknown.

If using prices, provide `currency` as three uppercase letters and `cost_micros` on every available piece. `handling_micros` defaults to zero per opened piece. Both are nonnegative whole millionths of the currency up to 9,007,199,254,740,991. A price alone reports a cost. Only `objective: "value"` changes its ranking priority.

For saws `min_drop_length` and, for panels, `min_drop_width` set retention thresholds in the request unit. Both default to zero. `credit_bps` ranges from 0 to 10,000 and defaults to zero. The solver sums qualifying drop measures for each piece, multiplies by that piece's price and the credit fraction, divides by gross measure and rounds the resulting credit down to a whole micro-unit. It subtracts the credit from cost plus handling. A hypothetical credit does not assign a stock ID or post a financial entry.

### Circular edges

A curve rule specifies a demand `line`, `tolerance` in job units, one outgoing `outline` bulge per distinct contour vertex and matching bulge arrays under `holes`. A bulge is the tangent of one quarter of the signed sweep. Zero is a line. An explicit closing vertex does not add a bulge. Bulges apply only to profiles. Closed DXF LWPOLYLINE contours require matching units.

The engine checks for extra intersections of neighboring source arcs before approximating. It bounds sagitta and coordinate snapping, refuses ambiguous contour separations and preserves the 64-vertex limit per converted ring. The largest exterior tolerance adds once to the required edge and twice to the required profile gap. Internal openings stay reserved. The approximation report includes the converted polygons, maximum error and required clearances. Measures on curves refer to the converted polygons. No exact exterior-arc optimum claim follows from a padded polygon search.

## How to read a response

| Evidence | Check |
| --- | --- |
| `plan_only` and `review_version` | Require literal `true` and integer 1. An invalid request returns an error with `status` set to `invalid` and no usable plan. |
| `plan_id`, `method`, `input` | A content identifier derived from the normalized input and plan, the selected search, and the complete replay input. ERP authorization and freshness must be established separately. |
| `plan` | Placement or explicit shortfall for each line and copy, source revisions, physical stock, saw sequence, drop bounds and totals. Check status and outstanding demand first. |
| `gross_optimum_proven` | A lower bound or completed search certifies the achieved gross measure for full coverage under this model. A false flag leaves the minimum unknown. It makes no claim about optimal travel, cost or run time. |
| `report.orders` | Requested, placed and missing quantities, per-line revision and net, and the net contribution of each order to every opened piece. |
| `report.stock` | Each physical ID appears once. For a saw, gross equals net parts plus trim including clamp, saw loss and the remaining drops. For a plate, unused area includes openings, reserved space and gaps. |
| `report.stock[].drops` | Each candidate has a plan-scoped reference, parent stock ID, generating cut, bounds, measure, retention flag and `requires_measurement`. Verify a retained piece separately before giving it a new physical identity. |
| `report.net_cost_micros` | Decimal integer string when priced. Exact stock and order measurements are also decimal strings, preserving half-square-tick areas. Use decimal arithmetic for reconciliation. |

See [independent layout checks](../tests/inspect_layout.py) and [benchmark replay](../benchmarks/analyze.py) for examples of verification. Search budgets limit coverage. A failed search does not establish infeasibility. Cutstock produces no machine program and makes no stock transactions.
