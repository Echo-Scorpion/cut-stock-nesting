// End-to-end against the built artifact. No fixtures or worker responses
// are stubbed. Serve only the public bundle over a temporary loopback port.
"use strict";
const assert=require("node:assert/strict");
const fs=require("node:fs");
const path=require("node:path");
const http=require("node:http");
const root=path.resolve(__dirname,"..");
const {chromium}=require(require.resolve("playwright-core",{paths:[root,path.join(root,"target/qa")]}));
const dir=path.join(root,"target/studio");
fs.mkdirSync(dir,{recursive:true});
const bundle=fs.readFileSync(path.join(root,"index.html"));
const server=http.createServer((req,res)=>{
  if(req.url!=="/"){res.writeHead(404).end();return;}
  res.writeHead(200,{"Content-Type":"text/html; charset=utf-8","Cache-Control":"no-store"});
  res.end(bundle);
});
async function main(){
  await new Promise(r=>server.listen(0,"127.0.0.1",r));
  const origin="http://127.0.0.1:"+server.address().port;
  const options={headless:true,executablePath:process.env.CHROMIUM_PATH||
    (process.platform==="win32"?"C:/Program Files/Google/Chrome/Application/chrome.exe":undefined)};
  const browser=await chromium.launch(options);
  try{
    const ctx=await browser.newContext({viewport:{width:1420,height:980},reducedMotion:"reduce"});
    const page=await ctx.newPage(),errors=[],external=[];
    page.setDefaultTimeout(25000);
    page.on("pageerror",err=>errors.push(err.message));
    page.on("request",req=>{if(!req.url().startsWith(origin)&&!req.url().startsWith("blob:"))external.push(req.url());});
    page.on("dialog",d=>d.accept());
    const at=s=>page.locator(s),click=s=>at(s).first().click();
    const waitFor=async(s,t)=>{await page.waitForFunction(([q,text])=>document.querySelector(q)?.textContent.includes(text),[s,t]);};
    const ready=()=>waitFor("#status","Complete");
    const shot=name=>page.screenshot({path:path.join(dir,name+".png"),fullPage:true});
    const upload=async obj=>at("#jobFile").setInputFiles({name:"job.json",mimeType:"application/json",buffer:Buffer.from(JSON.stringify(obj))});
    const fit=async()=>assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),true);
    const save=async(button)=>{
      const next=page.waitForEvent("download");
      await click(button);
      return JSON.parse(fs.readFileSync(await (await next).path(),"utf8"));
    };
    try{
      await page.goto(origin);
      await ready();
      await waitFor("#metrics","18 / 18");
      await waitFor("#snapshot","Freshness unverified");
      await fit();await shot("profile");
      await click("#about");
      await waitFor("#licenses","Copyright 2026 Echo-Scorpion");
      await waitFor("#licenses","Apache License");
      await waitFor("#licenses","Rust standard library");
      await click("#close");
      await at('[data-mode="linear"]').focus();
      await page.keyboard.press("Enter");
      await waitFor("#job","TUBE");await ready();
      await click('[data-report="orders"]');
      await waitFor("#report","8,391");
      await waitFor("#report","3,591");
      await click('[data-order="WO-331"]');
      assert.deepEqual(await at("#board [data-line].dimmed").evaluateAll(nodes=>nodes.map(el=>el.dataset.line)),["D","D","D"]);
      await click("#compare");
      await waitFor("#alternatives","Multi-pass");
      await at('[data-use="quick"]').waitFor();
      await shot("comparisons");
      await click('[data-use="quick"]');
      await waitFor("#metrics","3 / 3");
      await click('[data-report="offcuts"]');
      await waitFor("#report","4,797");
      assert.equal(await at("#report tbody tr").count(),3);
      await click('[data-use="optimize"]');
      await waitFor("#metrics","2 / 3");
      await click("#export");
      const saved=await save('[data-download="0"]');
      assert.equal(saved.plan.summary.stock_used,2);
      await page.reload();await ready();
      await upload(saved);await waitFor("#job","TUBE");await ready();
      await waitFor("#snapshot","Replay checked");
      const asFile=(name,obj)=>({name,mimeType:"application/json",buffer:Buffer.from(JSON.stringify(obj))});
      await at("#sourceFile").setInputFiles(asFile("source.json",saved.input));
      await waitFor("#snapshot","Matched supplied job");
      await ready();
      const changed=structuredClone(saved.input);
      changed.request.stock_revision="INV-REPLACED";
      await at("#jobFile").setInputFiles([asFile("saved.json",saved),asFile("source.json",changed)]);
      await waitFor("#status","Withdrawn");
      await waitFor("#snapshot","INV-REPLACED");
      assert.ok(await at("#compare").isDisabled());
      assert.ok(await at("#export").isDisabled());
      await at("#jobFile").setInputFiles([asFile("source.json",saved.input),asFile("saved.json",saved)]);
      await waitFor("#snapshot","Matched supplied job");
      await ready();
      saved.plan.layouts[0].cuts[0].step=1234;
      await upload(saved);
      await waitFor("#status","Withdrawn");
      assert.ok(await at("#export").isDisabled());
      assert.equal(await at("#board [data-line]").count(),0);
      await click("#retryPlan");await ready();
      await click('[data-mode="panel"]');
      await waitFor("#job","CASE-");await ready();
      await click('[data-report="cuts"]');
      assert.equal(await at("#report tbody tr").count(),13);
      await click('#report [data-step="3"]');
      await waitFor("#steps","Cut 3 of 13");
      assert.equal(await at('#report [data-step="3"]').evaluate(el=>el===document.activeElement),true);
      const nextCut=at('#steps [aria-label="Next cut"]');
      await nextCut.focus();
      for(const step of [4,5]){
        await page.keyboard.press("Enter");
        await waitFor("#steps","Cut "+step+" of 13");
        assert.equal(await nextCut.evaluate(el=>el===document.activeElement),true);
      }
      await shot("panel");
      await page.setViewportSize({width:360,height:740});
      await fit();await shot("mobile");
      await page.setViewportSize({width:320,height:740});
      await fit();
      assert.equal(await at("#reports").evaluate(el=>el.scrollWidth<=el.clientWidth+1),true);
      await click("#compare");await at('[data-use="quick"]').waitFor();await fit();
      await click('[data-use="quick"]');
      await click('[data-tab="setup"]');
      await at('[name="max_stages"]').fill("1");
      await click("#setupForm .primary");
      await waitFor("#status","unplaced");
      await click('[data-report="unplaced"]');
      assert.ok(await at("#report tbody tr").count()>0);
      await fit();
      // The larger remnant, smallest full bar and cheapest bar are different.
      // Switching scenarios should preserve each one's effective input on export.
      await page.setViewportSize({width:1280,height:900});
      const rail=JSON.parse(fs.readFileSync(path.join(root,"samples/rail-choice.json"),"utf8"));
      await upload(rail);
      await waitFor("#job","RAIL-CHOICE");await ready();
      await waitFor("#assumptions","Line restrictions active");
      await waitFor("#assumptions","USD 7.00");
      await click("#compare");await at('[data-use="quick"]').waitFor();
      await click('[data-use="value"]');
      await waitFor("#assumptions","USD 5.00");
      await click('[data-use="gross"]');
      await waitFor("#assumptions","USD 8.00");
      await click('[data-use="optimize"]');
      await waitFor("#assumptions","USD 7.00");
      await click('[data-use="gross"]');
      await waitFor("#assumptions","Remnant preference off");
      await waitFor("#alternatives","2,200 mm less stock than Optimized and opens 1 extra full bar");
      assert.doesNotMatch(await at("#alternatives").innerText(),/\b1 (bars|sheets|cuts|remnants)\b/);
      const tops=await at(".candidate").evaluateAll(all=>all.map(c=>c.offsetTop));
      assert.equal(tops.length,5);
      assert.equal(new Set(tops).size,1);
      assert.equal(await at('[data-use="gross"]').getAttribute("aria-pressed"),"true");
      await shot("choices");
      await click("#export");
      const choice=await save('[data-download="0"]');
      assert.equal(choice.plan.layouts[0].stock_id,"B-02");
      assert.equal(choice.input.request.policy.prefer_remnants,false);
      assert.equal(choice.input.settings.clamp_end,10);
      await page.reload();await ready();
      await upload(choice);await waitFor("#job","RAIL-CHOICE");await ready();
      await waitFor("#snapshot","Replay checked");
      await waitFor("#assumptions","USD 8.00");
      await waitFor("#assumptions","Remnant preference off");
      await page.setViewportSize({width:320,height:740});
      await fit();
      assert.equal(await at("#board").evaluate(el=>el.scrollWidth<=el.clientWidth+1),true);
      await click("#expand");
      await at(".largeBoard svg").waitFor();
      await page.keyboard.press("Escape");
      await shot("bar-narrow");
      assert.deepEqual(errors,[]);
      assert.deepEqual(external,[]);
      console.log("PASS • standalone review, compare, replay, withdrawal, saw cuts, mobile and keyboard");
    }catch(e){
      console.error(await at("body").innerText().then(t=>t.slice(0,1300)),errors,external);
      await shot("failure").catch(()=>{});
      throw e;
    }
  }finally{await browser.close();}
}
main().catch(err=>{console.error(err);process.exitCode=1;}).finally(()=>server.close());
