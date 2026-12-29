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
