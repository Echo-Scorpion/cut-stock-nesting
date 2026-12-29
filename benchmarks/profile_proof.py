"""Independent lower bounds on full coverage for the rectangular plate suite.

False means that some necessary condition failed for *every* possible
assignment. True also covers unsupported shapes and all work limits. This
checker never needs the solver's placement order or contact calculations.
"""
from functools import lru_cache
from itertools import combinations, product
from math import isqrt

from admission import contours, cross, inside, separated, t, translated, twice_area


def piece(ring):
    xs,ys = zip(*ring)
    return min(xs),min(ys),max(xs),max(ys),ring


def components(ring):
    # Input contours have already passed the simple-polygon check.
    turns = [cross(ring[i-2],ring[i-1],p) for i,p in enumerate(ring)]
    if min(turns)>=0 or max(turns)<=0:
        return (piece(ring),)
    if len(ring)>12 or any(a!=c and b!=d for (a,b),(c,d) in zip(ring,ring[1:]+ring[:1])):
        return ()
    # Rectilinear cell interiors cannot contain a boundary. Join each
    # run of inside cells in both directions. Overlapping runs are fine
    # since only one *contained* convex region is used at a time.
    xs,ys = [sorted(set(v)) for v in zip(*ring)]
    doubled = tuple((2*x,2*y) for x,y in ring)
    runs = set()
    for rev,(a,b) in enumerate(((xs,ys),(ys,xs))):
        for bot,top in zip(b,b[1:]):
            left = None
            for lo,hi in zip(a,a[1:]):
                midpoint = (bot+top,lo+hi) if rev else (lo+hi,bot+top)
                filled = inside(midpoint,doubled)
                if filled and left is None:
                    left = lo
                if left is not None and (not filled or hi==a[-1]):
                    end = hi if filled else lo
                    runs.add((bot,left,top,end) if rev else (left,bot,end,top))
                    left = None
    return tuple(piece(((x,y),(u,y),(u,v),(x,v))) for x,y,u,v in sorted(runs))


def collision(a,b,dx,dy,gap):
    x,y,w,h,ring = a
    u,v,r,s,other = b
    tx = max(x-r-dx,u+dx-w,0)
    ty = max(y-s-dy,v+dy-h,0)
    if tx*tx+ty*ty >= gap*gap:
        return False
    if (len(ring)==len(other)==4 and twice_area(ring)==2*(w-x)*(h-y)
            and twice_area(other)==2*(r-u)*(s-v)):
        return True
    return not separated(a,(u+dx,v+dy,r+dx,s+dy,translated(other,dx,dy)),gap)


def possible(job, ids, budget=3000):
    if budget<=0 or sum(p["qty"] for p in job["parts"])>12:
        return True
    trim = 2*t(job["policy"]["edge"])
    gap = t(job["policy"]["kerf"])+t(job["policy"]["web"])
    if gap<=0:
        return True
    sheets = [(t(job["stock"][i]["length"])-trim,t(job["stock"][i]["width"])-trim) for i in ids]
    side = isqrt(gap*gap//2)
    sizes,parts,areas,rows = [],[],[],[]
    for p in job["parts"]:
        choices = []
        seen = set()
        for angle in p["angles"]:
            w,h,_,rings = contours(p,angle)
            outline = rings[0]
            if outline in seen:
                continue
            seen.add(outline)
            key = len(sizes)
            sizes.append((w,h))
            parts.append(components(outline))
            # Expand by a square whose diagonal cannot exceed the gap.
            # Sweeping any connected region across each axis in turn
            # adds at least sweep distance times perpendicular projection.
            areas.append(twice_area(outline)+2*side*(w+h+side))
            choices.extend((s,key) for s,(a,b) in enumerate(sheets) if a>=w and b>=h)
        if not choices:
            return False
        rows.extend([choices]*p["qty"])
    rows.sort(key=lambda row:(len(row),-areas[row[0][1]]))
    remaining = [2*(w+side)*(h+side) for w,h in sheets]
    loads = [[] for _ in sheets]

    @lru_cache(maxsize=8192)
    def forbidden(a,b,x0,x1,y0,y1,depth):
        # For two convex components the translations giving less than
        # the required clearance form a convex set. A SINGLE component
        # pair must cover all four corners of this relative interval.
        corners = tuple(product((x0,x1),(y0,y1)))
        hit = 0
        for left in parts[a]:
            for right in parts[b]:
                mask = 0
                for i,(x,y) in enumerate(corners):
                    if collision(left,right,x,y,gap):
                        mask |= 1<<i
                if mask==15:
                    return True
                hit |= mask
        if hit!=15 or depth==0:
            return False
        if x1-x0 >= y1-y0:
            mid = (x0+x1)//2
            return (forbidden(a,b,x0,mid,y0,y1,depth-1) and
                    forbidden(a,b,mid+1,x1,y0,y1,depth-1))
        mid = (y0+y1)//2
        return (forbidden(a,b,x0,x1,y0,mid,depth-1) and
                forbidden(a,b,x0,x1,mid+1,y1,depth-1))

    def blocked(i,j,boxes,keys,depth):
        a,b,c,d = boxes[i]
        e,f,g,h = boxes[j]
        return forbidden(keys[i],keys[j],e-b,f-a,g-d,h-c,depth)

    @lru_cache(maxsize=2048)
    def sheet_possible(s,keys):
        nonlocal budget
        w,h = sheets[s]
        boxes = [(0,w-sizes[k][0],0,h-sizes[k][1]) for k in keys]
        pairs = list(combinations(range(len(keys)),2))
        if any(blocked(i,j,boxes,keys,5) for i,j in pairs):
            return False
        if len(keys)<3 or len(keys)>6:
            return True
        left = 384

        def split():
            nonlocal left,budget
            if left<=0 or budget<=0:
                return True
            left -= 1
            budget -= 1
            if any(blocked(i,j,boxes,keys,0) for i,j in pairs):
                return False
            width,i,axis = max((v[d+1]-v[d],i,d) for i,v in enumerate(boxes) for d in (0,2))
            if not width:
                return True
            orig = boxes[i]
            mid = (orig[axis]+orig[axis+1])//2
            # Integer positions are disjoint and exhaustive under this split.
            for index,limit in ((axis+1,mid),(axis,mid+1)):
                boxes[i] = orig[:index]+(limit,)+orig[index+1:]
                if split():
                    boxes[i] = orig
                    return True
            boxes[i] = orig
            return False

        return split()

    def assign(i,start=0):
        nonlocal budget
        if i==len(rows) or budget<=0:
            return True
        budget -= 1
        for option in range(start,len(rows[i])):
            s,key = rows[i][option]
            if areas[key]>remaining[s]:
                continue
            loads[s].append(key)
            remaining[s] -= areas[key]
            # Copies of a line may permute freely, never stock identities.
            lower = option if i+1<len(rows) and rows[i] is rows[i+1] else 0
            if (sheet_possible(s,tuple(sorted(loads[s]))) and assign(i+1,lower)):
                return True
            remaining[s] += areas[key]
            loads[s].pop()
        return False

    try:
        return assign(0)
    finally:
        forbidden.cache_clear()
        sheet_possible.cache_clear()
