"use strict";
const assert=require("node:assert/strict");
const fs=require("node:fs");
const vm=require("node:vm");
const test=require("node:test");
const {loadCutstock}=require("../web/bridge.js");
const engine=loadCutstock(fs.readFileSync("web/cutstock.wasm"));
const program=fs.readFileSync("web/review.js","utf8");
const sample=()=>JSON.parse(fs.readFileSync("examples/02-tube-bundle/input.json","utf8"));
function start(input){
  const context=vm.createContext({engine,structuredClone,job:input,mode:"linear",workspace:{linear:{
    job:input,alternatives:{},settings:{}
  }},message(){},refresh(){},$(){return {querySelector:()=>null}}});
  const run=text=>vm.runInContext(text,context);
  run(program);
  run('let plan,report,sheetIndex,step,selected;installResult(workspace[mode],runnerResult(envelope()));'+
    'function runnerResult(input){return JSON.parse(engine.reviewText(JSON.stringify(input)))}'+
    'for(const key of alternativeKeys()){const w=workspace[mode];'+
    'if(!w.alternatives[key]) w.alternatives[key]=runnerResult(alternativeInput(key));}');
  return run;
}

test("a comparison round trip restores the actual optimized input, including a quick fallback",()=>{
  const job=sample();
  job.policy.search="quick";
  const run=start(job);
  const original=run("review.plan_id");
  run('useAlternative("multi");useAlternative("optimize")');
  assert.equal(run("job.policy.search"),"quick");
  assert.equal(run("runnerResult(envelope()).plan_id"),original);
});

test("a gross comparison uses the exact stock records and names the extra full bar",()=>{
  const job=sample();
  job.parts.length=1;
  job.stock[0].kind="remnant";
  job.stock[1].length=3800;
  job.stock[2].length=4100;
  const run=start(job);
  const text="Gross first uses 2,200 mm less stock than Optimized and opens 1 extra full bar.";
  assert.equal(run("materialTradeoff(workspace[mode].alternatives)"),text);
  run('useAlternative("gross")');
  assert.equal(run("materialTradeoff(workspace[mode].alternatives)"),text);
  run('workspace[mode].alternatives.gross.plan.summary.unplaced=1');
  assert.equal(run("materialTradeoff(workspace[mode].alternatives)"),"");
});

test("stock savings preserve half-square-tick differences and exclude unchanged proposals",()=>{
  const run=start(sample());
  const results=run(`
    (()=>{
      const make=(gross,full)=>({
        report:{stock:[{gross}]},
        plan:{process:"laser",summary:{unplaced:0,requested:3,placed:3,measure_unit:"mm²",full_used:full}}
      });
      const optimize=make("9999999999.0000005",0),gross=make("9999999999",2);
      return [materialTradeoff({optimize,gross}),materialTradeoff({optimize,gross:optimize}),
        materialTradeoff({optimize}),materialTradeoff({optimize:gross,gross:optimize})];
    })()`);
  assert.deepEqual([...results],["Gross first uses 0.0000005 mm² less stock than Optimized and opens 2 extra full sheets.","","",""]);
});

test("gross-first is a reversible comparison on the same physical stock",()=>{
  const job=sample();
  job.policy.prefer_remnants=true;
  job.stock[0].kind="remnant";
  const run=start(job);
  const original=run("review.plan_id");
  assert.ok(run('alternativeKeys().includes("gross")'));
  run('useAlternative("gross")');
  assert.equal(run("job.policy.prefer_remnants"),false);
  assert.equal(run("identity()"),"gross");
  assert.equal(run("runnerResult(envelope()).plan_id===review.plan_id"),true);
  assert.deepEqual(JSON.parse(run("JSON.stringify(review.input.request.stock.map(s=>s.id))")),job.stock.map(s=>s.id));
  run('useAlternative("optimize")');
  assert.equal(run("job.policy.prefer_remnants"),true);
  assert.equal(run("runnerResult(envelope()).plan_id"),original);
});

test("a duplicate or escaped duplicate key cannot be hidden by parsing a saved review",()=>{
  const run=start(sample());
  const saved=run("JSON.stringify(review)");
  assert.equal(run("parseJob("+JSON.stringify(saved)+").saved.plan_id===review.plan_id"),true);
  const edited=saved.replace('"qty":','"q\\u0074y":72,"qty":');
  assert.notEqual(edited,saved);
  assert.throws(()=>run("parseJob("+JSON.stringify(edited)+")"),/repeat|duplicate/i);
});

function sourceCheck(){
  const run=start(sample());
  run('let section="parts";const family=x=>x;const performance={mark(){}};'+
      'runner={review:async x=>runnerResult(x),cancel(){}};'+
      'const saved=structuredClone(review);const text=JSON.stringify(job);');
  return run;
}

test("separate current job is mandatory for a checked source and both import orders work",async()=>{
  for(const expr of ["[text,JSON.stringify(saved)]","[JSON.stringify(saved),text]"]){
    const run=sourceCheck();
    await run("checkAgainstSource(async()=>"+expr+")");
    assert.equal(run("workspace[mode].matchedSource"),true);
    assert.equal(run("review.plan_id"),run("saved.plan_id"));
  }
  for(const expr of ["[text,text]","[JSON.stringify(saved),JSON.stringify(saved)]","[text,'{']"]){
    const run=sourceCheck();
    await run("checkAgainstSource(async()=>"+expr+")");
    assert.equal(run("workspace[mode].withdrawn"),true);
    assert.equal(run("plan"),null);
    assert.equal(run("Object.keys(workspace[mode].alternatives).length"),0);
  }
});

test("a hold, an edit, new terms or a new revision withdraws the previous plan and comparisons",async()=>{
  for(const edit of ['j.stock_revision="INV-OTHER"','j.demand_revision="NEW"','j.stock[0].state="held"',
                     'j.parts[0].qty++','j.parts[0].revision="NOT-A"','j.policy.kerf=3.125','j.job_id="WRONG"']){
    const run=sourceCheck();
    await run("checkAgainstSource(async()=>{const j=JSON.parse(text);"+edit+"; return [JSON.stringify(j)]},saved)");
    assert.equal(run("workspace[mode].withdrawn"),true,edit);
    assert.equal(run("plan"),null,edit);
    assert.equal(run("!!workspace[mode].matchedSource"),false,edit);
    assert.equal(run("Object.keys(workspace[mode].alternatives).length"),0,edit);
  }
});

test("a failed ordinary read releases a pending source check and never restores its late result",async()=>{
  const run=sourceCheck();
  run('let done,err;message=x=>{err=x};const pending=checkAgainstSource(()=>new Promise(ok=>{done=ok}),saved)');
  await run('readForEditor(async()=>{throw Error("Unreadable")},()=>{throw Error("Unexpected install")})');
  assert.equal(run("err"),"Unreadable");
  assert.equal(run("workspace[mode].checkingFile"),false);
  assert.equal(run("workspace[mode].withdrawn"),true);
  await run("done([text]);pending");
  assert.equal(run("plan"),null);
});

test("a slow file error cannot obscure a newer checked proposal",async()=>{
  const run=sourceCheck();
  run('let fail,err;message=x=>{err=x};const pending=readForEditor(()=>new Promise((_,reject)=>{fail=reject}))');
  await run("checkAgainstSource(async()=>[text],saved)");
  await run('fail(Error("Obsolete error"));pending');
  assert.equal(run("workspace[mode].matchedSource"),true);
  assert.notEqual(run("err"),"Obsolete error");
});

test("source check immediately hides an old result, and a late file cannot replace a newer edit",async()=>{
  const run=sourceCheck();
  run('let done;const readingSource=checkAgainstSource(()=>new Promise(resolve=>{done=resolve}),saved)');
  assert.equal(run("plan"),null);
  assert.equal(run("review"),null);
  await run('commit({...job,stock_revision:"LATEST"},{dirty:false})');
  await run('done([text]);readingSource');
  assert.equal(run("plan.stock_revision"),"LATEST");
  assert.equal(run("!!workspace[mode].matchedSource"),false);
});
