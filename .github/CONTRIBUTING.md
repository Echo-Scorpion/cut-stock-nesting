# Contributing to Cutstock

Start with the [tube example](../README.md#account-for-every-millimetre). A useful report gives the smallest fictional job that exposes the problem, the expected placement or shortfall and the result you saw. State the units, policy and version. For security concerns use [private reporting](SECURITY.md).

## Check a fresh checkout

Use Node.js 24 for the CLI, Python 3.10 or newer for the basic checks and Rust through rustup for native development. Run all commands from the repository root. The [CI workflow](workflows/ci.yml) pins Node.js 24.14.0, Python 3.13.12 and Rust 1.93.0 on Ubuntu 24.04.

```sh
python -B build.py --check
python -B verify.py --run node cli.cjs
node --test --test-concurrency=1 tests/browser-engine.cjs tests/worker.test.cjs tests/review-state.cjs tests/companion.test.mjs
python -B -m unittest discover -s tests -v
```

The first command checks generated files without writing them. The second compares all 24 v1 jobs with their stored JSON responses. Three requests intentionally return `invalid`. Use `python -B verify.py --show 02-tube-bundle` to inspect an expected result without running the planner.

## Build from source

Install a native linker and [rustup](https://rustup.rs/). The first dependency fetch needs network access. In a POSIX shell set the toolchain and compiler path mapping for this terminal.

```sh
export RUSTUP_TOOLCHAIN=1.93.0
export CARGO_BUILD_JOBS=1 RUST_TEST_THREADS=1
export CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=$HOME=/build/deps"
```

In PowerShell use the following environment variables instead.

```powershell
$env:RUSTUP_TOOLCHAIN = "1.93.0"
$env:CARGO_BUILD_JOBS = "1"
$env:RUST_TEST_THREADS = "1"
$env:CARGO_ENCODED_RUSTFLAGS = "--remap-path-prefix=$HOME=/build/deps"
```

Then run these commands in either shell. If you have a custom Cargo output directory, adjust the paths accordingly.

```sh
rustup toolchain install 1.93.0 --profile minimal --component clippy,rustfmt --target wasm32-unknown-unknown
cargo fetch --locked
cargo fmt --all -- --check
cargo test --locked
cargo clippy --all-targets --locked -- -D warnings
cargo build --release --locked --bin nest-plan
cargo build --release --locked --lib --target wasm32-unknown-unknown
python -B build.py --wasm target/wasm32-unknown-unknown/release/cutstock.wasm
python -B build.py --check
python -B tools/notices.py
```

Run `target/release/nest-plan examples/02-tube-bundle` on Linux or macOS, or `.\target\release\nest-plan.exe examples/02-tube-bundle` on Windows.

Edit [the Rust solver](../src/lib.rs) for planning behavior and [web sources](../web/) for the interface and imports. For a web-only change run `python -B build.py`. After a Rust change, rebuild the WebAssembly target first. Keep `web/cutstock.wasm`, `index.html` and `plugin/runtime.mjs` together. Generated text uses LF endings. Different compilers can produce different bytes, so compare runs using the same compiler, target and flags.

## Run the full verification

Use a virtual environment. On x86-64 Linux with CPython 3.13, use the [hashed wheels list](ci/requirements-linux.txt). On other platforms install the matching versions of NumPy, Shapely and psutil for your interpreter. The basic CLI and browser page have no Python dependencies.

```sh
python -m pip install --only-binary=:all: --require-hashes -r .github/ci/requirements-linux.txt
python -B tools/verify_candidate.py --out target/check-01 --target-dir target
```

Use a fresh output folder under `target/` each time. The verifier works offline once you have installed the tools and run `cargo fetch --locked`. It runs the Rust, Node and Python tests, replays geometry and saw cuts, checks generated jobs in both runtimes and exercises an extracted ZIP. Inspect `record.json` and the step logs in that folder. Verification does not publish an archive or measure operator time savings.

For the two optional browser tests, use the [locked Playwright Core dependency](ci/package-lock.json). These POSIX commands install it in the test directory. On Windows, create `target/qa` and copy the two JSON files there with PowerShell. The tests use installed Chrome on Windows or the Playwright browser on Linux. Set `CHROMIUM_PATH` to select a local executable.

```sh
mkdir -p target/qa
cp .github/ci/package.json .github/ci/package-lock.json target/qa/
npm ci --prefix target/qa --ignore-scripts --no-fund --no-audit
node target/qa/node_modules/playwright-core/cli.js install chromium --only-shell
node tests/studio.cjs
node tests/plugin-browser.cjs
```

## Submit a change

- Explain the problem and include a small counterexample. Preserve physical stock IDs, the stock and demand revisions, explicit rotations, integer geometry and a disposition for every copy.
- Compare missing demand before yield. Check a changed reference plan independently with `python -B tests/inspect_layout.py` and a hand calculation or separate test before replacing stored answers.
- Review each file with `git diff --cached`. The [ignore rules](../.gitignore) limit new paths. Add specific exceptions for reviewed fixtures as needed. Use synthetic data and inspect screenshots and metadata. Keep customer files, credentials, machine paths and generated records out of contributions.
- For a dependency change, inspect the lockfile, license terms and origins. Run `python -B tools/notices.py --write` to refresh the Cargo notices, review the Rust distribution section separately, and regenerate the browser bundle. Include [LICENSE](../LICENSE), [NOTICE](../NOTICE) and [third-party notices](../THIRD_PARTY_NOTICES.txt) with distributions.
- State what you tested and any gaps. Submit only material you can contribute under Apache-2.0. Follow the [community guidelines](CODE_OF_CONDUCT.md).
