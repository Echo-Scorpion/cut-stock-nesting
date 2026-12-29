// Editors work on copies. A rejected change leaves the previous job intact.
function input(key,title,val,type="text",opts=""){
  return '<label>'+esc(title)+'<input name="'+key+'" type="'+type+'" value="'+esc(val??"")+'" required '+(type==="text"?'maxlength="80" ':'')+opts+'></label>';
}
function measure(key,title,val,allowZero=false){
  return input(key,title+" ("+job.unit+")",val,"number",'min="'+(allowZero?0:0.001)+'" max="100000" step="0.001"');
}
function choice(name,title,val,options){
  return '<label>'+esc(title)+'<select name="'+name+'">'+Object.entries(options).map(([v,t])=>'<option value="'+esc(v)+'"'+(v===val?" selected":"")+'>'+esc(t)+'</option>').join("")+'</select></label>';
}
function check(name,value,title,checked){
  return '<label class="check"><input type="checkbox" name="'+name+'" value="'+esc(value)+'"'+(checked?' checked':'')+'>'+esc(title)+'</label>';
}
function note(s){return '<p class="note">'+esc(s)+'</p>';}
function modal(title,html,onSubmit,action="Apply",onDelete=null,wide=false){
  const d=$("dialog"), form=$("fields");
  d.classList.toggle("wide",wide);
  $("dialogTitle").textContent=title;
  $("formError").hidden=true;
  $("modalBody").innerHTML=html;
  $("apply").hidden=!onSubmit;
  $("apply").disabled=false;
  $("apply").textContent=action;
  $("cancel").textContent=onSubmit?"Cancel":"Close";
  $("remove").hidden=!onDelete;$("remove").textContent="Remove";
  function attempt(fn){
    try{if(fn()!==false)d.close();}
    catch(e){$("formError").textContent=e.message;$("formError").hidden=false;$("formError").scrollIntoView({block:"nearest"});}
  }
  $("remove").onclick=()=>attempt(onDelete);
  form.onsubmit=e=>{e.preventDefault();if(onSubmit)attempt(()=>onSubmit(new FormData(form)));};
  if(!d.open)d.showModal();
  d.scrollTop=0;
}
const procName={plasma:"Plasma",laser:"Laser",waterjet:"Waterjet",linear:"Bar, tube & extrusion",panel:"Panel saw"};
const profiles={plasma:procName.plasma,laser:procName.laser,waterjet:procName.waterjet};
function newJob(){
  const html='<div class="formGrid">'+input("job_id","Job ID","NEW-001")+
    choice("unit","Dimensions",job.unit,{mm:"Millimetres",in:"Inches"})+
    choice("process","Cutting process",job.process,procName)+
    input("kerf","Kerf in chosen unit","","number",'min=".001" step=".001" max="100000"')+
    input("demand_revision","Demand revision","DRAFT-1")+input("stock_revision","Stock revision","DRAFT-1")+'</div>'+
    note("Starts with no parts or stock and zero extra web and edge trim. Set your actual allowances in Setup. The new draft replaces the selected process workspace.");
  modal("New job",html,f=>{
    const proc=f.get("process"),key=family(proc);
    if(!canReplace(key))return false;
    const draft={version:1,job_id:f.get("job_id"),process:proc,unit:f.get("unit"),demand_revision:f.get("demand_revision"),
      stock_revision:f.get("stock_revision"),parts:[],stock:[],policy:{edge:0,web:0,kerf:Number(f.get("kerf")),prefer_remnants:true,search:"multi"}};
    commit(draft,{params:{},dirty:true,tab:"stock",allowEmpty:true});
  },"Start job");
}
function setupEditor(){
  const p=job.policy;
  return '<form id="setupForm">'+input("job_id","Job ID",job.job_id)+
    '<div class="formGrid">'+input("demand_revision","Demand revision",job.demand_revision)+input("stock_revision","Stock revision",job.stock_revision)+'</div>'+
    (mode==="profile"?choice("process","Process",job.process,profiles):"")+
    '<div class="formGrid">'+measure("edge",mode==="linear"?"Trim per end":"Trim per edge",p.edge,true)+measure("kerf","Kerf",p.kerf)+
    (mode==="profile"?measure("web","Extra web",p.web,true):"")+
    shopControls()+'</div>'+
    check("prefer","1","Prefer available remnants",p.prefer_remnants)+
    note(mode==="profile"?"Profile spacing is kerf plus web. Interior holes stay reserved. Changing the process keeps your allowances.":"Trim is already excluded. A cut consumes one kerf unless the part ends exactly at the stock boundary.")+
    note("All dimensions use "+job.unit+". Start a new job to change units.")+
    (mode==="panel"?note("A new stage begins when the cut direction changes along a branch."):"")+
    (mode==="linear"?note("The clamp allowance reserves extra length at the high end of each bar."):"")+
    (settings.currency?note(settings.currency+" · handling "+amount(settings.handling_micros??0)+" per piece · reuse credit "+(settings.credit_bps??0)/100+"%"):"")+
    '<button type="button" id="editValues">Material values…</button>'+
    '<button class="primary">Apply setup</button></form>';
}
function applySetup(f){
  const d=structuredClone(job);
  for(const k of ["job_id","demand_revision","stock_revision","process"])if(f.has(k))d[k]=f.get(k);
  for(const k of ["edge","kerf","web"])if(f.has(k))d.policy[k]=Number(f.get(k));
  const key=f.get("strategy");
  const {settings:params}=alternativeInput(key);
  d.policy.search=key==="quick"?"quick":"multi";d.policy.prefer_remnants=f.has("prefer");
  for(const name of ["min_drop_length","min_drop_width","clamp_end","max_stages"])
    if(f.has(name))params[name]=f.get(name)===""?null:Number(f.get(name));
  commit(d,{params,allowEmpty:true});
}
function nextId(rows,prefix){
  let n=1;while(rows.some(x=>x.id===prefix+n))n++;
  return prefix+n;
}
function editRow(group,index=-1,dxf=null){
  const part=group==="parts",isNew=index<0,linear=mode==="linear",profile=mode==="profile",metric=job.unit==="mm";
  const rows=job[group],ref=(part?job.stock:job.parts)[0]||rows[0]||{};
  let r;
  if(!isNew)r=rows[index];
  else {
    const size=metric?100:4,stockL=metric?(linear?6000:2440):(linear?240:96);
    r={id:nextId(rows,part?"L":"S"),material:ref.material||"",length:part?size:stockL};
    if(linear)r.section=ref.section||"";
    else {r.thickness=ref.thickness??"";r.width=part?size/2:(metric?1220:48);}
    if(part){
      Object.assign(r,{part:dxf?.name||"",qty:1,order:job.parts[0]?.order||job.job_id,revision:"A"});
      if(!linear)r.angles=[0];
      if(profile){
        r.outline=dxf?.outline||[[0,0],[size,0],[size,size/2],[0,size/2]];
        r.holes=dxf?.holes||[];
      }
    }else Object.assign(r,{kind:"full",state:"available"});
  }
  let body='<div class="formGrid">'+input("id",part?"Line ID":"Stock ID",r.id);
  if(part)body+=input("part","Part name or ID",r.part)+input("order","Work order",r.order)+
      input("revision","Part revision",r.revision)+input("qty","Quantity",r.qty,"number",'min="1" max="512" step="1"');
  body+=input("material","Material / grade",r.material);
  body+=linear?input("section","Section incl. wall",r.section):measure("thickness","Thickness",r.thickness);
  if(!part||!profile){
    body+=measure("length","Length",r.length);
    if(!linear)body+=measure("width","Width",r.width);
  }
  if(!part)body+=choice("kind","Stock type",r.kind,{full:"Full stock",remnant:"Remnant"})+
    choice("state","State",r.state,{available:"Available",held:"Held"});
  body+='</div>';
  if(part&&!linear){
    body+='<fieldset><legend>Allowed rotations</legend><div class="angleList">'+(profile?[0,90,180,270]:[0,90]).map(a=>check("angles",a,a+"°",r.angles.includes(a))).join("")+"</div></fieldset>";
    if(profile)body+='<label>Outline in '+job.unit+' · array of [x, y] points<textarea class="mono" name="outline" required>'+esc(JSON.stringify(r.outline))+'</textarea></label>'+
      '<label>Openings · array of rings<textarea class="mono" name="holes" required>'+esc(JSON.stringify(r.holes||[]))+'</textarea></label>'+
      note("Closure is automatic. Openings must be wholly inside the part.")+arcControls(r,dxf);
    else body+=note("Select only 0° to preserve the part's length direction along the sheet.");
  }
  if(!part)body+=stockControls(r)+note("One record per physical stock piece. Material and "+(linear?"section":"thickness")+" must match the part. Held stock stays unavailable.");
  const save=f=>{
    const item={};
    for(const [k,v] of f.entries()){
      if(k.startsWith("_"))continue;
      if(["thickness","qty","length","width"].includes(k))item[k]=Number(v);
      else if(k==="angles")item.angles=f.getAll(k).map(Number);
      else if(["outline","holes"].includes(k))item[k]=JSON.parse(v);
      else item[k]=v;
    }
    if(part&&!linear&&!item.angles)throw Error("Choose at least one allowed rotation.");
    const d=structuredClone(job);
    if(isNew)d[group].push(item);else d[group][index]=item;
    const params=editPolicy(part,isNew?null:r.id,item,f,dxf?.bulges);
    commit(d,{params,allowEmpty:true,tab:group});
  };
  const remove=()=>{
    if(!window.confirm("Remove "+r.id+" from this job?"))return false;
    const d=structuredClone(job);d[group].splice(index,1);commit(d,{params:editPolicy(part,r.id,null),allowEmpty:true});
  };
  modal((isNew?"Add ":"Edit ")+(part?"part":"stock"),body,save,isNew?"Add to job":"Save changes",isNew?null:remove);
  if(!part){
    const scope=$("fields").elements.namedItem("_scope");
    scope.onchange=()=>{$("eligible").hidden=scope.value!=="selected";};
  }
}
function rawEditor(){
  modal("Edit job JSON",note("The solver validates the whole request. Keep dimensions in one unit and update revision references for a new snapshot.")+
    '<label>Request<textarea id="json" class="mono" name="payload" spellcheck="false" required>'+esc(JSON.stringify(envelope(),null,2))+'</textarea></label>',f=>{
      const {req,params,saved}=parseJob(f.get("payload"));
      if(family(req.process)!==mode&&!canReplace(family(req.process)))return false;
      commit(req,{params,saved,tab:"parts"});
    },"Validate & run");
}
function exportPlan(){
  const actions=[
    ["Checked proposal JSON","The full job, constraints, order balances, placements, cuts and shortfalls. Open it again to recalculate and check the evidence.",()=>download("review.json",JSON.stringify(review),"application/json")],
    ["Layout SVG",mode==="linear"?"All bars in a single drawing.":"The sheet currently in view. For presentation only.",()=>download("layout.svg",drawing(job,plan,sheetIndex,labels,0,true,settings,review.report),"image/svg+xml")],
    ["Print view","Current layout and selected report. Other sheets are available in the plan JSON.",()=>window.print()]
  ];
  modal("Export plan",note("Preview only. A nesting plan does not reserve inventory or generate toolpaths.")+actions.map(([title,desc],i)=>
    '<button class="download" type="button" data-download="'+i+'"'+(i===1&&!plan.layouts.length?' disabled':'')+'>'+icon(i===2?"print":"download")+'<span>'+title+'<small>'+desc+'</small></span></button>').join(""),null);
  $("modalBody").querySelectorAll("[data-download]").forEach(el=>el.onclick=()=>{
    $("dialog").close();actions[Number(el.dataset.download)][2]();
  });
}
function importList(){
  const header=cutlist.columns(mode).join(",");
  modal("Import a cut list",note("Load a UTF-8 file or paste comma-separated or tab-separated cells, including the header. All rows must use "+job.unit+". Each ID identifies one demand line.")+
    '<label>Choose CSV or TSV<input id="fileList" type="file" accept=".csv,.tsv,text/csv,text/tab-separated-values"></label>'+
    '<label>Header and demand rows<textarea name="text" id="listBody" class="mono" spellcheck="false" required>'+header+'\n</textarea></label>'+
    (mode==="panel"?note("Use 0 for length along the sheet, 90 for a fixed turn, or 0|90 for either."):"")+
    choice("how","When imported","append",{append:"Add to current demand",replace:"Replace all demand lines"})+
    note("This keeps the current stock, policy, job ID and revision references. Review them under Setup."), f=>{
      const items=cutlist.parseCutList(f.get("text"),mode,job.unit);
      const d=structuredClone(job);
      if(f.get("how")==="replace"&&settings.stock_rules?.some(r=>r.allowed_lines!=null))
        throw Error("Review protected stock allocations before replacing demand. Replace the full snapshot through Open job.");
      d.parts=f.get("how")==="append"?d.parts.concat(items):items;
      commit(d,{tab:"parts"});
    },"Import & run");
  $("fileList").onchange=async e=>{
    const f=e.target.files[0];if(!f)return;
    const box=$("listBody");$("apply").disabled=true;
    try{
      box.value="";
      if(f.size>1048576)throw Error("File exceeds the 1 MiB preview limit.");
      box.value=new TextDecoder("utf-8",{fatal:true}).decode(await f.arrayBuffer());
      if(box.isConnected)$("formError").hidden=true;
    }catch(err){
      if(box.isConnected){$("formError").textContent=err.message;$("formError").hidden=false;}
    }finally{if(box.isConnected)$("apply").disabled=false;}
  };
}
function showHelp(){
  modal("Using Cutstock",
    '<p><b>1. Try a sample.</b> Each process has its own temporary workspace. Compare the quick and multi-pass searches on the tube bundle.</p>'+
    '<p><b>2. Start a job.</b> Select units and enter a kerf. Add one stock record per available bar, sheet or remnant. Set trim and web under Setup. Use exact material and section or thickness matches.</p>'+
    '<p><b>3. Add demand.</b> Enter lengths or panel dimensions, paste a cut list, or add a profile by coordinates or DXF. Use flat, closed LWPOLYLINE contours in matching units. Circular bulges require an explicit error tolerance. Openings stay reserved.</p>'+
    '<p><b>4. Review.</b> Edits rerun the planner when applied. Select a part in the drawing, check any unplaced copies and step through saw cuts. Origin is bottom left. Coordinates mark the start of the kerf. A complete layout covers demand within the model. It needs shop review.</p>'+
    '<p><b>5. Save and check.</b> Save the job and export the checked proposal separately. Open a proposal to replay it. Use Check source file or select both files with Open job to compare a separate current input. A file match cannot establish live ERP freshness. Unsaved edits stay in memory.</p>'+
    '<details><summary>Cutstock license and third-party notices</summary><pre class="notices" id="licenses"></pre></details>',null);
  $("licenses").textContent=$("notices").content.textContent;
}

// Additional shop policy stays in the review envelope. Raw v1 jobs remain
// readable. A saved job never discards its constraints or arc definitions.
const jsonArea=(k,label,val)=>'<label>'+esc(label)+'<textarea class="mono" name="'+k+'" spellcheck="false">'+esc(val==null?"":JSON.stringify(val))+'</textarea></label>';
const microsText=n=>n==null?"":amount(n).replaceAll(",","");
function micros(value){
  if(!/^\d{1,10}(\.\d{1,6})?$/.test(value))throw Error("Use a nonnegative amount with up to six decimal places.");
  const [w,f=""]=value.split("."),n=BigInt(w)*1000000n+BigInt(f.padEnd(6,"0"));
  if(n>9007199254740991n)throw Error("Amount exceeds the exact currency range.");
  return Number(n);
}
function shopControls(){
  return (mode==="linear"?measure("clamp_end","Extra end clamp",settings.clamp_end??0,true):"")+
    (mode==="panel"?'<label>Maximum stages<input name="max_stages" type="number" min="1" max="512" placeholder="No limit" value="'+(settings.max_stages??"")+'"></label>':"")+
    (mode==="profile"?"":measure("min_drop_length","Retain length ≥",settings.min_drop_length??0,true))+
    (mode==="panel"?measure("min_drop_width","Retain width ≥",settings.min_drop_width??0,true):"")+
    choice("strategy","Search",identity()==="gross"?"optimize":identity(),{optimize:"Optimized",...(settings.currency?{value:"Optimized by cost"}:{}),multi:"Multi-pass",quick:"Quick"});
}
function editValues(){
  const moneyInput=(key,title,val)=>input(key,title,microsText(val),"text",'inputmode="decimal"');
  const html=note("Use one currency and the full value of each available physical piece. These are comparison assumptions only.")+
    '<div class="formGrid">'+input("currency","Currency code",settings.currency??"","text",'pattern="[A-Z]{3}" placeholder="USD"')+
    moneyInput("handling","Handling per piece",settings.handling_micros??0)+
    job.stock.map((s,i)=>s.state==="held"?"":moneyInput("price"+i,s.id,ruleFor(s.id)?.cost_micros)).join("")+'</div>'+
    (mode==="profile"?"":input("credit","Reuse credit in basis points (0–10,000)",settings.credit_bps??0,"number",'min="0" max="10000" step="1"')+
      note("Eligible saw drops receive a fraction of their proportional stock value. 2,500 basis points means 25%. Set retained dimensions in Setup."))+
    check("value","1","Rank equal coverage by estimated cost",settings.objective==="value");
  modal("Material values",html,f=>{
    const params=structuredClone(settings);
    params.currency=f.get("currency");params.handling_micros=micros(f.get("handling"));
    params.credit_bps=Number(f.get("credit"));
    params.objective=f.has("value")?"value":"material";
    if(f.has("value"))params.strategy="optimize";
    params.stock_rules=job.stock.map((s,i)=>{
      const {cost_micros,...rule}=ruleFor(s.id)??{stock_id:s.id};
      if(f.has("price"+i))rule.cost_micros=micros(f.get("price"+i));
      return rule;
    });
    commit(job,{params,allowEmpty:true});
  },"Apply values",settings.currency?()=>{
    if(!window.confirm("Clear all value assumptions?"))return false;
    const params=structuredClone(settings);
    for(const key of ["currency","handling_micros","credit_bps","objective"])delete params[key];
    for(const row of params.stock_rules??[])delete row.cost_micros;
    commit(job,{params,allowEmpty:true});
  }:null);
  if(settings.currency)$("remove").textContent="Clear values";
}
function stockControls(r){
  const rule=ruleFor(r.id)||{};
  const lines=rule.allowed_lines;
  return '<fieldset><legend>Eligible demand</legend>'+
    choice("_scope","Allocation",lines==null?"all":"selected",{all:"All matching lines",selected:"Selected lines only"})+
    '<div id="eligible" '+(lines==null?'hidden':'')+'>'+
    job.parts.map(p=>check("_allowed",p.id,p.order+" · "+p.id+" · "+p.part,lines?.includes(p.id))).join("")+
    note("With no lines selected this piece is unavailable to every line.")+'</div></fieldset>'+
    (settings.currency?'<label>Value in '+esc(settings.currency)+'<input name="_price" inputmode="decimal" value="'+microsText(rule.cost_micros)+'"></label>':"")+
    (mode==="profile"?'<details '+(rule.boundary||rule.keepouts?.length?'open':'')+'><summary>Measured stock &amp; exclusions</summary>'+
      note("Use untrimmed stock coordinates in "+job.unit+". A remnant boundary must span the measured length and width. Leave it blank for rectangular stock.")+
      jsonArea("_boundary","Remnant boundary · one [x, y] ring",rule.boundary)+
      jsonArea("_zones","Keep-out zones · array of rings",rule.keepouts??[])+'</details>':"");
}
function arcControls(r,dxf){
  const spec=dxf?.bulges??curveFor(r.id);
  const data=spec?{outline:spec.outline,holes:spec.holes??[]}:null;
  return '<details '+(spec?"open":"")+'><summary>Circular arcs</summary>'+
    note("One signed bulge per outgoing edge. Zero means straight. Keep corresponding arrays for the outline and every opening.")+
    jsonArea("_bulges","Bulges · outline and holes",data)+
    '<label>Maximum error ('+job.unit+')<input name="_tolerance" type="number" min="0.001" step="0.001" max="100000" value="'+(spec?.tolerance??"")+'" '+(spec?"required":"")+'></label>'+
    note("Includes tick rounding. The planner increases clearance by this allowance on each side. Area is measured on the converted polygon.")+'</details>';
}
function editPolicy(part,old,item,f,imported){
  const params=structuredClone(settings);
  if(!part){
    params.stock_rules=(params.stock_rules||[]).filter(s=>s.stock_id!==old);
    if(item){
      const rule={stock_id:item.id};
      if(f.get("_scope")==="selected")rule.allowed_lines=f.getAll("_allowed");
      if(f.get("_price"))rule.cost_micros=micros(f.get("_price"));
      if(f.get("_boundary")?.trim())rule.boundary=JSON.parse(f.get("_boundary"));
      if(f.get("_zones")?.trim())rule.keepouts=JSON.parse(f.get("_zones"));
      params.stock_rules.push(rule);
    }
  }else{
    if(item?.id!==old){
      for(const rule of params.stock_rules??[]){
        if(rule.allowed_lines?.includes(old)){
          if(item)throw Error("Review stock restrictions before changing a protected line ID.");
          rule.allowed_lines=rule.allowed_lines.filter(l=>l!==old);
        }
      }
    }
    params.curves=(params.curves??[]).filter(c=>c.line!==old);
    if(item&&mode==="profile"){
      const text=f.get("_bulges").trim();
      if(!text&&(imported||curveFor(old)||f.get("_tolerance")))
        throw Error("Missing bulges. Replace the full curve definition in Edit job JSON to change a curved part to straight edges.");
      if(text){
        const data=JSON.parse(text);
        if(!f.get("_tolerance")||!data?.outline||Object.keys(data).some(k=>k!=="outline"&&k!=="holes"))
          throw Error("Provide the outline and hole bulges and a positive error tolerance.");
        params.curves.push({line:item.id,outline:data.outline,holes:data.holes??[],tolerance:Number(f.get("_tolerance"))});
      }
    }
  }
  return params;
}
