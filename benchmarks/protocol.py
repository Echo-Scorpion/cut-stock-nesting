"""The same frozen schedule and time limits for recording and replay."""
from hashlib import sha256
from pathlib import Path
import os


ROOT = Path(__file__).resolve().parents[1]
NATIVE = ROOT/"target/release"/("nest-plan.exe" if os.name=="nt" else "nest-plan")
LEGACY_ADAPTERS = ("benchmarks/admission.py","benchmarks/cases.py","benchmarks/packing.py",
            "benchmarks/protocol.py","benchmarks/analyze.py","benchmarks/bounds.py",
            "tests/qualify.py","tests/trials.py","tests/panel_oracle.py","tests/inspect_layout.py")
ADAPTERS = LEGACY_ADAPTERS + ("benchmarks/profile_proof.py",)
FORMAT = 4
CANDIDATES = ["optimized","multi","quick","packing","packing-fast","packing-guard","packing-wide"]
BUDGET = 1.0
MAX_CALLS = 5000


def entrants(pool, mode):
    return [name for name in pool if name!="packing-guard" or mode not in ("linear","panel")]


def schedule(pool, position, round_no):
    # Reverse an entire order within a pair. Rotate again for the next pair.
    start = (position + round_no//2) % len(pool)
    sequence = pool[start:] + pool[:start]
    return sequence if round_no%2==0 else sequence[::-1]


def file_hash(path):
    return sha256(path.read_bytes()).hexdigest()


def provenance(native, pool):
    result = dict(binary=file_hash(Path(native)),runner=file_hash(ROOT/"benchmarks/run.py"),
                  adapters={path:file_hash(ROOT/path) for path in ADAPTERS})
    if any(c.startswith("packing") for c in pool):
        # Match the binary loaded by the bridge. Never inspect a path from a log.
        package = ROOT/"target/competitors/packing/packingsolver"
        binary, = [p for p in package.glob("_packingsolver.*") if p.suffix in (".pyd",".so")]
        result["packing_binary"] = file_hash(binary)
    return result
