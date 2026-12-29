"use strict";
const test=require("node:test");
const assert=require("node:assert/strict");
const {createReviewRunner}=require("../web/worker.js");

function deferred(){
  const workers=[];
  const runner=createReviewRunner(null,()=>{},()=>{
    const sent=[];
    const worker={sent,postMessage:r=>sent.push(structuredClone(r)),terminate(){this.terminated=true;}};
    workers.push(worker);
    return worker;
  });
  return {workers,runner};
}
test("late responses cannot replace newer quantities, even after a worker restart",async()=>{
  const {workers,runner}=deferred();
  const stale=runner.review({qty:1});
  const oldReply=workers[0].onmessage;
  const current=runner.review({qty:2});
  await assert.rejects(stale,{name:"AbortError"});
  assert.ok(workers[0].terminated);
  const {id}=workers[1].sent.at(-1);
  oldReply({data:{id:id-1,result:{qty:1}}});
  workers[1].onmessage({data:{id,result:{qty:2}}});
  assert.deepEqual(await current,{qty:2});
  const next=runner.review({qty:3});
  workers[1].onmessage({data:{id,result:{qty:2}}});
  workers[1].onmessage({data:{id:id+1,result:{qty:3}}});
  assert.deepEqual(await next,{qty:3});
  assert.equal(workers.length,2);
  runner.close();
  assert.ok(workers[1].terminated);
});
test("explicit cancellation terminates CPU work and allows a clean retry",async()=>{
  const {workers,runner}=deferred(), controller=new AbortController();
  const pending=runner.review({qty:1},controller.signal);
  controller.abort();
  await assert.rejects(pending,{name:"AbortError"});
  assert.ok(workers[0].terminated);
  await assert.rejects(runner.review({},controller.signal),{name:"AbortError"});
  assert.equal(workers.length,1);
  const retry=runner.review({qty:1});
  workers[1].onerror({message:"broken worker"});
  await assert.rejects(retry,/broken worker/);
  assert.ok(workers[1].terminated);
  const last=runner.review({});
  runner.close();
  await assert.rejects(last,{name:"AbortError"});
  await assert.rejects(runner.review({}),/closed/);
});
