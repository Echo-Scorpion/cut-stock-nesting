"""Single-core warm comparisons. No publishing and no operational inputs.

Every measured attempt includes adaptation, solve and the same independent
admission. Rust is called by a persistent JSON pipe, PackingSolver by its
in-process Python binding. See README for clocks, limits and exclusions.
"""
import argparse
from collections import Counter
from hashlib import sha256
from importlib.metadata import version
import json
import math
import os
from pathlib import Path
import platform
import subprocess
from time import perf_counter_ns, process_time_ns

import psutil
import shapely

from admission import admit, local_boards, t, Rejected
from cases import controls, generate
from protocol import BUDGET, CANDIDATES, FORMAT, MAX_CALLS, NATIVE, entrants, schedule, provenance

def request(job, settings, mode):
    policy = dict(job["policy"])
    if mode in ("quick","multi"):
        policy["search"] = mode
    data = dict(review_version=1,request=dict(job,policy=policy),
                settings=dict(settings,strategy="optimize" if mode=="optimized" else "reference"))
    return data


def wire(data):
    return (json.dumps(data,separators=(",",":"))+"\n").encode()


def encode(job, settings, mode):
    return wire(request(job,settings,mode))


class Native:
    def __init__(self, filename):
        self.process = subprocess.Popen([filename,"--review-lines"],stdin=subprocess.PIPE,stdout=subprocess.PIPE)
        self.stats = psutil.Process(self.process.pid)
        if hasattr(self.stats,"cpu_affinity"):
            allowed = psutil.Process().cpu_affinity()
            self.stats.cpu_affinity(allowed)
            if self.stats.cpu_affinity()!=allowed:
                self.close()
                raise RuntimeError("Native and harness CPU affinity differ.")

    def cpu(self):
        times = self.stats.cpu_times()
        return round((times.user+times.system)*1e9)

    def run(self, candidate, job, settings):
        submitted = request(job,settings,candidate)
        self.process.stdin.write(wire(submitted))
        self.process.stdin.flush()
        result = json.loads(self.process.stdout.readline())
        if "error" in result:
            raise RuntimeError(result["error"])
        return local_boards(job,result,submitted), result["gross_optimum_proven"]

    def close(self):
        self.process.stdin.close()
        self.process.wait(timeout=15)
        if self.process.returncode!=0:
            raise RuntimeError("Native planner failed.")


def measure(candidate, native, job, settings, repeats, window_ms):
    foreign = candidate.startswith("packing")
    if foreign:
        from packing import solve
    clamp = t(settings.get("clamp_end",0))
    attempts,layouts = [],[]
    total_wall = solver_wall = 0
    value = invalid = None
    proof = False
    batch_start = perf_counter_ns()
    start_cpu = process_time_ns() + (0 if foreign else native.cpu())
    while len(attempts)<repeats or (len(attempts)<MAX_CALLS and total_wall<window_ms*1_000_000):
        board = middle = checked = None
        start = perf_counter_ns()
        try:
            if foreign:
                pad = 2 if candidate=="packing-guard" else 0
                queue = {"packing-fast":4,"packing-wide":2048}.get(candidate,128)
                board = solve(job,clamp,pad=pad,queue=queue,seconds=BUDGET)
            else:
                board,proof = native.run(candidate,job,settings)
            middle = perf_counter_ns()
            checked = admit(job,board,clamp,incomplete=True)
            end = perf_counter_ns()
        except (Rejected, ValueError, RuntimeError, ArithmeticError, IndexError) as error:
            end = perf_counter_ns()
            invalid = str(error).splitlines()[0][:180] if str(error) else type(error).__name__
        # Every attempt has its own clock and layout reference. Deduplicate
        # repeated answers outside the wall clock, even for rejected samples.
        reference = None
        if board is not None:
            if board not in layouts:
                layouts.append(board)
            reference = layouts.index(board)
        elapsed = end-start
        transfer = (middle if middle is not None else end)-start
        attempts.append([elapsed,transfer,reference])
        total_wall += elapsed
        solver_wall += transfer
        if invalid is not None:
            break
        if elapsed>BUDGET*1_000_000_000:
            invalid = "time budget exceeded"
            break
        if value is not None and value!=checked:
            invalid = "unstable result within timing sample"
            break
        value = checked
    total_cpu = process_time_ns() + (0 if foreign else native.cpu())-start_cpu
    batch = perf_counter_ns()-batch_start
    return dict(solver=candidate,calls=len(attempts),wall_ns=total_wall,cpu_ns=total_cpu,batch_ns=batch,
                solve_transfer_ns=solver_wall,rejected=invalid,score=value if invalid is None else None,
                proven=proof if invalid is None else False,attempts=attempts,layouts=layouts)


def validate_env(pool):
    if not __debug__:
        raise ValueError("Use an interpreter with assertions enabled.")
    process = psutil.Process()
    pinned = False
    if hasattr(process,"cpu_affinity"):
        allowed=process.cpu_affinity()
        process.cpu_affinity([allowed[-1]])
        pinned=len(process.cpu_affinity())==1
    for name in ("OMP_NUM_THREADS","MKL_NUM_THREADS","OPENBLAS_NUM_THREADS","RAYON_NUM_THREADS"):
        os.environ[name]="1"
    packages = {}
    if any(c.startswith("packing") for c in pool):
        import packing
        import packingsolver._packingsolver as backend
        if Path(backend.__file__).resolve().parent != (packing.ROOT/"target/competitors/packing/packingsolver").resolve():
            raise ValueError("Install the pinned wheel at target/competitors/packing.")
        packages["packing"]=version("packingsolver")
        if packages["packing"]!="0.1.1521":
            raise ValueError("Use the fixed 0.1.1521 comparator.")
    try:
        toolchain = subprocess.check_output(["rustc","--version"],text=True,timeout=15).strip()
    except (OSError,subprocess.SubprocessError):
        toolchain = "unknown"
    return dict(os=platform.system(),release=platform.release(),architecture=platform.machine(),
                processor=platform.processor(),local_toolchain=toolchain,
                ram_bytes=psutil.virtual_memory().total,available_bytes=psutil.virtual_memory().available,
                logical_cpus=psutil.cpu_count(),physical_cpus=psutil.cpu_count(logical=False),
                pinned=pinned,python=platform.python_version(),packages=packages,shapely=shapely.__version__,
                psutil=psutil.__version__,
                cpu_granularity_warning="Use aggregate CPU. Short Windows samples may be zero.")


def run():
    p = argparse.ArgumentParser()
    p.add_argument("--native",type=Path,default=NATIVE)
    p.add_argument("--output",required=True,type=Path)
    p.add_argument("--rounds",type=int,default=3)
    p.add_argument("--repeats",type=int,default=1)
    p.add_argument("--window-ms",type=float,default=0)
    p.add_argument("--seed",type=int,choices=[1701,28013])
    p.add_argument("--policy", choices=["supplied", "gross"], default="supplied",
                   help="Keep the supplied policy or turn off remnant preference for every entrant.")
    p.add_argument("--only",nargs="+")
    p.add_argument("--solvers",nargs="+",choices=CANDIDATES,default=CANDIDATES[:-1])
    args = p.parse_args()
    if (min(args.rounds,args.repeats)<1 or args.repeats>MAX_CALLS or
        not math.isfinite(args.window_ms) or args.window_ms<0 or "optimized" not in args.solvers):
        p.error("Include optimized and use positive rounds, 1–5000 repeats and a finite nonnegative window.")
    cases = list(generate(args.seed) if args.seed else controls())
    if args.policy == "gross":
        for _, job, _ in cases:
            job["policy"]["prefer_remnants"] = False
    if args.only:
        cases = [(n,j,s) for n,j,s in cases if n in args.only or j["process"] in args.only]
    if not cases:
        p.error("Requested cases not found.")
    pool=list(dict.fromkeys(args.solvers))
    info=validate_env(pool)
    if not args.native.is_file():
        p.error("Build nest-plan in release mode.")
    args.output.parent.mkdir(parents=True,exist_ok=True)
    native = Native(str(args.native.resolve()))
    try:
        with args.output.open("x",encoding="utf-8") as out:
            def log(row):
                print(json.dumps(row,separators=(",",":"),allow_nan=False),file=out,flush=True)
            log(dict(type="environment", format=FORMAT, **info, **provenance(args.native,pool),
                     suite=sha256(json.dumps(cases,sort_keys=True).encode()).hexdigest(),
                     cases=len(cases),rounds=args.rounds,repeats=args.repeats,window_ms=args.window_ms,
                     policy=args.policy, seed=args.seed, source="generated" if args.seed else "controls",
                     budget_s=BUDGET, pool=pool))
            warmed=set()
            failure = Counter()
            for pos,(name,job,settings) in enumerate(cases):
                group=job["process"]
                eligible=entrants(pool,group)
                if group not in warmed:
                    for c in eligible:
                        log(dict(type="warmup",case=name,mode=group,**measure(c,native,job,settings,1,0)))
                    warmed.add(group)
                for r in range(args.rounds):
                    for c in schedule(eligible,pos,r):
                        sample=measure(c,native,job,settings,args.repeats,args.window_ms)
                        log(dict(type="sample",case=name,mode=group,unit=job["unit"],round=r,
                                 load_pct=psutil.cpu_percent(),**sample))
                        if sample["rejected"] is not None:
                            failure[(c,sample["rejected"])]+=1
                if pos%25==0 or not args.seed:
                    print(f"{pos+1}/{len(cases)} {name}",flush=True)
            log(dict(type="end",completed=len(cases)))
            print(f"Measured {len(cases)} jobs. Excluded samples",failure.most_common(12))
    finally:
        native.close()


if __name__=="__main__":
    run()
