/**
 * Companion adapter. Uses the host's validated services, never a database,
 * credentials, or a new network transport. All identifiers in the resolver
 * are source scoped. Keep the returned object in the active window.
 */
import {createReviewRunner,loadCutstock} from "./runtime.mjs";

function requireThat(condition, message) {
  if (!condition) throw new Error(message);
}
const text = value => typeof value === 'string' && !!value.trim() && value.trim() === value;
function readReference(reference) {
  const code = String(reference).trim().match(/^WO[ -]?([a-f\d]{8}(?:[ -]?[a-f\d]{8}){3})[ -]?(\d{3})$/i);
  requireThat(code && !/^0{32}$/.test(code[1].replaceAll(/[ -]/g, '')) &&
    +code[2] >= 1 && +code[2] <= 500, 'Enter a valid Companion Work Order reference.');
  return {job_id:code[1].replaceAll(/[ -]/g, '').toLowerCase(),packet_number:+code[2]};
}

function snapshotKey(value) {
  return JSON.stringify(value, (_,v) => {
    requireThat(typeof v !== 'number' || Number.isFinite(v), 'Non-finite source value.');
    if (!v || Array.isArray(v) || typeof v !== 'object') return v;
    return Object.fromEntries(Object.keys(v).sort().map(k=>[k,v[k]]));
  });
}

function activeView(workOrders, inventory) {
  const state = inventory.getSnapshot();
  const {view} = state;
  requireThat(state.online && !state.blocked && state.lastRead === 'connected' && !state.loading &&
    view?.contract === 'companion-v1' && view.freshness?.is_stale === false &&
    view.freshness.offline === false && ['Operator','Administrator'].includes(view.role) &&
    text(view.context?.instance_id) && text(view.context?.actor_sid) &&
    view.context.actor_sid === inventory.getActorSid() &&
    /^[0-9a-f]{64}$/.test(view.generation_id) && text(view.policy_revision) &&
    text(view.result?.planning?.as_of_date) && Array.isArray(view.result?.items),
    'Inventory is stale, unavailable or outside the current user scope. Refresh before planning.');
  const source=inventory.getSource?.();
  if(source){
    requireThat(source.generation_id===view.generation_id && source.policy_revision===view.policy_revision &&
      source.context?.actor_sid===view.context.actor_sid && source.context?.instance_id===view.context.instance_id &&
      source.role===view.role && source.freshness?.offline===false && source.freshness.is_stale===false,
      'Inventory source and selection changed. Refresh both before planning.');
  }
  // A cached response must never mask an overdue or failed live check.
  const checks=[view.source_check,source?.source_check].filter(v=>v!=null);
  requireThat(checks.length>0 && checks.every(check=>check.overdue===false &&
    ['published','unchanged'].includes(check.outcome) &&
    Number.isFinite(Date.parse(check.last_success_at)) && Number.isFinite(Date.parse(check.checked_at))),
    'The Inventory source check is overdue or unverified.');
  const orders = workOrders.getSnapshot();
  requireThat(orders.online && !orders.blocked && !orders.loading &&
    orders.basis?.expected_context?.actor_sid === view.context.actor_sid &&
    orders.basis.expected_context.instance_id === view.context.instance_id &&
    orders.basis.generation_id===view.generation_id &&
    orders.basis.policy_revision===view.policy_revision &&
    orders.basis.business_date===view.result.planning.as_of_date &&
    orders.freshness?.offline === false && orders.freshness?.is_stale === false,
    'Work Orders and Inventory need a fresh session for the same user and instance.');
  return {view,basis:orders.basis,selection:state.query};
}

// Compare relevant business observations. A repeated check may advance wall
// time without changing any manufacturing fact.
function basisOf({view,basis,selection}) {
  return {basis,selection,context:view.context,role:view.role,generation_id:view.generation_id,
    policy_revision:view.policy_revision,day:view.result.planning.as_of_date,
    items:view.result.items.map(({partno,onhand,avail,planning_eligible_on_hand})=>
      ({partno,onhand,avail,planning_eligible_on_hand}))};
}
function checkPacket(data, lookup, view, now) {
  const p=data?.packet, release=data?.release;
  requireThat(data?.state === 'verified' && p && release &&
    p.document_job_id === lookup.job_id && p.packet_number === lookup.packet_number &&
    p.instance_id === view.context.instance_id && text(p.preparation_id) &&
    /^[a-f0-9]{64}$/.test(p.artifact_sha256) && readReference(data.reference).job_id === p.document_job_id &&
    readReference(data.reference).packet_number === p.packet_number &&
    Date.parse(data.observed_at) <= now && now < Date.parse(data.valid_until),
    'The Work Order packet is unverified, mismatched or expired.');
  requireThat(['released','in_progress'].includes(release.state) && text(release.job_id) &&
    text(release.routing_revision) && text(release.release_id) && text(release.revision) &&
    release.revision === p.revision && release.part_number === p.part_number,
    'The manufacturing release is not eligible or its revision changed.');
  requireThat(Array.isArray(data.components) && Array.isArray(data.materials?.lines) &&
    Date.parse(data.materials.observed_at) <= now &&
    (!data.progress || Date.parse(data.progress.observed_at)<=now),'Current component balances are unavailable.');
}

function quantity(raw) {
  requireThat(typeof raw==='string' && /^\d{1,23}(?:\.\d{1,9})?$/.test(raw), 'Expected an exact posted quantity.');
  const [whole,fraction='']=raw.split('.');
  return BigInt(whole+fraction.padEnd(9,'0'));
}
function copies(basis, row) {
  const balance=quantity(row.required)-quantity(row.issued)+quantity(row.returned)+quantity(row.scrapped);
  requireThat(quantity(row.outstanding)===(balance>0n?balance:0n) &&
    quantity(row.excess)===(balance<0n?-balance:0n),'The posted material balance does not reconcile.');
  if (basis.basis==='operation_count') {
    // Only the ERP can authorize a conversion, partial operation or a replacement.
    requireThat(text(basis.authority_revision) && Number.isSafeInteger(basis.copies) &&
      basis.copies>=0 && basis.copies<=512,'Missing approved operation count or conversion revision.');
    return basis.copies;
  }
  requireThat(basis.basis==='outstanding_each' && row.uom==='EA',
    'Confirm the cut count or provide an authorized conversion. Do not infer copies from length.');
  const exact=quantity(row.outstanding);
  requireThat(exact%1000000000n===0n && exact<=512000000000n,
    'The remaining demand must be whole copies within the job limit.');
  return Number(exact/1000000000n);
}

function mapInput(packet,view,map) {
  const release=packet.release;
  requireThat(map && text(map.geometry_revision) && text(map.stock_revision) &&
    map.release_id===release.release_id && map.assembly_revision===release.revision &&
    map.routing_revision===release.routing_revision && map.generation_id===view.generation_id &&
    map.policy_revision===view.policy_revision, 'The cut list, release, or stock generation changed.');
  const matches=text(map.operation_id) && Array.isArray(release.operations)
    ? release.operations.filter(op=>op?.operation_id===map.operation_id) : [];
  requireThat(matches.length===1, 'The cut list must identify exactly one release operation.');
  requireThat(['ready','in_progress'].includes(matches[0].state), 'The selected cutting operation is on hold or unavailable.');
  requireThat(Array.isArray(map.lines) && Array.isArray(map.stock),'Provide approved cut geometry and measured stock.');
  requireThat(!map.settings || (!('stock_rules' in map.settings) && !('strategy' in map.settings)),
    'Provide stock authorization exactly once, on each measured piece.');
  const parts=[], stock=[], stock_rules=[], seen=new Set();
  const balances=packet.materials.lines;
  for (const m of map.lines) {
    const component=packet.components.find(v=>v.component_number===m.component_number);
    requireThat(component && component.part_number===m.part_number && component.item_number===m.item_number &&
      component.uom===m.uom && !seen.has(m.component_number),
      'Every source component needs an unambiguous line and unit mapping.');
    seen.add(m.component_number);
    if(m.basis==='outside_operation') {
      requireThat(text(m.reason),'Explain every component outside the cutting operation.');
      continue;
    }
    const possible=balances.filter(x=>x.component_number===m.component_number);
    requireThat(possible.length===1 && possible[0].uom===m.uom, 'Missing or ambiguous posted balance.');
    const qty=copies(m,possible[0]);
    if(!qty)continue;
    requireThat(text(m.row?.id) && text(m.row?.revision) && !('qty' in m.row) &&
      !('part' in m.row) && !('order' in m.row),'Use approved component revisions and source-owned counts.');
    parts.push({...m.row,qty,order:release.job_id,part:component.part_number});
  }
  requireThat(packet.components.length===seen.size && packet.components.every(c=>seen.has(c.component_number)),
    'Review omitted components before planning.');
  requireThat(parts.length, 'No remaining copies for this cutting operation.');
  const active=new Set(parts.map(p=>p.id));
  const mapped=map.lines.filter(m=>m.basis!=='outside_operation');
  const lineIds=new Set(mapped.map(m=>m.row?.id));
  requireThat(mapped.length===lineIds.size && mapped.every(m=>text(m.row?.id)),
    'Each component needs its own demand line identity.');
  const stockIds=new Set();
  for (const item of map.stock) {
    const matching=view.result.items.filter(s=>s.partno===item.part_number);
    requireThat(matching.length===1 && text(item.part_number) && item.unit===map.unit &&
      text(item.row?.id) && Array.isArray(item.allowed_lines) &&
      item.allowed_lines.every(id=>lineIds.has(id)) && new Set(item.allowed_lines).size===item.allowed_lines.length,
      'Resolve measured piece identity, stock units and eligible lines in the current Inventory selection.');
    const available=matching[0].planning_eligible_on_hand;
    requireThat(!stockIds.has(item.row.id),'The same physical piece appeared more than once.');
    stockIds.add(item.row.id);
    // This count has no implied conversion into whole pieces. An explicit
    // zero or negative eligibility contradicts an available measured row.
    requireThat(item.row.state!=='available'||available==null||(Number.isFinite(available)&&available>0),
      'Inventory reports no planning-eligible material. Reconcile the measured stock.');
    // A total in a bin cannot identify physical bars, plates or remnants.
    stock.push(item.row);
    stock_rules.push({stock_id:item.row.id,allowed_lines:item.allowed_lines.filter(id=>active.has(id)),
      cost_micros:item.cost_micros, boundary:item.boundary, keepouts:item.keepouts});
  }
  return JSON.parse(JSON.stringify({review_version:1,request:{
    version:1,job_id:packet.reference, demand_revision:map.geometry_revision,stock_revision:map.stock_revision,
    process:map.process,unit:map.unit,policy:map.policy,parts,stock,
  },settings:{...map.settings,strategy:'optimize',stock_rules}}));
}

// The trusted, local Cutstock library serializes all defaulted request
// fields. Check its complete echo before pairing evidence with a packet.
function normalized(input){
  const value=structuredClone(input);
  const job=value.request;
  job.stock=job.stock.map(s=>({section:null,thickness:null,width:null,...s}));
  job.parts=job.parts.map(p=>({section:null,thickness:null,length:null,width:null,angles:[],outline:[],holes:[],...p}));
  const opts=value.settings={strategy:'optimize',objective:'material',currency:null,handling_micros:0,
    min_drop_length:0,min_drop_width:0,credit_bps:0,curves:[],stock_rules:[],clamp_end:0,max_stages:null,...value.settings};
  opts.stock_rules=opts.stock_rules.map(r=>({allowed_lines:null,boundary:null,cost_micros:null,keepouts:[],...r}));
  opts.curves=opts.curves.map(c=>({holes:[],...c}));
  return value;
}
function checkedReply(result,input) {
  const r=result?.plan;
  requireThat(result?.review_version===1 && result.plan_only===true && r?.plan_only===true &&
    /^[0-9a-f]{64}$/.test(result.plan_id) && result.report && !result.error &&
    ['job_id','stock_revision','demand_revision','process','unit'].every(k=>r[k]===input.request[k]) &&
    snapshotKey(result.input)===snapshotKey(normalized(input)),
    result?.error || 'Cutstock did not return the checked proposal for this work order and policy.');
}

// Stop waiting immediately without cancelling another caller's shared
// Inventory refresh. A late result can no longer advance a withdrawn pull.
function abortable(value, signal) {
  return new Promise((resolve,reject)=>{
    const stopped=()=>reject(new DOMException("Planning cancelled.","AbortError"));
    if(signal.aborted)stopped();
    else signal.addEventListener("abort",stopped,{once:true});
    Promise.resolve(value).then(
      v=>{signal.removeEventListener("abort",stopped);resolve(v);},
      e=>{signal.removeEventListener("abort",stopped);reject(e);}
    );
  });
}

/**
 * Supply existing Companion sessions, an approved read-only geometry and stock
 * resolver and the bundled Wasm. An optional external engine is a candidate
 * only. Check its entire reply against a fresh solve with the supplied module.
 */
export function connectCompanion({workOrders, inventory, resolveCutList, bytes, review, getEligibilityVersion, now=Date.now}) {
  requireThat(bytes,'Supply the checked Cutstock WebAssembly module.');
  const compiled=bytes instanceof WebAssembly.Module?bytes:new WebAssembly.Module(bytes);
  const local=typeof Worker==="function"
    ?createReviewRunner(compiled,loadCutstock,()=>new Worker(new URL("./worker.mjs",import.meta.url),
      {type:"module",name:"Cutstock"}))
    :loadCutstock(compiled);
  let closed=false;
  // The caller's synchronous version covers holds, posted changes,
  // reservations and geometry which can change without a stock generation.
  function eligibility(reference){
    const token=getEligibilityVersion?.(readReference(reference));
    requireThat(text(token),'Current work order and physical stock eligibility could not be verified.');
    return token;
  }
  let running=null, latest=null;
  function withdraw(){
    const old=running;
    running=null; latest=null;
    old?.abort();
  }
  function checkCurrent(controller) {
    if (controller!==running || controller.signal.aborted)
      throw new DOMException('Superseded work order read.', 'AbortError');
  }
  async function read(ref, controller) {
    const {signal}=controller;
    const lookup=readReference(ref);
    const refreshed=await abortable(inventory.refreshForPlanning(),signal);
    checkCurrent(controller);
    requireThat(refreshed===true,'Could not refresh Inventory. Previous preview withdrawn.');
    const basis=activeView(workOrders,inventory);
    const version=snapshotKey(basisOf(basis));
    const packet=structuredClone(await abortable(workOrders.inspectPacket(lookup,signal),signal));
    checkCurrent(controller);
    checkPacket(packet,lookup,basis.view,now());
    const mapping=structuredClone(await abortable(resolveCutList({packet:structuredClone(packet),
      inventory:structuredClone(basis.view),signal}),signal));
    checkCurrent(controller);
    const input=mapInput(packet,basis.view,mapping);
    const current=activeView(workOrders,inventory);
    requireThat(version===snapshotKey(basisOf(current)),'Inventory or session changed while reading.');
    checkPacket(packet,lookup,current.view,now());
    const {observed_at,valid_until,materials,progress,...business}=packet;
    // Source observation time advances on a fresh read. Confirmation times,
    // quantities, movement evidence and all release decisions must match.
    const identity=snapshotKey({version,business,materials:materials.lines,
      progress:progress&&{...progress,observed_at:undefined},mapping,input});
    const source={reference:packet.reference,preparation_id:packet.packet.preparation_id,
      packet_number:packet.packet.packet_number,release_id:packet.release.release_id,
      revision:packet.release.revision,routing_revision:packet.release.routing_revision,
      operation_id:mapping.operation_id,artifact_sha256:packet.packet.artifact_sha256,
      stock_generation:basis.view.generation_id,policy_revision:basis.view.policy_revision,
      business_date:basis.view.result.planning.as_of_date,
      geometry_revision:mapping.geometry_revision,stock_revision:mapping.stock_revision,
      materials_observed_at:materials.observed_at,
      lines:mapping.lines.map(({component_number,item_number,part_number,uom,basis,row,authority_revision,reason})=>
        ({component_number,item_number,part_number,uom,basis,line:row?.id,revision:row?.revision,authority_revision,reason,
          copies:basis==='outside_operation'?null:input.request.parts.find(p=>p.id===row.id)?.qty??0})),
      stock:mapping.stock.map(({part_number,row,unit})=>({part_number,stock_id:row.id,unit})),
      observed_at,valid_until,balances:packet.materials.lines.map(({movements,...row})=>row)};
    return {identity,input,version,source};
  }
  async function pull(reference, signal){
    requireThat(!closed,'Cutstock connection is closed.');
    withdraw();
    const controller=new AbortController();
    running=controller;
    const abort=()=>controller.abort();
    signal?.addEventListener('abort',abort,{once:true});
    try{
      signal?.throwIfAborted();
      const stamp=eligibility(reference);
      const before=await read(reference,controller);
      checkCurrent(controller);
      requireThat(stamp===eligibility(reference),'Eligibility changed while reading the work order.');
      const {signal:stop}=controller;
      let candidate;
      if(review){
        candidate=structuredClone(await abortable(review(structuredClone(before.input),stop),stop));
        checkCurrent(controller);
        checkedReply(candidate,before.input);
      }
      const result=await abortable(local.review(before.input,stop),stop);
      checkCurrent(controller);
      checkedReply(result,before.input);
      if(review)requireThat(snapshotKey(candidate)===snapshotKey(result),
        'The supplied proposal has inconsistent evidence. Withdraw it and replan.');
      const after=await read(reference,controller);
      checkCurrent(controller);
      requireThat(stamp===eligibility(reference) && before.identity===after.identity &&
        now()<Date.parse(after.source.valid_until),
        'Demand, policy, user or stock changed. Withdraw this preview and replan.');
      const answer={source:after.source,review:result};
      latest={answer,version:after.version,evidence:snapshotKey(answer),stamp,reference};
      return answer;
    } catch(error){
      checkCurrent(controller);
      latest=null;
      throw error;
    } finally {
      signal?.removeEventListener('abort',abort);
      if(controller===running) running=null;
    }
  }
  function current(){
    if(!latest)return null;
    try{
      if(now()<Date.parse(latest.answer.source.valid_until) &&
        latest.stamp===eligibility(latest.reference) &&
        latest.version===snapshotKey(basisOf(activeView(workOrders,inventory))) &&
        latest.evidence===snapshotKey(latest.answer))return latest.answer;
    }catch{/* Missing context withdraws the proposal. */}
    latest=null;
    return null;
  }
  function close(){
    if(closed)return;
    closed=true;
    withdraw();
    local.close?.();
  }
  return Object.freeze({pull,withdraw,current,close});
}
