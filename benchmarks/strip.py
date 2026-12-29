"""Cold CLI check for one homogeneous profile sheet via Sparrow v0.3.0.

A strip solver cannot assign a mixture of stock sizes. No strip is
silently cropped, split, mirrored or stretched. We translate the whole
answer and restore original contours at authorized tick-grid positions.
A finish outside the shared deadline stays available as quality evidence.
"""
import argparse
import json
import math
import os
import psutil
from hashlib import sha256
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
from time import perf_counter_ns, process_time_ns

from admission import Rejected, admit, local_boards, require, rotated, t
from cases import ROOT, controls
from protocol import ADAPTERS, BUDGET, NATIVE, file_hash
from run import encode, validate_env

BINARY = ROOT / "target/competitors/sparrow/target/release" / (
    "sparrow.exe" if os.name == "nt" else "sparrow"
)


def fingerprints(native, sparrow, pool):
    sources = (*ADAPTERS,"benchmarks/run.py","benchmarks/strip.py","benchmarks/cold.py")
    return dict(binary=file_hash(native), sparrow=file_hash(sparrow),
                adapters={path:file_hash(ROOT/path) for path in sources},
                suite=sha256(json.dumps(pool, sort_keys=True).encode()).hexdigest())


def instance(job, guard=0):
    stock = [s for s in job["stock"] if s["state"] == "available"]
    require(stock and job["process"] in ("laser", "plasma", "waterjet"), "profile stock required")
    require(len({(s["width"], s["length"], s["material"], s["thickness"], s["kind"])
                 for s in stock}) == 1, "mixed stock unsupported by the strip model")
    rule = job["policy"]
    gap = t(rule["kerf"]) + t(rule["web"]) + guard
    height = t(stock[0]["width"]) - 2 * t(rule["edge"])
    items = []
    for idx, part in enumerate(job["parts"]):
        points = [[t(x), t(y)] for x, y in part["outline"]]
        if points[-1] != points[0]:
            points.append(points[0])
        # Holes may not be filled. They are counted from original inputs on admission.
        items.append(dict(id=idx, demand=part["qty"],
                          shape=dict(type="simple_polygon", data=points),
                          orientation=dict(rotation=dict(mode="discrete", angles=part["angles"]))))
    # jagua-rs 1.0.0 both inflates the item and deflates the container by
    # gap/2 at each edge. Preserve the requested usable height after both
    # offsets. Recheck the resulting physical sheet against the original.
    return dict(name="control", strip_height=height + 2*gap, min_item_separation=gap, items=items)


def boards(job, solution):
    placements = []
    for item in solution["layout"]["placed_items"]:
        line = item["item_id"]
        require(type(line) is int and 0 <= line < len(job["parts"]), "unknown strip item")
        p = job["parts"][line]
        transform = item["transformation"]
        require(transform.get("reflected", False) is False, "reflection unsupported")
        angle = transform["rotation"]
        require(type(angle) in (int,float) and math.isfinite(angle),"invalid rotation")
        a = round(angle) % 360
        require(abs(angle - round(angle)) < 0.0001 and a in p["angles"], "unauthorized turn")
        dx, dy = transform["translation"]
        require(all(type(v) in (int,float) and math.isfinite(v) for v in (dx,dy)), "invalid translation")
        outer = rotated(p, a)[0]
        placements.append((line, a, dx + min(x for x, _ in outer), dy + min(y for _, y in outer)))
    require(placements, "empty strip")
    e = t(job["policy"]["edge"])
    left, bottom = min(p[2] for p in placements), min(p[3] for p in placements)
    restored = [(i, a, e + round(x - left), e + round(y - bottom)) for i, a, x, y in placements]
    idx = next(i for i, s in enumerate(job["stock"]) if s["state"] == "available")
    return [dict(stock=idx, parts=restored, cuts=[])]


def child_cpu(proc):
    if os.name == "nt":
        import ctypes
        from ctypes import wintypes
        # Windows retains the terminated child's CPU counters until the
        # Popen object releases its process handle. Units are 100 ns.
        values = [ctypes.c_uint64() for _ in range(4)]
        if not ctypes.windll.kernel32.GetProcessTimes(
                wintypes.HANDLE(int(proc._handle)), *(ctypes.byref(x) for x in values)):
            raise OSError("could not read child CPU")
        return (values[2].value + values[3].value) * 100
    import resource
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    return round((usage.ru_utime + usage.ru_stime) * 1e9)


def same_core(pid):
    try:
        parent,child = psutil.Process().cpu_affinity(),psutil.Process(pid).cpu_affinity()
    except (AttributeError,psutil.Error,ValueError,OSError,NotImplementedError):
        # Short-lived children may have exited before their mask can be read.
        return False
    return len(parent)==1 and parent==child


def measure(job, seed, seconds, guard, binary=None, native=NATIVE):
    with TemporaryDirectory(dir=ROOT / "target", prefix="strip-") as temp:
        folder = Path(temp)
        child_before = 0 if os.name == "nt" else child_cpu(None)
        start, cpu = perf_counter_ns(), process_time_ns()
        if binary is not None:
            (folder/"input.json").write_text(json.dumps(instance(job, guard)), encoding="utf-8")
            args = [str(binary.resolve()), "-i", "input.json", "-t", str(seconds),
                    "-s", str(seed), "--workers", "1"]
            data = None
        else:
            args = [str(native.resolve()), "--review"]
            data = encode(job, {}, "optimized")
        rejected, score, result, proof = None, None, None, False
        source = None
        with subprocess.Popen(args, cwd=temp, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.PIPE) as proc:
            pinned = same_core(proc.pid)
            try:
                out, _ = proc.communicate(data, timeout=seconds+20)
                require(proc.returncode == 0, f"CLI exited {proc.returncode}")
                if binary is not None:
                    response = json.loads((folder/"output/final_control.json").read_bytes())
                    result = boards(job, response["solution"])
                    source = response["solution"]["layout"]["placed_items"]
                else:
                    answer = json.loads(out)
                    result = local_boards(job, answer, json.loads(data))
                    proof = answer["gross_optimum_proven"]
                score = admit(job, result)
            except subprocess.TimeoutExpired:
                proc.kill()
                proc.communicate()
                rejected = "CLI timeout"
            except Rejected as err:
                rejected = str(err).strip()[:120] or "inadmissible answer"
            except OSError:
                rejected = "missing or unreadable CLI output"
            except (KeyError, ValueError, IndexError, TypeError, ArithmeticError, AttributeError):
                rejected = "malformed CLI output"
            end = perf_counter_ns()
            total_cpu = process_time_ns() - cpu + child_cpu(proc) - child_before
        return dict(solver="sparrow" if binary else "optimized", calls=1, seed=seed,
                    internal_budget_s=seconds if binary else None, guard_ticks=guard if binary else 0,
                    wall_ns=end-start, cpu_ns=total_cpu, score=score, proven=proof,
                    accepted_in_time=score is not None and end-start <= BUDGET*1e9,
                    rejected=rejected, boards=result, strip_items=source,
                    child_pinned=pinned, load_pct=psutil.cpu_percent())


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--sparrow", type=Path, default=BINARY)
    p.add_argument("--native", type=Path, default=NATIVE)
    p.add_argument("--output", type=Path, required=True)
    p.add_argument("--seeds", type=int, nargs="+", default=[1, 2, 3, 4, 5])
    p.add_argument("--seconds", type=int, default=1, choices=[0, 1])
    p.add_argument("--guard", type=int, default=0, choices=[0, 2])
    p.add_argument("--only", nargs="+")
    args = p.parse_args()
    pool = [(n, j) for n, j, _ in controls()
            if j["process"] not in ("linear", "panel") and (not args.only or n in args.only)]
    if not pool or not args.sparrow.is_file() or not args.native.is_file():
        p.error("Build both pinned CLIs and specify applicable controls.")
    if len(set(args.seeds)) != len(args.seeds) or any(s <= 0 or s >= 2**64 for s in args.seeds):
        p.error("Each seed must be a different positive 64-bit integer.")
    names = [n for n, _ in pool]
    if args.only and sorted(args.only) != sorted(names):
        p.error("Select distinct profile controls by name.")
    args.output.parent.mkdir(parents=True, exist_ok=True)
    with args.output.open("x", encoding="utf-8") as dest:
        def log(row):
            print(json.dumps(row, separators=(",", ":"), allow_nan=False), file=dest, flush=True)
        log(dict(type="environment", **validate_env([]), cold=True, cold_format=1,
                 **fingerprints(args.native,args.sparrow,pool), case_names=names,
                 seeds=args.seeds, seconds=args.seconds, guard_ticks=args.guard,
                 cases=len(pool), budget_s=BUDGET, rounds=len(args.seeds)))
        for pos, (name, job) in enumerate(pool):
            for r, seed in enumerate(args.seeds):
                engines = [None, args.sparrow]
                if (r+pos) % 2:
                    engines.reverse()
                for engine in engines:
                    data = measure(job, seed, args.seconds, args.guard, engine, args.native)
                    log(dict(type="sample", case=name, mode=job["process"], unit=job["unit"],
                             round=r, **data))
                    print(name, data["solver"], round(data["wall_ns"]/1e6, 2), "ms",
                          data["rejected"] or data["score"], flush=True)
                    # Preserve the complete paired record even when a local CLI fails.
        log(dict(type="end", completed=len(pool)))


if __name__ == "__main__":
    main()
