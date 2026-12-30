"""Run locked Cutstock checks locally. The generated record reports scope, not market readiness."""
import argparse
from datetime import datetime, timezone
from hashlib import sha256
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
from time import monotonic

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0,str(ROOT))
from tools.release import ALLOWED, BIN, require_binaries, spellings, verify
SUFFIX = ".exe" if os.name == "nt" else ""
SOURCES = ("Cargo.toml","Cargo.lock","LICENSE","NOTICE","src/**/*.rs","tests/*.rs","tests/*.py","tests/*.cjs",
           "tests/fixtures/single-sheets.json",
           "tests/*.test.mjs","tools/*.py","tools/DISTRIBUTION.md","web/*.js","web/*.html","web/*.css",
           "plugin/demo/*.mjs","plugin/demo/index.html",
           "plugin/*.mjs","plugin/*.mts","plugin/README.md","build.py","verify.py","cli.cjs",
           "erp_preview.py","examples/*/input.json","expected/*.json","samples/tube-mm.csv",
           "samples/panels-mm.csv","samples/bracket-in.dxf","samples/rail-choice.json",
           "samples/paired-rails.json",
           "benchmarks/*.py","THIRD_PARTY_NOTICES.txt",
           "docs/review.md","docs/examples.md","docs/studio.png","docs/bars.png","docs/panels.png",
           "SPEC.md","index.html","web/cutstock.wasm")


def fingerprint(*, study_controls=False, rehearse=False, host=False):
    """Only include optional adapter and study sources when running their checks."""
    files = {f.relative_to(ROOT).as_posix(): f
             for pattern in SOURCES for f in sorted(ROOT.glob(pattern))
             if f.is_file() and f.name != "study.cjs"}
    optional = []
    if study_controls or rehearse:
        optional.extend(("pilot/test_study.py", "pilot/study.py"))
    if rehearse:
        optional.extend(("pilot/session.html", "pilot/session.js", "tests/study.cjs"))
    if host:
        optional.extend(("tests/host-fixture.mjs", "tests/host-types.mjs"))
    for name in optional:
        if not (ROOT / name).is_file():
            raise ValueError(f"Missing optional verification source {name}.")
        files[name] = ROOT / name
    return {name: sha256(path.read_bytes()).hexdigest() for name, path in sorted(files.items())}


def now():
    return datetime.now(timezone.utc).isoformat(timespec="seconds")


class Recorder:
    def __init__(self, folder, redactions):
        folder.mkdir(parents=True, exist_ok=False)
        self.folder = folder
        self.redactions = sorted(redactions.items(), key=lambda pair: -len(str(pair[0])))
        self.data = dict(start=now(), status="running", steps=[], published=False,
                         competitive_claim=False, operator_study=False)
        self.save()

    def save(self):
        tmp = self.folder/"record.tmp"
        tmp.write_text(json.dumps(self.data, indent=2, allow_nan=False)+"\n", encoding="utf8")
        tmp.replace(self.folder/"record.json")

    def redact(self, s):
        for path,alias in self.redactions:
            for prefix in sorted(spellings(path),key=len,reverse=True):
                s=re.sub(re.escape(prefix),lambda _:alias,s,flags=re.IGNORECASE)
        return s

    def run(self, name, command, env=None):
        args=list(map(str,command))
        step=dict(name=name, start=now(), command=[self.redact(c) for c in args])
        self.data["steps"].append(step)
        self.save()
        print(name, flush=True)
        start=monotonic()
        try:
            result=subprocess.run(args, cwd=ROOT, env=env, stdin=subprocess.DEVNULL,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            code=result.returncode
            output=result.stdout.decode("utf-8","replace")
        except OSError as problem:
            code=-1
            output=str(problem)
        cleaned=self.redact(output).encode("utf-8")
        (self.folder/(name+".log")).write_bytes(cleaned)
        step.update(exit=code, seconds=round(monotonic()-start,3), log_sha256=sha256(cleaned).hexdigest())
        if code:
            self.data.update(status="failed", end=now())
        self.save()
        if code:
            raise RuntimeError(f"{name} failed with exit {code}. See {name}.log in the record folder.")


def binary_digests(native, wasm):
    return {p.name:sha256(p.read_bytes()).hexdigest() for p in (native,wasm)}


def check_staged(data, native, wasm, expected, allowed=ALLOWED):
    require_binaries(verify(data,allowed),expected)
    if binary_digests(native,wasm)!=expected:
        raise ValueError("Compiler outputs changed during verification.")


def run(args, record):
    target=args.target_dir.resolve()
    native=target/"release"/("nest-plan"+SUFFIX)
    wasm=target/"wasm32-unknown-unknown/release/cutstock.wasm"
    out=record.folder
    env=dict(os.environ, CARGO_NET_OFFLINE="true", CARGO_BUILD_JOBS="1", RUST_TEST_THREADS="1",
             CARGO_TARGET_DIR=str(target), PYTHONDONTWRITEBYTECODE="1", PYTHONOPTIMIZE="",
             PYTHONUTF8="1", CARGO_TERM_COLOR="never")
    env.pop("CARGO_ENCODED_RUSTFLAGS",None)
    env.pop("RUSTFLAGS",None)
    release_env=dict(env,CARGO_ENCODED_RUSTFLAGS=f"--remap-path-prefix={Path.home()}=/build/deps")
    py=[sys.executable,"-B"]

    def cmd(name,*command):
        record.run(name,command,env)

    scope = dict(study_controls=args.study_controls or args.rehearse,
                 rehearse=args.rehearse, host=args.fixture_root is not None)
    record.data.update(
        platform=f"{platform.system()} {platform.release()} {platform.machine()}",
        requested=dict(browser=args.browser, rehearsal=scope["rehearse"],
                       study_controls=scope["study_controls"], erp_fixture=scope["host"]))
    record.data["inputs"] = fingerprint(**scope)
    record.save()
    for tool in ("rustc","cargo","node"):
        cmd(tool,tool,"--version")
    cmd("environment",*py,"-c","import platform,shapely,psutil; print(platform.python_version(),shapely.__version__,psutil.__version__)")
    cmd("fmt","cargo","fmt","--all","--","--check")
    cmd("tests","cargo","test","--frozen")
    cmd("clippy","cargo","clippy","--all-targets","--frozen","--","-D","warnings")
    record.run("native",["cargo","build","--release","--frozen","--bin","nest-plan"],release_env)
    record.run("wasm",["cargo","build","--release","--frozen","--lib","--target","wasm32-unknown-unknown"],release_env)
    record.data["binaries"]=expected=binary_digests(native,wasm)
    cmd("bundle",*py,"build.py","--wasm",wasm,"--check")
    cmd("notices",*py,"tools/notices.py")
    cmd("python",*py,"-m","unittest","discover","-s","tests","-v")
    cmd("node-tests","node","--test","--test-concurrency=1","tests/browser-engine.cjs","tests/worker.test.cjs",
        "tests/review-state.cjs","tests/companion.test.mjs")
    cmd("golden-wasm",*py,"verify.py","--run","node","cli.cjs")
    cmd("golden-native",*py,"verify.py","--run",native)
    cmd("layouts",*py,"tests/inspect_layout.py")
    for name in ("contact_cases","tiny_profiles","linear_oracle","tiny_panels","measured_stock"):
        cmd(name,*py,f"tests/{name}.py",native)
    cmd("contact-wasm",*py,"tests/contact_cases.py")
    for seed in ("1701","28013"):
        cmd("panels-"+seed,*py,"tests/panel_oracle.py",seed,native)
    cmd("trials",*py,"tests/trials.py","--rounds","60")
    cmd("qualification",*py,"tests/qualify.py","--native",native,"--output",out/"qualification.json")
    cmd("scorer",*py,"benchmarks/test_evidence.py")
    if scope["study_controls"]:
        cmd("study",*py,"pilot/test_study.py")
    if args.fixture_root:
        cmd("fixture","node","--experimental-vm-modules","tests/host-fixture.mjs",args.fixture_root)
        cmd("types","node","tests/host-types.mjs",args.fixture_root)
    if args.browser:
        cmd("studio","node","tests/studio.cjs")
        cmd("panel","node","tests/plugin-browser.cjs")
        cmd("frames","node","tests/render-time.cjs","30",out/"render.json","--require-target")
    if args.rehearse:
        folder=out/"kit"
        cmd("prepare",*py,"pilot/study.py","prepare",folder,"--native",native)
        cmd("rehearse","node","tests/study.cjs",folder)
        cmd("score",*py,"pilot/study.py","score",folder/"facilitator.json",
            *(folder/"rehearsal"/f"P{i:02}.json" for i in range(1,4)),"--output",out/"rehearsal.json")
    staged=out/"evaluation.zip"
    cmd("package",*py,"tools/release.py","--native",native,"--wasm",wasm,"--output",staged,
        "--expected-native",expected[BIN],"--expected-wasm",expected["cutstock.wasm"])
    package=staged.read_bytes()
    check_staged(package,native,wasm,expected)
    if fingerprint(**scope)!=record.data["inputs"]:
        raise RuntimeError("Verified inputs changed during this run.")
    record.data.update(status="passed",end=now(),archive_sha256=sha256(package).hexdigest())
    record.save()


def main():
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--out",type=Path,required=True,help="New local directory under target/")
    parser.add_argument("--target-dir",type=Path,help="Optional Cargo output under target/ for a cached run")
    parser.add_argument("--fixture-root",type=Path,help="Authorized read-only Companion fixture checkout")
    parser.add_argument("--browser",action="store_true",help="Exercise app and plugin including render p95")
    parser.add_argument("--study-controls",action="store_true",help="Include local study scoring controls")
    parser.add_argument("--rehearse",action="store_true",help="Run local study controls and a 200-decision rehearsal")
    args=parser.parse_args()
    if not __debug__:
        parser.error("Run with assertions enabled.")
    args.target_dir=args.target_dir or args.out/"cargo"
    for path in (args.out,args.target_dir):
        if not path.resolve().is_relative_to(ROOT/"target"):
            parser.error("Use output folders under the project's target directory.")
    if args.fixture_root:
        args.fixture_root=args.fixture_root.resolve()
    paths={ROOT:"{root}",Path.home():"{home}",Path(sys.executable):"{python}"}
    if args.fixture_root:
        paths[args.fixture_root]="{fixture}"
    record=Recorder(args.out.resolve(),paths)
    record.data["cargo_target_preexisting"]=args.target_dir.exists()
    try:
        run(args,record)
    except BaseException as problem:
        record.data.update(status="failed",end=now(),cause=record.redact(str(problem)))
        record.save()
        raise
    print("All requested checks passed. Review scope and hashes in record.json.")


if __name__=="__main__":
    main()
