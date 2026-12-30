# Three layouts to try

Open [Cutstock](../index.html) in a browser, choose **Open job** and select a linked JSON file below. These are fictional jobs from this project's example set and browser tests. The screenshots show the app solving those jobs. All orders, inventory references and prices are synthetic. **Complete** means every requested copy has a placement. It says nothing about current ERP authorization or machine readiness.

## Fit two orders on one sheet

Open the [plasma frame](../examples/01-plasma-frame/input.json). Select **Optimized** and inspect **Orders**. Eight copies belong to WO-220 and ten to WO-221. Both orders share one 96 × 48 in sheet. Their combined net area is 3,287.9552 in², or 71.35% of the opened stock. Openings remain empty.

![Eighteen colored profile placements on the 96 by 48 inch plasma sheet with separate totals for two fictional orders](studio.png)

For a tighter check, keep only the first stock entry and change its length to 90 in using **Edit job JSON**. The optimized plan should still place 18 of 18. The screenshot shows the original 96 in example. The 90 in variation has different utilization.

## Decide whether to open a new bar

Open the [rail comparison](../samples/rail-choice.json), choose **Compare** and then **Gross first**. The [browser test](../tests/studio.cjs) uses this same file. It takes one 3,597 mm rail from the [tube bundle](../examples/02-tube-bundle/input.json), adds a 10 mm clamp allowance and assigns different stock lengths and example prices.

| Choice | Stock selected | Gross opened | Example cost | Yield |
| --- | --- | ---: | ---: | ---: |
| Optimized with remnant preference | B-01 remnant | 6,000 mm | USD 7 | 59.95% |
| Gross first | B-02 full | 3,800 mm | USD 8 | 94.66% |
| Value | B-03 full | 4,100 mm | USD 5 | 87.73% |

Gross first uses 2,200 mm less stock but opens a full bar. The 203 mm difference between 3,800 and 3,597 mm includes 3 mm of end trim, 10 mm of clamp allowance, a 3 mm kerf and a 187 mm candidate offcut. An operator can compare these plans without changing an ERP reservation or posting a remnant.

![Three different bar choices for one rail, with the 3,800 mm full bar selected and a 187 mm offcut](bars.png)

### Fill 33 bars with two lengths

Open [paired rails](../samples/paired-rails.json) and choose **Optimized**. This synthetic regression case uses the tube example’s section with two fictional work orders and 33 individually identified 1,028 mm bars. Each bar has 2 mm of trim at both ends and a 25 mm clamp allowance, leaving 999 mm.

One 399 mm rail, two 299 mm rails and two 1 mm kerfs consume those 999 mm exactly. The last piece needs no separating cut. Look for **99 of 99 pieces on 33 bars, 66 cuts and zero offcuts**. The opened length is 33,924 mm. Net parts account for 32,901 mm, with 957 mm of trim and clamping and 66 mm of saw loss. Each order appears on every bar.

In **Edit job JSON**, reduce the second quantity from 66 to 65. The shortened order still uses 33 bars and 66 cuts. The last bar now has a 299 mm candidate offcut. To check the original from a terminal, run `node cli.cjs --review samples/paired-rails.json`.

As a separate check, reload the original job and change the state of `RB-09` to `held`. The planner can use just 32 bars. Look for 96 placements and three missing copies. Line A is short one long rail and line B is short two short rails. There is no placement on the held bar.

## Replay a guillotine cut

Open the [cabinet panels](../examples/03-cabinet-panels/input.json), select **Saw cuts**, then choose step 3 and advance twice with **Next cut**. The optimized plan places nine pieces on one 2,440 × 1,220 mm sheet, with 13 cuts. At step 5 the highlighted cut is along Y at 1,073.2 mm, using a 3.2 mm kerf. The highlighted row identifies the live rectangle being split.

![The fifth of thirteen cabinet cuts highlighted on the sheet and in the matching saw-step table](panels.png)

## Reproduce the screenshots

In a development checkout with Node.js, Playwright Core and local Chromium, run `node tests/studio.cjs` against the bundled engine. Set `CHROMIUM_PATH` to the browser executable if needed. The full-page browser captures in `target/studio/` are `profile.png`, `choices.png` and `panel.png` respectively. The checked documentation copies are `studio.png`, `bars.png` and `panels.png`. Browser fonts, plan identifiers and exact placements can vary between builds. Compare the counts, material and cut replay against the examples above.
