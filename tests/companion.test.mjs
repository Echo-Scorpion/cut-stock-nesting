import test from 'node:test';
import assert from 'node:assert/strict';
import {connectCompanion} from '../plugin/companion.mjs';

import {example as create, reference} from '../plugin/demo/fictional.mjs';
import fs from 'node:fs';
import bridge from '../web/bridge.js';
const bytes=new WebAssembly.Module(fs.readFileSync(new URL('../web/cutstock.wasm',import.meta.url)));
const engine=bridge.loadCutstock(bytes);
const example=()=>{
  const value=create(input=>engine.review(input));
  value.host.bytes=bytes;
  return value;
};

test("a direct connection owns its planner and releases it on close",async()=>{
  const {host,calls}=example();
  delete host.review;
  assert.throws(()=>connectCompanion({...host,bytes:null}),/WebAssembly/);
  const plug=connectCompanion(host);
  assert.equal((await plug.pull(reference)).review.plan.summary.placed,5);
  plug.close();
  assert.equal(plug.current(),null);
  await assert.rejects(plug.pull(reference),/closed/);
  assert.equal(calls.length,2);
});

test('direct packet read keeps posted pieces, demand, inventory and physical bars separate',async()=>{
  const {host,calls}=example();
  const plugin=connectCompanion(host);
  const answer=await plugin.pull(reference);
  assert.deepEqual(calls[0].lookup,{job_id:'0123456789abcdef0123456789abcdef',packet_number:1});
  assert.ok(calls[0].signal instanceof AbortSignal);
  const {request,settings}=answer.review.input;
  assert.equal(request.parts[0].qty,5);
  assert.equal(request.parts[0].id,'001');
  assert.equal(request.parts[0].revision,'D');
  assert.equal(request.parts[0].order,'WO-11');
  assert.equal(request.stock.length,1);
  assert.equal(request.stock[0].id,'Bar-1');
  assert.deepEqual(settings.stock_rules[0].allowed_lines,['001']);
  assert.equal(answer.source.release_id,'REL-9');
  assert.equal(answer.source.balances[0].issued,'2');
  assert.equal(answer.source.balances[0].returned,'1');
  assert.equal(answer.source.balances[0].outstanding,'5.000');
  assert.ok(!JSON.stringify(answer).includes("fixture-planner"));
});

for(const [label,change] of [
  ['missing eligibility version',({host:h})=>delete h.getEligibilityVersion],
  ['unverified',({verified:v})=>v.state='preparation_only'],
  ['hold',({verified:v})=>v.release.state='on_hold'],
  ['operation paused',({verified:v})=>v.release.operations[0].state='paused'],
  ['expired',({verified:v})=>v.valid_until='2026-05-04T12:00:00Z'],
  ['acting user changed',({host:h})=>h.inventory.getActorSid=()=>'other'],
  ['stale stock',({view:v})=>v.freshness.is_stale=true],
  ['different generation',({view:v})=>v.generation_id='c'.repeat(64)],
  ['wrong release',({mapping:m})=>m.release_id='REL-10'],
  ['wrong quantity',({verified:v})=>v.materials.lines[0].outstanding='6'],
  ['fractional copy',({verified:v})=>Object.assign(v.materials.lines[0],{required:'5.000000001',outstanding:'4.000000001'})],
  ['missing component',({mapping:m})=>m.lines=[]],
  ['ambiguous piece',({mapping:m})=>delete m.stock[0].allowed_lines],
  ['unqualified material',({mapping:m})=>m.stock[0].part_number='PLATE'],
  ['unit guessed',({mapping:m})=>m.stock[0].unit='in'],
  ['two uses of component',({mapping:m})=>m.lines.push({...m.lines[0]})],
]){
  test('blocks '+label+' before solving',async()=>{
    const state=example();let attempts=0;
    change(state);
    state.host.review=()=>{attempts++;};
    const p=connectCompanion(state.host);
    await assert.rejects(p.pull(reference));
    assert.equal(attempts,0);assert.equal(p.current(),null);
  });
}
test('a hold during the solve withdraws the result even at the same generation',async()=>{
  const {host,mapping}=example();
  const run=host.review;host.review=input=>{mapping.stock[0].row.state='held';return run(input)};
  const p=connectCompanion(host);
  await assert.rejects(p.pull(reference),/changed/);
  assert.equal(p.current(),null);
});
test('late replies and actor changes cannot keep a preview current',async()=>{
  const {host,verified,view}=example();
  let resume,started;
  const first=new Promise(r=>{started=r});
  const wait=new Promise(r=>{resume=r});
  const old=host.workOrders.inspectPacket;
  host.workOrders.inspectPacket=async(...args)=>{
    host.workOrders.inspectPacket=old;
    started();
    await wait;
    return verified;
  };
  const p=connectCompanion(host);
  const a=p.pull(reference);await first;
  const b=await p.pull(reference);
  resume();
  await assert.rejects(a,{name:'AbortError'});
  assert.equal(p.current(),b);
  view.generation_id='d'.repeat(64);
  assert.equal(p.current(),null);
});
test('preview eligibility expires and mutated reports are withdrawn',async()=>{
  const {host}=example();let clock=host.now();
  host.now=()=>clock;
  const p=connectCompanion(host);
  const a=await p.pull(reference);
  a.review.plan.status='invented';
  assert.equal(p.current(),null);
  await p.pull(reference);
  clock+=120000;
  assert.equal(p.current(),null);
});

for(const [label,change] of [
  ['work orders behind the stock snapshot',({host})=>{
    const read=host.workOrders.getSnapshot;
    host.workOrders.getSnapshot=()=>{
      const s=read();s.basis.generation_id='f'.repeat(64);return s;
    };
  }],
  ['empty eligibility balance',({view})=>view.result.items[0].planning_eligible_on_hand=0],
  ['ambiguous physical identity',({mapping:m})=>m.stock.push(structuredClone(m.stock[0]))],
  ['late material observations',({verified:v})=>v.materials.observed_at='2026-05-04T12:00:01Z'],
  ['disabled source check',({view})=>view.source_check.overdue=true],
  ['an unaccounted reservation',({mapping:m})=>m.stock[0].allowed_lines=['ELSEWHERE']],
  ['line with override count',({mapping:m})=>m.lines[0].row.qty=6],
  ['unknown component revision',({mapping:m})=>delete m.lines[0].row.revision],
  ['missing allocation authority',({mapping:m})=>delete m.stock_revision],
  ['stock rules supplied twice',({mapping:m})=>m.settings={stock_rules:[]}],
]){
  test('withholds '+label,async()=>{
    const fixture=example();change(fixture);let plans=0;
    const original=fixture.host.review;
    fixture.host.review=input=>{plans++;return original(input);};
    const plug=connectCompanion(fixture.host);
    await assert.rejects(plug.pull(reference));
    assert.equal(plans,0);assert.equal(plug.current(),null);
  });
}
test('a renewed observation is distinct from changed manufacturing evidence',async()=>{
  const {host,verified}=example();
  const original=host.review;
  host.review=input=>{
    verified.materials.observed_at='2026-05-04T11:59:59Z';
    verified.observed_at='2026-05-04T11:59:59Z';
    return original(input);
  };
  const plug=connectCompanion(host);
  assert.equal((await plug.pull(reference)).review.plan.summary.placed,5);
});
test('one valid proposal for another policy cannot be displayed as the requested one',async()=>{
  const {host}=example();
  host.review=input=>{input.request.policy.kerf=5;return engine.review(input);};
  const plug=connectCompanion(host);
  await assert.rejects(plug.pull(reference));
  assert.equal(plug.current(),null);
});
test('posted length stays separate from an authorized whole operation count',async()=>{
  const {host,verified,mapping}=example();
  verified.components[0].uom=verified.materials.lines[0].uom=mapping.lines[0].uom='FT';
  Object.assign(mapping.lines[0],{basis:'operation_count',copies:2,authority_revision:'CONV-5'});
  const p=connectCompanion(host);
  const a=await p.pull(reference);
  assert.equal(a.review.plan.summary.requested,2);
  assert.equal(a.source.balances[0].outstanding,'5.000');
  assert.equal(a.source.lines[0].authority_revision,'CONV-5');
  assert.equal(a.source.lines[0].uom,'FT');
  delete mapping.lines[0].authority_revision;
  await assert.rejects(p.pull(reference));
});
for(const [label,change] of [
  ["operation hold",s=>s.verified.release.operations[0].state="on_hold"],
  ["held physical bar",s=>s.mapping.stock[0].row.state="held"],
  ["revoked reservation",s=>s.mapping.stock[0].allowed_lines=[]],
  ["geometry revision",s=>s.mapping.geometry_revision="G-NEW"],
  ["newer overdue source",s=>s.host.inventory.getSource=()=>({...s.view,
    source_check:{...s.view.source_check,checked_at:"2026-05-04T11:59:55Z",overdue:true}})],
  ["different source generation",s=>s.host.inventory.getSource=()=>({...s.view,generation_id:"c".repeat(64)})],
]){
  test("withdraws "+label+" even with unchanged Inventory view",async()=>{
    const state=example();
    const p=connectCompanion(state.host);
    await p.pull(reference);
    change(state);
    assert.equal(p.current()===null,true);
    if(label.includes("source"))await assert.rejects(p.pull(reference));
  });
}

for(const [problem,change] of [
  ["duplicate ID with a conflicting hold",({verified:v})=>{
    const ops=v.release.operations;
    ops.push({...ops[0],state:"on_hold"});
  }],
  ["missing ID on both sides",({verified:v,mapping:m})=>{
    delete v.release.operations[0].operation_id;
    delete m.operation_id;
  }],
  ["blank ID on both sides",({verified:v,mapping:m})=>{
    v.release.operations[0].operation_id=m.operation_id=" ";
  }],
  ["two ready operations with one ID",({verified:v})=>{
    const ops=v.release.operations;
    ops.push({...ops[0]});
  }]
]){
  test("withdraws before planning on "+problem,async()=>{
    const fixture=example();
    const {host}=fixture;
    let plans=0;
    const run=host.review;
    host.review=input=>{plans++;return run(input);};
    const plug=connectCompanion(host);
    try{
      const current=await plug.pull(reference);
      assert.equal(plug.current(),current);
      change(fixture);
      await assert.rejects(plug.pull(reference),/operation/i);
      assert.equal(plug.current(),null);
      assert.equal(plans,1);
    }finally{plug.close();}
  });
}

test("a different held operation does not block the selected in-progress cut",async()=>{
  const {host,verified}=example();
  const ops=verified.release.operations;
  ops[0].state="in_progress";
  ops.unshift({...ops[0],operation_id:"20",state:"on_hold"});
  const plug=connectCompanion(host);
  try{
    const answer=await plug.pull(reference);
    assert.equal(answer.source.operation_id,"10");
    assert.equal(answer.review.plan.summary.placed,5);
  }finally{plug.close();}
});

test("an operation hold during the second geometry read invalidates the pull",async()=>{
  const {host,verified}=example();
  const read=host.resolveCutList;
  let n=0;
  host.resolveCutList=async input=>{
    const mapped=await read(input);
    if(++n===2)verified.release.operations[0].state="on_hold";
    return mapped;
  };
  const p=connectCompanion(host);
  await assert.rejects(p.pull(reference),/changed|hold/);
  assert.equal(p.current(),null);
});

test("cancellation settles before the host's shared inventory read",async()=>{
  const {host,calls}=example();
  const controller=new AbortController();
  let release;
  host.inventory.refreshForPlanning=()=>new Promise(resolve=>{release=resolve;});
  const p=connectCompanion(host);
  const result=p.pull(reference,controller.signal).then(()=>"accepted",e=>e.name);
  controller.abort();
  const state=await Promise.race([result,new Promise(r=>setImmediate(()=>r("still pending")))]);
  release(true);
  assert.equal(state,"AbortError");
  assert.equal(calls.length,0);
  assert.equal(p.current(),null);
});

test("component exclusions remain distinct from the same part being cut",async()=>{
  const {host,mapping,verified}=example();
  verified.components.push({...verified.components[0],item_number:"020",component_number:2});
  verified.materials.lines.push({...verified.materials.lines[0],component_number:2});
  mapping.lines.push({basis:"outside_operation",component_number:2,item_number:"020",
    uom:"EA",part_number:"RAIL",reason:"Bought out finished"});
  const result=await connectCompanion(host).pull(reference);
  assert.equal(result.review.plan.summary.requested,5);
  assert.equal(result.source.lines[0].copies,5);
  assert.equal(result.source.lines[1].item_number,"020");
  assert.equal(result.source.lines[1].reason,"Bought out finished");
});

// A trusted in-process engine audits geometry. The host also needs to detect
// a broken transport or stale report joined to an otherwise correct request.
for(const [problem,alter] of [
  ["duplicate copy",r=>r.plan.layouts[0].placements[1].copy=1],
  ["omitted piece",r=>r.plan.layouts[0].placements.pop()],
  ["wrong line revision",r=>r.plan.layouts[0].placements[0].revision="X"],
  ["unauthorized turn",r=>r.plan.layouts[0].placements[0].angle=90],
  ["unmeasured bar",r=>r.plan.layouts[0].stock_id="other"],
  ["reordered cuts",r=>r.plan.layouts[0].cuts.reverse()],
  ["wrong live cut source",r=>r.plan.layouts[0].cuts[1].before.x+=3],
  ["shifted kerf",r=>r.plan.layouts[0].cuts[0].at+=1],
  ["false offcut",r=>r.plan.layouts[0].offcuts[0].length+=1],
  ["wrong order allocation",r=>r.report.orders[0].lines[0].placed--],
  ["other proposal's offcut",r=>r.report.stock[0].drops[0].reference="elsewhere/1/1"],
  ["false gross",r=>r.plan.summary.gross=1],
  ["inconsistent status",r=>r.plan.status="unplaced"],
]){
  test("reject intact request with "+problem,async()=>{
    const {host}=example();
    host.review=input=>{const r=engine.review(input);alter(r);return r;};
    const p=connectCompanion(host);
    await assert.rejects(p.pull(reference),/inconsistent|evidence|proposal|check/i);
    assert.equal(p.current(),null);
  });
}

test('an invalid printed ID never triggers a network-capable read',async()=>{
  const {host}=example();
  let refresh=0;host.inventory.refreshForPlanning=async()=>{refresh++;return true;};
  const p=connectCompanion(host);
  await assert.rejects(p.pull('WO-'+('0'.repeat(32))+'-001'));
  assert.equal(refresh,0);
});
