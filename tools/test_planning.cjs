// Disposable in-browser origin. Every request is intercepted, no running services are probed.
'use strict';
const assert=require('node:assert/strict');
const {spawnSync}=require('node:child_process');
const fs=require('node:fs/promises');
const path=require('node:path');
const {chromium}=require('playwright');
const root=path.resolve(__dirname,'..');
const base='http://127.0.0.1:18617';

function python(code,input=null) {
  const result=spawnSync('python3',['-IB','-c',`import sys, json
sys.path.insert(0, 'tools')
from management_plan import validate
${code}`],{cwd:root,input:JSON.stringify(input),encoding:'utf8'});
  assert.equal(result.status,0,result.stderr);
  return JSON.parse(result.stdout);
}

const original=python(`
from test_management import inventory, instance
from management_observations import snapshot
from management_samples import inspect
plan=inventory()
plan['instances']=[instance()]
s=snapshot(validate(plan),None)
model=plan['models'][1]
cfg=dict(schema='tachy.connector.model.v1',cluster=plan['cluster'],domain=plan['domain'],
    generation=1,model=model['id'],observed_at_ms=s['now_ms']-100,
    config_dtype='BF16',quantized=True,layers=78,features=['latent_kv','sparse_index'],
    weights_bytes=12345678901,external_reuse=False)
s['observations']['models'][1]['config']=inspect(cfg,'model',model,plan,s['now_ms'])
assert s['observations']['models'][1]['config']['state']=='static'
scope=dict(cluster=plan['cluster'],domain=plan['domain'],generation=1,observed_at_ms=s['now_ms']-50)
for i,node in enumerate(plan['nodes'][:4]):
    gpu=[dict(index=j,name=node['gpu_model'],total_mib=80000,used_mib=1250,
              utilization_pct=None,temperature_c=None) for j in range(8)]
    record=dict(**scope,schema='tachy.warp.host.v1',node=node['id'],role='nodev',
                gpus=gpu,gpu_error=None,ram=dict(available_bytes=1024,total_bytes=2048))
    s['observations']['hosts'][i]['host']=inspect(record,'host',node,plan,s['now_ms'])
unit=plan['instances'][0]
scope.update(node=unit['node'],model=unit['model'],instance=unit['id'],mode='local_only',external_reuse=False)
probe=dict(**scope,schema='tachy.connector.preflight.v1',vllm='verified',sdk='linked')
candidate=dict(**scope,schema='tachy.connector.candidate.v1',candidate_tokens=16,within_bound=False)
for key,record in [('connector',probe),('candidate',candidate)]:
    s['observations']['engines'][0][key]=inspect(record,key,unit,plan,s['now_ms'])
print(json.dumps(s))`);

const shell=`<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="/style.css"><link rel="stylesheet" href="/planning.css">
<body><main id="page"></main><script type="module" src="/test.js"></script></body></html>`;
const script=`import {planning,clearPlanning} from './planning.js';
import * as logic from './planning_logic.js';
window.logic=logic;
window.clearPlanning=clearPlanning;
window.paint=(s=window.sample)=>{
  window.sample=s;
  const [route,id]=location.hash.slice(1).split('/');
  const page=document.getElementById('page');
  page.innerHTML=planning[route](s,id,new Map());
};
window.addEventListener('hashchange',()=>paint());`;

async function main() {
  const browser=await chromium.launch({channel:'chrome',headless:true});
  const errors=[];
  try {
    const page=await browser.newPage({baseURL:base,viewport:{width:1440,height:920}});
    page.setDefaultTimeout(5000);
    page.on('pageerror',e=>errors.push(e.message));
    await page.route('**/*',async r=>{
      const url=new URL(r.request().url());
      const name=url.pathname.slice(1);
      const local={
        '':shell, 'test.js':script,
        'workspace.js':'export function openDraft(plan){ window.result=plan; }',
      };
      const files=['planning.js','planning_logic.js','cell_common.js','cell_instance.js','cell_members.js','format.js','planning.css','style.css'];
      if (r.request().method()!=='GET' || url.origin!==base ||
          (!Object.hasOwn(local,name) && !files.includes(name))) {
        errors.push('unexpected request');
        return r.abort();
      }
      const body=local[name]??await fs.readFile(path.join(root,'ui/management',name),'utf8');
      const contentType=name===''?'text/html':name.endsWith('.js')?'text/javascript':'text/css';
      return r.fulfill({body,contentType:contentType+'; charset=utf-8',headers:{
        'Content-Security-Policy':"default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'none'",
      }});
    });
    const paint=s=>page.evaluate(v=>paint(v),s);
    const nav=async hash=>{
      await page.evaluate(key=>{location.hash=key; paint();},hash);
      await page.waitForFunction(key=>location.hash==='#'+key && document.querySelector('h1'),hash);
    };
    const size=async()=>{
      for(const width of [320,375,680,840,1024,1170,1440,1920]){
        await page.setViewportSize({width,height:960});
        const info=await page.evaluate(()=>[document.documentElement.scrollWidth,document.body.innerText]);
        assert.ok(info[0]<=width,`width ${width} vs ${info[0]}`);
        assert.doesNotMatch(info[1],/undefined|NaN|\[object Object\]/);
      }
    };
    const action=name=>`[data-p-action="${name}"]`;
    const click=sel=>page.locator(sel).first().click();
    const button=name=>click(action(name));
    const message=()=>page.innerText('#plan-message');
    const draft=async()=>{
      const result=await page.evaluate(()=>{const v=window.result; delete window.result; return v;});
      assert.ok(result);
      assert.deepEqual(result,python('print(json.dumps(validate(json.load(sys.stdin))))',result));
      assert.equal(result.generation,2);
      return result;
    };
    const fill=(key,value)=>page.fill('#plan-'+key,String(value));
    await page.goto('/#models/GLM-5.3');
    await page.waitForFunction(()=>window.paint!==undefined);
    await paint(original);
    await size();
    assert.match(await page.innerText('#planning'),/目标精度与配置 dtype 不同/);
    assert.match(await page.innerText('#planning'),/潜变量 KV · 稀疏索引/);
    assert.match(await page.innerText('#planning'),/check_model\.py .* --index "\$INDEX"/);
    await button('adopt');
    assert.equal(await page.inputValue('#plan-bytes'),'12345678901');
    await click('#plan-register button[type=submit]');
    const edited=await draft();
    assert.equal(edited.models[1].weights_bytes,12345678901);
    assert.equal(edited.models[1].precision,'FP16');
    const changed=structuredClone(original);
    changed.observations.models[1].config={state:'rejected',reason:'identity'};
    await paint(changed);
    await click('#plan-register button[type=submit]');
    assert.match(await message(),/索引已变化/);
    assert.equal(await page.inputValue('#plan-bytes'),'');
    assert.doesNotMatch(await page.innerText('#planning'),/潜变量 KV/);
    await paint(original);
    await button('new');
    for(const value of ['192.0.2.1','gLm-5.3','../model','<b>bad</b>']) {
      await fill('id',value);
      await click('#plan-register button[type=submit]');
      assert.match(await message(),/代号/);
    }
    await fill('id','model-2');
    await fill('bytes','9007199254740992');
    await click('#plan-register button[type=submit]');
    assert.match(await message(),/字节/);
    await fill('bytes','');
    await click('#plan-register button[type=submit]');
    assert.deepEqual((await draft()).models.at(-1),{id:'model-2',precision:null,weights_bytes:null});
    await nav('models/DeepSeek-V4.1-Flash');
    assert.match(await page.innerText('#planning'),/链接通过/);
    assert.match(await page.innerText('#planning'),/超出边界/);
    await nav('templates/DeepSeek-V4.1-Flash');
    await fill('tp',1);
    await page.selectOption('#plan-origin','unit-1');
    assert.equal(await page.inputValue('#plan-tp'),'8');
    await nav('templates/GLM-5.3');
    await size();
    await click('[data-p-action=shape][data-pp="4"]');
    assert.equal(await page.inputValue('#plan-tp'),'8');
    await click('#plan-template button[type=submit]');
    assert.match(await page.innerText('#plan-preview'),/清单内可选卡位不足/);
    await fill('pp',3);
    const [file]=await Promise.all([page.waitForEvent('download'),button('export')]);
    const text=await fs.readFile(await file.path(),'utf8');
    await file.delete();
    const t=JSON.parse(text);
    assert.equal(t.external_reuse,false);
    assert.equal(t.config.quantized,true);
    assert.deepEqual([t.tp,t.pp,t.model],[8,3,'GLM-5.3']);
    const upload=value=>page.setInputFiles('#plan-file',{
      name:'template.json',mimeType:'application/json',buffer:Buffer.from(value),
    });
    for (const mutant of [{generation:2},{domain:'other'},{config:null},{raw:'secret'},{external_reuse:true},{tp:0}]) {
      await upload(JSON.stringify({...t,...mutant},null,2));
      await page.waitForFunction(()=>document.querySelector('#plan-message').textContent.includes('无法导入'));
    }
    await upload(text);
    await page.waitForFunction(()=>document.querySelector('#plan-message').textContent.includes('已导入'));
    await page.locator('[data-p-action=use]').last().click();
    await page.waitForSelector('#plan-allocation');
    assert.ok(await page.isDisabled('#plan-model'));
    await size();
    await button('suggest');
    assert.equal(await page.locator('[name=card]:checked').count(),24);
    assert.equal(await page.locator('[name=card]:disabled').count(),8);
    assert.equal(await page.locator('#plan-node option').count(),5);
    assert.match(await page.innerText('#plan-preview'),/2,016 GB/);
    assert.match(await page.innerText('#plan-preview'),/1,890,000 MiB/);
    const stale=structuredClone(original);
    stale.observations.hosts[1].host={state:'stale',timestamp:original.now_ms-61000};
    await paint(stale);
    assert.doesNotMatch(await page.innerText('#plan-preview'),/1,890,000 MiB/);
    assert.match(await page.innerText('#plan-preview'),/16 \/ 24 张/);
    await paint(original);
    assert.match(await page.innerText('#plan-preview'),/超出单组/);
    await fill('instance','unit-2');
    await fill('engine',0);
    await paint(original);
    assert.equal(await page.inputValue('#plan-allocation input[name=instance]'),'unit-2');
    await click('#plan-allocation button[type=submit]');
    const result=await draft();
    assert.deepEqual(result.instances[1],{id:'unit-2',model:'GLM-5.3',node:'gpu-02',engine:'0',tp:8,pp:3,
      allocations:['gpu-02','gpu-03','gpu-04'].map(node=>({node,cards:[0,1,2,3,4,5,6,7]}))});
    await paint(changed);
    await click('#plan-allocation button[type=submit]');
    assert.match(await message(),/模板依据已变化/);
    await button('detach');
    await button('clear');
    await fill('tp',2);
    await fill('pp',1);
    await page.check('#plan-card-1-0');
    await page.check('#plan-card-1-2');
    await page.selectOption('#plan-node','gpu-01');
    await click('#plan-allocation button[type=submit]');
    assert.match(await message(),/入口必须/);
    await page.selectOption('#plan-node','gpu-02');
    await click('#plan-allocation button[type=submit]');
    assert.deepEqual((await draft()).instances[1].allocations,[{node:'gpu-02',cards:[0,2]}]);
    await page.uncheck('#plan-card-1-2');
    await click('#plan-allocation button[type=submit]');
    assert.match(await message(),/卡数/);
    // A slow read cannot replace an edit or a newer file, even a rejected one.
    await paint(original);
    const slowUpload=async()=>{
      await page.evaluate(()=>{
        const read=File.prototype.arrayBuffer;
        File.prototype.arrayBuffer=function() {
          File.prototype.arrayBuffer=read;
          return new Promise(resolve=>{window.resumeUpload=async()=>resolve(await read.call(this));});
        };
      });
      await upload(text);
    };
    const finish=()=>page.evaluate(async()=>{
      const done=window.resumeUpload;
      delete window.resumeUpload;
      await done();
    });
    await slowUpload();
    await page.check('#plan-card-1-2');
    await finish();
    assert.ok(await page.isEnabled('#plan-model'));
    assert.equal(await page.locator('[name=card]:checked').count(),2);
    await slowUpload();
    await upload('{}');
    await page.waitForFunction(()=>document.querySelector('#plan-message').textContent.includes('无法导入'));
    await finish();
    assert.match(await message(),/无法导入/);
    assert.ok(await page.isEnabled('#plan-model'));
    // Neither source can silently override capacity concerns in the other.
    const heavy=structuredClone(original);
    heavy.plan.models[1].weights_bytes=84_000_000_001;
    heavy.observations.models[1].config.data.weights_bytes=null;
    await paint(heavy);
    await fill('tp',1);
    await page.check('#plan-card-1-0');
    assert.match(await page.innerText('#plan-preview'),/清单登记的体积超过标称显存总量/);
    heavy.observations.models[1].config.data.weights_bytes=86_000_000_000;
    await paint(heavy);
    assert.match(await page.innerText('#plan-preview'),/清单登记与索引声明的体积超过标称显存总量/);
    heavy.plan.models[1].weights_bytes=84_000_000_000;
    await paint(heavy);
    await fill('tp',1);
    await page.check('#plan-card-1-0');
    assert.match(await page.innerText('#plan-preview'),/索引声明的体积超过标称显存总量/);
    assert.doesNotMatch(await page.innerText('#plan-preview'),/清单登记与索引声明的体积超过/);
    const overlap=structuredClone(original);
    overlap.plan.instances[0].tp=1;
    overlap.plan.instances[0].allocations[0].cards=[0];
    await paint(overlap);
    assert.equal(await page.inputValue('#plan-allocation input[name=instance]'),'');
    await fill('instance','unit-3');
    await fill('engine','0');
    await fill('tp',1);
    await page.check('#plan-card-0-1');
    await click('#plan-allocation button[type=submit]');
    assert.match(await message(),/引擎序号已登记/);
    const blank=structuredClone(original);
    blank.plan.models=[];
    blank.plan.instances=[];
    blank.observations.models=[];
    blank.observations.engines=[];
    await paint(blank);
    for (const key of ['studio','templates','models']) {
      await nav(key);
      assert.match(await page.innerText('#planning'),/登记/);
    }
    assert.deepEqual(errors,[]);
    await page.close();
    await handoff(browser);
    console.log('D4 · models, templates, studio, draft validation, isolated browser and narrow layouts passed');
  } finally { await browser.close(); }
}

main().catch(error=>{console.error(error);process.exitCode=1;});


// Real management assets, handoff and server-side validator on an ephemeral
// loopback port. The read-only health source is disabled for this test.
async function handoff(browser) {
  const {spawn}=require('node:child_process');
  const {once}=require('node:events');
  const script=`
import json,sys,tempfile
from http.server import ThreadingHTTPServer
from pathlib import Path
from threading import Thread
sys.path.insert(0,'tools')
from test_management import inventory,instance
import management
management.Services.current=lambda self:[]
with tempfile.TemporaryDirectory() as directory:
    path=Path(directory)/'cluster.json'
    plan=inventory()
    plan['instances']=[instance()]
    path.write_text(json.dumps(plan))
    with ThreadingHTTPServer(('127.0.0.1',0),management.make_handler(path)) as server:
        Thread(target=server.serve_forever,daemon=True).start()
        print(server.server_address[1],flush=True)
        sys.stdin.readline()
        server.shutdown()
    assert json.loads(path.read_text())==plan
`;
  const child=spawn('python3',['-IB','-c',script],{cwd:root,stdio:['pipe','pipe','inherit']});
  const ended=once(child,'exit');
  const problems=[],posts=[];
  try {
    const port=await Promise.race([once(child.stdout,'data').then(([b])=>Number(b)),ended.then(()=>0)]);
    assert.ok(port);
    const origin='http://127.0.0.1:'+port;
    const page=await browser.newPage({baseURL:origin,viewport:{width:1440,height:960}});
    page.setDefaultTimeout(6000);
    page.on('pageerror',err=>problems.push(err.message));
    await page.route('**/*',r=>{
      const req=r.request(),url=new URL(req.url());
      if (url.origin!==origin) {
        problems.push('outbound request');
        return r.abort();
      }
      if (req.method()==='POST') posts.push(url.pathname);
      return r.continue();
    });
    await page.goto('/#models/GLM-5.3');
    await page.waitForSelector('#plan-register');
    await page.fill('#plan-bytes','12345678');
    await page.click('#plan-register button[type=submit]');
    await page.waitForSelector('#validation.valid');
    const modelDraft=JSON.parse(await page.inputValue('#draft'));
    assert.equal(modelDraft.models[1].weights_bytes,12345678);
    await page.evaluate(()=>{location.hash='templates/GLM-5.3';});
    await page.click('button[data-p-action=use]');
    await page.waitForSelector('#plan-allocation');
    await page.setViewportSize({width:375,height:850});
    await page.fill('#plan-instance','gpu-unit-2');
    await page.fill('#plan-engine','0');
    await page.click('button[data-p-action=suggest]');
    await page.click('#refresh');
    await page.waitForSelector('#refresh:not([aria-busy])');
    assert.equal(await page.locator('[name=card]:checked').count(),8);
    await page.click('#plan-allocation button[type=submit]');
    await page.waitForSelector('#validation.valid');
    const [download]=await Promise.all([page.waitForEvent('download'),page.click('[data-download=draft]')]);
    const plan=JSON.parse(await fs.readFile(await download.path(),'utf8'));
    await download.delete();
    assert.equal(plan.generation,2);
    assert.deepEqual(plan.models,original.plan.models);
    assert.equal(plan.instances[1].id,'gpu-unit-2');
    assert.equal(plan.instances[1].node,'gpu-02');
    assert.deepEqual(posts,['/api/management/validate','/api/management/validate']);
    assert.deepEqual(problems,[]);
    await page.close();
  } finally {
    child.stdin.end();
    assert.deepEqual(await ended,[0,null]);
  }
  console.log('D4 · management mode HTML, draft handoff, two validation-only requests and JSON download passed');
}
