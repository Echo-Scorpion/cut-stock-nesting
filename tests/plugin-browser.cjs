"use strict";
const fs=require("node:fs");
const http=require("node:http");
const path=require("node:path");
const assert=require("node:assert/strict");
const root=path.resolve(__dirname,"..");
const {chromium}=require(require.resolve("playwright-core",{paths:[root,path.join(root,"target/qa")]}));
const publicFiles=new Set(["/plugin/demo/index.html","/plugin/demo/demo.mjs","/plugin/demo/fictional.mjs",
  "/plugin/panel.mjs","/plugin/companion.mjs","/plugin/runtime.mjs","/plugin/worker.mjs","/web/worker.js","/web/bridge.js",
  "/web/draw.js","/web/cutstock.wasm"]);
const server=http.createServer((req,res)=>{
  const file=path.join(root,req.url);
  if(!publicFiles.has(req.url)||!fs.existsSync(file)){res.writeHead(404).end();return;}
  const type=file.endsWith(".html")?"text/html":file.endsWith(".wasm")?"application/wasm":"text/javascript";
  res.writeHead(200,{"Content-Type":type,"Cache-Control":"no-store"});
  res.end(fs.readFileSync(file));
});
async function check(){
  await new Promise(r=>server.listen(0,"127.0.0.1",r));
  const base="http://127.0.0.1:"+server.address().port;
  const browser=await chromium.launch({headless:true,executablePath:process.env.CHROMIUM_PATH||
      (process.platform==="win32"?"C:/Program Files/Google/Chrome/Application/chrome.exe":undefined)});
  try{
    const page=await browser.newPage({viewport:{width:1100,height:860}});
    const errors=[],external=[];
    page.setDefaultTimeout(30000);
    page.on("pageerror",e=>{errors.push(e.message);console.error(e.message);});
    page.on("console",msg=>{if(msg.type()==="error")console.error(msg.text());});
    page.on("requestfailed",req=>console.error(req.url(),req.failure()));
    page.on("request",r=>{if(!r.url().startsWith(base)&&r.url()!=="data:,")external.push(r.url());});
    assert.equal((await page.goto(base+"/plugin/demo/index.html")).status(),200);
    const byName=name=>page.getByRole("button",{name,exact:true});
    const seen=async text=>{
      try{await page.getByText(text,{exact:false}).first().waitFor();}
      catch(err){
        console.error(await page.locator("#host").evaluate(el=>el.shadowRoot?.querySelector("section")?.innerText),errors);
        await screenshot("erp-failure");
        throw err;
      }
    };
    const text=()=>page.locator("#host").evaluate(el=>el.shadowRoot.textContent);
    const screenshot=async name=>{
      const dir=path.join(root,"target/studio");fs.mkdirSync(dir,{recursive:true});
      await page.screenshot({path:path.join(dir,name+".png"),fullPage:true});
    };
    const pull=byName("Pull work order");
    await pull.click();await seen("5 / 5 placed");
    assert.match(await text(),/MEAS-2/);
    assert.match(await text(),/Posted material balances/);
    assert.match(await text(),/Component \d+ · item /);
    assert.match(await text(),/outstanding.*required .*issued .*returned .*scrapped .*excess /s);
    assert.ok(!(await text()).includes("fixture-planner"));
    assert.equal(await page.locator("#host svg [data-line]").count(),5);
    await byName("Next cut").click();
    await seen("Cut 1 of 5");
    await screenshot("erp");
    await byName("Change inventory").click();
    await seen("withdrawn");
    assert.equal(await page.locator("#host svg").count(),0);
    await page.setViewportSize({width:375,height:800});
    await pull.click();await seen("5 / 5 placed");
    assert.equal(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth+1),true);
    const fits=()=>page.locator("#host .chart").evaluate(el=>el.scrollWidth<=el.clientWidth+1);
    assert.equal(await fits(),true);
    await seen("Packet 001");
    const zoom=byName("Enlarge layout");
    await zoom.focus();await page.keyboard.press("Enter");
    assert.equal(await fits(),false);
    await byName("Fit layout").click();
    assert.equal(await fits(),true);
    await screenshot("erp-narrow");
    await byName("Hold operation").click();
    await seen("withdrawn");
    await pull.click();
    await seen("on hold");assert.equal(await page.locator("#host svg").count(),0);
    await byName("Release hold").click();
    await byName("Delay reply").click();
    await pull.click();
    await byName("Hold operation").click();
    await seen("withdrawn");
    await byName("Resume reply").click();
    await byName("Release hold").click();
    assert.equal(await page.locator("#host svg").count(),0);
    await byName("Delay reply").click();
    await pull.click();
    await byName("Cancel").click();
    await seen("cancelled");
    await byName("Resume reply").click();
    await pull.click();await seen("5 / 5 placed");
    const field=page.getByLabel("Work order reference");
    await field.fill("invalid");
    assert.equal(await page.locator("#host svg").count(),0);
    await field.press("Enter");
    await seen("valid Companion");
    assert.deepEqual(errors,[]);assert.deepEqual(external,[]);
    console.log("PASS • mounted ERP plugin pulls, renders, replays, cancels and withdraws in browser");
  }finally{await browser.close();}
}
check().catch(e=>{console.error(e);process.exitCode=1;}).finally(()=>server.close());
