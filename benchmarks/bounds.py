"""Independent necessary conditions for material-optimum ties.

An affirmative certificate only excludes the possibility of completing the
same job on *less* physical stock. All authorizations, enforcement, and the
existence of the nominated layout must be checked first. If the necessary
conditions are inconclusive, return False instead of assigning a tie.
"""
from itertools import combinations, product
from math import isqrt
from admission import require, rotated, t
from profile_proof import possible as profile_origins_possible


def bar_fits(job, ids, clamp):
    k = t(job["policy"]["kerf"])
    trim = 2*t(job["policy"]["edge"]) + t(clamp)
    lengths = [t(p["length"]) for p in job["parts"] for _ in range(p["qty"])]
    avail = [t(job["stock"][i]["length"])-trim for i in ids]
    if len(avail)**len(lengths) > 1000000:
        return True
    for assignment in product(range(len(ids)), repeat=len(lengths)):
        need = [0]*len(ids)
        for size, idx in zip(lengths,assignment):
            need[idx] += size+k
        # An exact end fit omits the final kerf. Every other legal cut
        # uses a complete kerf even if no positive tail remains.
        if all(u <= space or u == space+k for u,space in zip(need,avail)):
            return True
    return False


def twice(ring):
    return abs(sum(x*v-y*u for (x,y),(u,v) in zip(ring,ring[1:]+ring[:1])))


def maybe_profile(job, ids, *, max_states=3000):
    rule = job["policy"]
    trim = 2*t(rule["edge"])
    gap = t(rule["web"])+t(rule["kerf"])
    sheets = [(t(s["length"])-trim,t(s["width"])-trim) for i in ids for s in [job["stock"][i]]]
    # A square of diagonal <= gap can dilate each connected outline
    # without area overlap. Also check pure horizontal/vertical sweeps.
    side = isqrt(gap*gap//2)
    margins = ((0,0),(side,side),(gap,0),(0,gap))
    caps = [tuple(2*(w+x)*(h+y) for x,y in margins) for w,h in sheets]
    rows = []
    for p in job["parts"]:
        rings = [rotated(p,a)[0] for a in p["angles"]]
        geometry = [(max(x)-min(x),max(y)-min(y),twice(r)) for r in rings for x,y in [list(zip(*r))]]
        choices = []
        for i,(w,h) in enumerate(sheets):
            fit = [(a,b,s) for a,b,s in geometry if a<=w and b<=h]
            if not fit:
                continue
            cost = tuple(min(s+2*(x*b+y*a+x*y) for a,b,s in fit) for x,y in margins)
            choices.append((i,cost))
        if not choices:
            return False
        rows.extend([choices]*p["qty"])
    rows.sort(key=lambda c:(len(c),-c[0][1][0]))
    # All margins are lower bounds. We can also stop before enumerating
    # assignments if aggregate inflated demand cannot fit.
    if any(sum(min(c[d] for i,c in row) for row in rows)>sum(c[d] for c in caps)
           for d in range(len(margins))):
        return False
    if len(sheets)==1 or len(rows)>12:
        return True
    failed = set()
    def visit(index):
        if index==len(rows) or len(failed)>=max_states:
            return True
        # Once capacities are identical at the same depth, the remaining
        # rows see the same relaxation. No sheet identities are exchanged.
        state = index,tuple(caps)
        if state in failed:
            return False
        for i,cost in rows[index]:
            before = caps[i]
            if all(c<=x for c,x in zip(cost,before)):
                caps[i] = tuple(x-c for c,x in zip(cost,before))
                if visit(index+1):
                    return True
                caps[i] = before
        failed.add(state)
        return False
    return visit(0)


def gross_lower_bound(job, settings, feasible):
    """Smallest physical gross we could not rule out, subject to a checked witness.

    An unknown or timed-out smaller set stays in the bound. A lower bound
    below a witness need not be achievable. No timing credit follows.
    """
    require(not set(settings)-{"clamp_end"}, "bounds limited to the frozen fixture policy")
    if not job["parts"] or any(p["qty"]<1 for p in job["parts"]):
        return 0
    mode = job["process"]
    stock = job["stock"]
    sizes = [t(s["length"])*t(s.get("width",.001)) for s in stock]
    live = [i for i,s in enumerate(stock) if s["state"]=="available"]
    if not live or len(live)>6:
        return 0
    if feasible==min(sizes[i] for i in live):
        return feasible
    if mode=="panel":
        if len(live)>4 or sum(p["qty"] for p in job["parts"])>12:
            return 0
        from panel_oracle import fleet
        # The physical gross calculation sets aside remnant preference.
        policy=dict(job["policy"],prefer_remnants=False)
        score=fleet(dict(job,policy=policy))
        return score[3] if -score[0]==sum(p["qty"] for p in job["parts"]) else 0
    alternatives=sorted((sum(sizes[i] for i in ids),ids)
                        for n in range(1,len(live)+1) for ids in combinations(live,n))
    for gross,ids in alternatives:
        if gross>=feasible:
            break
        if mode=="linear":
            possible=bar_fits(job,ids,settings.get("clamp_end",0))
        else:
            possible=maybe_profile(job,ids) and profile_origins_possible(job,ids)
        if possible:
            return gross
    return feasible


def independently_minimal(job, settings, gross_ticks):
    return gross_ticks>0 and gross_lower_bound(job,settings,gross_ticks)==gross_ticks
