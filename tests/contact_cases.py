"""Deterministic profile regressions. Scores from independently replayed
feasible layouts define upper material bounds, not declarations of optimum.
Run separately on the native application and the offline engine.
"""
import json
import sys

from inspect_layout import ROOT, inspect, ticks
from qualify import batch, trials, BRIDGE


# Process, trial index, expected number of copies, largest acceptable gross area.
# The supplied remnant preference is unchanged in these cases.
WITNESSES = (
    ("waterjet", 2, 6, 6035),
    ("waterjet", 9, 9, 11615),
    ("plasma", 21, 6, 9882),
    ("waterjet", 29, 5, 7446),
    ("plasma", 30, 6, 5723),
    ("plasma", 35, 7, 6901),
    ("plasma", 36, 6, 19016),
    ("plasma", 38, 6, 8910),
    ("waterjet", 50, 11, 8748),
    ("plasma", 51, 8, 13658),
    ("laser", 53, 3, 4489),
    ("plasma", 54, 3, 8075),
    ("waterjet", 54, 4, 6552),
    ("waterjet", 56, 8, 12115),
)

# Setting remnant preference aside can also save material. Verify this as a
# separate scenario. Never change a supplied ERP policy behind the user's back.
ALTERNATIVES = (
    ("waterjet", 4, 2, 4355),
    ("laser", 7, 6, 10034),
    ("plasma", 8, 2, 8394),
    ("plasma", 11, 7, 7806),
    ("plasma", 21, 6, 9882),
    ("laser", 17, 3, 3844),
    ("laser", 27, 3, 3944),
    ("plasma", 29, 2, 5440),
    ("waterjet", 39, 3, 7245),
    ("laser", 34, 6, 11558),
    ("waterjet", 41, 3, 5220),
    ("plasma", 57, 6, 11670),
)


# Keep the first run over seed 28013 separate. Once its reproducible misses
# are used for development it is regression evidence, not a new blind trial.
ADDITIONAL = (
    ("plasma",20,11,13506),
    ("laser",35,10,12188),
)
TRADEOFFS = (
    ("laser",0,2,6952),("plasma",10,4,5029),("plasma",14,5,7600),("plasma",15,5,4730),
    ("waterjet",17,2,4422),("waterjet",20,5,6678),("waterjet",23,5,7739),
    ("plasma",24,3,3444),("plasma",37,3,5369),("waterjet",40,2,4080),
    ("laser",44,2,3600),("laser",46,8,11699),("waterjet",50,2,6150),
    ("laser",53,5,5767),("laser",59,3,4416),
)


def check_long_edge(command):
    """A thousandth of a millimetre decides whether a tangent still fits."""
    job=json.loads((ROOT/"examples/04-inner-corner/input.json").read_bytes())
    job["policy"].update(edge=0,kerf=1,web=0)
    job["parts"][0].update(outline=[[0,0],[1535.120,2.478],[0,2.478]])
    job["parts"][1].update(outline=[[0,0],[296.120,0],[296.120,10000],[0,10000]])
    sample=[dict(job,stock=[dict(job["stock"][0],length=1535.120,width=height)])
            for height in (10001.477,10001.478,10001.479)]
    replies=batch(command,[dict(review_version=1,request=test) for test in sample])
    for i,(request,reply) in enumerate(zip(sample,replies,strict=True)):
        plan=reply["plan"]
        inspect(request,plan)
        assert plan["summary"]["placed"]==(1 if i==0 else 2)
        if i==1:
            poses={p["line"]:(ticks(p["bounds"]["x"]),ticks(p["bounds"]["y"]))
                   for p in plan["layouts"][0]["placements"]}
            assert poses=={"A":(0,9999000),"B":(1239000,0)}
            # Squared point-to-edge distance, compared in whole ticks.
            dx,dy=1535120,2478
            x,y=poses["B"][0],10000000-poses["A"][1]
            assert (dy*x-dx*y)**2==1000**2*(dx**2+dy**2)


def check(command):
    check_long_edge(command)
    losses = []
    for seed,targets,tradeoffs in ((1701,WITNESSES,ALTERNATIVES),(28013,ADDITIONAL,TRADEOFFS)):
        all_jobs = {(j["process"],i//5):j for i,j in enumerate(trials(seed,60))}
        jobs = []
        for pos,(mode,index,_,_) in enumerate(targets+tradeoffs):
            j = all_jobs[mode,index]
            # The same physical upper bound can apply under both policies.
            if pos>=len(targets):
                j = dict(j,policy=dict(j["policy"],prefer_remnants=False))
            jobs.append(j)
        responses = batch(command,[dict(review_version=1,request=j) for j in jobs])
        for witness,job,reply in zip(targets+tradeoffs,jobs,responses,strict=True):
            mode,index,qty,bound = witness
            plan = reply["plan"]
            inspect(job,plan)
            s = plan["summary"]
            if s["requested"]!=qty or s["placed"]!=qty or s["gross"]>bound:
                losses.append((seed,mode,index,s["placed"],s["gross"],qty,bound))
    # A survey of held stock cannot invalidate a feasible assignment on
    # unrelated available plates, including under a strict repair budget.
    for seed,mode,index,qty,gross in ((28013,"plasma",20,11,13506),(28013,"laser",35,10,12188),
                                      (1701,"plasma",38,6,8910)):
        job = next(j for i,j in enumerate(trials(seed,60)) if i//5==index and j["process"]==mode)
        held = dict(job["stock"][0],kind="remnant",id="H",state="held",length=100,width=100)
        job["stock"].append(held)
        rule = dict(stock_id="H",boundary=[[0,0],[100,0],[100,100],[0,100]])
        reply, = batch(command,[dict(review_version=1,request=job,settings=dict(stock_rules=[rule]))])
        plan = reply["plan"]
        inspect(job,plan)
        s = plan["summary"]
        if s["placed"]!=qty or s["gross"]>gross:
            losses.append(("held",seed,mode,index,s["placed"],s["gross"],qty,gross))
    assert not losses, losses
    print(len(WITNESSES)+len(ADDITIONAL),"profile fits and",
          len(ALTERNATIVES)+len(TRADEOFFS),"gross-first alternatives plus three tangent checks verified.")


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Assertions required.")
    check([sys.argv[1],"--review-lines"] if len(sys.argv)>1 else ["node","-e",BRIDGE])
