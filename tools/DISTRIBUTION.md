# Cutstock offline evaluation

Use the enclosed fictional jobs for evaluation. This package does not authorize production use, inventory changes or machine control. The native executable targets the platform on which the archive was built. The offline app includes its own WebAssembly engine and notices.

## Open a plan

Extract into a new directory. Open [index.html](index.html) in a current desktop browser. Choose the tube bundle or load [the checked input](examples/tube-review.json). Confirm the six lengths fit two bars. For a panel, step through the cuts and check each drop against its parent. For a profile, check rotations and protected areas. Check the shortfall list on every proposal. Compare a saved proposal with the current source file before relying on it.

Try [three illustrated examples](docs/examples.md) to compare material cost with yield, check two orders on a single sheet and replay a panel cut. Each image uses the fictional job linked beside it.

## Use the same engine from another tool

In Windows PowerShell run these commands from the extracted folder.

```powershell
.\bin\nest-plan.exe examples/02-tube-bundle
.\bin\nest-plan.exe --validate examples/tube-review.json
.\bin\nest-plan.exe --review examples/tube-review.json
node cli.cjs --review examples/tube-review.json
```

On platforms with a Unix build use `./bin/nest-plan`. Node is only needed for the JavaScript CLI. Use [the v1 contract](SPEC.md) for ordinary jobs and [the review guide](docs/review.md) for measured stock, workholding, value, material reconciliation and decision evidence. For Rust consumers, use a path dependency on this folder and keep the dependency lock when reproducing a build. Compiling from source requires the locked dependencies and a compatible Rust toolchain. The native executable, browser app and JavaScript CLI can operate offline without a compiler.

## Connect an ERP host

Try the [fictional session](plugin/README.md#verify-from-a-development-checkout-without-operational-data) to pull a work order, place the outstanding five rails and withdraw the preview when the operation goes on hold. The [Python example](erp_preview.py) shows the same revision safeguard on the separate six-piece tube bundle. Run `python -B erp_preview.py` with Python 3.10 or newer and Node.js to check the two-bar result and simulate a stock revision change.

[The read-only panel](plugin/README.md) requires host-provided sessions, an approved cut list and individual stock records. Host authorization and live change notifications are essential. The plugin does not ship credentials, a host service or a database. The host retains every release, posting, reservation and remnant identity decision.

`MANIFEST.json` lists the size and SHA-256 of each payload file. Obtain the archive digest separately from the build record before opening it. The manifest supports consistency checks and carries no signature. References marked “development checkout” point to checks or examples outside this evaluation package.

Cutstock is distributed under the [Apache License 2.0](LICENSE). See the [project notice](NOTICE) and [third-party notices](THIRD_PARTY_NOTICES.txt).
