"use strict";
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const assert = require("node:assert/strict");
const {loadCutstock} = require("../web/bridge.js");
const {parseProfileDXF} = require("../web/dxf.js");
const {parseCutList} = require("../web/cutlist.js");
const at = (...segments) => path.resolve(__dirname, "..", ...segments);
const read = (...segments) => fs.readFileSync(at(...segments), "utf8");
const dxf = read("samples", "bracket-in.dxf").replace(/\r\n/g,"\n");
const bytes = fs.readFileSync(at("web", "cutstock.wasm"));
const engine = loadCutstock(bytes);

test("two rail orders fill 33 bars and withdraw the three slots of a held bar",()=>{
  const job=JSON.parse(read("samples","paired-rails.json"));
  const full=engine.review(job);
  assert.equal(full.method,"bar_patterns");
  assert.equal(full.plan.summary.placed,99);
  assert.equal(full.plan.summary.cuts,66);
  assert.equal(full.plan.summary.offcut_measure,0);
  job.request.stock[8].state="held";
  const held=engine.review(job);
  assert.equal(held.plan.summary.placed,96);
  assert.equal(held.plan.summary.cuts,64);
  assert.equal(held.gross_optimum_proven,false);
  assert.ok(!held.plan.layouts.some(row=>row.stock_id==="RB-09"));
  assert.deepEqual(held.plan.unplaced.map(row=>[row.line,row.copy]),[["A",33],["B",65],["B",66]]);
});

test("one fewer short rail leaves a single 299 mm offcut on 33 bars",()=>{
  const job=JSON.parse(read("samples","paired-rails.json"));
  job.request.parts.find(part=>part.id==="B").qty=65;
  const result=engine.review(job);
  const {summary,layouts}=result.plan;
  assert.equal(summary.requested,98);
  assert.equal(summary.placed,98);
  assert.equal(summary.stock_used,33);
  assert.equal(summary.cuts,66);
  assert.equal(summary.trim,33*29);
  assert.equal(summary.offcut_measure,299);
  assert.deepEqual(layouts.flatMap(bar=>bar.offcuts.map(tail=>tail.length)),[299]);
  assert.equal(result.method,"bar_patterns");
  assert.equal(result.gross_optimum_proven,true);
});

test("two rail orders can leave ten tails without losing copies",()=>{
  const job=JSON.parse(read("samples","paired-rails.json"));
  const [long,short]=job.request.parts;
  long.qty=23;
  // The long rails each share a flush bar with two shorts. The remaining
  // thirty shorts need ten three-cut bars with one 99 mm offcut apiece.
  for(const qty of [76,80]){
    short.qty=qty;
    const result=engine.review(job);
    const {summary,layouts,unplaced,search}=result.plan;
    assert.equal(summary.placed,99);
    assert.equal(summary.stock_used,33);
    assert.equal(summary.cuts,76);
    assert.equal(summary.offcut_measure,990);
    assert.deepEqual(layouts.flatMap(b=>b.offcuts.map(t=>t.length)),Array(10).fill(99));
    assert.equal(result.gross_optimum_proven,qty===76);
    assert.equal(search.budget_reached,false);
    assert.deepEqual(unplaced.map(p=>[p.line,p.copy]),
      Array.from({length:qty-76},(_,i)=>["B",77+i]));
  }
});

test("two-length orders at the 512-copy limit use all 64 legal tails",()=>{
  const {request,settings}=JSON.parse(read("samples","paired-rails.json"));
  const bar=request.stock[0];
  request.stock=Array.from({length:64},(_,i)=>({...bar,id:"B"+i}));
  Object.assign(request.parts[0],{length:139,qty:256});
  Object.assign(request.parts[1],{length:104,qty:256});
  // 140 and 105 are multiples of 35. At most 980 of 1,000 mm can
  // be occupied including kerfs, and 4 of each reach that bound.
  const result=engine.review({review_version:1,request,settings});
  const {summary,layouts}=result.plan;
  assert.equal(summary.placed,512);
  assert.equal(summary.stock_used,64);
  assert.equal(summary.cuts,512);
  assert.deepEqual(layouts.flatMap(b=>b.offcuts.map(t=>t.length)),Array(64).fill(19));
  assert.equal(result.gross_optimum_proven,true);
});

test("the two-length supply bound is widened before limiting to a 32-bit copy count",()=>{
  const {request,settings}=JSON.parse(read("samples","paired-rails.json"));
  settings.clamp_end=0;
  request.policy.edge=0;
  request.policy.kerf=0.001;
  const bar=request.stock[0];
  request.stock=Array.from({length:64},(_,i)=>({...bar,id:"B"+i,length:67108.879}));
  Object.assign(request.parts[0],{length:0.002,qty:256});
  Object.assign(request.parts[1],{length:0.001,qty:256});
  // In ticks the spare supply after 512 short slots is exactly 2^32.
  assert.equal(64*(67108879+1)-512*2,2**32);
  const result=engine.review({review_version:1,request,settings});
  assert.equal(result.method,"bar_patterns");
  assert.equal(result.plan.summary.placed,512);
  assert.equal(result.plan.summary.stock_used,1);
  assert.equal(result.plan.summary.cuts,512);
  assert.equal(result.gross_optimum_proven,true);
});

test("a reservation chain reassigns both lengths through line 128 and bar 64",()=>{
  const job=JSON.parse(read("samples","paired-rails.json"));
  const {request,settings}=job;
  const [long,short]=request.parts,bar=request.stock[0];
  // Each usable 43 mm bar can be filled by four 6 mm and four 3 mm
  // pieces, with seven cuts. Each line supplies four copies.
  request.parts=Array.from({length:128},(_,i)=>({
    ...(i<64?long:short),id:"L"+i,qty:4,length:i<64?6:3
  }));
  request.stock=Array.from({length:64},(_,i)=>({...bar,id:"S"+i,length:72}));
  settings.stock_rules=request.stock.map((s,i)=>{
    // On the last three bars the first two lines initially take 61 and
    // 62. The last line needs one of them, so line 62 must move to 63.
    const lines=i<61?[i]:[[61,63],[61,62,63],[62]][i-61];
    return {stock_id:s.id,allowed_lines:lines.flatMap(n=>["L"+n,"L"+(64+n)])};
  });
  const result=engine.review(job);
  assert.equal(result.plan.summary.placed,512);
  assert.equal(result.plan.summary.stock_used,64);
  assert.equal(result.plan.summary.cuts,448);
  assert.equal(result.gross_optimum_proven,true);
  const copies=new Set();
  for(const layout of result.plan.layouts){
    const rule=settings.stock_rules.find(r=>r.stock_id===layout.stock_id);
    for(const placement of layout.placements){
      assert.ok(rule.allowed_lines.includes(placement.line));
      copies.add(placement.line+"/"+placement.copy);
    }
  }
  assert.equal(copies.size,512);
});

test("standalone drawings keep the complete preview warning inside the sheet",()=>{
  const draw=require("node:vm").runInNewContext(read("web","draw.js")+"\ndrawing");
  for(const name of ["01-plasma-frame","02-tube-bundle","03-cabinet-panels"]){
    const req=JSON.parse(read("examples",name,"input.json"));
    const plan=engine.plan(req);
    const svg=draw(req,plan,0,true,plan.summary.cuts,true);
    const note=svg.match(/<text [^>]+>Planning only[^<]+<\/text>/)?.[0];
    assert.ok(note?.includes("Check the full job"));
    assert.match(note,/text-anchor="start"/);
    assert.match(note,/x="32"/);
  }
});

test("CSV and pasted spreadsheet cells reproduce both saw jobs", () => {
  for(const [dir, sample] of [["02-tube-bundle","tube-mm.csv"],["03-cabinet-panels","panels-mm.csv"]]){
    const req=JSON.parse(read("examples",dir,"input.json"));
    const text=read("samples",sample);
    assert.deepEqual(parseCutList(text,req.process,"mm"),req.parts);
    assert.deepEqual(parseCutList(text.replaceAll(",","\t"),req.process,"mm"),req.parts);
    assert.throws(()=>parseCutList(text,req.process,"in"),/Expected in/);
    assert.throws(()=>parseCutList(text.replace(",qty,",",unit,"),req.process,"mm"),/column/);
    assert.throws(()=>parseCutList(text.replace(",1,mm,",",0,mm,").replace(",2,mm,",",0,mm,"),req.process,"mm"),/Quantity/);
  }
  const source=read("samples","tube-mm.csv");
  const quoted=source.replace("Long rail",'"Long, ""front"" rail"').replace("WO-331","0007");
  const [row]=parseCutList(quoted,"linear","mm");
  assert.equal(row.order,"0007");
  assert.equal(row.part,'Long, "front" rail');
  assert.throws(()=>parseCutList(source.replace("Long rail",'"broken'),"linear","mm"),/line|quote/);
});

test("bundled engine decodes byte-exactly on native and fallback paths",()=>{
  const script=read("web","bridge.js");
  const vm=require("node:vm");
  const encoded=bytes.toString("base64");
  for(const native of [true,false]){
    let calls=0;
    const sandbox=vm.createContext({
      atob(text){
        if(native)throw Error("Unexpected fallback");
        calls++;
        return Buffer.from(text,"base64").toString("latin1");
      },
      fast(text){
        if(!native)throw Error("Missing decoder path");
        calls++;
        return new Uint8Array(Buffer.from(text,"base64"));
      }
    });
    vm.runInContext("Uint8Array.fromBase64="+(native?"fast":"undefined")+";"+script,sandbox);
    const decoded=sandbox.decodeCutstockBundle(encoded);
    assert.equal(calls,1);
    assert.ok(bytes.equals(Buffer.from(decoded)));
    const sample=JSON.parse(read("examples","02-tube-bundle","input.json"));
    assert.deepEqual(loadCutstock(decoded).plan(sample),engine.plan(sample));
  }
});

test("the offline app embeds this exact WebAssembly build", () => {
  const marker = read("index.html").match(/const WASM64="([A-Za-z0-9+/=]+)"/);
  assert.ok(marker);
  assert.deepEqual(Buffer.from(marker[1], "base64"), bytes);
});

test("the API reuses one engine across all reference cases", () => {
  const files = fs.readdirSync(at("expected")).filter(f=>f.endsWith(".json")).sort();
  assert.ok(files.length >= 24);
  for (const name of files) {
    const input = read("examples", path.basename(name, ".json"), "input.json");
    const expected = JSON.parse(read("expected", name));
    assert.deepEqual(JSON.parse(engine.planText(input)), expected, name);
  }
});

test("a flat DXF outline and its opening survive the full planner", () => {
  const profile = parseProfileDXF(dxf, "in");
  assert.equal(profile.outline.length, 6);
  assert.equal(profile.holes.length, 1);
  const req = JSON.parse(read("examples", "01-plasma-frame", "input.json"));
  req.parts = [{...req.parts[0], ...profile, qty: 1}];
  const result = engine.plan(req);
  assert.equal(result.status, "complete");
  assert.equal(result.summary.net, 51);
  assert.equal(result.layouts[0].placements[0].holes.length, 1);
});

test("refuse unsupported DXF data rather than dropping geometry", () => {
  assert.throws(() => parseProfileDXF(dxf, "mm"), /units/);
  for (const bad of [
    dxf.replace("LWPOLYLINE", "CIRCLE"), dxf.replace("LWPOLYLINE", "SPLINE"),
    dxf.replace("70\n1\n10", "70\n0\n10"), dxf.replace("90\n6", "90\n8"),
    dxf.replace("90\n6", "42\n1\n90\n6"), dxf.replace("90\n6", "67\n1\n90\n6"),
    dxf.replace("$INSUNITS", "$UNSET"), dxf.replace("90\n6", "230\n-1\n90\n6"),
    dxf.replace("EOF", ""), dxf.replace("10\n11", "10\n11.0001"),
  ]) {
    assert.notEqual(bad, dxf);
    assert.throws(() => parseProfileDXF(bad, "in"));
  }
});

test("rejected jobs cannot return a stale plan", () => {
  assert.throws(() => engine.planText(" ".repeat(1048577)), /1 MiB/);
  const rejected = JSON.parse(engine.planText("{}"));
  assert.equal(rejected.status,"invalid");
  assert.equal(rejected.layouts,undefined);
  const req = JSON.parse(read("examples","13-distinct-orders","input.json"));
  req.parts[0].part="Rail – 50 × 50";
  const result=engine.plan(req);
  assert.equal(result.status,"complete");
  assert.equal(result.layouts[0].placements[0].part,req.parts[0].part);
});

test("arc import requires a curve-aware caller and preserves each signed outgoing bulge", () => {
  const arc=dxf.replace("20\n0\n10\n11","20\n0\n42\n0.35\n10\n11")
    .replace("20\n2\n10\n1","20\n2\n42\n-0.25\n10\n1");
  assert.throws(()=>parseProfileDXF(arc,"in"));
  const result=parseProfileDXF(arc,"in",true);
  assert.deepEqual(result.bulges,{outline:[0.35,0,0,0,0,0],holes:[[0,0,-0.25,0]]});
  for(const bad of [arc.replace("90\n6","42\n1\n90\n6"),
      arc.replace("42\n0.35","42\n0.35\n42\n0.1"),arc.replace("70\n1\n10","70\n1\n70\n1\n10"),
      arc.replace("20\n0\n42","42\n0.35\n20\n0\n42")]){
    assert.notEqual(bad,arc);
    assert.throws(()=>parseProfileDXF(bad,"in",true));
  }
});

test("circular arc records survive conversion in the single WebAssembly solver",()=>{
  const arc=dxf.replace("20\n0\n10\n11","20\n0\n42\n0.35\n10\n11");
  const {bulges,...profile}=parseProfileDXF(arc,"in",true);
  const request=JSON.parse(read("examples","01-plasma-frame","input.json"));
  request.parts=[{...request.parts[0],...profile,qty:1}];
  const settings={curves:[{...bulges,line:request.parts[0].id,tolerance:0.01}]};
  const answer=engine.review({review_version:1,request,settings});
  assert.equal(answer.plan?.status,"complete",answer.error);
  assert.ok(answer.plan.summary.net>51);
  assert.equal(answer.report.approximation.max_error,0.01);
  assert.equal(answer.input.settings.curves[0].outline[0],0.35);
});
