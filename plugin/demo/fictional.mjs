// Entirely fictional host objects for tests and the local demonstration.
export const reference = 'WO-01234567-89ABCDEF-01234567-89ABCDEF-001';
export function example(review) {
  const now = Date.parse('2026-05-04T12:00:00Z');
  const context = {actor_sid:'fixture-planner',instance_id:'fixture-yard'};
  const at = '2026-05-04T11:59:40Z';
  const verified = {
    state:'verified', reference, observed_at:at, valid_until:'2026-05-04T12:02:00Z',
    packet:{instance_id:context.instance_id, document_job_id:'0123456789abcdef0123456789abcdef',
      packet_number:1, preparation_id:'fixture-1', artifact_sha256:'a'.repeat(64),part_number:'Frame',revision:'C',quantity:1},
    release:{job_id:'WO-11',release_id:'REL-9',routing_revision:'ROUTE-7',part_number:'Frame',revision:'C',
      state:'released',target:'1',operations:[{operation_id:'10',name:'Cut',work_center:'Saw',state:'ready'}]},
    components:[{component_number:1,item_number:'010',part_number:'RAIL',description:'Support',uom:'EA',packet_required:'6'}],
    progress:null,
    materials:{observed_at:at,lines:[{component_number:1,uom:'EA',required:'6',issued:'2',returned:'1',scrapped:'0',
      outstanding:'5.000',excess:'0',movements:[{movement_id:'I1',kind:'issue',quantity:'2',original_issue_id:null,posted_at:at},
        {movement_id:'R1',kind:'return',quantity:'1',original_issue_id:'I1',posted_at:at}]}]},
  };
  const view={context,contract:'companion-v1',freshness:{is_stale:false,offline:false,last_load:at},cursor:'7',
    generation_id:'b'.repeat(64),policy_revision:'1',role:'Operator',
    source_check:{outcome:'unchanged',overdue:false,checked_at:at,last_success_at:at},
    result:{planning:{as_of_date:'2026-05-04'},total:1,items:[{partno:'TUBE',onhand:200,avail:42,planning_eligible_on_hand:2}]}};
  const mapping={operation_id:'10',release_id:'REL-9',routing_revision:'ROUTE-7',assembly_revision:'C',
    generation_id:view.generation_id,policy_revision:'1',geometry_revision:'GEOM-2',stock_revision:'MEAS-2',
    process:'linear',unit:'mm',policy:{edge:0,kerf:3,web:0,prefer_remnants:true,search:'multi'},
    lines:[{component_number:1,part_number:'RAIL',item_number:'010',uom:'EA',basis:'outstanding_each',
      row:{id:'001',length:1100,revision:'D',section:'SHS-50',material:'A36'}}],
    stock:[{part_number:'TUBE',unit:'mm',allowed_lines:['001'],row:{id:'Bar-1',length:6000,
      section:'SHS-50',material:'A36',kind:'full',state:'available'}}]};
  const calls=[];
  const host={
    workOrders:{getSnapshot:()=>({online:true,blocked:false,loading:false,
      basis:{expected_context:context,generation_id:view.generation_id,policy_revision:view.policy_revision,business_date:'2026-05-04'},
      freshness:view.freshness}),async inspectPacket(lookup,signal){
      calls.push({lookup,signal});return structuredClone(verified);
    }},
    inventory:{refreshForPlanning:async()=>true,getActorSid:()=>context.actor_sid,
      getSnapshot:()=>({view,online:true,lastRead:'connected',windowStart:0,loading:false,blocked:false})},
    // Fixture only. A deployed host supplies its own synchronous version
    // of release decisions, posted balances and physical eligibility.
    getEligibilityVersion:()=>JSON.stringify([verified.state,verified.packet,verified.release,verified.components,
      verified.progress,verified.materials?.lines,mapping]),
    resolveCutList:async()=>structuredClone(mapping),
    now:()=>now,
    review,
  };
  return {host,verified,mapping,calls,view};
}
