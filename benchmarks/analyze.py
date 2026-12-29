"""Audit warm-run evidence and calculate per-job comparisons.

Never infer a time or yield from a rejected attempt. Win/lose counts are
case-by-case. A partial board may establish coverage but never a waste win.
Totals use matched complete jobs only. Mixed units are never summed.
"""
from collections import Counter, defaultdict
from fractions import Fraction
from hashlib import sha256
from pathlib import Path
from statistics import median
import argparse
import json
import math

from admission import admit, t, require, Rejected
from cases import controls, generate
from bounds import gross_lower_bound
from protocol import (ADAPTERS, BUDGET, CANDIDATES, FORMAT, LEGACY_ADAPTERS, MAX_CALLS, NATIVE,
                      entrants, schedule, provenance)

REFERENCE = {"multi", "quick"}
LOCAL = "optimized"


def unique_fields(items):
    result = dict(items)
    require(len(result)==len(items), "duplicate evidence field")
    return result


def finite(value):
    return type(value) in (int,float) and math.isfinite(value)


def valid_hash(value):
    return type(value) is str and len(value)==64 and all(c in "0123456789abcdef" for c in value)


def provenance_status(info, native):
    if info["format"]!=FORMAT:
        return "historical protocol"
    try:
        current = provenance(native, info["pool"])
    except (OSError,ValueError):
        return "build or comparator unavailable"
    changed = [k for k,value in current.items() if info[k]!=value]
    return "historical " + ", ".join(changed) if changed else "current"


def audit_sample(row, job, settings, repeats, window_ms, version=2, pinned=True):
    rejected = row["rejected"]
    require(rejected is None or (type(rejected) is str and rejected.strip()), "invalid rejection")
    require(type(row["proven"]) is bool, "invalid proof flag")
    attempts,layouts = row["attempts"],row["layouts"]
    require(type(attempts) is list and type(layouts) is list, "missing attempt evidence")
    require(all(type(row[k]) is int and row[k]>=0 for k in
                ("calls","wall_ns","cpu_ns","solve_transfer_ns")), "invalid clock or sample count")
    require(1<=row["calls"]==len(attempts)<=MAX_CALLS,"wrong number of recorded attempts")
    if version>=3 or "batch_ns" in row:
        batch = row.get("batch_ns")
        require(type(batch) is int and batch>=row["wall_ns"], "invalid enclosing timing window")
        # One 64 Hz clock quantum per process. CPU includes IPC accounting
        # outside the individual wall timers. On a pinned core it cannot
        # exceed the enclosing window apart from quantization.
        allowance = 15_625_000 * (1 if row["solver"].startswith("packing") else 2)
        require(not pinned or row["cpu_ns"]<=batch+allowance,"impossible single-core CPU time")
    wall = transfer = 0
    referenced = set()
    for index,attempt in enumerate(attempts):
        require(type(attempt) is list and len(attempt)==3, "malformed timing entry")
        duration,solve,ref = attempt
        require(type(duration) is int and type(solve) is int and 0<=solve<=duration and duration>0,
                "invalid attempt duration")
        require(index<repeats or wall<window_ms*1_000_000, "extra attempts after timing window")
        wall += duration
        transfer += solve
        if rejected is None or index+1<len(attempts):
            require(duration<=BUDGET*1_000_000_000,"overtime")
            require(ref is not None,"missing admitted layout")
        if ref is not None:
            require(type(ref) is int and 0<=ref<len(layouts),"bad layout reference")
            referenced.add(ref)
    require(len(referenced)==len(layouts),"unreferenced layout evidence")
    require(wall==row["wall_ns"] and transfer==row["solve_transfer_ns"], "incorrect clock sum")
    def replay(board):
        # Recovering an earlier call in a rejected batch requires the same
        # physical evidence as scoring the call in a successful batch.
        require(type(board) is list and all(type(b) is dict for b in board), "invalid layout set")
        if row["solver"] in REFERENCE or row["solver"]==LOCAL:
            require(all(type(b.get("drops")) is list for b in board),"missing native offcut evidence")
        return admit(job,board,t(settings.get("clamp_end",0)),incomplete=True)

    # Rebuild this field from replay only. Never accept externally reported
    # results for an otherwise rejected sample.
    row["on_time"] = []
    if rejected is not None:
        require(row["score"] is None and row["proven"] is False, "scored rejection")
        checked = {}
        for i,(duration,_,ref) in enumerate(attempts):
            if ref is None or duration>BUDGET*1_000_000_000:
                continue
            if ref not in checked:
                try:
                    checked[ref] = replay(layouts[ref])
                except (Rejected,ValueError,IndexError,TypeError,KeyError,ArithmeticError):
                    # A malformed final answer explains a rejection. All
                    # previous attempts must still agree with the fixed job.
                    require(i+1==len(attempts),"earlier attempt failed replay")
                    continue
            row["on_time"].append(dict(solver=row["solver"],score=checked[ref],wall_ns=duration))
        return
    require(len(attempts)>=repeats and (wall>=window_ms*1_000_000 or len(attempts)==MAX_CALLS),
            "incomplete timing window")
    for board in layouts:
        score = replay(board)
        require(json.dumps(score,sort_keys=True)==json.dumps(row["score"],sort_keys=True),
                "recorded result disagrees with physical replay")


def audit(path, *, compact=False):
    with Path(path).open(encoding="utf-8") as stream:
        rows = (json.loads(line,object_pairs_hook=unique_fields) for line in stream)
        return audit_rows(rows,compact)


def audit_rows(rows, compact):
    info = next(rows,None)
    require(type(info) is dict and info.get("type")=="environment" and
            type(info.get("format")) is int and info["format"] in (2,3,FORMAT)
            and not info.get("cold"), "expected complete warm evidence with individual timings")
    pool,rounds = info["pool"],info["rounds"]
    require(type(pool) is list and LOCAL in pool and set(pool)<=set(CANDIDATES) and
            len(pool)==len(set(pool)), "bad solver list")
    require(all(valid_hash(info.get(k)) for k in ("runner","binary")), "invalid build provenance")
    if info["format"]>=3:
        adapters = info.get("adapters")
        expected = ADAPTERS if info["format"]>=4 else LEGACY_ADAPTERS
        require(type(adapters) is dict and set(adapters)==set(expected) and
                all(valid_hash(v) for v in adapters.values()),"incomplete adapter provenance")
        require(all(type(info.get(k)) is str and info[k].strip() for k in ("python","psutil","shapely")),
                "missing dependency versions")
        if any(c.startswith("packing") for c in pool):
            require(valid_hash(info.get("packing_binary")) and
                    info.get("packages",{}).get("packing")=="0.1.1521","wrong comparator build")
    require(type(rounds) is int and rounds>=1 and
            type(info["repeats"]) is int and 1<=info["repeats"]<=MAX_CALLS and
            finite(info["window_ms"]) and info["window_ms"]>=0, "invalid timing protocol")
    require(finite(info["budget_s"]) and info["budget_s"]==BUDGET, "wrong budget")
    require(info["policy"] in ("gross","supplied") and info["seed"] in (None,1701,28013)
            and info["source"]==("controls" if info["seed"] is None else "generated"), "unknown suite")
    require(type(info["pinned"]) is bool and info["os"] in ("Windows","Linux","Darwin"),"unknown timing host")
    source = generate(info["seed"]) if info["seed"] else controls()
    catalog = {n:(i,j,s) for i,(n,j,s) in enumerate(source)}
    require(type(info["cases"]) is int and 1<=info["cases"]<=len(catalog),"invalid case count")
    cases = {}
    samples = defaultdict(lambda:defaultdict(list))
    rejections = Counter()
    warmed = set()
    previous = -1
    for pos in range(info["cases"]):
        # Filtered runs are still ordered subsequences of the frozen jobs.
        first = next(rows,None)
        require(type(first) is dict and type(first.get("case")) is str
                and first["case"] in catalog, "missing or unknown case")
        name = first["case"]
        index,job,settings = catalog[name]
        require(index>previous,"repeated or reordered case")
        previous = index
        if info["policy"]=="gross":
            job["policy"]["prefer_remnants"] = False
        cases[name] = job,settings
        mode = job["process"]
        candidates = entrants(pool,mode)
        warm_quality = {}
        for r in range(0 if mode in warmed else -1,rounds):
            warm = r==-1
            for solver in candidates if warm else schedule(candidates,pos,r):
                row = first if first is not None else next(rows,None)
                first = None
                require(type(row) is dict and row.get("type")==("warmup" if warm else "sample")
                        and row.get("case")==name and row.get("solver")==solver and row.get("mode")==mode,
                        "missing observation or wrong schedule, case or solver")
                if warm:
                    audit_sample(row,job,settings,1,0,info["format"],info["pinned"])
                    # Do not time the warmup, but never hide superior material
                    # evidence simply because it arrived in the first call.
                    warm_quality[solver] = ([row["score"]] if row["rejected"] is None
                                            else [a["score"] for a in row["on_time"]])
                    continue
                require(type(row["round"]) is int and row["round"]==r and row["unit"]==job["unit"] and
                        finite(row["load_pct"]) and 0<=row["load_pct"]<=100, "wrong round, units or load")
                audit_sample(row,job,settings,info["repeats"],info["window_ms"],info["format"],info["pinned"])
                if row["rejected"] is not None:
                    rejections[(solver,row["rejected"])] += 1
                row["warm_quality"] = warm_quality.pop(solver,[])
                if compact:
                    # Retain timing extrema only after checking every individual
                    # call and replaying the layouts it referred to.
                    attempts = row.pop("attempts")
                    row["duration_range"] = min(a[0] for a in attempts),max(a[0] for a in attempts)
                    del row["layouts"]
                samples[name][solver].append(row)
        warmed.add(mode)
    end = next(rows,None)
    require(type(end) is dict and end.get("type")=="end" and type(end.get("completed")) is int
            and end["completed"]==len(cases), "missing or invalid end of evidence")
    missing = object()
    require(next(rows,missing) is missing,"extra observation")
    digest = sha256(json.dumps([(n,j,s) for n,(j,s) in cases.items()],sort_keys=True).encode()).hexdigest()
    require(info["suite"]==digest,"input suite differs from logged suite")
    return info,cases,samples,rejections


def timing(rows, is_native, windows):
    wall = [r["wall_ns"] / r["calls"] for r in rows]
    individual = []
    for row,mean in zip(rows,wall):
        if "attempts" in row:
            individual.extend(d for d,_,_ in row["attempts"])
        else:
            individual.extend(row.get("duration_range",(mean,)))
    # Non-Windows child clocks can also be quantized (Linux scheduler
    # ticks). Keep a conservative diagnostic range and withhold sign-off.
    quantization = (2 if is_native else 1) * (15_625_000 if windows else 20_000_000)
    calls = sum(r["calls"] for r in rows)
    cpu = sum(r["cpu_ns"] for r in rows)
    error = quantization * len(rows)
    return dict(wall_ns=median(wall), fast_ns=min(individual), slow_ns=max(individual),
                min_round_mean_ns=min(wall), max_round_mean_ns=max(wall), calls=calls,
                cpu_ns=cpu/calls, cpu_low_ns=max(0,cpu-error)/calls, cpu_high_ns=(cpu+error)/calls,
                wall_samples=len(wall))


def case_result(name, job, settings, groups, windows, compare_reference, *, bounds=None):
    own = groups[LOCAL]
    own_valid = [r for r in own if r["rejected"] is None]
    valid = {k:[r for r in v if r["rejected"] is None] for k,v in groups.items()
             if k != LOCAL and (compare_reference or k not in REFERENCE)}
    recovered = {k:[a for r in runs if r["rejected"] is not None for a in r.get("on_time",[])]
                 for k,runs in groups.items()}
    warm = {k:[dict(solver=k,score=s) for r in runs for s in r.get("warm_quality",[])]
            for k,runs in groups.items()}
    all_valid = [r for k,runs in valid.items() for r in [*runs,*recovered[k],*warm[k]]]
    modes = job["parts"]
    grade = {(p["material"],p.get("section"),
              None if p.get("thickness") is None else t(p["thickness"])) for p in modes}
    require(len(grade)==1, "split mixed grades before measuring raw material")
    material,section,thickness=next(iter(grade))
    if thickness is not None:
        # JSON spellings such as 3 and 3.0 must identify one physical grade.
        thickness=thickness//1000 if thickness%1000==0 else thickness/1000
    group = json.dumps([job["unit"],material,section,thickness], separators=(",",":"))
    out = dict(case=name, process=job["process"], material=group,
               requested=sum(p["qty"] for p in modes),
               inconclusive_timing={},
               valid_from_rejected_samples={k:len(rows) for k,rows in recovered.items() if rows},
               warmup_quality={k:rows[0]["score"] for k,rows in warm.items() if rows},
               reference_placed={s:max([r["score"]["placed"] for r in rr if r["rejected"] is None]+
                                       [r["score"]["placed"] for r in recovered[s]+warm[s]],default=None)
                                 for s,rr in groups.items() if s in REFERENCE},
               valid_counts={k:len(rr) for k,rr in valid.items()},
               rival_placed=max((r["score"]["placed"] for r in all_valid), default=None),
               placed=None, yield_result="unmatched", speed="unmatched")
    if not own_valid:
        out["yield_result"] = "no_accepted_local_answer"
        return out
    b = own_valid[0]["score"]
    require(all(r["score"] == b for r in own_valid+warm[LOCAL]+recovered[LOCAL]), "nondeterministic local result")
    out["placed"] = b["placed"]
    out["gross"] = b["gross"]
    lower=0
    if out["placed"]==out["requested"]:
        if bounds is None:
            bounds={}
        witness=json.dumps([job,settings,b["gross_ticks"]],sort_keys=True,separators=(",",":"))
        if witness not in bounds:
            bounds[witness]=gross_lower_bound(job,settings,b["gross_ticks"])
        # Each witness must also cover every tick of net material. For
        # profiles the doubled area may be odd, while sheet area is whole.
        lower=max(bounds[witness],(b["net_twice_ticks"]+1)//2)
        require(lower<=b["gross_ticks"],"gross bound excludes the accepted local layout")
    out["gross_lower_bound_ticks"]=lower or None
    out["independent_minimum"] = lower>0 and lower==b["gross_ticks"]
    out["engine_minimum"] = all(r["proven"] for r in own_valid)
    if out["rival_placed"] is not None and out["placed"] < out["rival_placed"]:
        out["yield_result"] = "coverage_loss"
        return out
    complete = [r for r in all_valid if r["score"]["placed"]==out["requested"]]
    if out["placed"] != out["requested"] or not complete:
        return out
    rival = min(complete, key=lambda r:r["score"]["gross_ticks"])
    a = rival["score"]
    require(a["net_twice_ticks"] == b["net_twice_ticks"], "net demand mismatch")
    if b["gross_ticks"] == a["gross_ticks"]:
        outcome = "optimal_tie" if out["independent_minimum"] else "unproven_tie"
    else:
        outcome = "less_material" if b["gross_ticks"] < a["gross_ticks"] else "material_loss"
    out.update(yield_result=outcome, yield_rival=rival["solver"], rival_gross=a["gross"],
               rival_unused=a["unused"], unused=b["unused"], net=b["net"],
               gross_ticks=b["gross_ticks"], rival_gross_ticks=a["gross_ticks"],
               unused_twice_ticks=b["unused_twice_ticks"], rival_unused_twice_ticks=a["unused_twice_ticks"],
               unused_fraction=b["unused_twice_ticks"]/(2*b["gross_ticks"]),
               rival_unused_fraction=a["unused_twice_ticks"]/(2*a["gross_ticks"]))
    comparable = {}
    for candidate,runs in {LOCAL:own_valid,**valid}.items():
        matched = [r for r in runs if r["score"]["placed"]==b["placed"]]
        intermittent = [r["wall_ns"] for r in recovered[candidate] if r["score"]["placed"]==b["placed"]]
        if not matched and not intermittent:
            if any(r["score"]["placed"]==b["placed"] for r in warm[candidate]):
                out["inconclusive_timing"][candidate] = dict(warmup_only=True)
            continue
        clocks = timing(matched,candidate in REFERENCE or candidate==LOCAL,windows) if matched else {}
        if len(matched)!=len(own) or intermittent:
            if intermittent:
                clocks.update(recovered_calls=len(intermittent),best_recovered_ns=min(intermittent))
            out["inconclusive_timing"][candidate] = clocks
        elif candidate!=LOCAL:
            comparable[candidate] = clocks
    if len(own_valid) < len(own) or not comparable:
        return out
    local = timing(own,True,windows)
    name, fastest = min(comparable.items(),key=lambda x:x[1]["wall_ns"])
    cpu_name, efficient = min(comparable.items(),key=lambda x:x[1]["cpu_ns"])
    out.update(local=local, fastest=fastest, efficient=efficient, fastest_name=name, efficient_name=cpu_name,
               speedup=fastest["wall_ns"]/local["wall_ns"],
               cpu_floor_ns=min(s["cpu_low_ns"] for s in comparable.values()),
               time_floor_ns=min(s["fast_ns"] for s in comparable.values()))
    if len(own) < 5:
        out["speed"] = "insufficient_rounds"
    elif local["fast_ns"] > min(s["slow_ns"] for s in comparable.values()):
        # A disjoint stable loss stands even when a different contender is intermittent.
        out["speed"] = "slower"
    elif out["inconclusive_timing"]:
        out["speed"] = "intermittent"
    elif local["slow_ns"] < min(s["fast_ns"] for s in comparable.values()):
        out["speed"] = "faster"
    else:
        out["speed"] = "overlap"
    return out

def ratio(a,b):
    return a / b if b else None


def summarize(rows):
    full = [r for r in rows if "net" in r]
    clocked = [r for r in rows if "local" in r]
    def times(side,key):
        return sum(r[side][key] for r in clocked)
    totals = defaultdict(Counter)
    for row in full:
        totals[row["material"]].update({k:row[k] for k in ("net","unused","rival_unused","gross","rival_gross",
                                                           "unused_twice_ticks","rival_unused_twice_ticks")})
    for t0 in totals.values():
        base = t0["rival_unused_twice_ticks"]
        t0["reduction"] = ratio(base-t0["unused_twice_ticks"],base)
    local = sum(Fraction(r["unused_twice_ticks"],2*r["gross_ticks"]) for r in full)
    other = sum(Fraction(r["rival_unused_twice_ticks"],2*r["rival_gross_ticks"]) for r in full)
    fraction_change = (other-local)/other if other else None
    one_grade = len(totals)==1
    reduction = fraction_change
    if one_grade:
        raw = next(iter(totals.values()))
        baseline = raw["rival_unused_twice_ticks"]
        reduction = Fraction(baseline-raw["unused_twice_ticks"],baseline) if baseline else None
    # How much could even an ideal planner save on these same complete
    # matches? Keep the operational score and threshold entirely separate.
    unavoidable=[]
    for r in full:
        gross=r["gross_lower_bound_ticks"]
        net=2*r["gross_ticks"]-r["unused_twice_ticks"]
        require(0<=net<=2*gross<=2*r["rival_gross_ticks"],"gross bound contradicts a witness")
        unavoidable.append((2*gross-net,gross))
    if one_grade:
        floor=sum(w for w,_ in unavoidable)
        ceiling=Fraction(baseline-floor,baseline) if baseline else None
    else:
        floor=sum(Fraction(w,2*g) for w,g in unavoidable)
        ceiling=(other-floor)/other if other else None
    uncertain = [r["case"] for r in rows if r["inconclusive_timing"]]
    load = [r["local"]["wall_ns"] for r in clocked]
    slow = [r for r in clocked if r["speed"] == "slower"]
    lost = [r for r in rows if r["yield_result"] in ("material_loss","coverage_loss","no_accepted_local_answer")]
    regressions = [r["case"] for r in rows if r["reference_placed"].get("multi") is not None
                   and (r["placed"] is None or r["placed"]<r["reference_placed"]["multi"])]
    result = dict(cases=len(rows), complete_local=sum(r["placed"]==r["requested"] for r in rows),
                  matched_material=len(full), matched_time=len(clocked), by_grade=dict(totals),
                  mean_unused_fraction=ratio(float(local),len(full)), rival_mean_unused_fraction=ratio(float(other),len(full)),
                  material_basis="raw_unused" if one_grade else "mean_unused_fraction",
                  relative_reduction=float(reduction) if reduction is not None else None,
                  fraction_reduction=float(fraction_change) if fraction_change is not None else None,
                  reduction_ceiling=float(ceiling) if ceiling is not None else None,
                  rival_at_minimum=sum(r["gross_lower_bound_ticks"]==r["rival_gross_ticks"] for r in full),
                  material_target_impossible_on_matched=bool(full) and (ceiling is None or ceiling<Fraction(1,5)),
                  inconclusive_timing=uncertain, zero_rival_waste=sum(r["rival_unused_twice_ticks"]==0 for r in full),
                  speedup=ratio(times("fastest","wall_ns"),times("local","wall_ns")),
                  speedup_floor=ratio(sum(r["time_floor_ns"] for r in clocked), times("local","slow_ns")),
                  cpu_efficiency=ratio(times("efficient","cpu_ns"),times("local","cpu_ns")),
                  cpu_efficiency_floor=ratio(sum(r["cpu_floor_ns"] for r in clocked),times("local","cpu_high_ns")),
                  median_local_wall_ms=median(load)/1e6 if load else None,
                  multi_regressions=regressions,
                  yield_results=dict(Counter(r["yield_result"] for r in rows)),
                  speed_results=dict(Counter(r["speed"] for r in rows)),
                  yield_losses=[r["case"] for r in lost], speed_losses=[r["case"] for r in slow])
    stable = bool(full) and not uncertain and len(clocked)==len(full) and all(
        r["local"]["wall_samples"]>=5 for r in clocked)
    result["thresholds_on_matched_cases"] = dict(
        speed=stable and (result["speedup_floor"] or 0)>=2 and all(r["speed"]=="faster" for r in full),
        cpu=stable and (result["cpu_efficiency_floor"] or 0)>=2 and times("local","cpu_ns")>0,
        material=reduction is not None and reduction>=Fraction(1,5) and not lost and
                 all(r["yield_result"] in ("less_material","optimal_tie") for r in full))
    result["all_matched_gates"] = not regressions and all(result["thresholds_on_matched_cases"].values())
    return result


def analyze(file, compare_reference=True, native=NATIVE):
    info,cases,samples,rejected = audit(file,compact=True)
    status = provenance_status(info,native)
    # Both views use the same audited physical jobs and local witnesses.
    bounds={}
    def compare(include):
        results = [case_result(name,j,s,samples[name],info["os"]=="Windows",include,bounds=bounds)
                   for name,(j,s) in cases.items()]
        by_process = {m:summarize([r for r in results if r["process"]==m])
                      for m in sorted({r["process"] for r in results})}
        for report in by_process.values():
            report["current_suite_gates"] = (not omissions and report["all_matched_gates"]
                and report["matched_material"]==report["matched_time"]==report["cases"])
        return dict(include_reference=include,by_process=by_process,cases=results)
    loads = [r["load_pct"] for group in samples.values() for runs in group.values() for r in runs]
    omissions = []
    if status!="current":
        omissions.append("Build provenance is " + status)
    if set(info["pool"])!=set(CANDIDATES):
        omissions.append("Some warm configurations were omitted")
    if info["cases"]!=(300 if info["seed"] else 8):
        omissions.append("Filtered jobs")
    if info["policy"]!="supplied":
        omissions.append("Alternative remnant policy")
    if info["rounds"]<5:
        omissions.append("Fewer than five timing rounds")
    if not info["pinned"]:
        omissions.append("Single-core affinity unverified")
    if info["os"]!="Windows":
        omissions.append("Child CPU clock precision unverified")
    if rejected:
        omissions.append("Unscored observations")
    # No warm run alone covers offline rendering, cold CLI comparisons,
    # absent competitors or the operator trial.
    return dict(info=info, provenance=status, median_host_load=median(loads), limitations=omissions,
                rejected=[dict(solver=k,reason=reason,count=n) for (k,reason),n in rejected.items()],
                **compare(compare_reference),
                **{"external_only" if compare_reference else "inclusive":compare(not compare_reference)})


def main():
    p=argparse.ArgumentParser()
    p.add_argument("evidence",type=Path)
    p.add_argument("--include-reference",action="store_true",help="Retained for compatibility. Both comparisons are always shown.")
    p.add_argument("--output",type=Path)
    p.add_argument("--native",type=Path,default=NATIVE,help="Binary to compare with recorded fingerprints")
    args=p.parse_args()
    if not __debug__:
        p.error("assertions are required")
    result=analyze(args.evidence,native=args.native)
    if args.output:
        with args.output.open("x",encoding="utf8") as f:
            json.dump(result,f,indent=2,sort_keys=True,allow_nan=False)
            f.write("\n")
    for label,view in [("inclusive",result),("external_only",result["external_only"])]:
        for mode,report in view["by_process"].items():
            print(label,mode,json.dumps({k:v for k,v in report.items() if k!="by_grade"},sort_keys=True))
    print("Limitations",result["limitations"])
    print("Median host load",result["median_host_load"])
    print("Rejected attempts",sum(r["count"] for r in result["rejected"]))


if __name__=="__main__":
    main()
