// Last consistency check before rendering or exporting. Only the public
// synthetic exercise is supported here. No decoded response can supply input
// dimensions, new fields, authorization, HTML labels or additional commands.
const differences={normal:'none',future:'dependency',omitted_required:'plan',fallback_missing:'plan',
  duplicate_member:'activation',no_slot:'receiver',gap:'prefix',private:'prefix',missing:'transfer',
  old_generation:'registration',unsynced:'visibility',revoked:'authorization',cancelled:'cancel',reader:'release',
  slot_changed:'slot',late_grant:'window',misbound:'target',corrupt:'content',wrong_domain:'domain',materialize:'none'};
const model='host-odd-sum-v1';
const analysis={model,layout:'host-page-v1',block_items:10,private_from:30,ranks:4,bytes_per_rank:120,
  backend_variant_ref:'tachy-infer:backend-variant:host@v1#sha256=59dc202dc0cce595d30158b8b901a750ddcb84ced26ea05ea0387ff41954886c',
  inference_plan_ref:'tachy-infer:infer-plan:host-odd-sum-v1@v1#sha256=a75aa0bf8671ce5adf7fd76bf83789f9b3616f4fbaae0a2aeb053f12e1ec3779',
  segments:['output','output','next','audit','effect','recovery',null].map((x,i)=>({
    start:[0,30,60,68,72,76,80][i],end:[30,60,68,72,76,80,100][i],
    consumers:x?[x]:[],shareable:i===0,storage:['handoff','local','retain','retain','retain','retain','omit'][i]}))};
const stage={cell:'C1',group:'G1',run:'T001',epoch:1,phase:1,attempt:1,registration:1,tenant:'alpha',project:'alpha-one'};
const reference={model,output:3600,next:[121,123,125,127,129,131,133,135],audit:[137,139,141,143],
  effect:[145,147,149,151],recovery:[153,155,157,159]};
function layoutFor(layout,loss){
  const groups=layout==='internal'?[[1,2,3,4,5,6,7,8]]:[[1,2,3,4],[5,6,7,8]];
  const instances=groups.map((members,i)=>{
    const ready=!loss||!members.includes(8);
    return {members,group:'G'+(i+1),ready,active:members.length-Number(!ready)};
  });
  const ready=instances.filter(x=>x.ready).length;
  return {instances,ready,paths:layout==='split'?Number(ready===2):ready};
}
const layouts=['full','internal','split'].map(layout=>({layout,healthy:layoutFor(layout,false),lost:layoutFor(layout,true)}));

function attempt(p){
  const c=p.case, difference=differences[c];
  const a={difference,unique:0,plan:null,receipt:null,verified:null};
  if(['domain','dependency','plan'].includes(difference))return a;
  const prefix=difference==='prefix'?10:30, size=prefix*4;
  const bounds=[1,2,3,4].map(i=>({matched:i===4&&c==='gap'?10:30,private_from:i===4&&c==='private'?15:30,
    safe:i===4?prefix:30}));
  a.plan={bounds,prefix,local:80-prefix,bytes:size*4,fallback_local:80,fallback_bytes:0};
  if(['target','activation','receiver'].includes(difference))return a;
  const ok=['none','prefix','release'].includes(difference),read=ok||c==='corrupt';
  if(ok){
    a.verified={reference,actual:reference,work:{original:100,omitted:20,reused:prefix,executed:80-prefix,overlap_executed:60}};
    a.unique=1;
  }
  const start=p.storage==='shared'?80:0, end=start+100;
  const rows=[30,40,60,100].map((v,i)=>{
    const last=i===3, at=v+start;
    const write=!last||!['old_generation','missing'].includes(c);
    const sync=write&&!(last&&c==='unsynced');
    const stopped=c==='revoked'||(last&&['late_grant','slot_changed'].includes(c));
    return {member:i+1,bytes:write?size:0,extra_bytes:(start?0:size)+(c==='materialize'?size:0),
      open_ms:start,sent_ms:at-8,written_ms:write?at-4:null,materialized_ms:c==='materialize'?at-2:null,
      sync_ms:sync?at:null,visible_ms:sync&&!(c==='cancelled'&&at>90)?at:null,read_ms:read?end:null,
      stop_ms:c==='cancelled'?90:stopped?end:end+(sync?10:8),release_ms:end+(last&&c==='reader'?40:10)};
  });
  const received=rows.reduce((v,r)=>v+r.bytes,0);
  a.receipt={rows,slot_ms:80,claim_ms:start||(read?end:null),received_bytes:received,unused_bytes:ok?0:received,
    start_ms:ok?end:null,extra_ms:ok?end-80:null,other_held:true,released_ms:rows[3].release_ms};
  return a;
}

function decision(p){
  const reason=p.case==='revoked'?'revoked':p.storage==='shared'?'shared':
    ['prefill','no_candidate','no_supply'].includes(p.proof)?p.proof:null;
  const d={reason,selected:null,full:null,prepared_shards:8,new_slots:0,new_prefetch_bytes:0};
  if(reason)return d;
  const filtered=p.proof==='filtered', estimated=p.proof==='estimated';
  const times=[Math.max(60,p.decode_ms)+10,90], best=filtered?90:Math.min(...times);
  for(const k of ['selected','full']){
    const bounded=k==='selected'&&!estimated;
    const rows=(filtered?[1]:[0,1]).map(i=>{
      const expanded=!bounded||times[i]===best;
      return {target:'G'+(i+1),gate_ms:20*(i+1),start_ms:20*(i+1),visible_ms:0,work_ms:40,
        decode_ms:i?0:p.decode_ms,tail_ms:10,reason:'local',mode:estimated?'estimated':'fixed',
        expanded,first_ms:expanded?times[i]:null,lower_ms:bounded?times[i]:null};
    });
    d[k]={sequence:1,limit:8,nominated:2,eligible:rows.length,filtered:filtered?[{index:0,reason:'capacity'}]:[],
      f:rows[0].target,f_start_ms:rows[0].start_ms,f_first_ms:rows[0].first_ms,f_evaluated:1,
      shadow:filtered||times[0]>90?'G2':'G1',shadow_first_ms:best,bounded,
      expanded:rows.filter(x=>x.expanded).length,rows};
  }
  return d;
}

function windows(price){
  const cheapest=[null,null,null,null,null], best=[];
  const methods=observations.map(({method,extra_yuan,observations:points},k)=>{
    const samples=points.map(([a,b,ttft_ms,tpot_ms,gap_ms,wait_ms],i)=>{
      const qps=2+4*i, short=a*qps/2, long=b*qps/2, qualified=short+long, tokens=qualified*128;
      const cost=(price+extra_yuan)*100000000/(tokens*60);
      if(price&&a+b>=90&&(best[i]==null||best[i]>cost)){
        best[i]=cost;
        cheapest[i]=method;
      }
      return {qps,requests:qps*50,short,long,qualified,tokens,ttft_ms,tpot_ms,gap_ms,wait_ms,percent:a+b,
        fen_per_million:price?Math.round(cost):null};
    });
    return {method,extra_yuan,peak_qps:[10,10,10,14,14][k],crossing_milli_qps:[10000,11091,12667,14667,15556][k],samples};
  });
  return {source:'synthetic-60s-v1',seconds:60,arrival_seconds:50,threshold:90,tokens_per_request:128,cheapest,methods};
}

export function matches(input,r,same){
  const p=input.token_prepare;
  return Object.hasOwn(differences,p.case)&&same(r,{
    schema:'tachy.token.prepare.v1',inputs:p,source:'host-prepare',synthetic:true,resource_lease:false,execution_allowed:false,
    stage,analysis,layouts,attempt:attempt(p),decision:decision(p),windows:windows(p.hourly_yuan)});
}

// Literal copy of the immutable fixture for offline browser validation only.
const observations=[
  {"method": "mixed", "extra_yuan": 0, "observations": [[75, 25, 350, 18, 49, 60], [75, 23, 640, 23, 62, 160], [73, 17, 1610, 32, 111, 630], [64, 11, 2950, 45, 190, 1500], [52, 8, 4820, 67, 312, 3050]]},
  {"method": "split", "extra_yuan": 18, "observations": [[75, 24, 460, 19, 54, 90], [74, 22, 700, 24, 67, 190], [73, 20, 1300, 29, 93, 470], [68, 14, 2410, 40, 151, 1120], [57, 10, 4170, 54, 231, 2490]]},
  {"method": "batch", "extra_yuan": 11, "observations": [[75, 24, 495, 19, 57, 115], [75, 22, 660, 22, 66, 172], [74, 22, 1020, 25, 86, 376], [71, 16, 1920, 36, 123, 890], [61, 12, 3620, 47, 195, 2230]]},
  {"method": "reuse", "extra_yuan": 14, "observations": [[75, 24, 473, 18, 54, 94], [75, 24, 580, 21, 59, 146], [74, 23, 888, 24, 78, 323], [73, 20, 1530, 30, 108, 657], [62, 13, 3340, 42, 174, 1840]]},
  {"method": "staging", "extra_yuan": 22, "observations": [[74, 24, 511, 19, 56, 119], [75, 24, 546, 21, 58, 125], [75, 24, 810, 22, 70, 254], [74, 23, 1210, 26, 92, 531], [64, 15, 2880, 39, 159, 1610]]}
]
;
