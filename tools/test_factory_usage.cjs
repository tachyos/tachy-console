// Hand-calculated intervals, independent of Rust placement and the chart.
'use strict';
const assert=require('node:assert/strict');
function attempt(members,dispatch_ms,compute_ms,offset_ms=0) {
  const cards=members.length*8;
  return {cards,members,dispatch_ms,offset_ms,compute_ms,device_ms:cards*compute_ms};
}
function run(submitted_ms,...attempt_log) {
  return {submitted_ms,attempt_log,attempts:attempt_log.length,
    device_ms:attempt_log.reduce((s,a)=>s+a.device_ms,0)};
}
async function check() {
  const {accounting}=await import('../ui/analysis.js');
  const g1=[1,2,3,4],g2=[5,6,7,8];
  const a=run(60000,attempt(g1,105,321));
  const b=run(60000,attempt(g1,226,120));
  assert.deepEqual(accounting([a,b]),{attributed_ms:14112,busy_ms:10272,overlap_ms:3840});
  assert.deepEqual(accounting([b,a]),accounting([a,b]));
  assert.equal(accounting([a,run(60000,attempt(g2,226,120))]).overlap_ms,0);
  // Crossing, nested and adjacent attempts including a failed earlier try.
  // G1 union [10,50), G2 [30,60) and [60,70). Each has 32 devices.
  const c=run(0,attempt(g1,10,30),attempt(g2,10,10,50));
  const d=run(0,attempt(g1,20,30));
  const e=run(0,attempt(g2,30,30));
  assert.deepEqual(accounting([c,d,e]),{attributed_ms:3200,busy_ms:2560,overlap_ms:640});
  const merged=run(20,attempt([...g1,...g2],5,40));
  assert.deepEqual(accounting([c,d,e,merged]),{attributed_ms:5760,busy_ms:3200,overlap_ms:2560});
  assert.deepEqual(accounting([run(0,attempt(g1,null,0))]),{attributed_ms:0,busy_ms:0,overlap_ms:0});
  for (const patch of [{members:null},{members:[1,2,2,3]},{dispatch_ms:null},{cards:8},{device_ms:1}]) {
    const invalid=structuredClone(a);
    Object.assign(invalid.attempt_log[0],patch);
    assert.deepEqual(accounting([invalid]),{attributed_ms:10272,busy_ms:null,overlap_ms:null});
  }
  assert.equal(accounting([{device_ms:14496}]).busy_ms,null);
  console.log('PASS attributed device time, per-member interval union, incomplete evidence and retries');
}
check().catch(e=>{console.error(e);process.exitCode=1;});
