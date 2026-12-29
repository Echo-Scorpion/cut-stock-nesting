const $=id=>document.getElementById(id);
const family=p=>p==="linear"||p==="panel"?p:"profile";
const first={profile:"01",linear:"02",panel:"03"};
const workspace={},pct=n=>n==null?"—":num(n,2)+"%";
let engine,job,plan,mode,section="parts",report="placements",sheetIndex=0,labels=true,step=0,selected=null;
const paths={
  shape:"M4 3h16v6l-7 4v8H4z M8 7h1v1H8z",
  bars:"M3 5h18v5H3z M3 14h18v5H3z M14 5v5 M9 14v5",
  panel:"M3 4h18v16H3z M10 4v16 M10 12h11", plus:"M5 12h14 M12 5v14",
  folder:"M3 19V5h7l2 3h9v11z M3 11h18",
  save:"M4 3h13l4 4v14H4z M8 3v6h8V3 M8 21v-7h9v7",
  download:"M12 3v12 M7 10l5 5 5-5 M4 16v5h16v-5",
  compare:"M3 7h17l-4-4 M21 17H4l4 4 M12 3v18",
  code:"M7 7l-5 5 5 5 M17 7l5 5-5 5 M14 3l-4 18",
  reset:"M4 4v6h6 M4 10a8 8 0 1 1 1 7",
  label:"M4 6V3h16v3 M12 3v18 M8 21h8",
  expand:"M9 4H4v5 M15 4h5v5 M4 15v5h5 M15 20h5v-5",
  close:"M5 5l14 14 M5 19L19 5", prev:"M15 5l-7 7 7 7",next:"M9 5l7 7-7 7",
  up:"M12 16V3 M7 8l5-5 5 5 M4 16v5h16v-5",
  print:"M6 8V3h12v5 M6 17H3V8h18v9h-3 M6 14h12v7H6z"
};
function icon(name){return '<svg width="17" height="17" aria-hidden="true" viewBox="0 0 24 24" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round" stroke-linecap="round" fill="none"><path d="'+paths[name]+'"/></svg>';}
function message(s=""){
  $("message").hidden=!s;$("message").textContent=s;
  if(s)$("message").scrollIntoView({block:"nearest"});
}
function safe(fn){try{fn();}catch(e){message(e.message);}}
function download(suffix,content,type){
  const href=URL.createObjectURL(new Blob([content+"\n"],{type}));
  const a=document.createElement("a");a.href=href;
  a.download=(job.job_id.replace(/[^\w-]+/g,"_")||"job")+"-"+suffix;
  document.body.append(a);a.click();a.remove();setTimeout(()=>URL.revokeObjectURL(href),3000);
}
function refresh({keepDraft=false}={}){
  document.querySelectorAll("[data-mode]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.mode===mode));
  renderState();renderAlternatives();
  if(!keepDraft||section==="stock")renderEditor();
  renderMetrics();renderSheet();renderReport();
}
function renderEditor(){
  document.querySelectorAll("[data-tab]").forEach(b=>b.setAttribute("aria-pressed",b.dataset.tab===section));
  if(section==="setup"){
    $("editor").innerHTML=setupEditor();
    $("setupForm").onsubmit=e=>{e.preventDefault();safe(()=>applySetup(new FormData(e.target)));};
    return;
  }
  const parts=section==="parts",rows=job[section],p=job.policy;
  const title=parts?["Demand lines","Qty"]:["Inventory","Status"];
  let html='<div class="titleRow label"><span>'+title[0]+' · '+rows.length+'</span><span>'+title[1]+'</span></div><div class="rowList">';
  if(!rows.length)html+='<div class="empty">'+(parts?"Add the first part to plan this job.":"Add a stock piece or remnant.")+'</div>';
  rows.forEach((r,i)=>{
    const shape=parts?convertedPart(r):r;
    const name=parts?r.part:r.id;
    const desc=parts?r.id+" · "+dim(spanOf(shape),job.unit)+(curveFor(r.id)?" · arc":""):r.material+" · "+dim(r,job.unit);
    const sub=parts?"":(r.section||num(r.thickness)+" "+job.unit)+" · "+r.kind;
    const used=plan?.layouts.some(l=>l.stock_id===r.id);
    html+='<div class="row'+(parts&&selected===r.id?' selected':'')+'" data-row="'+i+'"><button class="edit" data-edit="'+i+'" title="Edit '+esc(name)+'">'+
      (parts?mini(job,shape):"")+'<span><strong>'+esc(name)+'</strong><small>'+esc(desc)+(sub?"<br>"+esc(sub):"")+'</small></span></button>'+
      (parts?'<input aria-label="Quantity for '+esc(name)+'" type="number" min="1" max="512" step="1" data-qty="'+i+'" value="'+r.qty+'">':
      '<span class="pill '+(r.state==="held"?"warn":"")+'">'+(r.state==="held"?"Held":used?"Used":"Free")+'</span>')+
      '<button class="more" aria-label="Edit '+esc(name)+'" data-edit="'+i+'">'+icon("next")+'</button></div>';
  });
  const setting=(k,v)=>'<div class="settingLine"><span>'+k+'</span><b>'+esc(v)+'</b></div>';
  html+='</div><div class="editorTools"><button id="addRow">'+icon("plus")+(parts?"Add part":"Add stock")+'</button>'+
    (parts?(mode==="profile"?'<button id="importDXF" title="Closed LWPOLYLINE contours, including circular arcs">'+icon("up")+'Import DXF</button>':
      '<button id="importList">'+icon("up")+'Cut list</button>'):"")+'</div>';
  const available=job.stock.filter(r=>r.state==="available").length;
  html+='<div class="settings">'+
    setting("Stock",available+" available · "+(job.stock.length-available)+" held")+
    setting("Kerf",num(p.kerf)+" "+job.unit)+
    setting(mode==="linear"?"End trim":"Edge trim",num(p.edge)+" "+job.unit)+
    (mode==="profile"?setting("Required gap",num(workspace[mode].approximation?.required_gap??p.kerf+p.web)+" "+job.unit):setting("Remnants",settings.objective==="value"?"By cost":p.prefer_remnants?"Preferred":"No preference"))+
    '<button id="settings">Edit setup →</button></div>';
  $("editor").innerHTML=html;
}
function renderMetrics(){
  const s=plan?.summary;
  if(!s){
    $("metrics").innerHTML='<div class="summaryPending"><b>'+job.parts.reduce((n,p)=>n+p.qty,0)+' parts requested</b> · '+job.stock.filter(s=>s.state==="available").length+' available stock pieces</div>';return;
  }
  const stat=(title,val,sub,cls="")=>'<div class="stat '+cls+'"><div class="label">'+title+'</div><strong>'+val+'</strong><small>'+esc(sub)+'</small></div>';
  const used=s?.stock_used||0,stock=mode==="linear"?"Bars":"Sheets",pm=mode==="profile";
  const un=s?.unplaced||0;
  $("metrics").innerHTML=stat("Parts placed",(s?.placed||0)+' <b>/ '+(s?.requested||0)+'</b>',un?un+" still needed":plan?"All demand covered":"No demand yet")+
    stat(stock+" used",used+' <b>/ '+job.stock.filter(r=>r.state==="available").length+'</b>',(s?.full_used||0)+" full · "+(s?.remnants_used||0)+" remnant"+(s?.remnants_used===1?"":"s"))+
    stat("Material yield",pct(s?.utilization_pct),used?num(s.net,2)+" "+s.measure_unit+" net":"No stock consumed","yield")+
    (pm?stat("Unused area",used?num(s.unused,2)+' <b>'+s.measure_unit+'</b>':"—","Includes trim & openings"):
      stat("Saw cuts",s?.cuts||0,used?num(s.offcut_measure,2)+" "+s.measure_unit+" offcuts":"No cuts planned"));
}
function currentLayouts(){return !plan?.layouts.length?[]:mode==="linear"?plan.layouts:[plan.layouts[sheetIndex]];}
function cutsHere(){return currentLayouts().flatMap(l=>l.cuts.map(c=>({...c,stock:l.stock_id})));}
function renderSheet(){
  const layouts=plan?.layouts||[],l=layouts[sheetIndex],bars=mode==="linear";
  $("sheetName").textContent=!l?"Layout":bars?"Cut list · "+layouts.length+" "+(layouts.length===1?"bar":"bars"):l.stock_id+"  /  "+l.material;
  $("sheetDesc").textContent=!l?"":bars?"All stock to the same scale":dim(l,job.unit)+"  ·  "+num(l.thickness)+" "+job.unit+" thick  ·  "+l.kind;
  $("sheetIndex").hidden=bars||layouts.length<2;
  $("sheetIndex").innerHTML=layouts.map((x,i)=>'<option value="'+i+'"'+(i===sheetIndex?' selected':'')+'>Sheet '+(i+1)+' · '+esc(x.stock_id)+'</option>').join("");
  $("labels").disabled=$("expand").disabled=!l;
  $("labels").setAttribute("aria-pressed",labels);
  $("board").innerHTML=l?drawing(job,plan,sheetIndex,labels,step,false,settings,review.report):'<div class="empty"><b>'+(plan?"No stock assigned":job.parts.length?$("status").textContent:"Start your first layout")+'</b>'+(plan?"Review the unplaced parts below. Add compatible stock or check the allowed rotations.":job.parts.length?workspace[mode].running?"Checking fit and clearance. You can still edit the job.":"No active proposal. Review the inputs or replan.":"Add physical stock and demand lines in the editor.")+'</div>';
  const lines=new Set(currentLayouts().flatMap(x=>x.placements.map(p=>p.line)));
  $("legend").hidden=!l;
  $("legend").innerHTML=job.parts.filter(p=>lines.has(p.id)).map(p=>
    '<button class="legendPill" data-line="'+esc(p.id)+'"><span class="swatch" style="background:'+colors(job,p.id)[0]+'"></span>'+esc(p.part)+'</button>').join("");
  const steps=cutsHere(),c=steps[step-1];
  $("steps").hidden=!steps.length;
  $("steps").innerHTML='<div class="stepTools"><button data-step="'+(step-1)+'" aria-label="Previous cut"'+(!step?' disabled':'')+'>'+icon("prev")+'</button><strong>'+(step?"Cut "+step+" of "+steps.length:"All parts")+'</strong><button data-step="'+(step+1)+'" aria-label="Next cut"'+(step>=steps.length?' disabled':'')+'>'+icon("next")+'</button></div>'+
    (c?'<span>'+esc(c.stock)+' · '+c.axis.toUpperCase()+' = '+num(c.at)+" "+job.unit+" · "+num(c.kerf)+" "+job.unit+' kerf</span><button data-step="0">Reset</button>':'<span>Step through '+steps.length+' planned cut'+(steps.length===1?'':'s')+'</span>');
  highlight();
}
function highlight(){
  document.querySelectorAll("#board [data-line],#legend [data-line]").forEach(el=>{
    const active=selected===el.dataset.line||job.parts.some(p=>p.id===el.dataset.line&&p.order===selectedOrder);
    el.classList.toggle("dimmed",!!(selected||selectedOrder)&&!active);
    el.setAttribute("aria-pressed",active);
  });
  document.querySelectorAll(".row").forEach(row=>row.classList.toggle("selected",section==="parts"&&job.parts[row.dataset.row]?.id===selected));
}
const reasons={
  no_matching_stock:"No stock of this grade and thickness or section.",
  restricted_stock:"Matching stock is unavailable to this line.",
  held_stock_only:"Only held stock matches.",
  outside_usable_size:"Too large after trim, kerf or rotation constraints.",
  no_layout_found:"No legal fit found in this search.",
  search_limit:"Search limit reached. Try a smaller job."
};
function renderReport(){
  const tabs={orders:"Orders",placements:"Placements",stock:"Stock",...(mode==="profile"?{}:{cuts:"Saw cuts",offcuts:"Offcuts"}),unplaced:"Unplaced",balance:"Material"};
  if(!tabs[report])report="placements";
  const layouts=plan?.layouts||[],m=mode==="linear",s=plan?.summary;
  const totals={placements:s?.placed||0,cuts:s?.cuts||0,offcuts:layouts.reduce((n,l)=>n+l.offcuts.length,0),unplaced:s?.unplaced||0};
  $("reports").innerHTML=Object.entries(tabs).map(([key,name])=>'<button data-report="'+key+'" aria-pressed="'+(key===report)+'" class="'+(key==="unplaced"&&totals.unplaced?"problem":"")+'">'+name+(key in totals?'<span>'+totals[key]+'</span>':"")+'</button>').join("");
  if(report==="orders"||report==="stock"){
    $("report").innerHTML=report==="orders"?renderOrders():renderStockBalance();
    return;
  }
  const info=[],body=[];
  const row=(cols,cls="")=>body.push('<tr class="'+cls+'">'+cols.map(c=>'<td>'+c+'</td>').join("")+'</tr>');
  const stock=(l,i)=>m?esc(l.stock_id):'<button data-stock="'+i+'" aria-pressed="'+(sheetIndex===i)+'">'+esc(l.stock_id)+'</button>';
  const origin=b=>num(b.x)+(m?"":" | "+num(b.y));
  let columns=[],empty="No items to display.";
  if(report==="placements"){
    columns=["Stock","Part","Line / copy","Order","Rev","Origin ("+job.unit+")",m?"Length":"Bounds","Turn"];
    layouts.forEach((l,i)=>l.placements.forEach(p=>row([stock(l,i),'<span class="swatch" style="background:'+colors(job,p.line)[0]+'"></span>'+esc(p.part),
      esc(p.line)+" / "+p.copy,esc(p.order),esc(p.revision),origin(p.bounds),dim(p.bounds,job.unit),m?"—":p.angle+"°"])));
  }else if(report==="cuts"){
    columns=["Stock","Step","Axis","Start ("+job.unit+")","Kerf","Source origin","Source size"];
    let global=0;
    layouts.forEach((l,i)=>l.cuts.forEach(c=>{
      global++;
      const n=m?global:c.step;
      row([stock(l,i),'<button data-stock="'+i+'" data-step="'+n+'">'+c.step+'</button>',c.axis.toUpperCase(),num(c.at),num(c.kerf),origin(c.before),dim(c.before,job.unit)],(m||sheetIndex===i)&&step===n?"on":"");
    }));empty="No separating cuts in this plan.";
  }else if(report==="offcuts"){
    columns=["Stock","Reference","After cut","Origin ("+job.unit+")","Size","Disposition"];
    (review?.report.stock||[]).forEach((l,i)=>l.drops.forEach(b=>row([stock(l,i),
      '<code title="'+esc(b.reference)+'">'+b.reference.slice(0,8)+'…'+b.reference.slice(64)+'</code>',b.after_step,
      origin(b.bounds),dim(b.bounds,job.unit),b.meets_minimum?"Candidate · measure before reuse":"Below retained size"])));
    empty="No separate offcuts in this layout.";
  }else if(report==="unplaced"){
    columns=["Part","Line / copy","Order","Rev","Reason"];
    (plan?.unplaced||[]).forEach(p=>row([esc(p.part),esc(p.line)+" / "+p.copy,esc(p.order),esc(p.revision),esc(reasons[p.reason]||p.reason)]));
    empty=plan?"All requested copies are placed.":"Add parts to start.";
  }else{
    columns=["Measure","Value","Interpretation"];
    if(s){
      const add=(name,n,desc)=>row([name,num(n,7)+" "+s.measure_unit,desc]);
      add("Gross",s.gross,"Physical stock opened, including remnants.");
      add("Net",s.net,"Placed material less any openings.");
      add("Unused",s.unused,"Gross minus net. Includes trim and processing losses.");
      if(review.report.stock.some(r=>r.trim==null))info.push("Edge loss on measured shapes stays in unused area. Separate trim is unknown.");
      else add("Trim",s.trim,"Excluded edge and clamp allowance on opened stock.");
      if(review.report.currency)row(["Estimated cost",valueText(review),"Stock plus handling less conditional reuse credit. See Setup for assumptions."]);
      if(s.cuts!==undefined){
        add("Saw loss",s.saw_loss,"Material consumed by separating cuts.");
        add("Offcuts",s.offcut_measure,"Pieces left after replaying the cuts.");
      }else info.push("No profile offcuts are returned. Unused area includes spacing, openings and the remaining skeleton.");
    }
    info.push("Totals combine all compatible and separate material groups in this job. Review each stock ID before making decisions.");
  }
  $("report").innerHTML=body.length?'<table><thead><tr>'+columns.map(c=>'<th>'+c+'</th>').join("")+'</tr></thead><tbody>'+body.join("")+'</tbody></table>'+info.map(t=>'<div class="note" style="padding:9px 16px">'+esc(t)+'</div>').join(""):'<div class="empty">'+empty+'</div>';
}
function wire(){
  document.querySelectorAll("[data-icon]").forEach(el=>el.innerHTML=icon(el.dataset.icon));
  $("examples").innerHTML='<option value="">Load example…</option>'+Object.keys(SAMPLES).sort().map(k=>'<option value="'+k+'">'+esc(SAMPLES[k].name)+'</option>').join("");
  $("examples").onchange=e=>{const key=e.target.value;e.target.value="";if(key)safe(()=>loadSample(key));};
  $("close").onclick=$("cancel").onclick=()=>$("dialog").close();
  $("reset").textContent="Reset demo";$("reset").onclick=()=>safe(()=>loadSample(first[mode]));
  $("new").onclick=newJob;
  $("open").onclick=()=>$("jobFile").click();
  $("checkSource").onclick=()=>$("sourceFile").click();
  $("save").onclick=()=>{download("job.json",JSON.stringify(envelope()),"application/json");workspace[mode].dirty=false;renderState();};
  $("cancelPlan").onclick=()=>{stopWork();renderState();renderAlternatives();renderSheet();$("retryPlan").hidden?$("compare").focus():$("retryPlan").focus();};
  $("retryPlan").onclick=()=>{const w=workspace[mode];if(w.withdrawn){w.saved=null;w.dirty=true;}runPlan();};
  $("editJson").onclick=rawEditor;
  $("about").onclick=showHelp;
  $("export").onclick=exportPlan;
  $("compare").onclick=()=>safe(compareJobs);
  $("expand").onclick=()=>modal("Layout · "+job.job_id,'<div class="largeBoard">'+drawing(job,plan,sheetIndex,labels,step,false,settings,review.report)+'</div>',null,"",null,true);
  $("labels").onclick=()=>{labels=!labels;renderSheet();};
  $("sheetIndex").onchange=e=>{sheetIndex=Number(e.target.value);selected=null;step=0;renderSheet();renderReport();};
  for(const id of ["jobFile","sourceFile","dxfFile"])$(id).onchange=async e=>{
    const files=Array.from(e.target.files),file=files[0];e.target.value="";if(!file)return;
    if(id==="sourceFile"||id==="jobFile"&&files.length>1){
      if(id==="sourceFile"&&!review)return;
      return checkAgainstSource(async()=>{
        if(files.length>2||files.some(f=>f.size>8*1048576))throw Error("Choose at most two files of up to 8 MiB each.");
        return Promise.all(files.map(async f=>new TextDecoder("utf-8",{fatal:true}).decode(await f.arrayBuffer())));
      },id==="sourceFile"?review:null);
    }
    return readForEditor(async()=>{
      if(file.size>(id==="jobFile"?8:1)*1048576)throw Error("File exceeds preview limits.");
      return new TextDecoder("utf-8",{fatal:true}).decode(await file.arrayBuffer());
    },text=>{
      if(id==="jobFile"){
        const {req,params,saved}=parseJob(text);
        if(canReplace(family(req.process)))commit(req,{params,saved,dirty:false,tab:"parts"});
      }else{
        if(mode!=="profile")throw Error("Switch to Profiles first.");
        const contour=parseProfileDXF(text,job.unit,true);
        editRow("parts",-1,{...contour,name:file.name.replace(/\.dxf$/i,"").slice(0,80)});
      }
    });
  };
  $("editor").onchange=e=>{
    const idx=e.target.dataset.qty;
    if(idx===undefined)return;
    const d=structuredClone(job);d.parts[idx].qty=Number(e.target.value);
    try{commit(d);}catch(err){e.target.value=job.parts[idx].qty;message(err.message+" The previous quantity was restored.");}
  };
  document.addEventListener("click",e=>{
    const target=e.target.closest("button, [data-line]");
    if(!target)return;
    const a=target.dataset;
    safe(()=>{
      if(a.mode&&mode!==a.mode)switchTo(a.mode);
      if(a.tab||target.id==="settings"){section=a.tab||"setup";renderEditor();}
      if(a.edit!==undefined)editRow(section,Number(a.edit));
      if(target.id==="addRow")editRow(section);
      if(target.id==="importDXF")$("dxfFile").click();
      if(target.id==="importList")importList();
      if(target.id==="editValues")editValues();
      if(a.order!==undefined)selectOrder(a.order);
      if(a.use)useAlternative(a.use);
      if(target.id==="resumeCompare")compareJobs(true);
      if(target.id==="closeCompare")compareJobs();
      if(a.report){
        report=a.report;renderReport();
        $("reports").querySelector('[data-report="'+report+'"]')?.focus({preventScroll:true});
      }
      if(a.line!==undefined){
        selectedOrder=null;
        document.querySelectorAll("[data-order]").forEach(b=>b.setAttribute("aria-pressed","false"));
        selected=selected===a.line?null:a.line;highlight();
        document.querySelectorAll(".largeBoard [data-line]").forEach(el=>el.classList.toggle("dimmed",selected!==null&&selected!==el.dataset.line));
      }
      if(a.step!==undefined||a.stock!==undefined){
        if(a.keepOrder!==undefined){selectedOrder=a.keepOrder;selected=null;}
        if(a.stock!==undefined&&mode!=="linear"){sheetIndex=Number(a.stock);selected=null;}
        step=Number(a.step||0);const scroll=$("report").scrollTop;
        const stepButton=$("steps").contains(target);
        const cutLink=$("report").contains(target)&&a.step!==undefined;
        const label=target.getAttribute("aria-label");
        renderSheet();renderReport();$("report").scrollTop=scroll;
        if(stepButton){
          const available=[...$("steps").querySelectorAll("button:enabled")];
          (available.find(b=>b.getAttribute("aria-label")===label)??available[0])?.focus({preventScroll:true});
        }else if(cutLink){
          $("report").querySelector('[data-step="'+step+'"]')?.focus({preventScroll:true});
        }
      }
    });
  });
  document.addEventListener("keydown",e=>{
    if((e.key==="Enter"||e.key===" ")&&e.target.matches("svg [data-line]")){
      e.preventDefault();e.target.dispatchEvent(new MouseEvent("click",{bubbles:true}));
    }
  });
  window.addEventListener("beforeunload",e=>{
    if(Object.values(workspace).some(w=>w.dirty)){e.preventDefault();e.returnValue=true;}
  });
}
try{
  const compiled=new WebAssembly.Module(decodeCutstockBundle(WASM64));
  engine=loadCutstock(compiled);
  runner=cutstockWorkers.createReviewRunner(compiled,loadCutstock);
  wire();loadSample(first.profile);
}catch(err){message("The planner could not load. Use a current browser with WebAssembly enabled. "+err.message);}
