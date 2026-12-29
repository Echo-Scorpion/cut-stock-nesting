/* Reuse one worker for successive reviews. Cancellation must end the
   synchronous wasm call itself, including when its normal reply is queued. */
(function install(root) {
  "use strict";
  function startReviewWorker(loadEngine){
    let engine;
    self.onmessage=({data:{id,input,compiled}})=>{
      try{
        if(!engine)engine=loadEngine(compiled);
        self.postMessage({id,result:engine.review(input)});
      }catch(error){self.postMessage({id,error:error.message});}
    };
  }
  function standaloneWorker(loader) {
    const source='"use strict";('+startReviewWorker.toString()+')('+loader.toString()+');';
    const url=URL.createObjectURL(new Blob([source],{type:"text/javascript"}));
    try{return new Worker(url,{name:"Cutstock review"});}
    finally{URL.revokeObjectURL(url);}
  }
  function createReviewRunner(compiled,loader,makeWorker=standaloneWorker) {
    let worker=null, active=null, serial=0, closed=false;
    const cancelled=()=>new DOMException("Planning cancelled.","AbortError");
    function discard(){
      if(worker)worker.terminate();
      worker=null;
    }
    function finish(id,error,value,terminate=false){
      if(!active||active.id!==id)return;
      const {resolve,reject,signal,cancel}=active;
      active=null;
      signal?.removeEventListener("abort",cancel);
      if(terminate)discard();
      if(error)reject(error);else resolve(value);
    }
    function cancel(){if(active)finish(active.id,cancelled(),null,true);}
    function review(input,signal){
      if(closed)return Promise.reject(Error("Planner is closed."));
      if(signal?.aborted)return Promise.reject(cancelled());
      cancel();
      return new Promise((resolve,reject)=>{
        const id=++serial;
        const abort=()=>finish(id,cancelled(),null,true);
        active={id,resolve,reject,signal,cancel:abort};
        signal?.addEventListener("abort",abort,{once:true});
        try{
          const fresh=!worker;
          if(fresh){
            const owner=worker=makeWorker(loader);
            owner.onmessage=({data})=>{
              if(owner!==worker)return;
              finish(data.id,data.error?Error(data.error):null,data.result,!!data.error);
            };
            owner.onmessageerror=owner.onerror=event=>{
              if(worker===owner&&active)
                finish(active.id,Error(event.message||"Unable to load the planning worker."),null,true);
              else if(worker===owner)discard();
            };
          }
          worker.postMessage({id,input,compiled:fresh?compiled:undefined});
        }catch(error){finish(id,error,null,true);}
      });
    }
    function close(){closed=true;cancel();discard();}
    return Object.freeze({review,cancel,close});
  }
  const api={createReviewRunner,startReviewWorker};
  if(typeof module!=="undefined"&&module.exports)module.exports=api;
  else root.cutstockWorkers=api;
})(globalThis);
