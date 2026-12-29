# Cutstock

[![Cutstock CI](https://github.com/Echo-Scorpion/cut-stock-nesting/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/Echo-Scorpion/cut-stock-nesting/actions/workflows/ci.yml)

Can you fill two work orders from two bars of tubing? A greedy layout opens three. With the same six pieces, end trim and saw width, Cutstock finds a two-bar layout and shows where every millimetre goes.

Cutstock is an offline cut planner for fabricators, estimators and developers building work-order tools. One Rust engine lays out **bars and tubes**, **rectangular panels** and **irregular plate profiles**. Run it in a browser, from the command line or inside a Rust application.

**Planning preview.** Adoption, operator time savings and comparative performance remain unverified. A complete plan covers the requested pieces within the model. A shop still needs to verify the stock, workholding, clearance and cutting process. Cutstock cannot reserve inventory, release work or generate machine programs.

## Try a job offline

[Download the source ZIP](https://github.com/Echo-Scorpion/cut-stock-nesting/archive/refs/heads/main.zip) and extract it, or clone the repository.

```sh
git clone https://github.com/Echo-Scorpion/cut-stock-nesting.git
cd cut-stock-nesting
```

Open the local [index.html](index.html) in a current desktop browser with WebAssembly and workers enabled. The page includes the engine and twelve examples. No server, account or installation is needed.

| Workspace | Try this | What to look for |
| --- | --- | --- |
| **Bar & tube** | Choose [Tube bundle](examples/02-tube-bundle/input.json) and **Compare**. Select order **WO-331**. | Quick opens three 6,000 mm bars. Multi-pass opens two. The order's rails share both bars with legs for WO-332. |
| **Panels** | Open [Cabinet panels](examples/03-cabinet-panels/input.json) and step through **Saw cuts**. | Nine parts fit one 2,440 × 1,220 mm sheet. The optimized review takes 13 full-span cuts. The [reference plan](expected/03-cabinet-panels.json) takes 17. |
| **Profiles** | Start with [Plasma frame](examples/01-plasma-frame/input.json). Select a bracket, then try Laser corner or Waterjet gussets. | Eighteen parts fit one 96 × 48 in plate at 71.35% net yield. Openings reduce net area and stay reserved. |

![Cutstock showing 18 color-coded frame parts nested on one plate, with five demand lines and two work-order balances](docs/studio.png)

The screenshot shows the built-in Plasma frame job. The [examples](examples/), [expected plans](expected/) and [import samples](samples/) are fictional test data created for this project. They contain no customer orders. See the [illustrated walkthrough](docs/examples.md) to reproduce the screenshots and compare remnant use, gross stock and price.

## Account for every millimetre

From the repository root, run this in PowerShell or a POSIX shell with Node.js 24. The CLI uses the included WebAssembly engine and Node's built-in modules. No npm install is needed.

```sh
node cli.cjs examples/02-tube-bundle |
  node -e "for (const bar of JSON.parse(require('node:fs').readFileSync(0)).layouts)
    console.log(bar.stock_id, ...bar.placements.map(p => p.bounds.length))"
```

Each row gives the physical bar ID followed by the finished lengths in millimetres.

```text
B-01 3597 1197 1197
B-02 2997 1797 1197
```

Each bar holds 5,991 mm of parts. Two 3 mm cuts and 1.5 mm of trim at each end bring each total to exactly 6,000 mm. There is no final separating cut or leftover drop. The [full JSON result](expected/02-tube-bundle.json) accounts for 11,982 mm of parts, 12 mm of saw loss and 6 mm of trim.

Run `node cli.cjs examples/02-tube-bundle` for that complete response. Compare [Quick](examples/15-tube-quick/input.json), then try [Short saw tail](examples/12-tiny-tail/input.json). A 999 mm piece leaves just 1 mm on a 1,000 mm bar. With a 3 mm kerf the result is `unplaced`.

## Plan your own work

1. Choose **New job**, a process, one unit and a kerf. Set edge trim, extra profile spacing and revisions under **Setup**. Supply one **Stock** record per physical piece.
2. Add **Parts** or import a [tube list](samples/tube-mm.csv), [panel list](samples/panels-mm.csv) or [inch DXF](samples/bracket-in.dxf). Match the units, material and section or thickness. Allow only approved rotations.
3. Check **Unplaced** before comparing yield. An incomplete search can miss a feasible layout. Even a proven minimum applies only to the reported objective and constraints.
4. Use **Save job** for the input and **Export plan** for a checked proposal, SVG or print view. Unsaved edits stay in memory. Reopen a proposal and choose **Check source file** to compare a separate current input. A file match cannot establish live stock availability.

Profiles accept closed contours, including supported circular arcs with a declared tolerance. The DXF importer handles one part made of closed, flat `LWPOLYLINE` contours in explicit matching units. Free rotation, mirroring, common-line cutting, bevels and pierce sequencing are outside the model. Bars assume square ends. Panel cuts must span the current rectangle.

## Integrate or contribute

- Use the [v1 contract](SPEC.md) and [24 worked cases](CASES.md) for deterministic reference plans with `cutstock::plan` or the CLI. The [checked review API](docs/review.md) adds optimization, physical restrictions, order balances, value ranking and replay.
- See [usage and troubleshooting](.github/USAGE.md) for JSON inputs, return statuses, imports and a read-only integration example. A host must supply authorized data and invalidate stale proposals.
- See [building and testing](.github/CONTRIBUTING.md) for Rust, WebAssembly, browser checks and package verification. Read the [community guidelines](.github/CODE_OF_CONDUCT.md) and [private reporting instructions](.github/SECURITY.md) before sharing a case.

## License

Copyright 2026 Echo-Scorpion. Licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) and [third-party notices](THIRD_PARTY_NOTICES.txt) for attribution and dependency licenses.
