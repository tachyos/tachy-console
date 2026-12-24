// Disposable loopback UI test. No Console, enrolled nodes or upstream services.
'use strict';
const assert=require('node:assert/strict');
const {once}=require('node:events');
const fs=require('node:fs/promises');
const http=require('node:http');
const path=require('node:path');
const {chromium}=require('playwright');

const driver=`
import {business,clearBusiness} from './business.js';
import * as math from './business_math.js';
const host=document.getElementById('page');
const plan={cluster:'private-cluster',domain:'private-domain',generation:3,
  nodes:Array.from({length:6},(_,n)=>({id:'node'+n,role:n<4?'nodev':'kvbox',gpu_model:n<4?'RTX6000D':null,
    gpu_gb:n<4?84:null,gpu_count:n<4?8:0,weight:1})),
  models:[{id:'private-model',weights_bytes:5368709120,precision:'BF16'}],
  instances:[{id:'private-instance',node:'node0',tp:8,pp:1,model:'private-model',
    allocations:[{node:'node0',cards:[0,1,2,3,4,5,6,7]}]}]};
const missing={state:'missing'};
const end=Date.parse('2026-01-12T11:00:00.000'),start=end-3600000;
const metrics={output_tokens:240,output_tps:120,tps_per_gpu:15,requests:6,failed:0,running:2,waiting:3,
  prefix_hits:45,prefix_queries:100,external_hits:null,external_queries:null,
  ttft_ms:[1,2,3],tpot_ms:[2,3,4],queue_ms:[2,3,4]};
const sample={start_ms:end-2000,end_ms:end,metrics};
const bench={state:'historical',data:{...sample,metrics:{...metrics,client:{qualified_requests:5,
    input_tokens:100,max_concurrency:3,request_rate:2}}}};
const engine={id:plan.instances[0].id,candidate:missing,connector:missing,live:{state:'current',data:sample},
  baseline:bench,bench:{state:'historical',data:{...structuredClone(bench.data),start_ms:end+1000,end_ms:end+3000}}};
const views=new Map([[engine.id,[{...sample,start_ms:start,end_ms:start+2000},sample]]]);
const run={id:'task-first',state:'succeeded',project:'private-project',instance:engine.id,kind:'token',model:'private-model',
  submitted_ms:start,started_ms:start+80,first_token_ms:start+105,finished_ms:end,input_tokens:800,
  output_tokens:2000000,delivered_tokens:1500000,qualified_tokens:1000000};
const ops={state:'historical',data:{issuer:'private-issuer',revision:7,window_start_ms:start,observed_at_ms:end,
  tenants:[{id:'private-tenant'}],projects:[{id:'private-project',tenant:'private-tenant',gpu_quota:null}],
  runs:[run,{...run,id:'task-agent',kind:'agent',delivered_tokens:null,qualified_tokens:null}],events:[],proposals:[]}};
const snapshot={plan,operations:ops,totals:{hosts:6,nodev:4,kvbox:2,gpus:32,allocated_gpus:8,instances:1},
  observations:{counts:{observed_instances:1},models:[{id:'private-model',config:missing}],domain:missing,engines:[engine],
    hosts:plan.nodes.map(n=>({id:n.id,host:missing,pool:missing}))}};
function render(){
  const [name,id]=location.hash.slice(1).split('/');
  host.innerHTML=business[name||'token'](snapshot,id,views);
  host.dataset.route=location.hash;
}
window.test={render,snapshot,ops,engine,run,math,clearBusiness};
window.addEventListener('hashchange',render);
render();
`;

async function run() {
  const files=new Map([['/',`<!doctype html><html lang="zh-CN"><head><meta charset="utf-8">
    <meta name="viewport" content="width=device-width,initial-scale=1">
    <link rel="stylesheet" href="/style.css"><link rel="stylesheet" href="/business.css">
    <script type="module" src="/driver.js"></script></head>
    <body><div class="frame"><aside></aside><main><div id="page"></div></main></div></body></html>`],
    ['/driver.js',driver]]);
  for (const file of ['format.js','style.css','business.js','business_math.js','business_ops.js','business.css']) {
    files.set('/'+file,await fs.readFile(path.resolve(__dirname,'../ui/management',file)));
  }
  const unexpected=[],errors=[];
  const server=http.createServer((req,res)=>{
    const asset=files.get(req.url);
    if(req.method!=='GET'||!asset) {unexpected.push(req.url);res.writeHead(404).end();return;}
    const type=req.url==='/'?'text/html':req.url.endsWith('.css')?'text/css':'text/javascript';
    res.writeHead(200,{'Content-Type':type+'; charset=utf-8','Content-Security-Policy':"default-src 'none'; style-src 'self'; script-src 'self'"});
    res.end(asset);
  });
  server.listen(0,'127.0.0.1');
  await once(server,'listening');
  const url='http://127.0.0.1:'+server.address().port;
  let browser;
  try {
    browser=await chromium.launch({headless:true,channel:'chrome',args:['--disable-background-networking']});
    const p=await browser.newPage({baseURL:url,viewport:{width:1440,height:900}});
    p.setDefaultTimeout(6000);
    p.on('pageerror',e=>errors.push(e.stack));
    await p.route('**/*',route=>{
      if(route.request().url().startsWith(url+'/')) return route.continue();
      unexpected.push('off site');
      return route.abort();
    });
    await p.goto('/#token/cost');
    await p.waitForSelector('#biz-bundle');
    const exact=await p.evaluate(()=>{
      const {production,apportion}=window.test.math;
      const small=production({mode:'bundle',bundle:'0.009999',start:'2026-01-12T10:00',
        end:'2026-01-12T10:30',output:'100',delivered:'100',qualified:'100'},32);
      const sums=[];
      for(let n=2;n<=64;n++) {
        const total=90071992547409919n+BigInt(n);
        const items=Array.from({length:n},(_,i)=>String(i));
        const {rows}=apportion({total},'shares',items);
        sums.push(rows[0].amount===0n&&rows.reduce((sum,r)=>sum+r.amount,0n)===total);
      }
      return [small.total.toString(),small.unit.toString(),sums.every(Boolean)];
    });
    assert.deepEqual(exact,['0','5000',true]);
    const route=async name=>{
      await p.evaluate(key=>{location.hash=key;},name);
      await p.waitForFunction(key=>document.getElementById('page').dataset.route==='#'+key,name);
    };
    const fill=async fields=>{
      for(const [key,value] of Object.entries(fields)) await p.fill('#biz-'+key,String(value));
    };
    const save='[data-biz-action="save"]';
    const summary=async()=>{
      const download=p.waitForEvent('download');
      await p.click(save);
      const text=await fs.readFile(await (await download).path(),'utf8');
      assert.doesNotMatch(text,/private-|task-|node0|\/Users|customer|issuer|price|tariff|rate"/);
      return JSON.parse(text);
    };
    assert.ok(await p.isDisabled(save));
    for(const key of ['start','end','bundle','output','delivered','qualified','requests','good']) {
      assert.equal(await p.inputValue('#biz-'+key),'');
    }
    await p.click('[data-biz-action=reference]');
    assert.equal(await p.inputValue('#biz-qualified'),'1000000');
    assert.equal(await p.inputValue('#biz-good'),'');
    await fill({bundle:'123.456789',requests:100,good:92});
    let data=await summary();
    assert.equal(data.total_fen,'12346');
    assert.equal(data.per_million_qualified_fen,'12346');
    assert.equal(data.qualified_requests,'92');
    assert.equal(data.per_qualified_request_fen,'134');
    assert.equal(data.window_ms,'3600000');
    for(const invalid of ['-1','1e2','1.2345678','NaN','0x10']) {
      await fill({bundle:invalid});
      assert.ok(await p.isDisabled(save));
    }
    await fill({bundle:'123.456789',qualified:0});
    assert.equal((await summary()).per_million_qualified_fen,null);
    await fill({qualified:1500001});
    assert.ok(await p.isDisabled(save));
    await fill({qualified:1000000,good:101});
    assert.ok(await p.isDisabled(save));
    await fill({good:92});
    await route('token/allocation');
    await p.click('[data-biz-action=add]');
    await fill({'weight-0':1,'weight-1':1,'weight-2':1});
    assert.deepEqual((await summary()).allocation.amounts_fen,['4116','4115','4115']);
    for(const n of [0,1]) await p.selectOption('#biz-target-'+n,'private-project');
    assert.ok(await p.isDisabled(save));
    await p.selectOption('#biz-target-1','');
    await p.evaluate(()=>{
      window.test.ops.data.projects[0].tenant='private-other';
      window.test.ops.data.revision++;
      window.test.render();
    });
    assert.ok(await p.isDisabled(save));
    assert.equal(await p.inputValue('#biz-weight-0'),'');
    await p.selectOption('#biz-target-0','private-project');
    await p.selectOption('#biz-basis','cards');
    await fill({'weight-0':8,'weight-1':8,'weight-2':0});
    assert.equal((await summary()).allocation.unassigned_fen,'6173');
    await fill({'weight-2':17});
    assert.ok(await p.isDisabled(save));
    await route('token/billing');
    await fill({input:1500000,cache:500000,sale:800000,regular:2,discount:1,rate:3,
      credit:'0.40',billed:'4.75',received:'4.15'});
    const billing=(await summary()).billing;
    assert.deepEqual(billing,{gross_fen:'490',credit_fen:'40',net_fen:'450',difference_fen:'25',
      balance_fen:'60',received_fen:'415',spread_fen:'-11896'});
    await fill({sale:1000001});
    assert.ok(await p.isDisabled(save));
    await fill({sale:800000,cache:1500001});
    assert.ok(await p.isDisabled(save));
    await route('token/cost');
    await p.click('[data-biz-mode=lease]');
    await fill({rent:'1.25',electricity:'20',tariff:'0.8',other:'12.5'});
    assert.equal((await summary()).total_fen,'6850');
    await p.click('[data-biz-mode=owned]');
    await fill({purchase:10100,residual:100,life:2000});
    assert.equal((await summary()).total_fen,'3350');
    await fill({residual:11000});
    assert.ok(await p.isDisabled(save));
    await p.selectOption('#biz-scope','private-instance');
    assert.equal(await p.inputValue('#biz-purchase'),'');
    assert.equal(await p.inputValue('#biz-qualified'),'');
    console.log('PASS manual-only prices, separate SLA counts, 3 cost methods, exact allocation, credits and reconciliation');
    await p.evaluate(()=>{
      const {render,ops,run}=window.test;
      ops.data.runs.push({...run,id:'task-failed',state:'failed',delivered_tokens:null,qualified_tokens:null},
        {...run,id:'task-partial',delivered_tokens:null,qualified_tokens:null});
      render();
    });
    assert.ok(await p.isDisabled('[data-biz-action=reference]'));
    await route('token/loss');
    assert.match(await p.innerText('#page'),/task-failed/);
    await route('factories/token');
    assert.match(await p.innerText('#page'),/历史运营窗口/);
    assert.doesNotMatch(await p.innerText('#page'),/task-agent/);
    await p.selectOption('#biz-project','private-project');
    await p.evaluate(()=>{
      const {ops,render}=window.test;
      ops.data.projects[0].id='renamed';
      ops.data.runs.forEach(r=>r.project='renamed');
      ops.data.revision++;
      render();
    });
    assert.doesNotMatch(await p.innerText('#page'),/task-first/);
    assert.match(await p.innerText('#page'),/重新选择项目/);
    await p.selectOption('#biz-project','');
    await p.click('[data-biz-phase=failed]');
    assert.match(await p.innerText('#page'),/task-failed/);
    assert.doesNotMatch(await p.innerText('#page'),/task-first/);
    await route('factories/agent');
    assert.match(await p.innerText('#page'),/task-agent/);
    assert.doesNotMatch(await p.innerText('#page'),/task-first/);
    await route('token/prepare');
    await p.locator('#biz-budget').pressSequentially('100');
    assert.equal(await p.inputValue('#biz-budget'),'100');
    assert.match(await p.innerText('#page'),/缩短 5 ms/);
    await route('token/batch');
    assert.match(await p.innerText('#page'),/已核对总量/);
    await p.evaluate(()=>{
      const {engine,render}=window.test;
      engine.bench.data.start_ms-=2999;
      engine.bench.data.end_ms-=2999;
      render();
    });
    assert.match(await p.innerText('#page'),/压测窗口重叠/);
    assert.match(await p.innerText('#page'),/P50.*P95.*P99/);
    await p.evaluate(()=>{window.test.engine.bench.data.metrics.client.input_tokens++;window.test.render();});
    assert.match(await p.innerText('#page'),/输入量不同/);
    await route('token/window');
    assert.match(await p.innerText('#page'),/缺 [\d,]+ ms/);
    await route('token/ready');
    assert.match(await p.innerText('#page'),/存储快照不足/);
    await route('token/cost');
    await fill({purchase:1234});
    await p.evaluate(()=>{const {render,snapshot}=window.test;snapshot.plan.generation++;render();});
    await p.click('[data-biz-mode=owned]');
    assert.equal(await p.inputValue('#biz-purchase'),'');
    await p.click('[data-biz-mode=bundle]');
    assert.equal(await p.inputValue('#biz-bundle'),'');
    assert.equal(await p.inputValue('#biz-qualified'),'');
    assert.equal(await p.evaluate(()=>localStorage.length+sessionStorage.length),0);
    console.log('PASS trace coverage, historical task isolation, wait budget, mismatched benchmark and generation reset');
    const sections=['cost','delivery','loss','allocation','billing','cell','gravity','ready','window','stream','batch','prepare'];
    for(const width of [320,375,768,1024,1440,1920]) {
      await p.setViewportSize({width,height:800});
      for(const name of [...sections.map(t=>'token/'+t),'factories/token','factories/agent']) {
        await route(name);
        const fit=await p.evaluate(()=>{
          const d=document.documentElement;
          return {overflow:d.scrollWidth-d.clientWidth,invalid:/undefined|NaN|\[object Object\]/.test(document.body.innerText)};
        });
        assert.deepEqual(fit,{overflow:0,invalid:false},width+' '+name+' '+JSON.stringify(fit));
        if(process.env.TACHY_BUSINESS_SHOTS && [375,1440].includes(width) && ['token/cost','factories/token'].includes(name)) {
          await p.screenshot({path:path.join(process.env.TACHY_BUSINESS_SHOTS,'business-'+width+'-'+name.split('/')[1]+'.png'),fullPage:true});
        }
      }
    }
    await p.evaluate(()=>{const {render,snapshot}=window.test;snapshot.operations={state:'missing'};render();});
    assert.match(await p.innerText('#page'),/运营记录未接入/);
    await route('token/cost');
    assert.ok(await p.isDisabled('[data-biz-action=reference]'));
    assert.deepEqual(errors,[]);
    assert.deepEqual(unexpected,[]);
    console.log('PASS all 12 Token workspaces and both factory views at six widths, no external access');
  } finally {await browser?.close();server.close();}
}
run().catch(e=>{console.error(e);process.exitCode=1;});
