"""Optional PackingSolver bridge. Only standard single-material fixtures."""
from pathlib import Path
import sys

from admission import opened_bins, require, rotated, t
from cases import ROOT

sys.path.insert(0, str(ROOT/"target/competitors/packing"))
from packingsolver import onedimensional as bars, rectangleguillotine as panels, irregular as profiles


def setup(job, clamp=0, objective=None, pad=0, queue=128, seconds=1, anytime=False):
    m = {"linear":bars, "panel":panels}.get(job["process"],profiles)
    builder = m.InstanceBuilder()
    stock = [(i,s) for i,s in enumerate(job["stock"]) if s["state"]=="available"]
    require(stock,"no physical stock")
    priority = job["policy"]["prefer_remnants"]
    sizes = [t(s["length"])*t(s.get("width",0.001)) for i,s in stock]
    different = len(set(sizes))>1 or priority and len(set(s["kind"] for i,s in stock))>1
    if not objective:
        objective = "VariableSizedBinPacking" if different else ("BinPackingWithLeftovers" if m==panels else "BinPacking")
    builder.set_objective(getattr(m.Objective,objective))
    k,e = t(job["policy"]["kerf"]),t(job["policy"]["edge"])
    if m == panels:
        builder.set_cut_thickness(k)
        builder.set_number_of_stages_unlimited()
        builder.set_first_stage_orientation(m.CutOrientation.Any)
        builder.set_cut_type(m.CutType.NonExact)
    else:
        builder.set_item_item_minimum_spacing(k+t(job["policy"]["web"])+pad)
    for (_,s),gross in zip(stock,sizes):
        w,h = t(s["length"])-2*e-clamp,t(s.get("width",0))-2*e
        options = dict(copies=1)
        if different:
            options["cost"] = gross+((1+sum(sizes)) if priority and s["kind"]=="full" else 0)
        if m==bars:
            builder.add_bin_type(w,**options)
        elif m==panels:
            builder.add_bin_type(w,h,**options)
        else:
            builder.add_bin_type(profiles.build_rectangle(w,h),**options)
    for p in job["parts"]:
        qty=p["qty"]
        if m==bars:
            builder.add_item_type(t(p["length"]),copies=qty)
        elif m==panels:
            w,h = t(p["length"]),t(p["width"])
            if p["angles"]==[90]:
                w,h=h,w
            builder.add_item_type(w,h,oriented=len(p["angles"])==1,copies=qty)
        else:
            # Openings are reserved. Restore originals when measuring material.
            points = [[t(x),t(y)] for x,y in p["outline"]]
            if sum(x*v-y*u for (x,y),(u,v) in zip(points,points[1:]+points[:1]))<0:
                points.reverse()
            shape=profiles.build_shape(points)
            builder.add_item_type(shape,allowed_rotations=[(a,a,False) for a in p["angles"]],copies=qty)
    instance = builder.build()
    params = m.OptimizeParameters()
    params.time_limit=seconds
    params.verbosity_level=0
    params.optimization_mode=m.OptimizationMode.Anytime if anytime else m.OptimizationMode.NotAnytimeSequential
    if queue:
        params.use_tree_search=True
        params.not_anytime_tree_search_queue_size=queue
    return m,instance,params,stock


def bar_layout(job,s,bin_,board,k,e,clamp):
    cursor = e
    end = t(s["length"])-e-clamp
    for item in bin_.items:
        require(e+item.start==cursor,"bar spacing differs")
        line = item.item_type_id
        finish = cursor+t(job["parts"][line]["length"])
        board["parts"].append((line,0,cursor,0))
        if finish!=end:
            require(end-finish>=k,"extra tail shorter than kerf")
            board["cuts"].append(("x",finish,(cursor,0,end-cursor,1)))
            cursor=finish+k
        else:
            cursor=end


def panel_layout(job,s,bin_,board,k,e):
    nodes = bin_.nodes
    seen = set()

    def visit(index):
        require(index not in seen,"repeated guillotine node")
        seen.add(index)
        n = nodes[index]
        if not n.children:
            line=n.item_type_id
            if line>=0:
                p=job["parts"][line]
                a,b=t(p["length"]),t(p["width"])
                angles=[angle for angle in p["angles"]
                        if (n.r-n.l,n.t-n.b)==((a,b) if not angle else (b,a))]
                require(angles,"panel orientation mismatch")
                board["parts"].append((line,angles[0],n.l+e,n.b+e))
            return
        rows=[nodes[i] for i in n.children]
        vertical=all(r.b==n.b and r.t==n.t for r in rows)
        require(vertical or all(r.l==n.l and r.r==n.r for r in rows),
                "children do not span the live region")
        x,y=n.l,n.b
        for i,child in enumerate(rows):
            require((child.l,child.b)==(x,y),"children have an unreported gap")
            at=child.r if vertical else child.t
            end=n.r if vertical else n.t
            if at!=end:
                require(end>=at+k, "incomplete panel kerf")
                board["cuts"].append(("x" if vertical else "y",at+e,(x+e,y+e,n.r-x,n.t-y)))
                if vertical:
                    x=at+k
                else:
                    y=at+k
            else:
                require(i==len(rows)-1,"extra child beyond edge")
                x,y=n.r,n.t
        require(x==n.r if vertical else y==n.t,"unclassified panel tail")
        for child in n.children:
            visit(child)
    root = nodes[0]
    require((root.l,root.b,root.r,root.t)==(0,0,t(s["length"])-2*e,t(s["width"])-2*e),
            "different trim or root bounds")
    visit(0)
    require(len(seen)==len(nodes),"disconnected cutting tree")


def profile_item(job,line,angle,dx,dy,e):
    a=round(angle)%360
    require(abs(angle-round(angle))<1e-6 and a in job["parts"][line]["angles"],"unauthorized turn")
    outer=rotated(job["parts"][line],a)[0]
    # The external translation applies to the rotated source origin.
    return (line,a,round(dx)+min(x for x,_ in outer)+e,round(dy)+min(y for _,y in outer)+e)


def solve(job,clamp=0,**options):
    m,instance,params,stock=setup(job,clamp,**options)
    result=m.optimize(instance,params)
    solution=result.solution
    require(solution is not None,"no external answer")
    k,e=t(job["policy"]["kerf"]),t(job["policy"]["edge"])
    boards=[]
    for i in range(solution.number_of_different_bins()):
        b=solution.bin(i)
        require(b.copies==1,"ambiguous physical stock multiplicity")
        require(0<=b.bin_type_id<len(stock),"unknown external bin")
        idx,s=stock[b.bin_type_id]
        board=dict(stock=idx,parts=[],cuts=[])
        if m==bars:
            bar_layout(job,s,b,board,k,e,clamp)
        elif m==panels:
            panel_layout(job,s,b,board,k,e)
        else:
            for p in b.items:
                require(not p.mirror,"mirrored placement")
                board["parts"].append(profile_item(job,p.item_type_id,p.angle,p.bl_corner.x,p.bl_corner.y,e))
        boards.append(board)
    return opened_bins(job,boards)
