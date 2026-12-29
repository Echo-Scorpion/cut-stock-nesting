"""Independent acceptance checks. Requires Shapely 2 for polygon tests only."""
from collections import Counter
from math import isclose
from pathlib import Path
import json

ROOT = Path(__file__).resolve().parents[1]

def ticks(value):
    return round(1000 * value)

def box(r):
    return ticks(r["x"]),ticks(r.get("y",0)),ticks(r["length"]),ticks(r.get("width",0.001))

def inspect(job,plan):
    if not __debug__:
        raise RuntimeError("Run this checker without Python optimization.")
    assert plan['plan_only'] and plan['status']!='invalid'
    for k in ('unit','process','version','job_id','demand_revision','stock_revision'):
        assert plan[k]==job[k]
    mode=job['process']
    bar=mode=='linear'
    flat=mode not in ('linear','panel')
    edge=ticks(job['policy']['edge'])
    kerf=ticks(job['policy']['kerf'])
    gap=(kerf+ticks(job['policy']['web']))/1000
    items={p['id']:p for p in job['parts']}
    stock={s['id']:s for s in job['stock']}
    demand={(p['id'],c) for p in job['parts'] for c in range(1,p['qty']+1)}
    used=set()
    net=gross=loss=drop=trim=0
    for board in plan['layouts']:
        key=board['stock_id']
        assert key not in used
        used.add(key)
        s=stock[key]
        assert s['state']=='available' and board['placements']
        for attr in ('length','width','material','section','thickness','kind'):
            assert board.get(attr)==s.get(attr)
        if flat:
            assert not board['cuts'] and not board['offcuts']
        w=ticks(s['length'])
        h=ticks(s.get('width',.001))
        e=0 if bar else edge
        scale=1000 if bar else 1000000
        gross+=w*h/scale
        trim+=(w*h-(w-2*edge)*(h-2*e))/scale
        cells=Counter({(edge,e,w-2*edge,h-2*e):1})
        for index,cut in enumerate(board['cuts'],1):
            assert not flat and cut['step']==index and ticks(cut['kerf'])==kerf
            before=box(cut['before'])
            assert cells[before]>0
            cells[before]-=1
            x,y,a,b=before
            at=ticks(cut['at'])
            if cut['axis']=='x':
                assert x<at<=x+a-kerf
                cells[x,y,at-x,b]+=1
                if x+a>at+kerf:
                    cells[at+kerf,y,x+a-at-kerf,b]+=1
                loss+=kerf*b/scale
            else:
                assert not bar and cut['axis']=='y' and y<at<=y+b-kerf
                cells[x,y,a,at-y]+=1
                if y+b>at+kerf:
                    cells[x,at+kerf,a,y+b-at-kerf]+=1
                loss+=kerf*a/scale
        envelopes=[]
        this_net=0
        for placement in board['placements']:
            line=placement['line']
            demand.remove((line,placement['copy']))
            original=items[line]
            for name in ('order','part','revision'):
                assert placement[name]==original[name]
            for field in ('material','section','thickness'):
                assert s.get(field)==original.get(field)==board.get(field)
            angle=placement['angle']
            assert angle in (original.get('angles') or [0])
            x,y,a,b=box(placement['bounds'])
            assert edge<=x and x+a<=w-edge and e<=y and y+b<=h-e
            if flat:
                from shapely.geometry import Polygon
                from shapely.affinity import rotate,translate
                actual=Polygon(placement['outline'],placement['holes'])
                source=Polygon(original['outline'],original.get('holes', []))
                turned=rotate(source,angle,origin=(0,0))
                expected=translate(turned,x/1000-turned.bounds[0],y/1000-turned.bounds[1])
                assert actual.is_valid and actual.symmetric_difference(expected).area<1e-7
                external=Polygon(placement['outline'])
                assert tuple(map(ticks,external.bounds))==(x,y,x+a,y+b)
                for other in envelopes:
                    assert external.distance(other)+1e-8>=gap
                envelopes.append(external)
                this_net+=source.area
            else:
                length,width=ticks(original['length']),ticks(original.get('width',.001))
                assert (a,b)==((width,length) if angle==90 else (length,width))
                assert cells[x,y,a,b]>0
                cells[x,y,a,b]-=1
                this_net+=a*b/scale
        net+=this_net
        assert isclose(this_net,board['net'],abs_tol=1e-6)
        assert isclose(w*h/scale,board['gross'],abs_tol=1e-6)
        assert abs(board['utilization_pct']-100*this_net/(w*h/scale))<.0050001
        if not flat:
            assert +cells==Counter(box(r) for r in board['offcuts'])
            drop+=sum(a*b*n for (_,_,a,b),n in cells.items())/scale
    for u in plan['unplaced']:
        demand.remove((u['line'],u['copy']))
        for attr in ('order','part','revision'):
            assert u[attr]==items[u['line']][attr]
        assert u['reason']
    assert not demand
    m=plan['summary']
    assert len(used)==m['stock_used']
    assert m['remnants_used']==sum(stock[key]['kind']=='remnant' for key in used)
    assert m['full_used']==m['stock_used']-m['remnants_used']
    assert m['requested']==sum(p['qty'] for p in items.values())
    assert m['unplaced']==len(plan['unplaced'])==m['requested']-m['placed']
    assert plan['status']==('complete' if m['unplaced']==0 else 'partial' if m['placed'] else 'unplaced')
    for name,amount in [('gross',gross),('net',net),('unused',gross-net),('trim',trim)]:
        assert isclose(m[name],amount,abs_tol=1e-6),(name,m[name],amount)
    if gross:assert abs(m['utilization_pct']-100*net/gross)<.0050001
    else:assert m['utilization_pct'] is None
    if not flat:
        assert m['cuts']==sum(len(b['cuts']) for b in plan['layouts'])
        assert isclose(loss,m['saw_loss'],abs_tol=1e-6)
        assert isclose(drop,m['offcut_measure'],abs_tol=1e-6)
        assert isclose(gross,net+loss+drop+trim,abs_tol=1e-6)

if __name__=='__main__':
    good=0
    for answer in sorted((ROOT/'expected').glob('*.json')):
        plan=json.loads(answer.read_text(encoding='utf-8'))
        if plan['status']=='invalid':
            continue
        packet=ROOT/'examples'/answer.stem/'input.json'
        inspect(json.loads(packet.read_text(encoding='utf-8')),plan)
        good+=1
    assert good
    print(f"Validated {good} well-formed layouts and shortfalls using independent checks.")
