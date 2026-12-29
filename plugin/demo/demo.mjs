import {mountCutstock} from "../panel.mjs";
import {example,reference} from "./fictional.mjs";
const byId=id=>document.getElementById(id);
const {host,view,mapping,verified}=example();
const readers=new Set();
const subscribe=fn=>{readers.add(fn);return ()=>readers.delete(fn);};
host.inventory.subscribe=subscribe;
let eligibility,release;
function configure(){
  const original=host.workOrders.inspectPacket;
  host.workOrders.inspectPacket=async(lookup,signal)=>{
    if(release)await new Promise(resolve=>{
      const last=release;
      release=()=>{last();resolve();};
      signal.addEventListener("abort",resolve,{once:true});
    });
    return original(lookup,signal);
  };
  byId("inventory").onclick=()=>{
    mapping.generation_id=view.generation_id=(view.generation_id.startsWith("c")?"b":"c").repeat(64);
    readers.forEach(fn=>fn());
  };
  byId("hold").onclick=()=>{
    const op=verified.release.operations[0],hold=op.state==="ready";
    op.state=hold?"on_hold":"ready";byId("hold").textContent=hold?"Release hold":"Hold operation";
    eligibility?.();
  };
  byId("delay").onclick=()=>{
    if(release){release();release=null;}else release=()=>{};
    byId("delay").textContent=release?"Resume reply":"Delay reply";
  };
}
async function demo(){
  const response=await fetch(new URL("../../web/cutstock.wasm",import.meta.url));
  if(!response.ok)throw Error("Build the Cutstock Wasm artifact first.");
  configure();
  mountCutstock(byId("host"),{...host,reference,bytes:await response.arrayBuffer(),
    subscribeEligibility(listener){eligibility=listener;return ()=>{eligibility=null;};}});
}
demo().catch(error=>byId("error").textContent=error.message);
