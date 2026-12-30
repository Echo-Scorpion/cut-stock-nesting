"""Stage and exercise a private, offline Cutstock candidate. No publication."""
import argparse
from base64 import b64encode
from hashlib import sha256
from io import BytesIO
import json
import os
from pathlib import Path
import re
import subprocess
import sys
from tempfile import TemporaryDirectory
from urllib.parse import quote
from zipfile import ZipFile, ZipInfo, ZIP_DEFLATED

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
import build

BIN = "nest-plan.exe" if os.name == "nt" else "nest-plan"
MANIFEST = "MANIFEST.json"
SOURCES = """
    contact contact/boundary contact/pairs contact/repair
    contact/support contact/support/bounds contact/support/tests curves engine geometry lib
    linear linear/counts linear/patterns main model output panels profile report review saw slicing solver stocksets surface
""".split()
INPUTS = ("01-plasma-frame", "02-tube-bundle", "03-cabinet-panels", "04-inner-corner")
DOCS = ("SPEC.md", "docs/review.md", "docs/examples.md", "plugin/README.md")
PAYLOAD = (
    "Cargo.toml", "Cargo.lock", "LICENSE", "NOTICE", "THIRD_PARTY_NOTICES.txt", "index.html", "cli.cjs",
    "erp_preview.py", "web/bridge.js", "web/worker.js", "web/dxf.js", "web/cutstock.wasm",
    "docs/studio.png", "docs/bars.png", "docs/panels.png",
    "plugin/companion.d.mts", "plugin/companion.mjs", "plugin/panel.d.mts",
    "plugin/panel.mjs", "plugin/runtime.mjs", "plugin/worker.mjs",
    "plugin/demo/index.html", "plugin/demo/demo.mjs", "plugin/demo/fictional.mjs",
    "tests/fixtures/single-sheets.json",
    "samples/tube-mm.csv", "samples/rail-choice.json", "samples/paired-rails.json",
    "samples/panels-mm.csv", "expected/11-no-final-kerf.json",
    *(f"src/{name}.rs" for name in SOURCES),
    *(f"examples/{name}/input.json" for name in INPUTS),
)
ALLOWED = set(PAYLOAD) | set(DOCS) | {"README.md", "examples/tube-review.json", f"bin/{BIN}"}


def spellings(root):
    slash=str(root).replace("\\","/")
    windows=slash.replace("/","\\")
    return {slash,windows,windows.replace("\\","\\\\"),quote(slash,safe="/:"),
            quote(slash),quote(windows),slash.replace(" ","%20")}


def local_roots():
    roots=[Path.home(),ROOT]
    for name in ("CARGO_HOME","CARGO_TARGET_DIR","RUSTUP_HOME"):
        if os.environ.get(name):
            roots.append(Path(os.environ[name]).resolve())
    return roots


def scan(name, data, roots=None):
    normal = data.replace(b"\x00", b"").lower()
    slashes = normal.replace(b"\\", b"/")
    prefixes={s.lower().encode() for p in (local_roots() if roots is None else roots)
              for s in spellings(p)}
    if b"/users/" in slashes or b"/home/" in slashes or any(p in normal for p in prefixes):
        raise ValueError(f"Local build path in {name}. Remap compiler paths before staging.")


def require_binaries(files, expected):
    actual={BIN:sha256(files["bin/"+BIN]).hexdigest(),
            "cutstock.wasm":sha256(files["web/cutstock.wasm"]).hexdigest()}
    if actual!=expected:
        raise ValueError("Native or WebAssembly payload differs from the tested build.")


def validate(names):
    used = {MANIFEST.casefold()}
    for name in names:
        if (name.casefold() in used or any(
                not re.fullmatch(r"[A-Za-z0-9_][-A-Za-z0-9_.]*", part) or part.endswith(".")
                or re.fullmatch(r"(con|prn|aux|nul|com[1-9]|lpt[1-9])(\..*)?", part, re.I)
                for part in name.split("/"))):
            raise ValueError(f"Invalid or duplicate package name {name!r}.")
        used.add(name.casefold())


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def manifest(files):
    return json_bytes({
        "format": 1, "plan_only": True,
        "files": {name: {"bytes": len(data), "sha256": sha256(data).hexdigest()}
                  for name, data in files.items()}})


def archive(files):
    validate(files)
    body = BytesIO()
    with ZipFile(body, "w") as package:
        for name, data in sorted({**files, MANIFEST: manifest(files)}.items()):
            scan(name, data)
            entry = ZipInfo(name)
            entry.create_system = 3
            entry.external_attr = (0o100755 if name.startswith("bin/") else 0o100644) << 16
            package.writestr(entry, data, compress_type=ZIP_DEFLATED, compresslevel=9)
    return body.getvalue()


def verify(data, allowed):
    with ZipFile(BytesIO(data)) as package:
        names = package.namelist()
        if set(names) != allowed | {MANIFEST} or names.count(MANIFEST) != 1:
            raise ValueError("Package members differ from the allowlist.")
        validate(name for name in names if name != MANIFEST)
        if sum(member.file_size for member in package.infolist()) > 64 * 1024**2:
            raise ValueError("Package unexpectedly large.")
        files = {name: package.read(name) for name in allowed}
        if manifest(files) != package.read(MANIFEST):
            raise ValueError("Package inventory, sizes or byte digests changed.")
        for name, payload in files.items():
            scan(name, payload)
        return files


def document(path):
    """Keep only links that work in this smaller archive."""
    def reference(match):
        label, target = match.groups()
        if target.startswith(("https://", "#")):
            return match.group()
        file = (ROOT / path).parent / target.split("#")[0]
        if file.resolve().relative_to(ROOT).as_posix() in ALLOWED:
            return match.group()
        return label + " (development checkout, " + target + ")"

    content = (ROOT / path).read_text(encoding="utf8")
    return re.sub(r"\[([^\]\n]+)\]\(([^)\n]+)\)", reference, content).encode()


def check_embedded(files):
    data = b'const WASM64="' + b64encode(files["web/cutstock.wasm"]) + b'";'
    html = files["index.html"]
    if html.count(b'const WASM64=')!=1 or data not in html:
        raise ValueError("Embedded app engine differs from the WebAssembly payload.")


def collect(native, wasm):
    rust={p.relative_to(ROOT).as_posix() for p in (ROOT/"src").rglob("*.rs")}
    if rust!={p for p in PAYLOAD if p.endswith(".rs")}:
        raise ValueError("Rust modules changed. Review the explicit source inventory before packaging.")
    build.bundle(wasm, check=True)
    files = {name: (ROOT / name).read_bytes() for name in PAYLOAD}
    check_embedded(files)
    files.update({name: document(name) for name in DOCS})
    files["README.md"] = (ROOT / "tools/DISTRIBUTION.md").read_bytes()
    files[f"bin/{BIN}"] = native.read_bytes()
    files["examples/tube-review.json"] = json_bytes({
        "review_version": 1, "request": json.loads(files["examples/02-tube-bundle/input.json"]),
        "settings": {"strategy": "optimize"}})
    if set(files) != ALLOWED:
        raise ValueError("Staged files differ from the inventory.")
    return files


def verify_rail(result, stock, gross, utilization, cost):
    """Check the material and price trade-off shown in the packaged walkthrough."""
    plan, report = result["plan"], result["report"]
    summary = plan["summary"]
    if (result["plan_only"] is not True or plan["status"] != "complete" or plan["unplaced"]
            or [row["stock_id"] for row in plan["layouts"]] != [stock]
            or report["currency"] != "USD" or report["net_cost_micros"] != str(cost * 1_000_000)
            or (summary["gross"], summary["net"], summary["utilization_pct"]) != (gross, 3597, utilization)
            or (summary["trim"], summary["saw_loss"], summary["offcut_measure"]) != (13, 3, gross - 3613)):
        raise ValueError(f"Rail comparison differs from the walkthrough for {stock}.")


def exercise(data):
    """Only execute bytes collected here from this build, never an arbitrary zip."""
    files = verify(data, ALLOWED)
    check_embedded(files)
    with TemporaryDirectory(prefix="staged-", dir=ROOT / "target") as tmp:
        base = Path(tmp)
        for name, body in files.items():
            path = base / name
            path.parent.mkdir(exist_ok=True, parents=True)
            path.write_bytes(body)
        native = base / "bin" / BIN
        if os.name != "nt":
            native.chmod(0o755)

        def decode(command, body=b""):
            out = subprocess.check_output(command, cwd=base, input=body, timeout=120)
            return [json.loads(line) for line in out.splitlines()]

        jobs = [files[f"examples/{name}/input.json"] for name in INPUTS]
        v1 = b"".join(json.dumps(json.loads(row)).encode() + b"\n" for row in jobs)
        plans = decode([native, "--lines"], v1)
        if len(plans) != len(jobs) or any("layouts" not in row for row in plans):
            raise ValueError("Packaged native v1 examples failed.")
        path = "examples/tube-review.json"
        if decode([native, "--validate", path])[0].get("status") != "valid":
            raise ValueError("Packaged native validation failed.")
        result, = decode([native, "--review", path])
        plan = result["plan"]
        if (result["plan_only"] is not True or plan["status"] != "complete"
                or plan["summary"]["stock_used"] != 2 or plan["unplaced"]):
            raise ValueError("Expected a two-bar checked preview.")
        if decode(["node", "cli.cjs", "--review", "-"], files[path]) != [result]:
            raise ValueError("Packaged Node and native reviews differ.")
        for mode, stock, gross, utilization, cost in (
                ("remnant", "B-01", 6000, 59.95, 7),
                ("gross", "B-02", 3800, 94.66, 8),
                ("value", "B-03", 4100, 87.73, 5)):
            job = json.loads(files["samples/rail-choice.json"])
            if mode == "gross":
                job["request"]["policy"]["prefer_remnants"] = False
            elif mode == "value":
                job["settings"]["objective"] = "value"
            body = json_bytes(job)
            choice, = decode([native, "--review", "-"], body)
            verify_rail(choice, stock, gross, utilization, cost)
            if decode(["node", "cli.cjs", "--review", "-"], body) != [choice]:
                raise ValueError(f"Packaged Node and native rail choices differ for {mode}.")
        paired = "samples/paired-rails.json"
        rails, = decode([native, "--review", paired])
        summary = rails["plan"]["summary"]
        if (rails["plan_only"] is not True or rails["gross_optimum_proven"] is not True
                or (summary["placed"], summary["stock_used"], summary["cuts"],
                    summary["offcut_measure"]) != (99, 33, 66, 0)):
            raise ValueError("Paired rails no longer fill all 33 bars.")
        if decode(["node", "cli.cjs", "--review", paired]) != [rails]:
            raise ValueError("Packaged Node and native two-length bar results differ.")
        demo = subprocess.check_output(
            [sys.executable, "-B", "erp_preview.py", "examples/02-tube-bundle", "--native", native],
            cwd=base, timeout=120, text=True)
        if ("6 of 6 placed / 2 stock pieces / 0 unplaced" not in demo
                or "Simulated stock change detected." not in demo):
            raise ValueError("Packaged Python preview or stale withdrawal failed.")
        plugin = """
import {readFileSync as read} from 'node:fs';
import {mountCutstock} from './plugin/panel.mjs';
import {connectCompanion} from './plugin/companion.mjs';
import {example,reference} from './plugin/demo/fictional.mjs';
import {loadCutstock} from './plugin/runtime.mjs';
if (typeof mountCutstock !== 'function' || typeof connectCompanion !== 'function')
  throw new Error('Missing ERP entry point');
const bytes = read('./web/cutstock.wasm');
const {host,verified,calls} = example();
const panel = connectCompanion({...host,bytes});
try {
  const proposal = await panel.pull(reference);
  const plan = proposal.review.plan;
  if (calls.length !== 2 || !plan.plan_only || plan.status !== 'complete' ||
      plan.summary.placed !== 5 || plan.summary.stock_used !== 1 ||
      plan.layouts[0].stock_id !== 'Bar-1' || !panel.current())
    throw new Error('Packaged work order did not produce the expected read-only plan');
  verified.release.operations[0].state = 'on_hold';
  if (panel.current() !== null) throw new Error('Packaged preview survived a hold');
} finally {
  panel.close();
}
const engine = loadCutstock(bytes);
for (const row of read(0, 'utf8').trim().split('\\n')) console.log(engine.planText(row));
console.log(engine.reviewText(read('./examples/tube-review.json', 'utf8')));
"""
        if decode(["node", "--input-type=module", "-e", plugin], v1) != plans + [result]:
            raise ValueError("Packaged plugin engine and native answers differ.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--native", type=Path, default=ROOT / "target/release" / BIN)
    parser.add_argument("--wasm", type=Path, default=ROOT / "target/wasm32-unknown-unknown/release/cutstock.wasm")
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--expected-native")
    parser.add_argument("--expected-wasm")
    args = parser.parse_args()
    if args.output.exists() or args.output.suffix != ".zip":
        parser.error("Use a new .zip path. Existing candidates are retained.")
    files = collect(args.native, args.wasm)
    if args.expected_native is not None or args.expected_wasm is not None:
        require_binaries(files, {BIN: args.expected_native, "cutstock.wasm": args.expected_wasm})
    data = archive(files)
    if archive(dict(reversed(list(files.items())))) != data or verify(data, ALLOWED) != files:
        raise ValueError("Package differs from input or depends on enumeration order.")
    exercise(data)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("xb") as output:
        output.write(data)
    if args.output.read_bytes() != data:
        raise ValueError("Written package differs from the exercised archive.")
    print(json.dumps({"file": args.output.name, "files": len(files), "sha256": sha256(data).hexdigest(),
                      "bytes": len(data), "smoke": "passed", "published": False}))


if __name__ == "__main__":
    main()
