"""Independent exhaustive rectangle-domain oracle for small panel jobs.

For an exact slicing tree the set of allowed blank sizes is a product of
two domains. Each is a singleton or all ticks at least a lower bound.
A part has two exact sizes, and a waste-only leaf can take any extent.
Joining trees sums the split axis plus kerf and intersects the other
axis. Padding a fixed side spends one cut and permits every larger size
starting at one kerf more, including kerf-only cuts. Two redundant waste
strips on the same side cannot help minimize the number of cuts.

Keep only nondominated domains for each multiset. A cheaper domain
containing another can replace it inside every parent. This oracle
assumes unrestricted stages, a positive uniform kerf, no defects and no
clamps. It does not require that parts be placed at the same corner.
"""
from functools import lru_cache
from itertools import product
import json
from math import inf

from inspect_layout import ticks, ROOT


def intersection(a, b):
    amin, afree = a
    bmin, bfree = b
    if (amin < bmin and not afree) or (bmin < amin and not bfree):
        return None
    return max(amin,bmin), afree and bfree


def oracle(job, max_plain_cuts=None):
    assert __debug__ and job["process"]=="panel"
    rows = job["parts"]
    counts = tuple(r["qty"] for r in rows)
    if sum(counts)>12:
        raise ValueError("Oracle is for tiny jobs.")
    kerf = ticks(job["policy"]["kerf"])
    edge = 2*ticks(job["policy"]["edge"])
    sizes = [(ticks(s["length"])-edge,ticks(s["width"])-edge) for s in job["stock"]]
    w_max,h_max = map(max,zip(*sizes))
    choices = []
    for p in rows:
        w,h=ticks(p["length"]),ticks(p["width"])
        choices.append({(w,h) if a==0 else (h,w) for a in p["angles"]})

    @lru_cache(None)
    def domains(group):
        options = {}

        def save(x,y,cost):
            # Each other part requires at least one separating cut.
            if max_plain_cuts is not None and cost+sum(counts)-sum(group)>max_plain_cuts:
                return
            if x[0]>w_max or y[0]>h_max:
                return
            for pad_x,pad_y in product((False,True), repeat=2):
                if (pad_x and x[1]) or (pad_y and y[1]):
                    continue
                a = (x[0]+kerf,True) if pad_x else x
                b = (y[0]+kerf,True) if pad_y else y
                if a[0]<=w_max and b[0]<=h_max:
                    key=(a,b)
                    options[key]=min(options.get(key,inf),cost+pad_x+pad_y)

        if sum(group)==1:
            for w,h in choices[group.index(1)]:
                save((w,False),(h,False),0)
        else:
            for a in product(*(range(q+1) for q in group)):
                b=tuple(g-x for g,x in zip(group,a))
                if not any(a) or a>b:
                    continue
                for x1,y1,c1 in domains(a):
                    for x2,y2,c2 in domains(b):
                        if h:=intersection(y1,y2):
                            save((x1[0]+x2[0]+kerf,x1[1] or x2[1]),h,c1+c2+1)
                        if w:=intersection(x1,x2):
                            save(w,(y1[0]+y2[0]+kerf,y1[1] or y2[1]),c1+c2+1)
        keep=[]
        for (x,y),cost in sorted(options.items(),key=lambda pair: (pair[1],pair[0])):
            if any((a==x or a[1] and a[0]<=x[0]) and (b==y or b[1] and b[0]<=y[0])
                   for a,b,_ in keep):
                continue
            keep.append((x,y,cost))
        return keep

    def best_cut_count(group, index):
        width,height = sizes[index]
        return min((cost for x,y,cost in domains(group)
                    if intersection((width,False),x) and intersection((height,False),y)),default=inf)

    return counts,best_cut_count


def full_one_sheet(job, budget=None):
    counts,fit = oracle(job,budget)
    return min(fit(counts,i) for i,s in enumerate(job["stock"]) if s["state"]=="available")


def control():
    cabinet=json.loads((ROOT/"examples/03-cabinet-panels/input.json").read_text())
    assert full_one_sheet(cabinet)==13
    print("Independent panel oracle confirms the one-sheet minimum of 13 cuts.")



def fleet(job):
    """Third-party-free exact coverage and stock bound on the generated panels."""
    required,fit=oracle(job)
    amounts=[ticks(p["length"])*ticks(p["width"]) for p in job["parts"]]
    avail=[i for i,s in enumerate(job["stock"]) if s["state"]=="available"]
    assert len(avail)<=4
    assert len({(r["material"],r["thickness"]) for r in job["stock"]+job["parts"]})==1
    groups=tuple(product(*(range(q+1) for q in required)))
    empty=groups[0]
    # For each fulfilled demand vector keep (full pieces, gross, pieces, cuts).
    best={empty:(0,0,0,0)}
    for idx in avail:
        s=job["stock"][idx]
        options=[(v,c) for v in groups[1:] if (c:=fit(v,idx))<inf]
        new=best.copy()
        gross=ticks(s["length"])*ticks(s["width"])
        for used,(fresh,area,pieces,cuts) in best.items():
            for group,n in options:
                added=tuple(x+y for x,y in zip(used,group))
                if any(x>y for x,y in zip(added,required)):
                    continue
                score = (fresh+int(job["policy"]["prefer_remnants"] and s["kind"]=="full"),
                         area+gross,pieces+1,cuts+n)
                new[added]=min(score,new.get(added,(inf,)))
        best=new
    return min((-sum(v),-sum(a*b for a,b in zip(v,amounts)),*score) for v,score in best.items())


def compare(seed):
    from qualify import trials,batch
    import sys
    plans = [job for job in trials(seed,60) if job["process"]=="panel"]
    results=batch([sys.argv[2],"--review-lines"],[dict(review_version=1,request=r) for r in plans])
    misses=[]
    for i,(job,r) in enumerate(zip(plans,results)):
        b=r["plan"]["summary"]
        expected=fleet(job)
        actual=(-b["placed"],-round(1e6*b["net"]),b["full_used"],round(1e6*b["gross"]),
                b["stock_used"],b["cuts"])
        if actual!=expected:
            assert actual>expected,(i,actual,expected)
            misses.append(i)
            print("panel",seed,i,"actual",actual,"bound",expected,flush=True)
    print("Panel oracle gaps",len(misses),"/",len(plans))
    assert not misses, ("Lost a known coverage, material or cut optimum",seed,misses)


if __name__=="__main__":
    import sys
    control()
    if len(sys.argv)>1:
        compare(int(sys.argv[1]))
