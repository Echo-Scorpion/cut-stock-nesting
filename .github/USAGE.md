# From a cut list to a checked proposal

Start in the [project root](../README.md). Use the browser for editing and review, or run the same engine through Node.js 24. The native CLI adds input validation and line-by-line processing.

## Choose the right input

| Input | Command | Result |
| --- | --- | --- |
| [Tube bundle](../examples/02-tube-bundle/input.json) | `node cli.cjs examples/02-tube-bundle` | A v1 plan. Six pieces on two bars. |
| [Rail choice](../samples/rail-choice.json) | `node cli.cjs --review samples/rail-choice.json` | A checked review. The default policy chooses remnant B-01. The estimated net cost is USD 7. |
| [Reserved opening](../examples/06-reserved-opening/input.json) | `node cli.cjs examples/06-reserved-opening` | A partial plan. Line B remains in `unplaced` because the opening is reserved. |
| [Duplicate stock](../examples/18-stock-id-collision/input.json) | `node cli.cjs examples/18-stock-id-collision` | An `invalid` result with an error. No layout is usable. |

Both CLIs read a UTF-8 JSON file, a directory containing `input.json` or standard input (`-`). Keep each input within 1 MiB. Use one process and one unit per job. Supply both revisions and a unique ID for each bar or sheet. Use the exact material and section strings, including tube wall thickness. Sheet thickness must match as well. Dimensions use at most three decimal places in the job unit.

A [v1 request](../SPEC.md) goes directly to `cutstock::plan`. The [checked interface](../docs/review.md) wraps that request in an object with `review_version` set to 1, `request` holding the original job and optional `settings`. It defaults to optimization. Set `settings.strategy` to `"reference"` to use the job's Quick or Multi-pass search.

Check the process exit code first. File and invocation failures return a nonzero code. Then parse the response and check for `status: "invalid"` before reading a layout. For a valid review read `plan.status`. For a v1 result read `status` directly.

- `complete` accounts for every requested copy.
- `partial` and `unplaced` leave work outstanding. Show each missing line, copy and reason before comparing material use.
- Check `plan_only`, the stock and demand revisions, and all physical IDs. Never use a previous layout after an error or a source change.

## Load a cut list or drawing

In **Bar & tube** or **Panels**, choose **Cut list**. Load [tube-mm.csv](../samples/tube-mm.csv) or [panels-mm.csv](../samples/panels-mm.csv) into the corresponding millimetre example. Select **Replace all demand lines** to reproduce the original demand. Appending the same IDs creates duplicates. A tab-separated paste also works with the same headers.

For [the sample DXF](../samples/bracket-in.dxf), select **Profiles** and the inch Plasma frame job. Choose **Import DXF**. Confirm the six-vertex outline, one opening, grade, thickness, order, revision and approved turns. The file supplies geometry only. Bulged edges need an explicit approximation tolerance. Review the converted contour before using it.

## Recheck a snapshot

Run this fictional example with Python 3.10 or later and Node.js.

```sh
python -B erp_preview.py examples/02-tube-bundle
```

The [adapter](../erp_preview.py) first reports six placements on two bars. It then changes the stock revision in memory and withdraws the preview. It makes no network or inventory calls. An integrating host must supply a fresh authorized snapshot, check availability again before release and handle any reservation separately. Candidate offcuts require measurement and a new physical identity before reuse. The [read-only plugin](../plugin/README.md) describes the host interface.

## Troubleshooting

| Symptom | Check |
| --- | --- |
| GitHub shows HTML or an archive file instead of the planner | Extract the downloaded ZIP. Open its local `index.html` in a browser that allows WebAssembly and workers, or run the CLI. |
| Node cannot open the engine | Run from the project root with `web/cutstock.wasm` and `web/bridge.js` present. For a source build, [regenerate the bundle](CONTRIBUTING.md). |
| A piece looks small enough but stays unplaced | Check holds, material, allowances and approved angles. Compare the [locked panel](../examples/07-panel-grain-locked/input.json) with the [same panel allowed to turn](../examples/08-panel-turn/input.json). |
| A DXF is rejected | Check explicit inch or millimetre units and closed model-space polylines. Split multi-part drawings and convert unsupported entities separately. |
| The browser and CLI show different layouts | Compare the same input, search strategy and allowances. The browser uses a checked review. A plain CLI call uses the v1 reference search. |
| A saved proposal is withdrawn | Compare both revisions, geometry, eligibility and settings against a separately supplied job. Replan from the current source. |
