// A validated edit replaces the active snapshot and withdraws its result.
// Only the reply owned by that exact workspace generation may be displayed.
let runner,review,settings={},selectedOrder=null,runNumber=0,reading=0;
const envelope=(request=job,opts=settings)=>({review_version:1,request,settings:opts});
const strategyName=key=>({optimize:"Optimized",gross:"Gross first",value:"Value",quick:"Quick",multi:"Multi-pass"})[key];
const variant=(req,opts)=>opts.strategy==="reference"?req.policy.search:opts.objective==="value"?"value":"optimize";
const identity=()=>workspace[mode]?.viewKey??variant(job,settings);
const grouped=val=>{
  const [whole,frac]=String(val).split(".");
  return whole.replace(/\B(?=(\d{3})+(?!\d))/g,",")+(frac?"."+frac:"");
};
const amount=micros=>{
  const x=BigInt(micros);
  return grouped(x/1000000n)+"."+(x%1000000n).toString().padStart(6,"0").replace(/0{1,4}$/,"");
};
const valueText=r=>r.report.currency?r.report.currency+" "+amount(r.report.net_cost_micros):"";
const curveFor=id=>settings.curves?.find(c=>c.line===id);
const ruleFor=id=>settings.stock_rules?.find(r=>r.stock_id===id);
function convertedPart(p){
  const c=workspace[mode].approximation?.contours.find(c=>c.line===p.id);
  return c?{...p,outline:c.outline,holes:c.holes}:p;
}
function sameEvidence(x,y){
  if(x===y)return true;
  if(!x||!y||typeof x!=="object"||typeof y!=="object"||Array.isArray(x)!==Array.isArray(y))return false;
  const keys=Object.keys(x);
  return keys.length===Object.keys(y).length&&keys.every(k=>Object.hasOwn(y,k)&&sameEvidence(x[k],y[k]));
}
function validate(text){
  const r=engine.validateText(text);
  if(r.status!=="valid")throw Error(r.error||"Unable to validate the job.");
  return r.approximation;
}
// JSON.parse keeps the last value of duplicate keys. Check the original
// spelling of every saved object before allowing the normalized replay.
function rejectRepeatedKeys(text){
  const stack=[];
  for(let i=0;i<text.length;i++){
    const c=text[i];
    if(c==="{")stack.push(new Set());
    if(c==="}")stack.pop();
    if(c!=='"')continue;
    const first=i++;
    for(;i<text.length&&text[i]!=='"';i++)if(text[i]==="\\")i++;
    let j=i+1;
    while(j<text.length&&/\s/.test(text[j]))j++;
    if(text[j]!==":")continue;
    const key=JSON.parse(text.slice(first,i+1)),seen=stack.at(-1);
    if(seen.has(key))throw Error("Repeated field in saved evidence. Open a clean copy of the job.");
    seen.add(key);
  }
}
function parseJob(text){
  text=text.replace(/^\uFEFF/,"");
  const obj=JSON.parse(text);
  // Validate the original text before normalization so repeated keys and
  // unsupported fields cannot be silently dropped from a job file.
  if(obj?.review_version!==undefined){
    const proof=obj.input!==undefined;
    const source=proof?obj.input:obj;
    if(proof)rejectRepeatedKeys(text);
    validate(proof?JSON.stringify(source):text);
    return {req:source.request,params:source.settings??{},saved:proof?obj:null};
  }
  validate('{"review_version":1,"request":'+text+'}');
  return {req:obj,params:{}};
}
// Scope a replay to a separately supplied current job. The job determines
// every constraint. Never copy missing settings from the proposal under test.
async function readForEditor(load,apply){
  if(workspace[mode]?.checkingFile){
    stopWork();
    refresh({keepDraft:true});
  }
  const n=++reading;
  try{
    const value=await load();
    if(n===reading)apply(value);
  }catch(err){
    if(n===reading)message(err.message);
  }
}

async function checkAgainstSource(readTexts,existing=null){
  const w=workspace[mode];
  stopWork();
  const n=reading;
  Object.assign(w,{result:null,alternatives:{},showCompare:false,baseInput:null,saved:null,
    replayed:false,matchedSource:false,checkingFile:true,withdrawn:true,failure:null});
  activate(mode,section);
  refresh({keepDraft:true});
  try{
    const texts=await readTexts();
    if(n!==reading)return;
    if(texts.length!==(existing?1:2))throw Error("Select one current job and one saved proposal.");
    const items=texts.map(parseJob);
    const sources=items.filter(item=>!item.saved);
    const saved=existing??items.find(item=>item.saved)?.saved;
    if(!saved||sources.length!==1)throw Error("A current job file and a separate proposal are required.");
    const {req,params}=sources[0];
    if(req.job_id!==saved.input.request.job_id||req.process!==saved.input.request.process)
      throw Error("The proposal and the current file name different jobs or processes.");
    if(!canReplace(family(req.process)))throw Error("Source check cancelled. Replan to restore the preview.");
    await commit(req,{params,saved,againstSource:true,dirty:false,tab:"parts"});
  }catch(err){
    if(n!==reading)return;
    w.checkingFile=false;w.failure=err.message;w.withdrawn=true;
    refresh({keepDraft:true});
  }
}
function canReplace(key){
  return !workspace[key]?.dirty||window.confirm("Replace the edited "+workspace[key].job.job_id+" workspace? Save the job first to keep your edits.");
}
function stopWork(){
  runNumber++;reading++;
  runner.cancel();
  const w=workspace[mode];
  if(!w)return;
  if(w.checkingFile){w.checkingFile=false;w.failure="Source check cancelled. Check the current job before replanning.";}
  if(w.running){w.running=false;w.cancelled=true;}
  w.comparing=false;
}
function commit(req,{params=settings,dirty=true,tab=section,allowEmpty=false,saved=null,againstSource=false}={}){
  const key=family(req.process);
  let checkJob=req;
  if(allowEmpty&&req.parts.length===0){
    // Preflight a draft only. Never save or solve the placeholder demand.
    checkJob={...req,parts:[structuredClone(SAMPLES[first[key]].job.parts[0])]};
  }
  const approximation=validate(JSON.stringify(envelope(checkJob,params)));
  stopWork();
  workspace[key]={job:req,settings:params,dirty,approximation,saved,againstSource,alternatives:{},result:null};
  activate(key,tab);
  if(req.parts.length)return runPlan();
  else refresh();
}
function activate(key,tab){
  mode=key;
  const w=workspace[key];
  job=w.job;settings=w.settings;review=w.result;plan=review?.plan??null;
  sheetIndex=0;step=0;selected=null;selectedOrder=null;section=tab;
  report=plan?.unplaced.length?"unplaced":"orders";
  message();
}
function switchTo(key,tab="parts"){
  if(!workspace[key])return loadSample(first[key]);
  stopWork();activate(key,tab);refresh();
}
function loadSample(k){
  const req=structuredClone(SAMPLES[k].job);
  if(canReplace(family(req.process)))commit(req,{params:{},dirty:false,tab:"parts"});
}
function installResult(w,r){
  w.result=review=r;plan=r.plan;
  w.baseInput??=structuredClone(envelope());
  w.alternatives[identity()]=r;
  report=plan.unplaced.length?"unplaced":"orders";
  sheetIndex=step=0;selected=selectedOrder=null;
}
async function runPlan(){
  stopWork();
  const id=runNumber,w=workspace[mode];
  w.cancelled=w.withdrawn=false;w.running=true;w.failure=null;
  message();refresh();
  try{
    const result=await runner.review(envelope());
    if(id!==runNumber)return;
    if(result.error||!result.plan)throw Error(result.error||"No planning result.");
    if(w.saved&&!sameEvidence(result,w.saved)){
      w.withdrawn=true;
      throw Error(w.againstSource?"The proposal differs from the supplied current job. Check revisions, holds, quantities and layout before replanning.":
        "Saved evidence differs from the recalculated proposal. Check the source job before replanning.");
    }
    w.matchedSource=!!(w.saved&&w.againstSource);
    w.replayed=!!w.saved;w.saved=null;w.againstSource=false;
    installResult(w,result);
  }catch(error){
    if(id!==runNumber)return;
    w.failure=error.message;message(error.message);
  }finally{
    if(id===runNumber){
      w.running=false;
      refresh({keepDraft:true});
      if(review)performance.mark("cutstock-review-ready");
    }
  }
}
function renderState(){
  const w=workspace[mode],working=w.running||w.comparing||w.checkingFile;
  $("process").textContent=procName[job.process]+(mode==="profile"?" profiles":"")+"  /  "+job.unit+"  /  "+strategyName(identity());
  $("job").textContent=job.job_id;
  $("status").textContent=plan?(plan.status==="complete"?"Complete":plan.unplaced.length+" unplaced"):
    w.checkingFile?"Checking source…":w.running?"Planning…":w.withdrawn?"Withdrawn":w.cancelled?"Cancelled":w.failure?"Review failed":"Draft";
  $("status").className=plan?.status==="complete"?"":w.running?"working":"warn";
  $("snapshot").textContent="Demand "+job.demand_revision+"  ·  Stock "+job.stock_revision+
    (w.matchedSource?"  ·  Matched supplied job":w.replayed?"  ·  Replay checked":"")+"  ·  Freshness unverified";
  $("checkSource").hidden=!plan;
  $("version").textContent="Offline · "+(review?"Plan "+review.plan_id.slice(0,12):"Cutstock")+(w.dirty?" · Unsaved changes":"");
  $("save").disabled=!job.parts.length;
  $("export").disabled=$("compare").disabled=!plan;
  $("cancelPlan").hidden=!working;
  $("retryPlan").hidden=!!plan||!!w.running||!!w.checkingFile||!job.parts.length;
  $("retryPlan").textContent=w.withdrawn?"Replan input":"Replan";
  $("compare").setAttribute("aria-expanded",!!w.showCompare);
  $("board").setAttribute("aria-busy",!!w.running);
  $("progress").textContent=w.running?"Checking placements…":w.comparing?"Comparing alternatives…":"";
  $("assumptions").textContent=reviewNotes();
  $("assumptions").hidden=!$("assumptions").textContent;
  if(w.failure)message(w.failure);
  else if(plan?.search.budget_reached)message("Search limit reached. Inspect outstanding demand and compare alternatives.");
}
function reviewNotes(){
  if(!review)return "";
  const parts=[];
  const a=review.report.approximation;
  if(a)parts.push("Polygon estimate · curve error ≤ "+a.max_error+" "+job.unit+" · required gap "+a.required_gap+" · edge "+a.required_edge);
  if(settings.clamp_end)parts.push("Extra clamp allowance "+settings.clamp_end+" "+job.unit+" per bar");
  if(settings.max_stages)parts.push("Stage limit "+settings.max_stages);
  if(settings.stock_rules?.some(r=>r.allowed_lines!=null))parts.push("Line restrictions active");
  if(settings.stock_rules?.some(r=>r.keepouts?.length))parts.push("Hatched red zones are excluded");
  if(settings.objective==="value")parts.push("Lowest estimated cost first");
  else if(job.stock.some(s=>s.state==="available"&&s.kind==="remnant")){
    parts.push(job.policy.prefer_remnants?"Fewer full pieces first":"Remnant preference off");
  }
  if(review.report.currency)parts.push("Estimated material cost "+valueText(review));
  if(review.gross_optimum_proven)parts.push("Minimum gross stock proved for this model");
  return parts.join("  ·  ");
}

// Comparisons are scoped to one job and its physical rules. Reference
// searches rank by the legacy policy. They can still report the same prices.
function alternativeKeys(){
  const base=workspace[mode].baseInput??envelope();
  const stock=base.request.stock.filter(s=>s.state==="available");
  const gross=base.request.policy.prefer_remnants&&stock.length>1&&stock.some(s=>
    s.kind!==stock[0].kind||s.length!==stock[0].length||s.width!==stock[0].width);
  return ["optimize",...(gross?["gross"]:[]),...(base.settings.currency?["value"]:[]),"multi","quick"];
}
function alternativeInput(key){
  const {request:req,settings:opts}=structuredClone(workspace[mode].baseInput??envelope());
  opts.strategy=key==="quick"||key==="multi"?"reference":"optimize";
  opts.objective=key==="value"?"value":"material";
  if(opts.strategy==="reference")req.policy.search=key;
  if(key==="gross")req.policy.prefer_remnants=false;
  return envelope(req,opts);
}
function describeMissing(r){
  const copies=r.plan.unplaced;
  return copies.length?copies.map(p=>p.order+" · "+p.line+" / "+p.copy+" · rev "+p.revision).join(", "):"";
}
function materialTradeoff({optimize,gross}){
  if(!optimize||!gross)return "";
  const a=optimize.plan.summary,b=gross.plan.summary;
  if(a.unplaced!==0||b.unplaced!==0||a.placed!==a.requested||b.placed!==b.requested||
    a.requested!==b.requested||a.measure_unit!==b.measure_unit)return "";
  // The report uses decimal strings down to a half square tick. Rounded
  // percentages and v1 summary floats cannot distinguish every stock area.
  const scale=10000000n;
  const total=result=>result.report.stock.reduce((sum,row)=>{
    const [whole,fraction=""]=row.gross.split(".");
    return sum+BigInt(whole)*scale+BigInt(fraction.padEnd(7,"0"));
  },0n);
  const saved=total(optimize)-total(gross);
  if(saved<=0n)return "";
  const tail=String(saved%scale).padStart(7,"0").replace(/0+$/,"");
  const quantity=grouped(saved/scale)+(tail?"."+tail:"");
  const extra=b.full_used-a.full_used;
  const piece=optimize.plan.process==="linear"?"bar":"sheet";
  const change=extra>0?" and opens "+extra+" extra full "+piece+(extra===1?"":"s"):"";
  return "Gross first uses "+quantity+" "+a.measure_unit+" less stock than Optimized"+change+".";
}
function renderAlternatives(){
  const w=workspace[mode],box=$("alternatives");
  box.hidden=!w.showCompare||!plan;
  if(box.hidden){box.innerHTML="";return;}
  const focus=box.contains(document.activeElement)?document.activeElement.dataset.use:null;
  const keys=alternativeKeys();
  const cards=keys.map(key=>{
    const r=w.alternatives[key],active=key===identity();
    const title='<h3>'+strategyName(key)+'</h3>';
    if(!r)return '<div class="candidate">'+title+note(w.comparing?"Waiting for checked layout…":"No result yet.")+'</div>';
    const s=r.plan.summary;
    const counted=(n,label)=>n+" "+label+(n===1?"":"s");
    const details=[counted(s.stock_used,mode==="linear"?"bar":"sheet"),s.full_used+" full",counted(s.remnants_used,"remnant")];
    const loss=[grouped(s.unused)+" "+s.measure_unit+" unused"];
    if(s.cuts!=null)loss.push(counted(s.cuts,"cut"),grouped(s.offcut_measure)+" "+s.measure_unit+" in drops");
    if(mode==="panel")loss.push(num(r.report.stock.reduce((n,x)=>n+Number(x.cut_span),0))+" "+job.unit+" travel");
    if(key==="gross")details.push("Remnant preference off");
    if(key==="optimize"&&keys.includes("gross"))details.push("Fewer full pieces first");
    const missing=describeMissing(r);
    return '<div class="candidate'+(active?" current":"")+'">'+title+
      '<p><strong>'+s.placed+' / '+s.requested+'</strong> placed · '+pct(s.utilization_pct)+' yield</p>'+
      note(details.join(" · "))+note(loss.join(" · "))+(valueText(r)?note("Est. "+valueText(r)):"")+
      (missing?'<details><summary>'+s.unplaced+' missing</summary>'+note(missing)+'</details>':"")+
      (r.plan.search.budget_reached?note("Search limit reached."):"")+
      '<button data-use="'+key+'" aria-label="View layout · '+strategyName(key)+'" aria-pressed="'+active+'">'+(active?"Viewing":"View layout")+'</button></div>';
  });
  const current=new Set(plan.unplaced.map(p=>JSON.stringify([p.line,p.copy])));
  const changed=keys.some(k=>w.alternatives[k]?.plan.unplaced.some(p=>!current.has(JSON.stringify([p.line,p.copy])))||
    (w.alternatives[k]&&w.alternatives[k].plan.unplaced.length!==current.size));
  box.innerHTML='<div class="comparisonHead"><div><b>Compare layouts</b>'+note(changed?
      "Missing copies differ. Review the shortfall in each layout before comparing yield.":
      materialTradeoff(w.alternatives)||"Same orders, stock and allowances. Coverage comes first.")+'</div>'+
    (!w.comparing&&keys.some(k=>!w.alternatives[k])?'<button id="resumeCompare">Resume</button>':"")+
    '<button id="closeCompare" aria-label="Close comparison">'+icon("close")+'</button></div><div class="candidates">'+cards.join("")+'</div>';
  if(focus)box.querySelector('[data-use="'+focus+'"]')?.focus({preventScroll:true});
}
async function compareJobs(resume=false){
  const w=workspace[mode];
  if(!plan)return;
  stopWork();message();
  if(!resume&&w.showCompare){
    w.showCompare=false;renderState();renderAlternatives();$("compare").focus();return;
  }
  const id=runNumber;
  w.showCompare=w.comparing=true;renderState();renderAlternatives();
  try{
    for(const key of alternativeKeys()){
      if(w.alternatives[key])continue;
      const r=await runner.review(alternativeInput(key));
      if(id!==runNumber)return;
      if(!r.plan)throw Error(r.error||"No comparison available.");
      w.alternatives[key]=r;
      renderAlternatives();
    }
  }catch(error){
    if(id===runNumber)message(error.message);
  }finally{
    if(id===runNumber){w.comparing=false;renderState();renderAlternatives();}
  }
}
function useAlternative(key){
  const w=workspace[mode],r=w.alternatives[key];
  if(!r||key===identity())return;
  // Switch using the exact verified echo. Rebuilding from the previous
  // card can silently change the fallback policy on a round trip.
  const next=structuredClone(r.input);
  w.viewKey=key;
  job=w.job=next.request;settings=w.settings=next.settings;
  w.replayed=w.matchedSource=false;w.dirty=true;
  message();installResult(w,r);refresh();
  $("alternatives").querySelector('[data-use="'+key+'"]')?.focus({preventScroll:true});
}
function selectOrder(value){
  selected=null;
  selectedOrder=selectedOrder===value?null:value;
  if(selectedOrder!==null&&mode!=="linear"){
    const idx=plan.layouts.findIndex(l=>l.placements.some(p=>p.order===selectedOrder));
    if(idx>=0){sheetIndex=idx;step=0;}
  }
  renderSheet();
  document.querySelectorAll("[data-order]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.order===selectedOrder));
}
function renderOrders(){
  if(!review)return '<div class="empty">No reviewed orders yet.</div>';
  const unit=review.report.measure_unit;
  return review.report.orders.map(o=>{
    const stock=o.stock.map(a=>{
      const i=plan.layouts.findIndex(l=>l.stock_id===a.stock_id);
      return '<button data-stock="'+i+'" data-keep-order="'+esc(o.order)+'">'+esc(a.stock_id)+' · '+grouped(a.net)+' '+unit+'</button>';
    }).join("");
    return '<div class="order"><div><button class="orderName" data-order="'+esc(o.order)+'" aria-pressed="'+(selectedOrder===o.order)+'">'+esc(o.order)+
      '</button><span>'+o.placed+' / '+o.requested+' placed</span>'+
      (o.missing?'<button class="shortage" data-report="unplaced">'+o.missing+' missing</button>':"")+
      '<b>'+grouped(o.net)+' '+unit+' net</b></div><div class="shares">'+stock+'</div>'+
      '<details><summary>'+o.lines.length+' demand '+(o.lines.length===1?'line':'lines')+'</summary>'+
      o.lines.map(l=>'<p><button data-line="'+esc(l.line)+'">'+esc(l.line)+'</button> '+esc(l.part)+' · Rev '+esc(l.revision)+
        ' · '+l.placed+' / '+l.requested+' placed · '+grouped(l.net)+' '+unit+'</p>').join("")+'</details></div>';
  }).join("");
}
function renderStockBalance(){
  if(!review?.report.stock.length)return '<div class="empty">No stock opened.</div>';
  const unit=review.report.measure_unit;
  return review.report.stock.map((s,i)=>{
    const rows=[["Gross",s.gross],["Placed",s.net],["Unused",s.unused],["Trim",s.trim??"Unclassified"],["Saw loss",s.saw_loss],
      ["Saw travel",s.cut_span,job.unit],["Stages",mode==="panel"?s.stages:null,""]];
    if(s.drops.length)rows.push(["Candidate drops",s.drops.length,""]);
    const line=s.section||s.thickness+" "+job.unit;
    return '<div class="stockBalance"><div><button data-stock="'+i+'">'+esc(s.stock_id)+'</button> '+esc(s.material)+" · "+esc(line)+" · "+s.kind+
      '</div><dl>'+rows.filter(([,value])=>value!=null).map(([name,val,u=unit])=>
        '<div><dt>'+name+'</dt><dd>'+grouped(val)+(val==="Unclassified"?"":" "+u)+'</dd></div>').join("")+'</dl></div>';
  }).join("");
}
