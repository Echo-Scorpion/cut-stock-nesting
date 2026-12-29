"""Development A/B probe. No competitive claims. No ERP or live inputs.

Time one persistent pipe request at a time. Replay every output independently
outside the timing boundary, and report placement and raw material changes.
"""
import argparse
import json
import random
from collections import defaultdict
from hashlib import sha256
from pathlib import Path
from statistics import median
from time import perf_counter_ns

from admission import admit, local_boards, require, t
from cases import controls, generate, standard
from run import Native, encode, validate_env


def repeated_bars():
    """Targeted scaling examples kept outside the frozen competition."""
    source=standard("02")
    bars=[dict(source["stock"][0],id=f"B{i}",length=5109,state="available",kind="full")
          for i in range(64)]
    job=dict(source,stock=bars,parts=[dict(source["parts"][0],qty=512,length=9)],
             policy=dict(source["policy"],kerf=1,edge=0,prefer_remnants=False))
    yield "run-material",dict(job,job_id="RUN-MATERIAL"),{}
    prices=[dict(stock_id=b["id"],cost_micros=238732+i,allowed_lines=None,boundary=None,keepouts=[])
            for i,b in enumerate(bars)]
    yield "run-value",dict(job,job_id="RUN-VALUE"),dict(currency="USD",objective="value",
            min_drop_length=1,credit_bps=9997,stock_rules=prices)


def verify_run(plan,settings,report):
    # A bar fits 511 pieces when the last piece is flush. The second bar
    # has one saw cut and a 5099 mm tail. Price each physical tail alone.
    counts=[(b["stock_id"],len(b["placements"])) for b in plan["layouts"]]
    require(counts==[("B0",511),("B1",1)] and plan["summary"]["cuts"]==511,
            "changed bar allocation or kerf count")
    if settings.get("objective")=="value":
        credit=238733*5099*9997//(5109*10000)
        require(report["net_cost_micros"]==str(238732+238733-credit),"wrong rounded credit")

def measure(client, request, job, settings, check=None):
    pipe = client.process
    start = perf_counter_ns()
    pipe.stdin.write(request)
    pipe.stdin.flush()
    wire = pipe.stdout.readline()
    duration = perf_counter_ns()-start
    result = json.loads(wire)
    require(not result.get("error"), "invalid response")
    boards = local_boards(job,result,json.loads(request))
    score = admit(job,boards,t(settings.get("clamp_end",0)),incomplete=True)
    plan = result["plan"]
    require(score["placed"]==plan["summary"]["placed"], "incorrect count")
    if check:
        check(plan,settings,result["report"])
    return dict(wall_ns=duration, method=result["method"], passes=plan["search"]["passes"],
                nodes=plan["search"]["bar_nodes"], limited=plan["search"]["budget_reached"],
                proof=result["gross_optimum_proven"],
                quality=[score[k] for k in ("placed","net_twice_ticks","full","gross_ticks","cuts")],
                id=result["plan_id"])


def compare(files, cases, repeats, output, check=None):
    clients = []
    data = defaultdict(lambda:defaultdict(list))
    try:
        clients.extend(Native(str(f.resolve())) for f in files)
        packet = {n:encode(j,s,"optimized") for n,j,s in cases}
        for client in clients:
            seen = set()
            for n,j,s in cases:
                if j["process"] not in seen:
                    measure(client,packet[n],j,s,check)
                    seen.add(j["process"])
        used = [0]*len(clients)
        for r in range(repeats):
            jobs = cases.copy()
            random.Random(1727+r//2).shuffle(jobs)
            for pos,(n,j,s) in enumerate(jobs):
                order = list(enumerate(clients))
                if (pos+r)%2:
                    order.reverse()
                for i,client in order:
                    before = client.cpu()
                    row = measure(client,packet[n],j,s,check)
                    used[i] += client.cpu()-before
                    prior = data[n][i]
                    require(not prior or prior[0]["id"]==row["id"],"nonrepeatable plan for "+n)
                    prior.append(row)
    finally:
        for client in clients:
            client.close()
    changed = []
    for name,j,s in cases:
        group = data[name]
        if len(group)>1:
            a,b = [group[i][0]["quality"] for i in range(2)]
            if a!=b:
                changed.append((name,a,b))
    out = dict(binaries=[sha256(f.read_bytes()).hexdigest() for f in files],
               samples=data,cpu_ns=used,repeats=repeats,changed=changed)
    json.dump(out,output,sort_keys=True,separators=(",",":"),allow_nan=False)
    print(len(data),"jobs,",repeats,"rounds. Aggregate native CPU (ms)",[round(x/1e6,2) for x in used])
    print("Changed coverage, net, fresh pieces, gross or cuts",len(changed),changed[:15])
    for m in sorted({j["process"] for n,j,s in cases}):
        timed = [(n,[median(x["wall_ns"] for x in data[n][i])/1e6 for i in range(len(files))])
                 for n,j,_ in cases if j["process"]==m]
        totals = [round(sum(col),3) for col in zip(*(v for n,v in timed))]
        print(m,len(timed),"sum of job medians (ms)",totals)
        for n,times in sorted(timed,key=lambda p:-p[1][-1])[:3]:
            x = data[n][len(files)-1][0]
            print(n,[round(ms,3) for ms in times],x["method"],x["passes"],x["quality"][0],x["limited"])


def main():
    p = argparse.ArgumentParser()
    p.add_argument("binary",nargs="+",type=Path)
    p.add_argument("--only",nargs="+")
    p.add_argument("--rounds",type=int,default=5)
    group=p.add_mutually_exclusive_group()
    group.add_argument("--seed",type=int,choices=[1701,28013])
    group.add_argument("--repeated-bars",action="store_true",help="512 equal pieces on 64 bars, with and without pricing")
    p.add_argument("--output",type=Path,required=True)
    args = p.parse_args()
    if args.rounds<1 or len(args.binary)>2:
        p.error("Supply one or two binaries and positive rounds.")
    validate_env([])
    pool = repeated_bars() if args.repeated_bars else generate(args.seed) if args.seed else controls()
    jobs = [(n,j,s) for n,j,s in pool if not args.only or n in args.only or j["process"] in args.only]
    require(jobs,"no selected jobs")
    with args.output.open("x",encoding="utf8") as out:
        compare(args.binary,jobs,args.rounds,out,verify_run if args.repeated_bars else None)


if __name__=="__main__":
    main()
