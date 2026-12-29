/**
 * Mount directly in the ERP window. The caller owns the authenticated
 * sessions, authorized cut list and measured pieces. No network transport,
 * inventory commands, production release or persistent cache is created.
 */
import {connectCompanion} from "./companion.mjs";
import {createReviewRunner,loadCutstock,drawing} from "./runtime.mjs";

const css = [
  ":host{display:block;color:#142735;font:14px/1.45 'Segoe UI',system-ui,sans-serif;font-variant-numeric:tabular-nums}",
  "*{box-sizing:border-box} [hidden]{display:none!important} h2,p,h3,dl,dd{margin:0} h2{font-size:19px} h3{font-size:15px}",
  "section{border:1px solid #d3dfe3;overflow:hidden;border-radius:12px;background:white;overflow-wrap:anywhere}",
  "header,form,.flex,.tools{display:flex;align-items:center;gap:10px;flex-wrap:wrap}",
  "header{background:#0e2432;color:white;justify-content:space-between;padding:13px 18px}",
  "header b{color:#ffc563} label{display:grid;gap:5px;font-size:13px;font-weight:600;flex:1 1 320px;min-width:0}",
  "form{align-items:flex-end;padding:15px 18px 10px}button,input,select{font:inherit;border-radius:7px;border:1px solid #bccdd2;min-height:38px;padding:7px 11px;min-width:0;background:white;color:#142735}",
  "input{width:100%;font-family:Consolas,monospace;font-weight:400}button{cursor:pointer;font-weight:600}",
  "button[type=submit]{background:#00675f;color:white;border-color:#00675f}button:disabled{opacity:.55;cursor:default}",
  ":focus-visible{outline:3px solid #007269;outline-offset:2px}small,.hint{font-size:12px;color:#526777}",
  ".status{padding:8px 18px 13px;font-weight:600;color:#00675f}.status.warn{color:#8a3519;background:#fff2e1;padding-top:13px}",
  ".flex{justify-content:space-between}#facts{padding:12px 18px;background:#f0f7f6;display:grid;gap:6px}",
  ".metrics{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(145px,100%),1fr));gap:9px;padding:16px 18px}",
  "dt{font-size:12px;font-weight:600;color:#526777}dd{font-size:18px;font-weight:650}",
  ".chart{background:#f6f9fa;overflow:auto;border-block:1px solid #dbe3e6;max-height:65vh}svg{display:block;width:100%;max-height:460px}svg.bars{max-height:none}",
  ".chart.zoom svg{min-width:860px;width:160%;max-height:none}.chart.zoom{overscroll-behavior:contain}",
  ".chart [data-line]{cursor:pointer}.dimmed{opacity:.24}.tools{padding:12px 18px}.tools select{max-width:100%}",
  "details{padding:10px 18px 13px;border-top:1px solid #dbe3e6}summary{cursor:pointer;font-weight:600;color:#00675f;padding:5px 0}",
  ".record{margin-top:8px;padding:9px 0;border-top:1px solid #e9edef}.record:first-of-type{border:0;margin-top:0}",
  ".notice{background:#fff4e7;color:#8a3519;padding:12px 18px}footer{padding:10px 18px;background:#f7fafb;font-size:12px;color:#526777}",
  "button[aria-pressed=true]{background:#e6f5f0;color:#00675f}pre{white-space:pre-wrap}",
].join("\n");
function el(tag,content,cls){
  const node=document.createElement(tag);
  if(content!=null)node.textContent=String(content);
  if(cls)node.className=cls;
  return node;
}
function button(label,act){
  const b=el("button",label);b.type="button";b.onclick=act;return b;
}
function listing(title,lines,open=false){
  const box=el("details");
  box.open=open;
  box.append(el("summary",title),...lines.map(([name,info])=>{
    const line=el("div",null,"record");
    line.append(el("strong",name),el("p",info,"hint"));return line;
  }));
  return box;
}

function layout(block,answer){
  const {plan,input,report}=answer.review;
  const job=input.request, bars=job.process==="linear";
  const controls=el("div",null,"tools"),image=el("div",null,"chart"),desc=el("div",null,"hint");
  const choose=el("select");choose.setAttribute("aria-label","Sheet");
  let id=0,step=0,focus=null;
  const cuts=()=> (bars?plan.layouts:[plan.layouts[id]]).flatMap(l=>l.cuts.map(c=>({...c,stock:l.stock_id})));
  const back=button("Previous cut",()=>{if(step>0){step--;paint();}});
  const next=button("Next cut",()=>{if(step<cuts().length){step++;paint();}});
  const reset=button("All parts",()=>{step=0;focus=null;paint();});
  if(!bars&&plan.layouts.length>1){
    plan.layouts.forEach((l,i)=>choose.add(new Option(l.stock_id,String(i))));
    choose.onchange=()=>{id=Number(choose.value);step=0;focus=null;paint();};
    controls.append(choose);
  }
  const pick=node=>{
    const item=node.closest("[data-line]");
    if(!item)return;
    focus=item.dataset.line===focus?null:item.dataset.line;
    highlight();
  };
  function highlight(){
    image.querySelectorAll("[data-line]").forEach(item=>{
      item.classList.toggle("dimmed",focus!==null&&focus!==item.dataset.line);
      item.setAttribute("aria-pressed",item.dataset.line===focus);
    });
  }
  image.onclick=e=>pick(e.target);
  image.onkeydown=e=>{if(["Enter"," "].includes(e.key)){e.preventDefault();pick(e.target);}};
  const zoom=button("Enlarge layout",()=>{
    const larger=image.classList.toggle("zoom");
    zoom.textContent=larger?"Fit layout":"Enlarge layout";
    if(!larger)image.scrollTo(0,0);
  });
  image.setAttribute("role","region");
  image.setAttribute("aria-label","Material layout");
  image.tabIndex=0;
  desc.setAttribute("aria-live","polite");
  controls.append(back,next,reset,zoom,desc);
  function paint(){
    // Source text is escaped by the shared SVG renderer. Its only input
    // is a checked Rust result produced in this window.
    image.innerHTML=drawing(job,plan,id,true,step,false,input.settings,report);
    const rows=cuts(),c=rows[step-1];
    back.disabled=step===0;next.disabled=step===rows.length;
    back.hidden=next.hidden=!rows.length;
    desc.textContent=c?"Cut "+step+" of "+rows.length+" · "+c.stock+" · "+c.axis.toUpperCase()+" = "+c.at+" "+job.unit+" · kerf "+c.kerf:
      (bars?"Bars shown to scale":plan.layouts[id].stock_id)+(rows.length?" · "+rows.length+(rows.length===1?" cut":" cuts"):"");
    highlight();
  }
  paint();block.append(image,controls);
}
function present(block,answer){
  const {source,review}=answer,{plan,report,input}=review,s=plan.summary;
  const facts=el("div");facts.id="facts";
  facts.append(el("h3",report.orders.map(o=>o.order).join(" · ")+" · "+source.release_id+" · Rev "+source.revision),
    el("span","Packet "+String(source.packet_number).padStart(3,"0")+" · Routing "+source.routing_revision+" · Operation "+source.operation_id+
      " · Geometry "+source.geometry_revision+" · Stock "+source.stock_revision),
    el("span","Inventory "+source.stock_generation.slice(0,12)+" · Policy "+source.policy_revision+
      " · Checked through "+new Date(source.valid_until).toLocaleString(),"hint"));
  const metrics=el("dl",null,"metrics");
  for(const [label,value] of [["Coverage",s.placed+" / "+s.requested+" placed"],["Pieces of stock",s.stock_used],
    ["Material yield",s.utilization_pct==null?"—":s.utilization_pct+"%"],
    [s.cuts==null?"Unused area":"Saw cuts",s.cuts??s.unused+" "+s.measure_unit]]){
    const metric=el("div");metric.append(el("dt",label),el("dd",value));metrics.append(metric);
  }
  block.append(facts,metrics);
  if(plan.unplaced.length){
    block.append(el("div",plan.unplaced.length+" outstanding. This proposal does not cover all demand.","notice"));
    block.append(listing("Missing copies",plan.unplaced.map(p=>[p.order+" · "+p.line+" / "+p.copy+
      " · "+p.part+" · Rev "+p.revision,p.reason.replaceAll("_"," ")]),true));
  }
  if(report.approximation)block.append(el("div","Approximate curves · maximum error "+
      report.approximation.max_error+" "+input.request.unit+" · required gap "+report.approximation.required_gap,"notice"));
  if(s.stock_used)layout(block,answer);
  block.append(listing("Work order demand",report.orders.flatMap(o=>o.lines.map(l=>[
    o.order+" · "+l.line+" · "+l.part+" · Rev "+l.revision,
    l.placed+" of "+l.requested+" copies · "+l.net+" "+s.measure_unit+" net"])),true));
  block.append(listing("Posted material balances",source.lines.map(link=>{
    const b=source.balances.find(row=>row.component_number===link.component_number);
    const heading="Component "+link.component_number+" · item "+link.item_number+" · "+link.part_number;
    const allocation=link.basis==="outside_operation"?"Outside this operation · "+link.reason:
      "Line "+link.line+" · Rev "+link.revision+" · "+link.copies+" requested"+
      (link.authority_revision?" · authorized count "+link.authority_revision:"");
    if(!b)return [heading,allocation+" · no posted balance supplied"];
    return [heading+" · "+b.outstanding+" "+b.uom+" outstanding",
      allocation+" · required "+b.required+" · issued "+b.issued+" · returned "+b.returned+
      " · scrapped "+b.scrapped+" · excess "+b.excess];
  })));
  if(report.stock.length)block.append(listing("Physical stock and candidate drops",report.stock.flatMap(b=>[
    [b.stock_id+" · "+b.material+" · "+(b.section??b.thickness+" "+input.request.unit),
      "Gross "+b.gross+" · net "+b.net+" · unused "+b.unused+" "+s.measure_unit],
    ...b.drops.map(d=>["After cut "+d.after_step+" · "+d.measure+" "+s.measure_unit+
      (d.meets_minimum?" · verify after cutting":" · below minimum"),d.reference]),
  ])));
}

/**
 * Returns a handle with one explicit refresh, immediate invalidation and
 * teardown. The host starts and stops its own sessions. This plugin never
 * connects to a service outside those authorized read interfaces.
 */
export function mountCutstock(container,options){
  const {workOrders,inventory,resolveCutList,bytes,reference="",now=Date.now,
    getEligibilityVersion,subscribeEligibility}=options;
  if(typeof getEligibilityVersion!=="function"||typeof subscribeEligibility!=="function")
    throw Error("Connect current eligibility and its change notifications before mounting Cutstock.");
  if(!container?.attachShadow||typeof resolveCutList!=="function")
    throw Error("Supply a mount element and an approved cut-list resolver.");
  const compiled=bytes instanceof WebAssembly.Module?bytes:new WebAssembly.Module(bytes);
  const runner=options.createWorker?createReviewRunner(compiled,loadCutstock,options.createWorker):null;
  const connection=connectCompanion({workOrders,inventory,resolveCutList,getEligibilityVersion,now,
    bytes:compiled,review:runner?.review});
  const root=container.shadowRoot??container.attachShadow({mode:"open"});
  if(root.childNodes.length)throw Error("Use an empty Cutstock mount.");
  const style=el("style",css);if(options.nonce)style.nonce=options.nonce;
  const panel=el("section"),header=el("header"),form=el("form"),label=el("label","Work order reference");
  const input=el("input");input.required=true;input.autocomplete="off";input.spellcheck=false;
  input.placeholder="WO-XXXXXXXX-XXXXXXXX-XXXXXXXX-XXXXXXXX-001";input.value=reference;
  const submit=el("button","Pull work order");submit.type="submit";
  const status=el("div",null,"status"),body=el("div");
  status.setAttribute("role","status");
  const cancel=button("Cancel",()=>withdraw("Planning cancelled."));
  header.append(el("h2","Cutstock · Work order"),el("b","Planning only"));
  label.append(input);form.append(label,submit,cancel);
  panel.append(header,form,status,body,el("footer","Review only · ERP owns release, stock and posting. Measure every candidate before reuse."));
  root.append(style,panel);
  let epoch=0,pending=false,shown=false,timer,closed=false;
  function update(working,message,warning=false){
    pending=working;submit.disabled=working;cancel.hidden=!working;
    status.classList.toggle("warn",warning);status.textContent=message;
    body.setAttribute("aria-busy",String(working));
  }
  function withdraw(message="Preview withdrawn. Pull the work order again."){
    if(closed)return;
    epoch++;shown=false;clearTimeout(timer);
    connection.withdraw();runner?.cancel();
    body.replaceChildren();
    update(false,message,true);
  }
  function recheck(){
    if(shown&&!connection.current())withdraw();
  }
  function watchExpiry(){
    if(!shown||closed)return;
    const current=connection.current();
    if(!current){withdraw();return;}
    const wait=Math.max(1,Date.parse(current.source.valid_until)-now());
    timer=setTimeout(watchExpiry,Math.min(wait,60000));
  }
  const unsub=[];
  for(const owner of [workOrders,inventory]){
    if(owner.subscribe)unsub.push(owner.subscribe(recheck));
  }
  unsub.push(subscribeEligibility(()=>{if(shown||pending)withdraw();}));
  document.addEventListener("visibilitychange",recheck);
  window.addEventListener("pageshow",recheck);
  update(false,"Enter the full reference on the printed packet.");
  async function pull(ref=input.value){
    if(closed)throw Error("Cutstock panel is closed.");
    withdraw();
    const id=epoch;
    input.value=ref;
    update(true,"Checking packet, releases and measured stock…");
    try{
      const answer=await connection.pull(ref);
      if(id!==epoch||closed)return null;
      if(connection.current()!==answer){withdraw();return null;}
      present(body,answer);
      shown=true;
      const limited=answer.review.plan.search.budget_reached;
      update(false,limited?"Search limit reached. Review the shortfall and layout.":
        "Packet and stock checked · "+answer.review.plan_id.slice(0,12),limited);
      watchExpiry();
      return shown?answer:null;
    }catch(e){
      if(id===epoch&&!closed)withdraw(e.name==="AbortError"?"Planning cancelled.":
        "Preview withdrawn. "+e.message);
      return null;
    }
  }
  form.onsubmit=e=>{e.preventDefault();if(!pending)void pull();};
  input.oninput=()=>{if(shown||pending)withdraw();};
  function close(){
    if(closed)return;
    withdraw();closed=true;
    connection.close();runner?.close();unsub.forEach(fn=>fn());
    document.removeEventListener("visibilitychange",recheck);
    window.removeEventListener("pageshow",recheck);
    root.replaceChildren();
  }
  return Object.freeze({pull,withdraw:()=>withdraw(),current(){recheck();return connection.current();},close});
}
