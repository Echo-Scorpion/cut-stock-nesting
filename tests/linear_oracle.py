"""Independent small-stock allocation and pricing oracle. Units are whole ticks."""
from itertools import product
from random import Random
import sys

from inspect_layout import ticks
from qualify import batch


def jobs(count=120,seed=91437):
    rng=Random(seed)
    for i in range(count):
        size=rng.randint(1,3)
        kerf,edge,clamp=rng.choice([1,3,10]),rng.randint(0,3),rng.randint(0,5)
        stock=[]
        parts=[]
        rules=[]
        for j in range(rng.randint(2,5)):
            parts.append(dict(id=f"P{j}",part="Bracket",order=f"W{j%2}",revision="A",material="A",
                              section="25 SQ",qty=1+int(j==0 and i%3==0),length=rng.randint(8,46)/1000))
        for j in range(size):
            k=f"B{j}"
            stock.append(dict(id=k, material="A",section="25 SQ",kind=rng.choice(["remnant","full"]),
                              state="held" if j==1 and i%3==0 else "available",
                              length=(rng.randint(31,102)+2*edge+clamp)/1000))
            rules.append(dict(stock_id=k,cost_micros=rng.randint(1,1000),
                              allowed_lines=[p["id"] for p in parts if rng.randrange(5)]))
        job=dict(version=1,job_id=f"TUBE-{i}",demand_revision="D",stock_revision="I",
                 unit="mm",process="linear",parts=parts,stock=stock,
                 policy=dict(kerf=kerf/1000,edge=edge/1000,web=0,prefer_remnants=i%4<2,search="multi"))
        settings=dict(currency="USD",objective="value" if i%2 else "material",handling_micros=rng.randint(0,19),
                      credit_bps=rng.choice([0,5000,9999,10000]),min_drop_length=rng.randint(1,12)/1000,
                      clamp_end=clamp/1000,stock_rules=rules)
        yield dict(review_version=1,request=job,settings=settings)


def evaluate(packet, result):
    job,params=packet["request"],packet["settings"]
    bars=job["stock"]
    terms=job["policy"]
    rules=params["stock_rules"]
    pieces={(p["id"],n):ticks(p["length"]) for p in job["parts"] for n in range(1,p["qty"]+1)}
    kerf=ticks(terms["kerf"])
    margin=2*ticks(terms["edge"])+ticks(params["clamp_end"])
    money=params["objective"]=="value"
    ids={s["id"]:j for j,s in enumerate(bars)}
    allowed={k:[-1]+[i for i,s in enumerate(bars)
             if k[0] in rules[i]["allowed_lines"] and s["state"]=="available"] for k in pieces}

    def allocation(choice):
        missed=missing=cost=fresh=gross=opened=cuts=remaining=0
        segments=[[] for _ in bars]
        for j,length in zip(choice,pieces.values(),strict=True):
            if j<0:
                missed+=1
                missing+=length
            else:
                segments[j].append(length)
        for i,group in enumerate(segments):
            if not group:
                continue
            length=ticks(bars[i]["length"])
            excess=length-margin-sum(group)-(len(group)-1)*kerf
            if excess<0 or 0<excess<kerf:
                return None
            tail=max(0,excess-kerf)
            amount=rules[i]["cost_micros"]
            credit=0
            if tail>=ticks(params["min_drop_length"]):
                credit=amount*tail*params["credit_bps"]//(length*10000)
            cost+=amount+params["handling_micros"]-credit
            fresh+=int(terms["prefer_remnants"] and not money and bars[i]["kind"]=="full")
            gross+=length
            opened+=1
            cuts+=len(group)-int(excess==0)
            if tail>=ticks(params["min_drop_length"]):
                remaining+=tail
        score=(missed,missing,cost if money else 0,fresh,gross,opened,cuts,-remaining)
        return score,cost

    best=minimum=None
    for slots in product(*allowed.values()):
        value=allocation(slots)
        if value is not None:
            rank=value[0]
            best=rank if best is None else min(rank,best)
            if not rank[0]:
                minimum=rank[4] if minimum is None else min(minimum,rank[4])
    plan=result["plan"]
    assigned={}
    for layout in plan["layouts"]:
        j=ids[layout["stock_id"]]
        assert j not in assigned.values()
        for placement in layout["placements"]:
            k=(placement["line"],placement["copy"])
            assert k not in assigned and j in allowed[k]
            assigned[k]=j
    for missing in plan["unplaced"]:
        k=(missing["line"],missing["copy"])
        assert k not in assigned
        assigned[k]=-1
    assert set(assigned)==set(pieces)
    observed,amount=allocation([assigned[k] for k in pieces])
    assert best==observed,(best,observed)
    assert int(result["report"]["net_cost_micros"])==amount
    assert observed[6]==plan["summary"]["cuts"]
    if result["gross_optimum_proven"]:
        assert not observed[0] and observed[4]==minimum
    return best[0]==0


def runs():
    """Three unreserved physical bars with large common-length orders."""
    rng=Random(50211)
    for i,packet in enumerate(jobs(64,seed=6822)):
        j,s=packet["request"],packet["settings"]
        k=ticks(j["policy"]["kerf"])
        trim=2*ticks(j["policy"]["edge"])+ticks(s["clamp_end"])
        length=rng.randint(4,31)
        j["parts"]=j["parts"][:2]
        for p in j["parts"]:
            p.update(length=length/1000,qty=rng.randint(30,72))
        j["stock"]=[]
        s["stock_rules"]=[]
        s["min_drop_length"]=rng.randint(0,48)*(length+k)/1000
        if i%8 in (1,3):
            s["credit_bps"]=0
        for b in range(3):
            # A positive remainder shorter than the blade disallows a
            # marginal part. Include both flush ends and full-kerf tails.
            buffer=rng.choice([0,k,k+1,k-1,rng.randint(0,length)])
            size=rng.randint(24,64)*(length+k)-k+buffer+trim
            j["stock"].append(dict(id=f"S{b}",kind=rng.choice(["full","remnant"]),
                    state="available",length=size/1000,material="A",section="25 SQ"))
            s["stock_rules"].append(dict(stock_id=f"S{b}",cost_micros=rng.randint(0,123456),
                    allowed_lines=[p["id"] for p in j["parts"]]))
        yield packet


def check_run(packet,answer):
    """Enumerate all triples meeting the independent maximum piece count."""
    job,s=packet["request"],packet["settings"]
    policy=job["policy"]
    n=sum(p["qty"] for p in job["parts"])
    length=ticks(job["parts"][0]["length"])
    k=ticks(policy["kerf"])
    margin=2*ticks(policy["edge"])+ticks(s["clamp_end"])
    threshold=ticks(s["min_drop_length"])
    choices=[]
    for bar,rule in zip(job["stock"],s["stock_rules"],strict=True):
        gross=ticks(bar["length"])
        price=rule["cost_micros"]
        scores={0:(0,0,0,0,0,0)}
        for count in range(1,n+1):
            spare=gross-margin-count*length-(count-1)*k
            if spare<0 or 0<spare<k:
                continue
            cuts=count-int(spare==0)
            tail=max(0,spare-k)
            kept=tail if tail>=threshold else 0
            credit=price*kept*s["credit_bps"]//(10000*gross)
            scores[count]=(price+s["handling_micros"]-credit,int(bar["kind"]=="full"),
                           gross,1,cuts,-kept)
        choices.append(scores)
    wanted=min(n,sum(max(v) for v in choices))

    def score(counts):
        use=[v[q] for v,q in zip(choices,counts,strict=True)]
        cost,full,gross,bars,cuts,drop=map(sum,zip(*use))
        money=s["objective"]=="value"
        return (cost if money else 0,full if not money and policy["prefer_remnants"] else 0,
                gross,bars,cuts,drop),cost

    scores=[score([a,b,wanted-a-b])[0] for a in choices[0] for b in choices[1]
            if wanted-a-b in choices[2]]
    counts={l["stock_id"]:len(l["placements"]) for l in answer["plan"]["layouts"]}
    actual,cost=score([counts.get(b["id"],0) for b in job["stock"]])
    assert answer["method"]=="bar_counts"
    check_capacity(packet,answer)
    assert actual==min(scores),(job["job_id"],actual,min(scores))
    assert cost==int(answer["report"]["net_cost_micros"])
    assert answer["plan"]["summary"]["cuts"]==actual[4]
    assert answer["gross_optimum_proven"]==(wanted==n and actual[2]==min(v[2] for v in scores))


def long_orders():
    """More than 64 equal pieces with distinct permissions and nonuniform bar sizes."""
    rng=Random(94761)
    for i,task in enumerate(jobs(32,seed=633)):
        job,settings=task["request"],task["settings"]
        length=rng.randint(5,15)
        for line in job["parts"]:
            line.update(length=length/1000,qty=rng.randint(33,65))
        job["stock"]=[]
        settings["stock_rules"]=[]
        for j in range(rng.randint(3,10)):
            bar=dict(id=f"S{j}",kind="full",state="available" if j!=4 else "held",
                     length=rng.randint(120,860)/1000,material="A",section="25 SQ")
            job["stock"].append(bar)
            settings["stock_rules"].append(dict(stock_id=bar["id"],cost_micros=1000+j,
                allowed_lines=[p["id"] for p in job["parts"] if rng.randrange(3)]))
        yield task


def check_capacity(packet,result):
    """Capacitated Hall bound from every subset of lines. No matching search."""
    j,s=packet["request"],packet["settings"]
    plan=result["plan"]
    demand={p["id"]:p["qty"] for p in j["parts"]}
    n=sum(demand.values())
    kerf=ticks(j["policy"]["kerf"])
    edge=ticks(j["policy"]["edge"])
    length=ticks(j["parts"][0]["length"])
    allowed={r["stock_id"]:set(r["allowed_lines"]) for r in s["stock_rules"]}
    capacity={}
    for b in j["stock"]:
        usable=ticks(b["length"])-2*edge-ticks(s["clamp_end"])
        good=[0]
        if b["state"]=="available":
            for count in range(1,n+1):
                remaining=usable-length*count-(count-1)*kerf
                if remaining==0 or remaining>=kerf:
                    good.append(count)
        capacity[b["id"]]=max(good)
    short=0
    for mask in range(1<<len(demand)):
        subset={key for i,key in enumerate(demand) if mask>>i&1}
        union=sum(c for k,c in capacity.items() if allowed[k]&subset)
        short=max(short,sum(demand[p] for p in subset)-union)
    seen=set()
    for layout in plan["layouts"]:
        bar=layout["stock_id"]
        assert len(layout["placements"])<=capacity.pop(bar)
        for p in layout["placements"]:
            k=p["line"],p["copy"]
            assert k[0] in allowed[bar] and k not in seen and 1<=k[1]<=demand[k[0]]
            seen.add(k)
    assert len(seen)==n-short==plan["summary"]["placed"],(j["job_id"],n,short,len(seen))
    assert len(plan["unplaced"])==short


if __name__=="__main__":
    if not __debug__:
        raise SystemExit("Assertions required")
    requests=list(jobs())
    extra=list(jobs(96,seed=40265))
    for i,task in enumerate(extra):
        job=task["request"]
        for p in job["parts"]:
            p["length"]=job["parts"][0]["length"]
        if i%2==0:
            for rule in task["settings"]["stock_rules"]:
                rule["allowed_lines"]=[p["id"] for p in job["parts"]]
    requests+=extra
    answers=batch([sys.argv[1],"--review-lines"],requests)
    complete=0
    for packet,answer in zip(requests,answers,strict=True):
        try:
            complete+=evaluate(packet,answer)
        except Exception:
            print("Replay",packet,answer.get("error"),flush=True)
            raise
    methods={key:sum(r["method"]==key for r in answers) for key in ("bar_counts","residual_search")}
    assert methods["bar_counts"]>=48 and methods["residual_search"]>=96,methods
    print(len(answers),"exhaustive bar jobs matched eligibility, exact credits, ranking and cut counts.",
          complete,"complete.",methods)
    long=list(long_orders())
    replies=batch([sys.argv[1],"--review-lines"],long)
    for packet,answer in zip(long,replies,strict=True):
        check_capacity(packet,answer)
    print(len(replies),"large restricted tube orders matched all subset capacity bounds.")
    repeated=list(runs())
    replies=batch([sys.argv[1],"--review-lines"],repeated)
    for packet,answer in zip(repeated,replies,strict=True):
        check_run(packet,answer)
    print(len(replies),"long tube runs matched exhaustive three-bar allocations and prices.")
