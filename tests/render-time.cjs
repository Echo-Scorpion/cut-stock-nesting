// Render evidence is separate from solve-only measurements and human review time.
// Exercise the actual standalone artifact. No result stubs or network assets.
"use strict";
const assert=require("node:assert/strict");
const {createHash}=require("node:crypto");
const fs=require("node:fs");
const http=require("node:http");
const os=require("node:os");
const path=require("node:path");
const root=path.resolve(__dirname,"..");
const {chromium}=require(require.resolve("playwright-core",{paths:[root,path.join(root,"target/qa")]}));
const bundle=fs.readFileSync(path.join(root,"index.html"));
const compare=process.argv.indexOf("--compare-boot");
const previous=compare===-1?null:fs.readFileSync(process.argv[compare+1]);
if(previous){
  assert.ok(!process.argv.includes("--require-target"),"Keep comparisons separate from the review gate.");
  const wasm=data=>data.toString().match(/const WASM64="([A-Za-z0-9+/=]+)"/)?.[1];
  assert.ok(wasm(bundle)&&wasm(bundle)===wasm(previous),"Compare the same engine bytes.");
}
const input=(key)=>{
  const folder=fs.readdirSync(path.join(root,"examples")).find(s=>s.startsWith(key+"-"));
  return JSON.parse(fs.readFileSync(path.join(root,"examples",folder,"input.json"),"utf8"));
};
const jobs=["02","03","04","01","05"].map(input);
const plasma=jobs.find(j=>j.process==="plasma");
plasma.stock=[{...plasma.stock[0],length:90}];
const server=http.createServer((req,res)=>{
  if(req.url!=="/"&&!(previous&&req.url==="/before")){res.writeHead(404).end();return;}
  res.writeHead(200,{"Content-Type":"text/html; charset=utf-8","Cache-Control":"no-store"});
  res.end(req.url==="/before"?previous:bundle);
});
function summarize(values){
  const sorted=values.slice().sort((a,b)=>a-b);
  const at=p=>sorted[Math.ceil(p*sorted.length)-1];
  return {count:values.length,median:at(.5),p95:at(.95),max:at(1),over_1s:values.filter(v=>v>=1000).length};
}
function observe(){
  let start=0;
  const evidence=[];
  // Capture before the normal file reader runs. A page navigation begins at 0.
  document.addEventListener("change",e=>{
    if(e.target.id==="jobFile")start=performance.now();
  },true);
  const observer=new PerformanceObserver(list=>{
    for(const e of list.getEntries()){
      if(e.name!=="cutstock-review-ready")continue;
      const began=start,id=document.getElementById("job").textContent;
      requestAnimationFrame(()=>requestAnimationFrame(()=>{
        const board=document.querySelector("#board svg");
        evidence.push({id,prepared:e.startTime-began,frame:performance.now()-began,
          status:document.getElementById("status").textContent,
          visible:document.visibilityState==="visible"&&!!board?.getClientRects().length,
          count:document.querySelectorAll("#board svg [data-line]").length});
      }));
    }
  });
  observer.observe({entryTypes:["mark"]});
  window.reviewSamples=evidence;
}
async function run(){
  const rounds=Number(process.argv[2]||30);
  const destination=process.argv[3]||path.join(root,"target/render-time.json");
  assert.ok(Number.isInteger(rounds)&&rounds>0,"Use a positive round count.");
  assert.ok(!fs.existsSync(destination),"Use a new file for each run.");
  await new Promise(r=>server.listen(0,"127.0.0.1",r));
  const origin="http://127.0.0.1:"+server.address().port;
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH||
      (process.platform==="win32"?"C:/Program Files/Google/Chrome/Application/chrome.exe":undefined)});
  const errors=[],samples=[];
  try{
    const viewport={width:1360,height:920};
    const counts=jobs.map(j=>j.parts.reduce((n,p)=>n+p.qty,0));
    let initial;
    for(let index=0;index<rounds*(previous?2:1);index++){
      const round=previous?Math.floor(index/2):index;
      const before=previous&&(index+round)%2===0;
      const ctx=await browser.newContext({viewport,reducedMotion:"reduce"});
      try{
        const page=await ctx.newPage();
        page.on("pageerror",e=>errors.push(e.message));
        page.on("request",r=>{if(!r.url().startsWith(origin+"/")&&!r.url().startsWith("blob:"))errors.push("External request");});
        await page.addInitScript(observe);
        await page.goto(before?origin+"/before":origin);
        const collect=async(id,count,processName)=>{
          await page.waitForFunction(job=>window.reviewSamples?.at(-1)?.id===job,id);
          const value=await page.evaluate(()=>window.reviewSamples.at(-1));
          assert.equal(value.status,"Complete",id);
          assert.equal(value.count,count,id);
          assert.ok(value.visible&&value.prepared>0&&value.frame>=value.prepared,id);
          samples.push({...value,round,process:processName});
        };
        await collect(plasma.job_id,18,before?"previous":"navigation");
        if(previous){
          const identity=await page.evaluate(()=>review.plan_id);
          assert.match(identity,/^[0-9a-f]{64}$/);
          initial??=identity;
          assert.equal(identity,initial,"Different initial plans");
          assert.deepEqual(errors,[]);
          continue;
        }
        for(let turn=0;turn<jobs.length;turn++){
          const i=(turn+round)%jobs.length;
          const j={...jobs[i],job_id:"TIME-"+round+"-"+i};
          await page.locator("#jobFile").setInputFiles({
            name:"plan.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(j))
          });
          await collect(j.job_id,counts[i],j.process);
        }
        assert.deepEqual(errors,[]);
      }finally{await ctx.close();}
    }
    const summary={};
    const groups=previous?["previous","navigation"]:["navigation",...jobs.map(j=>j.process)];
    for(const group of groups){
      const groupRows=samples.filter(r=>r.process===group);
      summary[group]={prepared_ms:summarize(groupRows.map(r=>r.prepared)),
                      frame_ms:summarize(groupRows.map(r=>r.frame))};
      console.log(group,summary[group].frame_ms);
    }
    const result={kind:previous?"startup_experiment":"automated_browser",
      ...(previous?{previous_sha256:createHash("sha256").update(previous).digest("hex"),initial}:{}),
      browser:browser.version(),node:process.version,
      os:os.platform(),arch:os.arch(),cpu:os.cpus()[0]?.model,logical_cpus:os.cpus().length,
      memory_gib:Math.round(os.totalmem()/2**30),viewport,rounds,
      sha256:createHash("sha256").update(bundle).digest("hex"),
      // Two animation frames include the browser's opportunity to paint.
      clock:"navigation or file change through second animation frame after ready",
      navigation:"fresh context, running browser, no-store loopback",summary,samples};
    fs.mkdirSync(path.dirname(path.resolve(destination)),{recursive:true});
    fs.writeFileSync(destination,JSON.stringify(result,null,2)+"\n",{flag:"wx"});
    if(rounds<20)console.log("Smoke test only. Fewer than 20 observations per group.");
    if(process.argv.includes("--require-target")){
      assert.ok(rounds>=20,"Collect at least 20 observations per group.");
      assert.ok(Object.values(summary).every(s=>s.frame_ms.p95<1000),"Frame p95 exceeded target.");
    }
  }finally{await browser.close();}
}
run().catch(e=>{console.error(e);process.exitCode=1;}).finally(()=>server.close());
