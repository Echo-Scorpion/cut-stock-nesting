"""Cross-check tiny panels by trying actual cuts at every integer tick.

This uses neither the solver's flexible dimensions nor the domain oracle.
For each possible parent, enumerate all partitions including a waste side.
Kerf-only waste can be zero wide. A part itself must have positive width.
"""
from functools import lru_cache
from math import inf
from random import Random
import sys

from inspect_layout import inspect, ticks, box
from qualify import batch


def scenarios(count=96):
    rng = Random(96268)

    def span(a, b):
        return rng.randint(a, b) / 1000

    for k in range(count):
        parts = [
            dict(id=f"L{i}", order=f"O{i % 2}", part=f"P{i}", revision="A",
                 material="M", thickness=1, qty=1, angles=rng.choice([[0],[90],[0,90]]),
                 length=span(1,7), width=span(1,6))
            for i in range(2 + k % 3)
        ]
        if k % 3 == 0:
            parts[0]["qty"] = 2
        stock = [
            dict(id=f"S{i}", kind="remnant" if i else "full",
                 state="held" if i and k % 7 == 0 else "available",
                 material="M", thickness=1, length=span(6,13), width=span(5,11))
            for i in range(2)
        ]
        job = dict(version=1, job_id="TINY", process="panel", unit="mm",
                   demand_revision="D1", stock_revision="S1", stock=stock,
                   parts=parts, policy=dict(search="multi", prefer_remnants=k % 2 == 0,
                   kerf=span(1,3), edge=span(0,1), web=0))
        settings = dict(max_stages=rng.randint(1,4), stock_rules=[
            dict(stock_id=s["id"], allowed_lines=[p["id"] for p in parts if rng.random() < .88])
            for s in stock])
        yield dict(review_version=1, request=job, settings=settings)


def submasks(mask):
    sub = mask
    while True:
        yield sub
        if not sub:
            break
        sub = (sub-1) & mask


def check(task, answer):
    job = task["request"]
    settings = task["settings"]
    cap = settings.get("max_stages",32)
    rules = {r["stock_id"]:set(r["allowed_lines"]) for r in settings["stock_rules"]}
    copies = [part for part in job["parts"] for _ in range(part["qty"])]
    full = (1 << len(copies))-1
    edge = ticks(job["policy"]["edge"])
    kerf = ticks(job["policy"]["kerf"])
    shapes = []
    for p in copies:
        dims = ticks(p["length"]), ticks(p["width"])
        shapes.append({dims if a == 0 else dims[::-1] for a in p["angles"]})
    areas = [sum(ticks(p["length"])*ticks(p["width"]) for i,p in enumerate(copies) if mask >> i & 1)
             for mask in range(1 + full)]

    @lru_cache(None)
    def cuts(w,h,mask,previous,budget):
        if not mask:
            return 0
        if w*h < areas[mask]:
            return inf
        if mask.bit_count()==1 and (w,h) in shapes[mask.bit_length()-1]:
            return 0
        best = inf
        for axis, side in enumerate([w,h]):
            left = budget-int(previous!=axis)
            if left < 0:
                continue
            for split in range(1,side-kerf+1):
                a = (split,h) if axis==0 else (w,split)
                b = (side-split-kerf,h) if axis==0 else (w,side-split-kerf)
                for va in submasks(mask):
                    vb = mask ^ va
                    if a[0]*a[1] < areas[va] or b[0]*b[1] < areas[vb]:
                        continue
                    cost = 1+cuts(*a,va,axis,left)
                    if cost < best:
                        best = min(best,cost+cuts(*b,vb,axis,left))
        return best

    results = [(0,0,0,0,0)]
    for s in job["stock"]:
        if s["state"] != "available":
            continue
        allowed = sum(1 << i for i,p in enumerate(copies) if p["id"] in rules[s["id"]])
        w, h = ticks(s["length"]), ticks(s["width"])
        new = []
        for placed, fresh, area, opened, n in results:
            for chosen in submasks((full ^ placed) & allowed):
                if not chosen:
                    continue
                cost = cuts(w-2*edge,h-2*edge,chosen,-1,cap)
                if cost < inf:
                    new.append((placed|chosen, fresh+int(s["kind"]=="full"),
                                area+w*h, opened+1, n+cost))
        results += new
    pref = int(job["policy"]["prefer_remnants"])
    expected = min((-m.bit_count(),-areas[m],pref*f,a,b,c) for m,f,a,b,c in results)
    plan = answer["plan"]
    inspect(job,plan)
    for board, report in zip(plan["layouts"], answer["report"]["stock"], strict=True):
        assert all(p["line"] in rules[board["stock_id"]] for p in board["placements"])
        branches = {}
        height = 0
        for i, step in enumerate(board["cuts"]):
            rect = box(step["before"])
            prev, depth = branches.pop(rect) if i else (None,0)
            axis = step["axis"]
            depth += int(prev != axis)
            height = max(height,depth)
            x,y,w,h = rect
            v = ticks(step["at"])
            children = ([(x,y,v-x,h),(v+kerf,y,x+w-v-kerf,h)] if axis=="x"
                        else [(x,y,w,v-y),(x,v+kerf,w,y+h-v-kerf)])
            branches.update((child,(axis,depth)) for child in children if min(child[2:])>0)
        assert report["stages"] == height <= cap
    s = plan["summary"]
    actual = (-s["placed"],-round(1e6*s["net"]),pref*s["full_used"],
              round(1e6*s["gross"]),s["stock_used"],s["cuts"])
    assert actual == expected, (expected,actual,task,answer)
    if answer["gross_optimum_proven"]:
        assert s["placed"]==len(copies)
        assert actual[3]==min(a for m,f,a,b,c in results if m==full)


if __name__ == "__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    tasks = list(scenarios())
    tasks += [dict(task,settings=dict(stock_rules=task["settings"]["stock_rules"])) for task in tasks]
    answers = batch([sys.argv[1],"--review-lines"],tasks)
    for case, response in zip(tasks,answers,strict=True):
        check(case,response)
    print(f"{len(tasks)} restricted and unrestricted jobs agreed with exhaustive integer cuts.")
