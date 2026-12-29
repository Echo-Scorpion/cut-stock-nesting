"""Independent candidate admission for identical tick-grid jobs.

A benchmark board contains a source index, a list of (line, angle, min-x,
min-y) placements and ordered (axis, coordinate, live rectangle) cuts.
All distances are ticks, including transformed origins. External answers
are untrusted. A reported utilization is never used as evidence.
"""
from collections import Counter
from decimal import Decimal
from itertools import combinations

from functools import lru_cache
from shapely.geometry import Polygon


class Rejected(ValueError):
    pass


def require(ok, message):
    if not ok:
        raise Rejected(message)


def t(value):
    if type(value) is int:
        return value*1000
    require(type(value) in (float,Decimal), "expected numeric dimension")
    scaled = Decimal(str(value))*1000
    require(scaled.is_finite() and scaled == int(scaled), "off-grid length")
    return int(scaled)


def rect(value):
    return t(value["x"]), t(value.get("y", 0)), t(value["length"]), t(value.get("width", 0.001))


def turn(v, angle):
    x, y = v
    return {0:(x,y), 90:(-y,x), 180:(-x,-y), 270:(y,-x)}[angle]


def rotated(part, angle):
    rings = [[[t(x),t(y)] for x,y in ring] for ring in [part["outline"],*part.get("holes",[])]]
    return [[turn(point,angle) for point in ring] for ring in rings]


def ticks(value):
    require(type(value) is int, "expected integer ticks or index")
    return value


def rectangle(value):
    require(isinstance(value,(list,tuple)) and len(value)==4, "invalid rectangle")
    return tuple(ticks(n) for n in value)


def twice_area(ring):
    return abs(sum(x*v-u*y for (x,y),(u,v) in zip(ring, ring[1:]+ring[:1])))


@lru_cache(maxsize=1024)
def profile(raw, angle):
    # Reuse geometry only. Identity, turns, material and separation are
    # independently checked for every placement.
    rings = []
    for points in raw:
        ring = tuple(turn((t(x),t(y)),angle) for x,y in points)
        if ring and ring[0]==ring[-1]:
            ring = ring[:-1]
        # Consecutive duplicates can conceal concave turns even when
        # the polygon library accepts the outline. Match the Rust rings.
        require(3<=len(ring)<=64 and len(set(ring))==len(ring) and twice_area(ring)>0,
                "invalid or repeated contour vertex")
        rings.append(ring)
    require(Polygon(rings[0],rings[1:]).is_valid, "invalid contour")
    xs,ys = zip(*rings[0])
    x0,y0 = min(xs),min(ys)
    net2 = twice_area(rings[0])-sum(twice_area(h) for h in rings[1:])
    require(net2>0, "empty profile")
    return max(xs)-x0,max(ys)-y0,net2,tuple(
        tuple((x-x0,y-y0) for x,y in ring) for ring in rings)


def contours(part, angle):
    raw = tuple(tuple(map(tuple,ring)) for ring in [part["outline"],*part.get("holes",[])])
    return profile(raw,angle)


def translated(ring,x,y):
    return tuple((x+u,y+v) for u,v in ring)


def too_close(point, start, stop, squared):
    x,y = point[0]-start[0],point[1]-start[1]
    u,v = stop[0]-start[0],stop[1]-start[1]
    along = x*u+y*v
    if along<=0:
        return x*x+y*y < squared
    length2 = u*u+v*v
    if along>=length2:
        return (x-u)**2+(y-v)**2 < squared
    return (x*v-y*u)**2 < squared*length2


def cross(a,b,c):
    return (b[0]-a[0])*(c[1]-a[1])-(b[1]-a[1])*(c[0]-a[0])


def inside(point, ring):
    # Winding number only after boundary intersections have been ruled out.
    winding = 0
    for a,b in zip(ring,ring[1:]+ring[:1]):
        if a[1]<=point[1]<b[1] and cross(a,b,point)>0:
            winding += 1
        elif b[1]<=point[1]<a[1] and cross(a,b,point)<0:
            winding -= 1
    return winding!=0


def separated(first,second,gap):
    x,y,right,top,a = first
    u,v,last,high,b = second
    if max(x-last,y-high,u-right,v-top)>=gap:
        return True
    squared = gap*gap
    for p,q in zip(a,a[1:]+a[:1]):
        for r,s in zip(b,b[1:]+b[:1]):
            if (cross(p,q,r)*cross(p,q,s)<0 and cross(r,s,p)*cross(r,s,q)<0 or
                too_close(p,r,s,squared) or too_close(q,r,s,squared) or
                too_close(r,p,q,squared) or too_close(s,p,q,squared)):
                return False
    return not inside(a[0],b) and not inside(b[0],a)


def replay(board, live, kerf, bar):
    cells = {live}
    loss = span = 0
    for axis, at, before in board["cuts"]:
        before = rectangle(before)
        ticks(at)
        require(before in cells, "not a live saw piece")
        cells.remove(before)
        x, y, w, h = before
        if axis == "x":
            pieces = [(x,y,at-x,h),(at+kerf,y,x+w-at-kerf,h)]
            distance = h
        else:
            require(not bar and axis == "y","unauthorized saw axis")
            pieces = [(x,y,w,at-y),(x,at+kerf,w,y+h-at-kerf)]
            distance = w
        a,b = pieces
        require(min(a[2:])>0 and min(b[2:])>=0, "incomplete kerf")
        cells.add(a)
        if min(b[2:])>0:
            cells.add(b)
        loss += distance*kerf
        span += distance
    return cells, loss, span


def opened_bins(job, boards):
    """PackingSolver may enumerate uncut, empty bins between used sheets."""
    seen = set()
    used = []
    for board in boards:
        idx = ticks(board["stock"])
        require(0<=idx<len(job["stock"]) and idx not in seen and
                job["stock"][idx]["state"]=="available", "invalid listed stock")
        seen.add(idx)
        if board["parts"]:
            used.append(board)
        else:
            require(board["parts"]==[] and board["cuts"]==[] and not board.get("drops"),
                    "empty stock has a physical operation")
    return used


def admit(job, boards, clamp=0, incomplete=False):
    """Return exact raw measures only after geometric reconstruction."""
    mode = job["process"]
    bar, panel = mode == "linear", mode == "panel"
    saw = bar or panel
    k, edge = t(job["policy"]["kerf"]), t(job["policy"]["edge"])
    require(k>0 and ticks(clamp)>=0 and (bar or not clamp),"invalid kerf or clamp")
    gap = k+t(job["policy"]["web"])
    stock = job["stock"]
    items = job["parts"]
    remaining = Counter({i:p["qty"] for i,p in enumerate(items)})
    used = set()
    gross = net2 = count = cuts = full = travel = 0
    extent = 0
    for board in boards:
        idx = ticks(board["stock"])
        require(0<=idx<len(stock) and idx not in used and board["parts"], "duplicate, empty or unknown stock")
        used.add(idx)
        s = stock[idx]
        require(s["state"]=="available", "held stock")
        full += int(s["kind"]=="full")
        w,h = t(s["length"]), t(s.get("width",0.001))
        area = w*h
        gross += area
        net = 0
        margin = 0 if bar else edge
        live = edge, margin, w-2*edge-clamp, h-2*margin
        require(min(live[2:])>0,"empty stock")
        if saw:
            cells,loss,distance = replay(board, live, k, bar)
            cuts += len(board["cuts"])
            travel += distance
        else:
            require(not board["cuts"] and not board.get("drops"),"unexpected profile cut or drop")
            polygons = []
        for line,angle,x,y in board["parts"]:
            require(all(type(n) is int for n in (line,angle,x,y)), "off-grid placement or index")
            require(remaining[line]>0,"wrong line or extra copy")
            remaining[line] -= 1
            p = items[line]
            count += 1
            require(all(p.get(key)==s.get(key) for key in ("material","thickness","section")), "material mismatch")
            require(angle in (p.get("angles") or [0]), "unauthorized turn")
            if saw:
                a,b = t(p["length"]), t(p.get("width",0.001))
                if angle==90:
                    a,b=b,a
                cell = x,y,a,b
                require(cell in cells, "saw leaf mismatch")
                cells.remove(cell)
                net += 2*a*b
            else:
                width,height,amount,rings = contours(p,angle)
                right,top = x+width,y+height
                require(x>=edge and y>=edge and right<=w-edge and top<=h-edge, "outside sheet")
                polygons.append((x,y,right,top,translated(rings[0],x,y)))
                extent = max(extent,right-edge)
                net += amount
        if saw:
            drop = sum(a*b for _,_,a,b in cells)
            require(net+2*(loss+drop)==2*live[2]*live[3],"saw conservation failed")
            if "drops" in board:
                require(Counter(cells)==Counter(map(rectangle,board["drops"])), "changed offcut")
        else:
            for a,b in combinations(polygons,2):
                require(separated(a,b,gap),"profile gap or collision")
        require(0<net<=2*area, "opened area cannot cover these parts")
        net2+=net
    require(incomplete or not +remaining, "incomplete demand")
    factor = 1000 if bar else 1000000
    return dict(placed=count,requested=sum(x["qty"] for x in items),gross=gross/factor,
                net=net2/(2*factor),unused=(gross*2-net2)/(2*factor),
                gross_ticks=gross,net_twice_ticks=net2,unused_twice_ticks=gross*2-net2,
                opened=len(used),full=full,cuts=cuts if saw else None,
                travel=travel/1000 if panel else None,extent=None if saw else extent/1000)


def same_value(a,b):
    """Rust writes some whole lengths with a decimal suffix. Never equate true with one."""
    if type(a) is dict:
        return type(b) is dict and a.keys()==b.keys() and all(same_value(v,b[k]) for k,v in a.items())
    if type(a) is list:
        return type(b) is list and len(a)==len(b) and all(same_value(x,y) for x,y in zip(a,b))
    if type(a) in (int,float):
        return type(b) in (int,float) and a==b
    return type(a) is type(b) and a==b


def normalized(submitted):
    """Defaults of the review wire format used by the frozen cases."""
    source = submitted["request"]
    stock = [{"section":None,"thickness":None,"width":None,**s} for s in source["stock"]]
    parts = [{"section":None,"thickness":None,"length":None,"width":None,
              "angles":[],"outline":[],"holes":[],**p} for p in source["parts"]]
    settings = {"strategy":"optimize","objective":"material","currency":None,"handling_micros":0,
                "credit_bps":0,"min_drop_length":0,"min_drop_width":0,"stock_rules":[],"curves":[],
                "clamp_end":0,"max_stages":None,**submitted["settings"]}
    return dict(submitted,request=dict(source,stock=stock,parts=parts),settings=settings)


def check_echo(job, answer, submitted):
    require(type(answer.get("review_version")) is int and answer["review_version"]==1 and
            type(answer.get("gross_optimum_proven")) is bool, "invalid review header")
    policy = submitted["request"]["policy"]
    expected = job
    if submitted["settings"]["strategy"]=="reference" and policy["search"] in ("quick","multi"):
        expected = dict(job,policy=dict(job["policy"],search=policy["search"]))
    require(same_value(expected,submitted["request"]) and same_value(normalized(submitted),answer.get("input")),
            "review does not match the submitted input")


def amounts(object_,**expected):
    require(all(key in object_ and same_value(value,object_[key]) for key,value in expected.items()),
            "reported quantities disagree with stock and placements")


def utilization(net2,gross):
    return ((net2*10000+gross)//(2*gross))/100 if gross else None


def local_boards(job, answer, submitted=None):
    """Use the exact submitted request. Golden v1 files have no review envelope."""
    plan = answer["plan"]
    require(answer.get("plan_only") is True and plan.get("plan_only") is True,"missing plan boundary")
    require(type(plan.get("version")) is int and plan["version"]==job["version"]==1, "wrong plan version")
    if submitted is None:
        require(set(answer)=={"plan_only","plan"}, "review needs a submitted request")
    else:
        check_echo(job,answer,submitted)
        plan_id = answer.get("plan_id")
        require(type(plan_id) is str and len(plan_id)==64 and all(c in "0123456789abcdef" for c in plan_id)
                and type(answer.get("method")) is str and answer["method"].strip() and
                type(answer.get("report")) is dict, "incomplete review evidence")
        if submitted["settings"]["strategy"]=="reference":
            require(answer["method"]=="reference","wrong baseline method")
    for key in ("job_id","demand_revision","stock_revision","process","unit"):
        require(plan[key]==job[key],"wrong revision or job")
    lines = {p["id"]:i for i,p in enumerate(job["parts"])}
    stocks = {s["id"]:i for i,s in enumerate(job["stock"])}
    copies = {(p["id"],c) for p in job["parts"] for c in range(1,p["qty"]+1)}
    def consume(p):
        require(p["line"] in lines and ticks(p["copy"])>0,"unknown copy")
        line = lines[p["line"]]
        pair = p["line"],p["copy"]
        require(pair in copies and all(p[k]==job["parts"][line][k] for k in ("order","part","revision")),
                "copy identity")
        copies.remove(pair)
        return line
    boards = []
    bar = job["process"]=="linear"
    saw = bar or job["process"]=="panel"
    factor = 1000 if bar else 1000000
    clamp = t(submitted["settings"].get("clamp_end",0)) if submitted else 0
    edge = t(job["policy"]["edge"])
    gross = net2 = trim = loss = drops = 0
    for layout in plan["layouts"]:
        require(layout["stock_id"] in stocks,"unknown layout stock")
        idx = stocks[layout["stock_id"]]
        src = job["stock"][idx]
        require(all(same_value(src.get(k),layout.get(k)) for k in ("kind","material","section","thickness","length","width")),
                "reported stock differs from original")
        board = dict(stock=idx,parts=[],cuts=[],drops=[rect(b) for b in layout["offcuts"]])
        w0,h0 = t(src["length"]),t(src.get("width",.001))
        gross += w0*h0
        trim += w0*h0-(w0-2*edge-clamp)*(h0 if bar else h0-2*edge)
        content = 0
        for p in layout["placements"]:
            line,angle = consume(p),ticks(p["angle"])
            part = job["parts"][line]
            require(angle in (part.get("angles") or [0]),"unauthorized reported angle")
            x,y,w,h = rect(p["bounds"])
            if job["process"] in ("linear","panel"):
                width,height = t(part["length"]),t(part.get("width",.001))
                if angle==90:
                    width,height = height,width
                require("outline" not in p and "holes" not in p,"unexpected saw outline")
                content += 2*width*height
            else:
                width,height,area,rings = contours(part,angle)
                content += area
                actual = (p["outline"],*p["holes"])
                require(len(rings)==len(actual) and all(
                    translated(ring,x,y)==tuple((t(u),t(v)) for u,v in path)
                    for ring,path in zip(rings,actual)), "reported contour differs from original")
            require((w,h)==(width,height),"reported bounds differ from original")
            board["parts"].append((line,angle,x,y))
        for step,cut in enumerate(layout["cuts"],1):
            require(step==ticks(cut["step"]) and t(cut["kerf"])==t(job["policy"]["kerf"]),"cut sequence")
            reach = rect(cut["before"])
            loss += t(cut["kerf"])*(reach[3] if cut["axis"]=="x" else reach[2])
            board["cuts"].append((cut["axis"],t(cut["at"]),reach))
        drops += sum(a*b for _,_,a,b in board["drops"])
        net2 += content
        amounts(layout,gross=w0*h0/factor,net=content/(2*factor),utilization_pct=utilization(content,w0*h0))
        boards.append(board)
    for p in plan["unplaced"]:
        consume(p)
    require(not copies,"missing copy")
    requested = sum(p["qty"] for p in job["parts"])
    placed = sum(len(board["parts"]) for board in boards)
    full = sum(job["stock"][board["stock"]]["kind"]=="full" for board in boards)
    status = "complete" if placed==requested else "partial" if placed else "unplaced"
    require(plan.get("status")==status, "incorrect plan status")
    counts = dict(requested=requested,placed=placed,unplaced=requested-placed,stock_used=len(boards),
                  full_used=full,remnants_used=len(boards)-full)
    if job["process"] in ("linear","panel"):
        counts["cuts"] = sum(len(board["cuts"]) for board in boards)
    summary = plan["summary"]
    require(all(type(summary.get(k)) is int and summary[k]==v for k,v in counts.items()),
            "summary counts do not match dispositions")
    amounts(summary,measure_unit=job["unit"]+("" if bar else "²"),gross=gross/factor,net=net2/(2*factor),
            unused=(2*gross-net2)/(2*factor),trim=trim/factor,utilization_pct=utilization(net2,gross))
    if saw:
        amounts(summary,saw_loss=loss/factor,offcut_measure=drops/factor)
    if submitted is not None:
        from qualify import check_report
        try:
            check_report(job,answer)
        except (AssertionError,KeyError,TypeError,ValueError,ArithmeticError) as error:
            raise Rejected("invalid review balance") from error
    return boards
