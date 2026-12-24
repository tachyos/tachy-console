// Clock and bounded-receipt checks for the Console's existing local snapshot format.
'use strict';
const assert=require('node:assert/strict');
(async()=>{
  const {ReadingWindow,probeSummary}=await import('../ui/common.js');
  const t=1_900_000_000_000;
  const lab=(rev,change={})=>({
    ok:true,scope:'platform',synthetic:true,source:'tachy.factory.lab.v1',
    execution_allowed:false,resource_lease:false,revision:rev,projected_at_ms:t,
    events:Array.from({length:Math.min(rev-1,50)},(_,i)=>({
      revision:rev-i,before_revision:rev-i-1,at_ms:t-10,synthetic:true,
      preview_id:(rev-i).toString(16).padStart(32,'0'),idempotency_key:'key-'+(rev-i)
    })), ...change
  });
  const current=()=>new ReadingWindow('platform');
  const r=current();
  assert.equal(r.status(t,0),'waiting');
  assert.equal(r.read(lab(1),false,t,0),'current');
  assert.equal(r.status(t+59999,59999),'current');
  assert.equal(r.status(t+60000,60000),'expired');
  assert.equal(r.status(t+1,60001),'clock');
  assert.equal(r.read(lab(2,{projected_at_ms:t+60001}),true,t+60001,60001),'current');
  assert.equal(r.permits({revision:2,issued_at_ms:t+200}),false);
  assert.equal(r.permits({revision:2,issued_at_ms:t+60001}),true);
  const wall=current();
  wall.read(lab(1),false,t,0);
  assert.equal(wall.status(t+60000,60),'expired');
  const elapsed=current();
  elapsed.read(lab(1,{projected_at_ms:t-20}),false,t,30);
  assert.equal(elapsed.status(t+50,60010),'expired');
  for(const [value,code] of [
    [null,'unavailable'],[lab(2,{source:'other'}),'invalid'],[lab(2,{scope:'beta'}),'invalid'],
    [lab(2,{synthetic:false}),'invalid'],[lab(2,{resource_lease:true}),'invalid'],
    [lab(2,{execution_allowed:true}),'invalid'],[lab(2,{revision:0}),'invalid'],
    [lab(2,{projected_at_ms:undefined}),'invalid'],[lab(2,{projected_at_ms:t+1}),'clock'],
    [lab(2,{projected_at_ms:t-60000}),'expired'],[lab(2,{events:[]}), 'incomplete'],
    [lab(2,{events:[null]}),'incomplete'],[lab(3,{events:lab(3).events.reverse()}),'incomplete'],
    [lab(3,{events:Array(2).fill(lab(3).events[0])}),'incomplete']
  ]) {
    const a=current();
    a.read(lab(1),false,t,0);
    assert.equal(a.read(value,false,t,1),code,JSON.stringify(value));
    assert.equal(a.last.revision,1);
    assert.equal(a.last.time,t);
  }
  for (const [now,tick] of [[t-1,101],[t+1,99]]) {
    const a=current();
    a.read(lab(1),false,t,100);
    assert.equal(a.status(now,tick),'clock');
  }
  const frozen=current();
  for (const tick of [0,30000,59999])assert.equal(frozen.read(lab(1),false,t,tick),'current');
  assert.equal(frozen.read(lab(1),false,t,60000),'expired');
  assert.equal(frozen.read(lab(1),true,t,60001),'expired');
  assert.equal(frozen.read(lab(1,{projected_at_ms:t+1}),true,t+1,60002),'current');
  const backwards=current();
  backwards.read(lab(1),false,t+12,0);
  assert.equal(backwards.status(t+8,1),'clock');
  assert.equal(backwards.read(lab(1),true,t+8,2),'clock');
  assert.equal(backwards.read(lab(1),true,t+15,3),'expired');
  assert.equal(backwards.read(lab(1,{projected_at_ms:t+16}),true,t+16,4),'current');
  assert.equal(backwards.status(t+25,5),'current');
  assert.equal(backwards.status(t+22,6),'clock');
  const window=current();
  window.read(lab(6),false,t,0);
  const changed=lab(6);
  changed.events[3].preview_id='f'.repeat(32);
  assert.equal(window.read(changed,true,t+1,1),'regressed');
  const repeated=lab(7);
  repeated.events[1].idempotency_key=repeated.events[0].idempotency_key;
  assert.equal(window.read(repeated,true,t+2,2),'incomplete');
  const a=current();
  assert.equal(a.read(lab(91),false,t,0),'current');
  assert.equal(a.read(lab(90),true,t+1,1),'regressed');
  assert.equal(a.last.revision,91);
  const divergent=lab(92);
  divergent.events[1].preview_id='f'.repeat(32);
  assert.equal(a.read(divergent,false,t+2,2),'regressed');
  assert.equal(a.read(lab(92,{projected_at_ms:t-1}),false,t+3,3),'regressed');
  assert.equal(a.read(lab(141),false,t+4,4),'current');
  assert.equal(a.read(lab(192),false,t+5,5),'gap');
  assert.equal(a.read(lab(192),false,t+6,6),'gap');
  assert.equal(a.last.revision,141);
  assert.equal(a.read(lab(191),true,t+7,7),'regressed');
  assert.equal(a.read(lab(192),true,t+8,8),'current');
  assert.equal(a.log.at(-1).code,'relisted');
  assert.equal(a.permits({revision:141,issued_at_ms:t+7}),false);
  assert.equal(a.permits({revision:192,issued_at_ms:t+1}),false);
  for(let i=0;i<30;i++)a.read(lab(192),false,t+9+i,9+i);
  assert.equal(a.log.length,12);
  assert.equal(JSON.stringify(a.log).includes('preview_id'),false);
  const p=new ReadingWindow('alpha-one');
  const scoped=n=>lab(n,{scope:'alpha-one',events:[]});
  assert.equal(p.read(scoped(8),false,t,0),'current');
  assert.equal(p.read(scoped(401),false,t,1),'current');
  assert.equal(p.read(lab(402,{scope:'alpha-one'}),false,t,2),'incomplete');
  const local={ok:true,scope:'localhost-read-model',as_of:t,checks:{
    console:{service:'tachy-console',control_only:true,port:7311,ok:true},
    loom:{service:'loom',control_only:true,port:7312,ok:false},
    warp:{service:'warp-provider',control_only:true,port:7313,ok:true},
    infer:{service:'tachy-infer',control_only:true,port:7315,ok:true}
  }};
  assert.deepEqual(probeSummary(local,t).rows.map(x=>x.state),['ready','offline','ready','ready']);
  assert.equal(probeSummary(local,t+60000).code,'expired');
  assert.ok(probeSummary(local,t+60000).rows.every(x=>x.state!=='ready'));
  const stale={...local};
  assert.equal(probeSummary(stale,t,10).code,'current');
  assert.equal(probeSummary(stale,t+10,60010).code,'expired');
  assert.equal(probeSummary(stale,t+11,60011).code,'expired');
  const partial={...local,services:[{id:'console',port:7311,state:'degraded'}]};
  assert.equal(probeSummary(partial,t).rows[0].state,'unknown');
  local.checks.warp.port=7312;
  assert.equal(probeSummary(local,t).rows[2].state,'unknown');
  assert.equal(probeSummary(null,t).code,'unavailable');
  console.log('PASS dual-clock expiry, source, bounded receipts, relist, scoped readings and independent probes');
})().catch(e=>{console.error(e);process.exitCode=1;});
