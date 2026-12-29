"""Replay the single-sheet CLI experiment without rerunning either solver.

Late solutions are retained for inspection. They cannot set an on-time
reference. Neither a rejected rival nor a partial plan is a speed win.
"""
from collections import Counter
from statistics import median
from pathlib import Path
import argparse
import json

from admission import Rejected, admit, require, t
from analyze import timing, unique_fields
from bounds import independently_minimal
from cases import controls
from protocol import BUDGET, NATIVE
from strip import BINARY, boards as strip_boards, fingerprints


def schedule(names, seeds):
    require(isinstance(seeds,list) and seeds and
            all(type(s) is int and 0 < s < 2**64 for s in seeds) and
            len(set(seeds)) == len(seeds), "invalid seed list")
    for i, name in enumerate(names):
        for r, seed in enumerate(seeds):
            order = ["optimized", "sparrow"]
            for caller in (order if (i+r)%2 == 0 else order[::-1]):
                yield name, r, seed, caller


def exact(a, b):
    return json.dumps(a,sort_keys=True,allow_nan=False) == json.dumps(b,sort_keys=True,allow_nan=False)


def checked_sample(row, job, seconds, guard):
    local = row["solver"] == "optimized"
    require(row["type"] == "sample" and (local or row["solver"] == "sparrow") and
            row["mode"] == job["process"] and row["unit"] == job["unit"], "sample identity")
    require(exact(row["calls"],1) and exact(row["guard_ticks"],0 if local else guard) and
            exact(row["internal_budget_s"],None if local else seconds), "wrong solver settings")
    require(type(row["proven"]) is bool and (local or not row["proven"]), "invalid proof flag")
    require(type(row["accepted_in_time"]) is bool and type(row["wall_ns"]) is int and
            type(row["cpu_ns"]) is int and row["wall_ns"] > 0 and
            0 <= row["cpu_ns"] <= row["wall_ns"] + 40_000_000, "invalid timing")
    if row["rejected"] is not None:
        require(type(row["rejected"]) is str and row["rejected"].strip() and
                row["score"] is None and not row["accepted_in_time"], "invalid rejection")
        if row["boards"] is not None:
            try:
                admit(job,row["boards"])
            except Rejected:
                pass
            else:
                raise Rejected("rejection discarded an admissible answer")
        return "rejected"
    require(exact(admit(job,row["boards"]),row["score"]), "quality does not replay")
    if not local:
        first = next(i for i,s in enumerate(job["stock"]) if s["state"]=="available")
        require(len(row["boards"])==1 and row["boards"][0]["stock"]==first, "strip identity")
        parts = row["boards"][0]["parts"]
        require(all(min(p[k] for p in parts)==t(job["policy"]["edge"]) for k in (2,3)),
                "unanchored strip")
    require(row["accepted_in_time"] == (row["wall_ns"] <= BUDGET * 1e9), "wrong deadline")
    return "accepted" if row["accepted_in_time"] else "late"


def compare(name, job, groups, info):
    demand = sum(p["qty"] for p in job["parts"])
    accepted, clocks = {}, {}
    result = dict(case=name, process=job["process"], requested=demand,
                  timing="unmatched", quality="unmatched", runs={})
    for caller, pairs in groups.items():
        counts = Counter(status for status,_ in pairs)
        reasons = Counter(r["rejected"] for status,r in pairs if status=="rejected")
        rows = [r for status,r in pairs if status=="accepted"]
        result["runs"][caller] = dict(counts=dict(counts),reasons=dict(reasons),
            accepted_placements=[r["score"]["placed"] for r in rows],
            late_placements=[r["score"]["placed"] for s,r in pairs if s=="late"])
        accepted[caller] = rows
        if (rows and len(rows)==info["rounds"] and
                all(r["score"]["placed"]==demand and len(r["boards"])==1 for r in rows)):
            clocks[caller] = timing(rows,True,info["os"]=="Windows")
            result["runs"][caller]["clocks"] = clocks[caller]
    own = accepted["optimized"]
    other = accepted["sparrow"]
    if not own:
        return result
    score = own[0]["score"]
    require(all(exact(r["score"],score) for r in own),"inconsistent local answer")
    result["minimum"] = (score["placed"]==demand and
                         independently_minimal(job,{},score["gross_ticks"]))
    if not other or any(len(r["boards"])!=1 for r in own):
        return result
    best = min((r["score"] for r in other),key=lambda s:(-s["placed"],s["gross_ticks"]))
    if score["placed"] < best["placed"]:
        result["quality"] = "coverage_loss"
    elif score["placed"] == best["placed"] == demand:
        result["gross_ticks"] = dict(optimized=score["gross_ticks"],sparrow=best["gross_ticks"])
        if score["gross_ticks"] == best["gross_ticks"]:
            result["quality"] = "proven_tie" if result["minimum"] else "unproven_tie"
        else:
            result["quality"] = "less_material" if score["gross_ticks"] < best["gross_ticks"] else "more_material"
    if (len(clocks)==2 and info["rounds"]>=5 and info["pinned"] and
            all(r["child_pinned"] for r in own + other)):
        a,b = clocks["optimized"],clocks["sparrow"]
        result["speedup"] = b["wall_ns"]/a["wall_ns"]
        result["timing"] = ("faster" if a["slow_ns"] < b["fast_ns"] else
                            "slower" if b["slow_ns"] < a["fast_ns"] else "overlap")
        if min(a["cpu_ns"],b["cpu_ns"]) == 0 or info["os"]!="Windows":
            result["cpu"] = "unresolved"
        else:
            result["cpu"] = ("lower" if a["cpu_high_ns"] < b["cpu_low_ns"] else
                             "higher" if b["cpu_high_ns"] < a["cpu_low_ns"] else "overlap")
            result["cpu_ratio_lower_bound"] = b["cpu_low_ns"]/a["cpu_high_ns"]
    return result


def audit(source, native=NATIVE, sparrow=BINARY):
    def decode(line):
        row = json.loads(line,object_pairs_hook=unique_fields,parse_constant=nonfinite)
        require(type(row) is dict, "expected evidence object")
        return row

    def nonfinite(_):
        raise Rejected("nonfinite number")

    def take():
        value = next(stream,None)
        require(value is not None,"truncated evidence")
        return value

    stream = (decode(line) for line in source)
    info = take()
    require(info["type"]=="environment" and info["cold"] is True and
            exact(info["cold_format"],1) and type(info["pinned"]) is bool and
            info["os"] in ("Windows","Darwin","Linux","FreeBSD") and
            type(info["seconds"]) is int and info["seconds"] in (0,1) and
            type(info["guard_ticks"]) is int and info["guard_ticks"] in (0,2) and
            exact(info["budget_s"],BUDGET), "incorrect cold protocol")
    pool = [(n,j) for n,j,_ in controls() if j["process"] in ("laser","plasma","waterjet")]
    selected = [(n,j) for n,j in pool if n in info["case_names"]]
    jobs = dict(selected)
    require(jobs and info["case_names"]==list(jobs) and exact(info["cases"],len(jobs)) and
            exact(info["rounds"],len(info["seeds"])), "incorrect controls or rounds")
    for field,expected in fingerprints(native,sparrow,selected).items():
        require(info[field]==expected,"different " + field)
    groups = {name:{"optimized":[],"sparrow":[]} for name in jobs}
    load = []
    for n,r,seed,caller in schedule(list(jobs),info["seeds"]):
        row = take()
        require(exact([row["case"],row["round"],row["seed"],row["solver"]],[n,r,seed,caller]),
                "missing, reordered or duplicate sample")
        require(type(row["child_pinned"]) is bool and type(row["load_pct"]) in (float,int) and
                0 <= row["load_pct"] <= 100, "invalid CPU metadata")
        load.append(row["load_pct"])
        status = checked_sample(row,jobs[n],info["seconds"],info["guard_ticks"])
        if caller=="sparrow" and row["boards"] is not None:
            raw = dict(layout=dict(placed_items=row["strip_items"]))
            restored = strip_boards(jobs[n],raw)
            saved = [{k:b[k] for k in ("stock","parts","cuts")} for b in row["boards"]]
            require(exact(restored,saved),"strip transformations do not replay")
        else:
            require(row["strip_items"] is None,"unexpected transformation list")
        groups[n][caller].append((status,row))
    require(exact(take(),dict(type="end",completed=len(jobs))) and next(stream,None) is None,
            "broken evidence footer")
    primary = (len(selected)==len(pool) and info["seeds"]==[1,2,3,4,5] and
               info["seconds"]==1 and info["guard_ticks"]==0)
    return dict(environment=info,all_profile_controls=len(selected)==len(pool),
                primary_schedule=primary,median_host_load=median(load),
                results=[compare(n,j,groups[n],info) for n,j in selected])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("evidence",type=Path)
    p.add_argument("--native",type=Path,default=NATIVE)
    p.add_argument("--sparrow",type=Path,default=BINARY)
    p.add_argument("--output",type=Path,required=True)
    args = p.parse_args()
    with args.evidence.open(encoding="utf-8") as source:
        result = audit(source,args.native,args.sparrow)
    with args.output.open("x",encoding="utf-8") as dest:
        json.dump(result,dest,indent=2,allow_nan=False)
        dest.write("\n")
    print("Primary schedule" if result["primary_schedule"] else "Diagnostic schedule",
          "• median load",result["median_host_load"])
    for r in result["results"]:
        print(r["case"],r["quality"],r["timing"],r["runs"]["sparrow"]["counts"])


if __name__=="__main__":
    main()
