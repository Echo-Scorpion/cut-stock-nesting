# Regression cases

These 24 fictional jobs test the [v1 reference planner](SPEC.md). Run `node cli.cjs examples/02-tube-bundle` with the directory of your choice. Each linked response records the exact coordinates and search statistics for the supplied input. The browser defaults to a [checked, optimized review](docs/review.md), which can choose a different arrangement.

| Case | Result | Placed | Opened | Check |
| --- | --- | ---: | ---: | --- |
| [01-plasma-frame](examples/01-plasma-frame/input.json) | [complete](expected/01-plasma-frame.json) | 18/18 | 1 | Net part area is 3,287.9552 in² on one 4,608 in² plate. Verify holes and 0.20 in outside spacing. |
| [02-tube-bundle](examples/02-tube-bundle/input.json) | [complete](expected/02-tube-bundle.json) | 6/6 | 2 | Two 6,000 mm bars cover six lengths with four kerfs and 6 mm total trim. [Check each bar by hand](README.md#account-for-every-millimetre). |
| [03-cabinet-panels](examples/03-cabinet-panels/input.json) | [complete](expected/03-cabinet-panels.json) | 9/9 | 1 | Nine panels leave 535,064.88 mm² of drops. Replaying 17 full-span cuts accounts for 36,085.12 mm² of saw loss. |
| [04-inner-corner](examples/04-inner-corner/input.json) | [complete](expected/04-inner-corner.json) | 2/2 | 1 | The insert sits inside the L-shaped notch. The bounding boxes overlap and the outer rings have clearance. |
| [05-opposed-gussets](examples/05-opposed-gussets/input.json) | [complete](expected/05-opposed-gussets.json) | 2/2 | 1 | Opposed right triangles fit after one is rotated 180°. Net area is twice 92 × 92 / 2. |
| [06-reserved-opening](examples/06-reserved-opening/input.json) | [partial](expected/06-reserved-opening.json) | 1/2 | 1 | An 80 × 80 opening reduces net area to 3,600 mm². The second line cannot occupy that reserved opening. |
| [07-panel-grain-locked](examples/07-panel-grain-locked/input.json) | [unplaced](expected/07-panel-grain-locked.json) | 0/1 | 0 | A 380 × 550 face with no turn exceeds a 600 × 400 panel in Y. |
| [08-panel-turn](examples/08-panel-turn/input.json) | [complete](expected/08-panel-turn.json) | 1/1 | 1 | Allowing a quarter turn on the preceding face gives a 550 × 380 fit. |
| [09-held-and-mismatched](examples/09-held-and-mismatched/input.json) | [unplaced](expected/09-held-and-mismatched.json) | 0/2 | 0 | Distinguish an available wrong thickness and a held correct match from a missing grade. |
| [10-linear-remnant](examples/10-linear-remnant/input.json) | [complete](expected/10-linear-remnant.json) | 2/2 | 1 | Two 12 in lengths and one 0.125 in kerf use a 24.125 in remnant exactly. |
| [11-no-final-kerf](examples/11-no-final-kerf/input.json) | [complete](expected/11-no-final-kerf.json) | 2/2 | 1 | 500 + 3 + 497 = 1,000 mm. No terminal kerf is charged. |
| [12-tiny-tail](examples/12-tiny-tail/input.json) | [unplaced](expected/12-tiny-tail.json) | 0/1 | 0 | A 999 mm piece leaves only 1 mm for a 3 mm saw cut on the 1,000 mm bar. |
| [13-distinct-orders](examples/13-distinct-orders/input.json) | [complete](expected/13-distinct-orders.json) | 2/2 | 1 | Two lines for 0007 must retain different orders and revisions. |
| [14-no-stock](examples/14-no-stock/input.json) | [unplaced](expected/14-no-stock.json) | 0/2 | 0 | No stock is a valid shortage. Both copies remain visible and yield is null. |
| [15-tube-quick](examples/15-tube-quick/input.json) | [complete](expected/15-tube-quick.json) | 6/6 | 3 | Quick search uses three bars for the same demand as 02. Compare placed count before yield. |
| [16-material-groups](examples/16-material-groups/input.json) | [partial](expected/16-material-groups.json) | 3/4 | 2 | Two grades require separate plates. The 8 mm line remains unplaced. |
| [17-bad-outline](examples/17-bad-outline/input.json) | [invalid](expected/17-bad-outline.json) | — | — | The self-intersecting outline crosses itself even though its signed area is nonzero. |
| [18-stock-id-collision](examples/18-stock-id-collision/input.json) | [invalid](expected/18-stock-id-collision.json) | — | — | Repeated physical stock IDs would make consumption ambiguous. |
| [19-panel-exact-grid](examples/19-panel-exact-grid/input.json) | [complete](expected/19-panel-exact-grid.json) | 4/4 | 1 | Four 50 × 50 squares fit a 101 × 101 sheet after three cuts with a 1 mm kerf. |
| [20-section-mismatch](examples/20-section-mismatch/input.json) | [unplaced](expected/20-section-mismatch.json) | 0/1 | 0 | The section includes wall thickness. A 2 mm wall cannot serve the 3 mm wall line. |
| [21-negative-origin](examples/21-negative-origin/input.json) | [complete](expected/21-negative-origin.json) | 1/1 | 1 | Negative source coordinates and a repeated closing vertex survive a 90° turn and translation. |
| [22-gap-limits-fit](examples/22-gap-limits-fit/input.json) | [partial](expected/22-gap-limits-fit.json) | 1/2 | 1 | 49 + 2.001 + 49 exceeds 100 mm. Reducing extra web by one tick permits both copies. |
| [23-bad-openings](examples/23-bad-openings/input.json) | [invalid](expected/23-bad-openings.json) | — | — | An opening touching the outside contour is rejected. |
| [24-panel-remnant](examples/24-panel-remnant/input.json) | [complete](expected/24-panel-remnant.json) | 2/2 | 1 | Eligible maple remnant is preferred to a new full sheet. Three cuts leave measurable rectangular drops. |

## Reading a change

Compare geometry, physical stock IDs, order references, allowed angles and remaining demand first. Identical objective values can have different placements. Keep the old input and answer for comparison. Document why a layout changed and how it was independently checked before replacing a reference answer. See [building and testing](.github/CONTRIBUTING.md).
