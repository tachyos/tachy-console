// Local, deterministic responses only. No browser, filesystem session or network.
'use strict';
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const source = fs.readFileSync(path.resolve(__dirname, '../../../ui/tenancy.js'), 'utf8');
const a = {tenant_id:'tenant-a',project_id:'campus',isolation_domain:'campus-retrieval',policy_revision:'policy-17'};
const b = {...a,tenant_id:'tenant-b'};
const expires = Date.now()+60000;
const envelope = {ok:true,mode:'synthetic-preview',authority:'reference-only',resource_lease:false,execution_allowed:false,generation:1,session_expires_at_ms:expires};
const session = {...envelope,subject:'human:operator',scopes:[{scope:a,scope_digest:'a'.repeat(64)},{scope:b,scope_digest:'b'.repeat(64)}],active:a};
const row = {scope:a,status:'unobserved',cell:'cell-east',object_id:'node-1'};
const page = {...envelope,page:{scope:a,generation:1,rows:[row],query:'nodes',total:1,observed_at_ms:Date.now(),next_cursor:null}};
const plan = {...envelope,plan:{scope:a,scope_digest:'a'.repeat(64),authorization_digest:'b'.repeat(64),plan_revision:'c'.repeat(64),
  intent_digest:'d'.repeat(64),plan_id:'preview:v1:'+'d'.repeat(64),expires_at_ms:expires,inference_plan_ref:null,backend_variant_ref:null}};
const usage = {gpu_millis:17,cpu_millis:128,hbm_bytes:4096,dram_bytes:0,nvme_bytes:12,network_bytes:78};
const token = {scope:a,generation:1,observed_at_ms:Date.now(),valid_until_ms:expires,execution_allowed:false,factory:'token',
  status:'qualified',pending:0,quality_revision:1,run_epoch:0,attempts:2,late_attempts:1,resource_usage_partial:true,qualified_tasks:0,
  qualified_output_units:24,data_only:0,rejected:0,canceled:0,failed:0,uncertain:0,resource_usage:usage};
const quality = {...envelope,source:'loom-quality-ledger-synthetic',rows:[token,
  {...token,factory:'agent',qualified_tasks:1,qualified_output_units:0,resource_usage_partial:false,late_attempts:0,rejected:1}]};
function node() {
  return {children:[],hidden:false,textContent:'',value:'',append(...items){this.children.push(...items);},
    replaceChildren(...items){this.children=items;},setAttribute(){}};
}
function harness() {
  const cache=new Map();
  const el=id=>{if (!cache.has(id)) cache.set(id,node()); return cache.get(id);};
  const document={getElementById:el,createElement:node,createDocumentFragment:node,querySelectorAll:()=>[],addEventListener(){}};
  const env=vm.createContext({document,window:{addEventListener(){}},AbortController,DOMException,Date,
    setInterval(){},clearInterval(){},setTimeout(){},clearTimeout(){},location:{origin:'http://127.0.0.1:7311'}});
  const run=expr=>vm.runInContext(expr,env);
  run(source);
  const respond=(value,status=200)=>{env.fetch=async()=>({ok:status===200,status,json:async()=>structuredClone(value)});};
  async function start(){
    respond(session);
    await run("connect({size:1,text:async()=>JSON.stringify({url:location.origin,session_token:'0'.repeat(64)})})");
    env.fetch=async url=>({ok:true,status:200,json:async()=>url.endsWith('select') ? {...envelope,generation:2,active:a}
      : {...page,generation:2,page:{...page.page,query:'overview',generation:2}}});
    await el('choices').children[0].onclick();
    assert.equal(run('state.generation'),2);
    assert.equal(el('rows').children.length,1);
    el('draft').value=JSON.stringify({tenant_id:'tenant-a',author:'human:operator',policy_revision:'policy-17',expires_at_ms:expires});
  }
  return {run,respond,el,start,env};
}
function text(node){return typeof node==='string'? node:[node.textContent,...node.children.map(text)].join(' ');}
async function check() {
  const okPage={...page,generation:2,page:{...page.page,generation:2}};
  const okPlan={...plan,generation:2};
  const okQuality={...quality,generation:2,rows:quality.rows.map(row=>({...row,generation:2}))};
  const {run,respond,el,start,env}=harness();
  await start();
  respond(okPlan);
  await run('preview()');
  assert.match(el('result').textContent,/preview:v1/);
  for (const status of [400,409]) {
    respond({ok:false,error:'draft error'},status);
    await run('preview()');
    assert.ok(el('draft').value);
    assert.equal(run('state.generation'),2);
  }
  respond(okQuality);
  await run("show('quality')");
  const cards=el('quality-cards').children[0].children;
  assert.match(text(cards[0]),/迟到.*1/);
  assert.match(text(cards[0]),/17 ms/);
  assert.match(text(cards[0]),/未知/);
  assert.doesNotMatch(text(cards[0]),/128 ms|0 B/);
  assert.match(text(cards[1]),/128 ms/);
  for (const [op,result,status] of [
    ["show('nodes')",{...okPage,generation:3}],
    ["show('nodes')",{...okPage,session_expires_at_ms:Date.now()-1}],
    ["show('nodes')",{...okPage,session_expires_at_ms:expires+1000}],
    ["show('nodes')",{...okPage,page:{...okPage.page,query:'audit'}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,generation:1}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,rows:[{...row,scope:b}]}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,total:0}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,total:0,rows:[]}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,next_cursor:'c'.repeat(64)}}],
    ["show('nodes')",{...okPage,page:{...okPage.page,scope:{...a,project_id:'archive'}}}],
    ["show('nodes')",{...okPage,error:'inconsistent result'}],
    ["show('nodes')",{...okPage,resource_lease:true}],
    ["show('quality')",{...okQuality,rows:[{...okQuality.rows[0],late_attempts:'1'},okQuality.rows[1]]}],
    ["show('quality')",{...okQuality,rows:[{...okQuality.rows[0],scope:b},okQuality.rows[1]]}],
    ["show('quality')",{...okQuality,rows:[{...okQuality.rows[0],rejected:1},okQuality.rows[1]]}],
    ["show('quality')",{...okQuality,rows:[{...okQuality.rows[0],resource_usage_partial:'true'},okQuality.rows[1]]}],
    ["show('quality')",{...okQuality,rows:[{...okQuality.rows[0],resource_usage_partial:false},okQuality.rows[1]]}],
    ["preview()",{...okPlan,plan:{...okPlan.plan,scope:b}}],
    ["preview()",{...okPlan,plan:{...okPlan.plan,scope_digest:'b'.repeat(64)}}],
    ["preview()",{...okPlan,plan:{...okPlan.plan,expires_at_ms:Date.now()-1}}],
    ['checkSession()',{...session,generation:2,active:b}],
    ['checkSession()',{...session,generation:2,scopes:[session.scopes[0],{scope:a,scope_digest:'e'.repeat(64)}]}],
    ["preview()",{ok:false},400],
    ["preview()",{ok:false,error:'conflict',plan:okPlan.plan},409],
  ]) {
    await start();
    respond(result,status);
    await run(op);
    assert.equal(run('state.token'),null,op);
    assert.equal(el('rows').children.length,0);
    assert.equal(el('quality-cards').children.length,0);
    assert.equal(el('draft').value,'');
    assert.equal(el('result').textContent,'');
  }
  // Even a valid overview response cannot authorize a mismatched selection.
  await start();
  let requests=0;
  env.fetch=async url=>{
    requests++;
    return {ok:true,status:200,json:async()=>url.endsWith('select') ? {...envelope,generation:3,active:b}
      : {...page,generation:3,page:{...page.page,query:'overview',generation:3}}};
  };
  await el('choices').children[0].onclick();
  assert.equal(requests,1);
  assert.equal(run('state.token'),null);
  assert.equal(el('draft').value,'');
  console.log('PASS local UI scope, generation, expiry, partial usage and draft handling');
}
check().catch(e=>{console.error(e.message);process.exitCode=1;});
