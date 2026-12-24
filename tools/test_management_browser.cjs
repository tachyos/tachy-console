// Headless Chrome, two disposable SQLite files and local observation contracts.
// No external requests, listening on a private loopback test port. No production probes.
'use strict';
const {chromium}=require('playwright');
const {spawn}=require('node:child_process');
const {once}=require('node:events');
const readline=require('node:readline');
const fs=require('node:fs/promises');
const path=require('node:path');
const os=require('node:os');
const assert=require('node:assert/strict');
const root=path.resolve(__dirname,'..');
const boot=`
from pathlib import Path
from http.server import ThreadingHTTPServer
from threading import Thread
import random, sys, json
sys.path.insert(0, 'tools')
import management, console
from test_management import inventory
base=Path(sys.argv[1])
p=base/'cluster.json'
obs=base/'obs'
p.write_text(json.dumps(inventory()))
management.Services.current=lambda self:[]
def select(cmd):
    args=[] if cmd=='empty' else ['--cluster',str(p),'--observations',str(obs)]
    if cmd in ('a','b'):
        import demo_server
        def offline(*a, **kw): raise OSError("offline")
        demo_server._local_open=offline
        demo_server._Handler.log_message=lambda *a, **kw:None
        args=['--demo-db', str(base/(cmd+'.sqlite3'))]
    return console.make_handler(console.arguments(args))
for port in random.sample(range(18000,19000),64):
    if '4' in str(port): continue
    try:
        server=ThreadingHTTPServer(('127.0.0.1',port),select('empty'))
        break
    except OSError:
        continue
else: raise SystemExit(1)
thread=Thread(target=server.serve_forever, daemon=True)
thread.start()
print(port,flush=True)
for cmd in sys.stdin:
    server.RequestHandlerClass=select(cmd.strip())
    print("ok",flush=True)
server.shutdown()
server.server_close()
`;

async function main(){
  const dir=await fs.mkdtemp(path.join(os.tmpdir(),'tachy-management-'));
  const obs=path.join(dir,'obs');
  await fs.mkdir(obs);
  const child=spawn('python3',['-IB','-c',boot,dir],{cwd:root,stdio:['pipe','pipe','inherit']});
  const reader=readline.createInterface({input:child.stdout});
  const line=()=>Promise.race([once(reader,'line').then(([s])=>s),
    once(child,'exit').then(()=>{throw Error('server terminated');})]);
  const errors=[],posts=[];
  let browser,p,base;
  const move=async mode=>{
    const l=line();child.stdin.write(mode+'\n');assert.equal(await l,'ok');
  };
  const width=async w=>{
    await p.setViewportSize({width:w,height:850});
    const actual=await p.evaluate(()=>{
      const doc=document.documentElement;
      return {width:doc.clientWidth,scroll:doc.scrollWidth,
        bad:/undefined|NaN|\[object Object\]/.test(document.querySelector('main').innerText),
        bottom:Math.max(...[...document.querySelectorAll('tr')].map(r=>r.offsetHeight),0)};
    });
    assert.ok(actual.width>=actual.scroll && !actual.bad && actual.bottom<150,JSON.stringify(actual));
  };
  const nav=async key=>{
    await p.evaluate(k=>location.hash=k,key);
    await p.waitForFunction(k=>document.querySelector('#nav a[aria-current]')?.dataset.nav===k.split('/')[0]
      && document.querySelector('h1'),key);
  };
  const refresh=async()=>{
    await p.click('#refresh');
    await p.waitForSelector('#refresh:not([aria-busy])');
  };
  const file=async button=>{
    const [download]=await Promise.all([p.waitForEvent('download'),p.click(button)]);
    const contents=JSON.parse(await fs.readFile(await download.path(),'utf8'));
    await download.delete();
    return contents;
  };
  const write=(name,data)=>fs.writeFile(path.join(obs,name),JSON.stringify(data));
  try{
    base='http://127.0.0.1:'+Number(await line());
    browser=await chromium.launch({channel:'chrome',headless:true});
    p=await browser.newPage({baseURL:base,viewport:{width:1440,height:900}});
    p.setDefaultTimeout(6000);
    p.on('pageerror',e=>errors.push(e.message));
    p.on('request',req=>{if(req.method()==='POST')posts.push(new URL(req.url()).pathname);});
    await p.route('**/*',r=>{
      if(new URL(r.request().url()).origin===base)return r.continue();
      errors.push('external request');
      return r.abort();
    });
    await p.addInitScript(()=>{
      localStorage.setItem('tachy.ui.scope','alpha-one');
      localStorage.setItem('demo','1');
    });
    await p.goto('/#token?view=prepare');
    await p.waitForSelector('h1');
    assert.equal(await p.innerText('h1'),'Token 运营');
    assert.match(await p.innerText('main'),/尚未接入集群/);
    assert.equal(new URL(p.url()).hash,'#token');
    await nav('overview');
    assert.equal(await p.innerText('h1'),'尚未接入集群');
    assert.equal(new URL(p.url()).hash,'#overview');
    assert.equal(await p.locator('.machine,#demo-banner,#scope,#command-center').count(),0);
    assert.ok(await p.isDisabled('#export'));
    assert.equal((await p.request.post('/api/lab/apply',{data:{}})).status(),404);
    assert.equal((await p.request.get('/token.js')).status(),404);
    const emptyNeeds=new Set();
    for(const key of await p.locator('#nav [data-nav]').evaluateAll(links=>links.map(a=>a.dataset.nav))) {
      await nav(key);
      assert.ok(!/undefined|NaN|甲租户/.test(await p.innerText('main')),key);
      emptyNeeds.add(await p.innerText('h1'));
      assert.ok(await p.isDisabled('#export'));
    }
    assert.equal(emptyNeeds.size,24);
    await nav('overview');
    await move('plan');
    await refresh();
    await p.waitForSelector('.machine');
    assert.equal(await p.locator('.compute').count(),4);
    assert.equal(await p.locator('.storage').count(),2);
    assert.equal(await p.locator('.slots .slot').count(),32);
    assert.equal(await p.locator('.slot.seen:not(i)').count(),0);
    assert.deepEqual(await p.locator('.metric strong').allTextContents(),['6','32','—','—']);
    const source=await fs.readFile(path.join(root,'ui','index.html'),'utf8');
    const old=[...source.matchAll(/data-page="([^"]+)"[^>]*>([^<]+)<\/a>/g)].map(r=>[r[1],r[2]]);
    const all=await p.locator('#nav a[data-nav]').evaluateAll(links=>links.map(a=>[a.dataset.nav,a.textContent.trim()]));
    assert.equal(old.length,19);
    assert.deepEqual(all.filter(([key])=>old.some(([id])=>id===key)),old);
    assert.equal(new Set(all.map(([k])=>k)).size,24);
    for(const [key] of all){
      await nav(key);
      for(const w of [320,375,390,680,768,850,1024,1170,1280,1440,1920,2560]) await width(w);
    }
    console.log('PASS empty mode, old links, planned 4+2 hosts and 32 cards, 19 matching business entries, 24 pages and 12 widths');
    await width(375);
    const original=await fs.readFile(path.join(dir,'cluster.json'),'utf8');
    const plan=JSON.parse(original);
    await nav('overview');
    for(const [widthPx,height] of [[1366,768],[1440,900],[1920,1080]]) {
      await p.setViewportSize({width:widthPx,height});
      const shown=await p.locator('#nav').evaluate(el=>{
        el.closest('aside').scrollTop=0;
        const rect=el.getBoundingClientRect();
        return rect.top>=0 && rect.bottom<=innerHeight && [...el.querySelectorAll('a')].every(a=>a.clientHeight>=24);
      });
      assert.ok(shown,'visible links at '+widthPx+' x '+height);
    }
    await nav('scheduling');
    assert.equal(await p.locator('a[href^="#sources/n/"]').count(),6);
    assert.equal(await p.locator('a[href^="#sources/m/"]').count(),3);
    await nav('analytics');
    const blank=await file('[data-desk=blank]');
    const cli=require('node:child_process').execFileSync;
    const dest=path.join(dir,'records.json');
    cli('python3',['-IB','tools/cluster.py','records','--cluster',path.join(dir,'cluster.json'),'--output',dest],{cwd:root});
    assert.deepEqual(blank,JSON.parse(await fs.readFile(dest,'utf8')));
    await nav('performance');
    await p.selectOption('#measure-model',plan.models[0].id);
    const batch={workload:'mixed-3',requests:'101',rate:'0.125',concurrency:'8',ttft:'450',tpot:'50.5',percent:'90'};
    for(const [key,value] of Object.entries(batch))await p.fill('#measure-'+key,value);
    const measured=await file('#measure-save');
    assert.equal(measured.execution_allowed,false);
    assert.equal(measured.instance,null);
    assert.equal(measured.minimum_qualified_requests,91);
    assert.equal(measured.minimum_basis_points,9000);
    assert.equal(measured.arguments.join(' '),'--num-prompts 101 --request-rate 0.125 --max-concurrency 8 --percentile-metrics ttft,tpot --metric-percentiles 50,95,99 --goodput ttft:450 tpot:50.5 --save-result');
    assert.match(await p.innerText('#measure-result'),/最多 10 次/);
    assert.equal((await file('#export')).observations.counts.output_tps,null);
    assert.equal(new URL(p.url()).hash,'#performance');
    for(const w of [320,390,930,1280,1920])await width(w);
    for(const [key,value] of [['workload','/private/input'],['workload','10.1.2.3'],['workload','a --bad'],
      ['percent','90.001'],['percent','100.01'],['percent','0'],['ttft','-1'],['tpot','1e2'],
      ['rate','0.0000001'],['concurrency','1.0'],['requests','1000000000']]){
      await p.fill('#measure-'+key,value);
      await p.click('#measure-save');
      assert.equal(await p.locator('.measure-tip').getAttribute('data-check'),key);
      assert.equal(await p.locator('#measure-result code').count(),0);
      assert.equal(await p.evaluate(()=>document.activeElement.id),'measure-'+key);
      await p.fill('#measure-'+key,batch[key]);
    }
    await p.fill('#measure-percent','99.99');
    await p.fill('#measure-requests','10000');
    await refresh();
    assert.equal((await file('#measure-save')).minimum_qualified_requests,9999);
    await p.click('#measure-clear');
    assert.equal(await p.inputValue('#measure-workload'),'');
    assert.deepEqual(posts,[]);
    console.log('PASS laptop navigation, six hosts, blank records match CLI, paired workload rounding and isolation');
    await nav('config');
    const inventory=await file('[data-download=inventory]');
    assert.equal(inventory.members.length,6);
    await p.fill('[name=instance]','service-1');
    await p.fill('[name=tp]','8');
    await p.click('[data-node=gpu-01]');
    await p.click('#assignment button[type=submit]');
    const draftButton='[data-download=draft]';
    await p.waitForSelector(draftButton+':enabled');
    const next=await file(draftButton);
    assert.equal(next.generation,2);
    assert.equal(next.instances[0].allocations[0].cards.length,8);
    await p.fill('[name=instance]','other');
    assert.ok(await p.isDisabled(draftButton));
    assert.equal(await p.inputValue('#draft'),'');
    await p.fill('#draft','keep');
    await p.setInputFiles('#upload',{name:'too-big.json',mimeType:'application/json',buffer:Buffer.alloc(131073)});
    await p.locator('.skip').focus();
    await p.keyboard.press('Enter');
    assert.equal(await p.inputValue('#draft'),'keep');
    await p.fill('#draft','{"private":"unsafe","private":"other"}');
    await p.click('#validate');
    await p.waitForSelector('#validation.error');
    assert.ok(await p.isDisabled(draftButton));
    assert.equal(await fs.readFile(path.join(dir,'cluster.json'),'utf8'),original);
    assert.ok(posts.length===2 && posts.every(v=>v==='/api/management/validate'));
    console.log('PASS physical card selection, validation, no writes, draft invalidation and private download');
    await fs.writeFile(path.join(dir,'cluster.json'),JSON.stringify(next));
    const tag={cluster:plan.cluster,domain:plan.domain,generation:2,node:'gpu-01'};
    const goal={...tag,instance:'service-1',model:plan.models[0].id};
    const host={...tag,role:'nodev',schema:'tachy.warp.host.v1',observed_at_ms:Date.now()-5,
      gpu_error:null,ram:{total_bytes:4294967296,available_bytes:1073741824},
      gpus:Array.from({length:8},(_,index)=>({index,name:'RTX 6000D Blackwell',total_mib:80000,
        used_mib:1000,utilization_pct:50,temperature_c:null}))};
    await write('host.gpu-01.json',host);
    await write('pool.gpu-01.json',{...tag,schema:'tachy.warp.pool.v1',role:'nodev',observed_at_ms:host.observed_at_ms,
      stats:{psw:141,io_failures:false,ndev:0,shards:1,pool_slots:64,pool_used:20,gets:4,
        puts:2,pool_hit:1,hits:2,misses:2,evictions:0}});
    await write('domain.json',{...inventory,schema:'tachy.connector.domain.v1',generation:2,
      ring:'consistent',external_reuse:false,observed_at_ms:host.observed_at_ms});
    await write('model.'+plan.models[0].id+'.json',{cluster:tag.cluster,domain:tag.domain,generation:2,
      schema:'tachy.connector.model.v1',model:plan.models[0].id,observed_at_ms:1,
      config_dtype:'BF16',quantized:true,layers:40,features:['compressed_kv'],weights_bytes:null,external_reuse:false});
    await write('connector.service-1.json',{...goal,schema:'tachy.connector.preflight.v1',
      observed_at_ms:host.observed_at_ms,vllm:'verified',sdk:'linked',mode:'local_only',external_reuse:false});
    const record=end_ms=>({...goal,schema:'tachy.vllm.observation.v1',start_ms:end_ms-2000,end_ms,
      source:'prometheus',engine:'0',gpus:8,error:null,metrics:{output_tokens:240,output_tps:120,tps_per_gpu:15,
        requests:6,failed:0,kv_usage:.5,running:1,waiting:0,prefix_queries:20,prefix_hits:5,external_queries:0,
        external_hits:0,ttft_ms:[10,20,30],tpot_ms:[2,4,8]}});
    const publish=async rec=>{await write('live.service-1.json',rec);await refresh();};
    await publish(record(Date.now()-15000));
    await nav('overview');
    await width(1440);
    assert.equal(await p.locator('.slots .seen').count(),8);
    assert.equal(await p.locator('.slots .assigned').count(),8);
    assert.deepEqual(await p.locator('.metric strong').allTextContents(),['6','32','120','20']);
    await nav('nodes/gpu-01');
    assert.match(await p.innerText('main'),/80,000/);
    await nav('data-layer');
    assert.match(await p.innerText('main'),/20 \/ 64/);
    assert.match(await p.innerText('main'),/顺序一致/);
    assert.match(await p.innerText('.ring-budget'),/96.09 GiB/);
    assert.match(await p.innerText('.ring-budget'),/1.5 GiB/);
    await p.fill('#budget-p0','6');
    await refresh();
    assert.equal(await p.inputValue('#budget-p0'),'6');
    assert.match(await p.innerText('#pool-state-0'),/无余量/);
    for(let i=0;i<6;i++)await p.fill('#budget-w'+i,'0');
    await p.click('#pools button[type=submit]');
    assert.match(await p.innerText('#pool-result'),/正权重/);
    await p.click('#pools button[type=reset]');
    assert.equal(await p.inputValue('#budget-p0'),'');
    await p.fill('#budget-w3','0');
    await p.fill('#budget-p2','128');
    await p.click('#pools button[type=submit]');
    await p.waitForSelector(draftButton+':enabled');
    const weighted=await file(draftButton);
    assert.equal(weighted.nodes[2].pool_gib,128);
    assert.equal(weighted.nodes[3].weight,0);
    assert.equal(weighted.generation,3);
    await nav('deployments/service-1');
    const profile=await file('[data-profile]');
    assert.equal(profile.execution_allowed,false);
    assert.equal(profile.instance.tp,8);
    assert.equal(profile.model.id,goal.model);
    await p.click('[data-retire]');
    await p.waitForSelector(draftButton+':enabled');
    const retired=await file(draftButton);
    assert.equal(retired.instances.length,0);
    assert.equal(retired.generation,3);
    assert.deepEqual(JSON.parse(await fs.readFile(path.join(dir,'cluster.json'),'utf8')),next);
    for(const area of ['nodes','deployments','performance','sources']) {
      await nav(area+'/no-longer-registered');
      assert.match(await p.innerText('main'),/重新选择/);
      assert.equal(await p.locator('[data-retire]').count(),0);
    }
    console.log('PASS shared pool and weight plans, deployment Profile, retirement draft, missing object and no mutations');
    await nav('deployments');
    assert.match(await p.innerText('main'),/压缩 KV/);
    assert.match(await p.innerText('main'),/未放行/);
    await nav('performance');
    const sample=record(Date.now()-3000);
    sample.metrics.queue_ms=[500,950,990];
    const trial=record(Date.now()-86400000);
    trial.source='bench_serve';
    Object.assign(trial.metrics,{requests:3,failed:1,ttft_ms:[15,null,37],tpot_ms:[5,null,19],
      running:null,waiting:null,prefix_queries:null,prefix_hits:null,external_hits:null,external_queries:null,
      kv_usage:null,client:{max_concurrency:null,qualified_requests:2,input_tokens:300,request_rate:'inf'}});
    await write('baseline.service-1.json',trial);
    await publish(sample);
    assert.match(await p.innerText('main'),/950 ms/);
    assert.match(await p.innerText('main'),/15 \/ — \/ 37/);
    assert.match(await p.innerText('main'),/2 \/ 4\s+50%/);
    assert.equal(await p.locator('svg.chart circle').count(),4);
    assert.match(await p.innerText('main'),/25%/);
    assert.match(await p.innerText('main'),/0 \/ 0\s+—/);
    for(const w of [320,390,1440,2560]) await width(w);
    await publish({...record(Date.now()-10),prompt:'must-never-leave'});
    const sanitized=await file('#export');
    assert.equal(sanitized.observations.engines[0].live.state,'rejected');
    assert.ok(!JSON.stringify(sanitized).includes('must-never-leave'));
    await publish(record(Date.now()-58000));
    await p.waitForFunction(()=>document.querySelector('.strip')?.textContent.includes('已过期'),null,{timeout:3800});
    assert.equal((await file('#export')).observations.counts.output_tps,null);
    await publish(record(Date.now()-20));
    assert.equal(await p.innerText('.metric:first-child strong'),'120');
    console.log('PASS current telemetry, disjoint samples, private fields, expiry before poll, sanitized export, recovery');
    await p.fill('#measure-workload','gen2');
    const more=structuredClone(next);
    more.generation++;
    more.instances.push({...more.instances[0],id:'service-2',node:'gpu-02',
      allocations:[{node:'gpu-02',cards:[0,1,2,3,4,5,6,7]}]});
    await fs.writeFile(path.join(dir,'cluster.json'),JSON.stringify(more));
    const stamp=Date.now()-2000;
    await write('live.service-2.json',{...record(stamp-1),generation:3,node:'gpu-02',instance:'service-2'});
    await publish({...record(stamp),generation:3});
    assert.equal(await p.locator('.engines tbody tr').count(),2);
    assert.equal(await p.inputValue('#measure-workload'),'');
    assert.ok(await p.isDisabled('#measure-model'));
    await p.fill('#measure-workload','first');
    await p.selectOption('#engine-choice','service-2');
    await p.waitForFunction(()=>document.querySelector('#measure-workload')?.value==='');
    assert.equal((await p.locator('.metric strong').allInnerTexts())[0],'120');

    assert.match(await p.innerText('.engines'),/时间窗不同/);
    for(const w of [320,390,1440,2560]) await width(w);
    await nav('overview');
    assert.equal((await p.locator('.metric strong').allTextContents())[2],'—');
    await p.click('.engines a[href="#performance/service-2"]');
    await p.waitForFunction(()=>document.querySelector('#engine-choice')?.value==='service-2');
    await write('live.service-2.json',{...record(stamp),generation:3,node:'gpu-02',instance:'service-2'});
    await refresh();
    assert.match(await p.innerText('.engines'),/合计 240/);
    console.log('PASS P50 and P99 without P95, goodput, queuing and distinct engine windows');
    await nav('config');
    await p.click('#load-current');
    const total=posts.length;
    await move('a');
    await p.click('#validate');
    await p.waitForSelector('#demo-banner');
    assert.equal(posts.length,total);
    const first=await p.locator('meta[name=tachy-session]').getAttribute('content');
    await move('b');
    const oldWrite=await p.request.post('/api/lab/apply',{data:{},headers:{'X-Console-Session':first}});
    assert.equal(oldWrite.status(),409);
    await p.evaluate(()=>window.dispatchEvent(new Event('focus')));
    await p.waitForFunction(k=>document.querySelector('meta[name=tachy-session]')?.content!==k,first);
    await p.waitForSelector('#demo-banner');
    assert.equal((await p.request.get('/management/app.js')).status(),404);
    assert.equal((await p.request.get('/api/management/snapshot')).status(),404);
    await move('plan');
    await p.evaluate(()=>window.dispatchEvent(new Event('focus')));
    await p.waitForSelector('.machine');
    assert.equal(await p.locator('#demo-banner').count(),0);
    assert.deepEqual(errors,[]);
    console.log('PASS same-origin management to demo A to demo B and back, stale writes blocked, no outbound requests');
  }catch(e){
    if(p) console.error(new URL(p.url()).hash,errors,await p.locator('main').innerText({timeout:500}).then(s=>s.slice(0,440)).catch(()=>''));
    throw e;
  }finally{
    if(browser) await browser.close();
    child.stdin.end();
    if(child.exitCode===null)await once(child,'exit');
    await fs.rm(dir,{recursive:true,force:true});
  }
}
main().catch(e=>{console.error(e);process.exitCode=1;});
