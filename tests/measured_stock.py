"""Independent full-grid oracle for surveyed profile stock and clamp zones."""
from itertools import product
from random import Random
import sys

from shapely.geometry import Polygon

from inspect_layout import ticks
from qualify import batch
from tiny_profiles import orientations


def scale(points):
    return [[x/1000,y/1000] for x,y in points]


def ring(points):
    return Polygon([(ticks(x),ticks(y)) for x,y in points])


def cases(n=180, seed=42373):
    """Millimetres at tick scale make the entire translation space finite."""
    rng=Random(seed)
    for i in range(n):
        a,b=rng.randint(1,5),rng.randint(1,5)
        shape=rng.choice([
            [(0,0),(a,0),(a,b),(0,b)],[(0,0),(a,0),(0,b)],
            [(0,0),(a+1,0),(a+1,1),(1,1),(1,b+1),(0,b+1)]])
        w,h=rng.randint(7,13),rng.randint(7,13)
        x,y=rng.randint(2,w-2),rng.randint(2,h-2)
        edge=rng.choice([0,0,1,1,2])
        boundary=[
            [(0,0),(w,0),(x,h)],
            [(0,0),(w,y),(w,h),(0,h-y)],
            [(0,y),(x,0),(w,y),(x,h)],
            [(0,0),(w,0),(w,h),(x,h),(x,y),(0,y)],
            [(0,0),(w,0),(w,h),(x,y),(0,h)],
            [(0,0),(w,0),(w,h),(0,h)]][i%6]
        if i%5:
            boundary.reverse()
        k=rng.randrange(len(boundary))
        boundary=boundary[k:]+boundary[:k]
        zones=[]
        if i%3!=1:
            zones=[scale([(x-1,y-1),(x+1,y-1),(x+1,y+1),(x-1,y+1)])]
        # Exercise all three processes on each shape.
        job=dict(version=1, job_id=f"MEASURE-{i}", demand_revision="D", stock_revision="S",
                 process=("laser","waterjet","plasma")[(i//6)%3], unit="mm",
                 policy=dict(edge=edge/1000,kerf=.001,web=rng.choice([0,.001]),
                             prefer_remnants=False,search="multi"),
                 stock=[dict(id="R",material="A",thickness=1,length=w/1000,width=h/1000,
                             kind="remnant",state="available")],
                 parts=[dict(id="P",part="Bracket",order="W",qty=rng.choice([1,1,2]),revision="A",
                             material="A",thickness=1,angles=rng.choice([[0],[90],[0,90],[0,90,180,270]]),
                             outline=scale(shape))])
        yield dict(review_version=1,request=job,settings=dict(stock_rules=[
            dict(stock_id="R",boundary=scale(boundary),keepouts=zones)]))


def exact(packet,answer):
    job=packet["request"]
    rule=packet["settings"]["stock_rules"][0]
    material=ring(rule["boundary"])
    zones=list(map(ring,rule["keepouts"]))
    policy=job["policy"]
    edge=ticks(policy["edge"])
    gap=ticks(policy["kerf"])+ticks(policy["web"])
    row=job["parts"][0]
    stock=job["stock"][0]
    w,h=ticks(stock["length"]),ticks(stock["width"])
    legal={}
    for angle,shape in zip(row["angles"],orientations(row),strict=True):
        xs=w-max(x for x,y in shape)+1
        ys=h-max(y for x,y in shape)+1
        for x,y in product(range(xs),range(ys)):
            p=Polygon([(a+x,b+y) for a,b in shape])
            if (material.covers(p) and material.boundary.distance(p)+1e-10>=edge
                    and all(p.distance(zone)+1e-10>=gap for zone in zones)):
                legal[angle,x,y]=p
    candidates=list(legal.values())
    best=int(bool(legal))
    if row["qty"]==2 and any(p.distance(q)+1e-10>=gap
            for i,p in enumerate(candidates) for q in candidates[:i]):
        best=2
    plan=answer["plan"]
    placed=[]
    for layout in plan["layouts"]:
        assert layout["stock_id"]=="R"
        for p in layout["placements"]:
            b=p["bounds"]
            expected=legal[p["angle"],ticks(b["x"]),ticks(b["y"])]
            assert ring(p["outline"]).equals(expected)
            assert all(expected.distance(other)+1e-10>=gap for other in placed)
            placed.append(expected)
    assert len(plan["layouts"])==int(bool(placed))
    assert plan["summary"]["placed"]==len(placed)<=best
    assert len(placed)+len(plan["unplaced"])==row["qty"]
    assert (plan["status"]=="complete")==(len(placed)==row["qty"])
    gross=round(plan["summary"]["gross"]*2_000_000)
    assert gross==(int(2*material.area) if placed else 0)
    if answer["gross_optimum_proven"]:
        assert len(placed)==row["qty"]
    return best,len(placed)


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Assertions required.")
    requests=list(cases())
    answers=batch([sys.argv[1],"--review-lines"],requests)
    missed=[]
    feasible=0
    for request,reply in zip(requests,answers,strict=True):
        try:
            best,found=exact(request,reply)
        except Exception:
            print("Replay",request,reply)
            raise
        feasible+=best>0
        if found<best:
            missed.append((request["request"]["job_id"],best,found))
    print(len(requests),"surveyed stock grids,",feasible,"with a feasible copy. Missed",missed)
    assert not missed, "Missed feasible copies on surveyed stock."
