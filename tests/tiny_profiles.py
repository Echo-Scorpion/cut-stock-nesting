"""Enumerate integer translations on two very small plates.

No Minkowski, contact or area-bound code is shared with the planner. Compare
every claimed lower bound to the optimum of direct translated polygons.
"""
from functools import lru_cache
from random import Random
from itertools import product
import sys

from shapely.geometry import Polygon

from inspect_layout import inspect, ticks
from qualify import batch


def fixtures(n=120):
    rng = Random(331027)
    for k in range(n):
        stock = [
            dict(id=f"S{i}", kind="remnant" if i else "full", state="available", material="M",
                 thickness=1, length=rng.randint(5,10)/1000, width=rng.randint(4,9)/1000)
            for i in range(2)]
        parts = []
        for i in range(2 + int(k%2==0)):
            w, h = rng.randint(2,6), rng.randint(2,6)
            raw = rng.choice([
                [(0,0),(w,0),(w,h),(0,h)],
                [(0,0),(w,0),(0,h)],
                [(0,0),(w,0),(w,1),(1,1),(1,h),(0,h)],
                [(0,0),(w,0),(w-1,h),(0,h)]])
            vertices = [[x/1000,y/1000] for x,y in raw]
            if rng.choice([True,False]):
                vertices.reverse()
            parts.append(dict(id=f"L{i}", part="Test", order=f"W{i%2}", revision="A", material="M",
                              thickness=1, qty=2 if i==0 and k%5==1 else 1,
                              outline=vertices, angles=rng.choice([[0],[90],[0,180],[0,90,180,270]])))
        yield dict(version=1, job_id="SMALL", demand_revision="D", stock_revision="S",
                   process=("laser","waterjet","plasma")[k%3], unit="mm",
                   policy=dict(edge=0, kerf=rng.choice([.001,.002]), web=0,
                               prefer_remnants=(k%5==3), search="multi"),
                   stock=stock, parts=parts)


def orientations(p):
    for a in p["angles"]:
        vertices = [complex(ticks(x),ticks(y))*1j**(a//90) for x,y in p["outline"]]
        ox = min(z.real for z in vertices)
        oy = min(z.imag for z in vertices)
        yield tuple((int(z.real-ox),int(z.imag-oy)) for z in vertices)


def exact(job):
    gap = ticks(job["policy"]["kerf"])
    pieces = [i for i,p in enumerate(job["parts"]) for _ in range(p["qty"])]
    dims = [(ticks(s["length"]),ticks(s["width"])) for s in job["stock"]]

    @lru_cache(None)
    def positions(i, sheet):
        w,h = dims[sheet]
        layouts = []
        for shape in orientations(job["parts"][i]):
            xmax = w - max(x for x,y in shape)
            ymax = h - max(y for x,y in shape)
            for dx,dy in product(range(xmax+1),range(ymax+1)):
                layouts.append(Polygon([(x+dx,y+dy) for x,y in shape]))
        return layouts

    @lru_cache(None)
    def fits(group, sheet):
        groups = sorted([positions(i,sheet) for i in group], key=len)
        def place(j, used):
            if j==len(groups):
                return True
            for p in groups[j]:
                if all(p.distance(q)+1e-10>=gap for q in used) and place(j+1,used+[p]):
                    return True
            return False
        return place(0,[])

    def score(ids):
        return sum(dims[i][0]*dims[i][1] for i in set(ids))
    for ids in sorted(product(range(len(dims)),repeat=len(pieces)),key=score):
        if all(fits(tuple(p for p,i in zip(pieces,ids) if i==s),s) for s in set(ids)):
            return score(ids)
    return None


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    tasks = list(fixtures())
    answers = batch([sys.argv[1],"--review-lines"],[dict(review_version=1,request=j) for j in tasks])
    proved = possible = missed = higher = 0
    for job, answer in zip(tasks,answers,strict=True):
        plan = answer["plan"]
        inspect(job,plan)
        s = plan["summary"]
        optimum = exact(job)
        placed = s["placed"]==s["requested"]
        gross = round(s["gross"]*1_000_000)
        if answer["gross_optimum_proven"]:
            assert placed and gross==optimum, (optimum,job,answer)
            proved += 1
        if placed:
            assert optimum is not None and gross>=optimum
        possible += optimum is not None
        missed += optimum is not None and not placed
        higher += placed and gross>optimum and not job["policy"]["prefer_remnants"]
    print(len(tasks),"full translation searches,", possible,"possible,", proved,"certified,",
          missed,"missed completions,",higher,"higher gross with preference off.")
    assert not missed and not higher, "Feasible miniature job or minimum gross layout missed."
