"""Local declaration, ingress, observation and HTTP contracts. No real probes or model access."""
from __future__ import annotations

from copy import deepcopy
from http.client import HTTPConnection
from http.server import ThreadingHTTPServer
import json
import os
from pathlib import Path
import stat
import sys
import tempfile
import threading
import time
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))

import cluster
import management as web
from management_import import ingest
from management_observations import snapshot
from management_plan import Problem, decode, load, members, save, summary, validate
from management_samples import inspect, throughput


def inventory():
    return cluster.proposed("local-compute", "local-kv")


def instance(index=1):
    name = f"gpu-{index:02d}"
    return dict(node=name, id=f"unit-{index}", model="DeepSeek-V4.1-Flash", engine="0",
                tp=8, pp=1, allocations=[dict(node=name, cards=list(range(8)))])


def observation(end, index=1):
    deployment = instance(index)
    return dict(schema="tachy.vllm.observation.v1", cluster="local-compute", domain="local-kv",
                generation=1, source="prometheus", instance=deployment["id"], model=deployment["model"],
                node=deployment["node"], engine="0", gpus=8, start_ms=end-2000, end_ms=end, error=None,
                metrics=dict(output_tokens=240, output_tps=120, tps_per_gpu=15, running=1, waiting=0,
                             requests=12, failed=0, kv_usage=.6, prefix_queries=100, prefix_hits=80,
                             external_queries=0, external_hits=0, ttft_ms=[10,20,30], tpot_ms=[2,4,8]))


class Files(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.path = self.root / "cluster.json"
        self.obs = self.root / "obs"
        self.obs.mkdir()
        self.plan = inventory()
        self.plan["instances"].append(instance())
        save(self.path, self.plan)
        self.end = time.time_ns()//1_000_000 - 1000
        self.live = observation(self.end)

    def view(self, at=None):
        return snapshot(self.plan, self.obs, now=self.end if at is None else at)["observations"]

    def record(self, file, data):
        (self.obs/file).write_text(json.dumps(data))


class Plan(Files):
    def test_roles_are_not_hosts(self):
        self.assertEqual(summary(inventory()),
                         dict(hosts=6, nodev=4, kvbox=2, gpus=32, nominal_gb=2688,
                              allocated_gpus=0, models=3, instances=0))
        self.assertEqual(summary(self.plan)["allocated_gpus"],8)
        self.assertEqual(members(self.plan)["members"][-1],dict(node="kvbox-02",role="kvbox",weight=1))
        self.assertEqual(self.plan["models"][1]["precision"], "FP16")
        self.assertEqual(stat.S_IMODE(self.path.stat().st_mode),0o600)
        with self.assertRaises(FileExistsError):
            save(self.path, self.plan)

    def test_mutants(self):
        for field, values in {"weight":[-1,17,0.5,True],"role":["other","kvbox",None],
                              "gpu_count":[-1,2,0,False,8.0],"gpu_model":["<script>",None],
                              "id":["192.0.2.1","host/path",False,"GPU-02"],"ip":["restricted"]}.items():
            for value in values:
                copy=deepcopy(self.plan)
                copy["nodes"][0][field]=value
                with self.subTest(field=field,value=value), self.assertRaises(Problem):
                    validate(copy)
        for key, values in {"engine":["01","65536",False],"model":["none",None],
                            "tp":[0,1,True],"pp":[9,False],"node":["gpu-02",["gpu-01"]],
                            "allocations":[[],None,[dict(node="gpu-01",cards=[0]*8)]]}.items():
            for value in values:
                copy=deepcopy(self.plan)
                copy["instances"][0][key]=value
                with self.subTest(key=key,value=value), self.assertRaises(Problem):
                    validate(copy)

    def test_disjoint_cards_and_unique_measurement(self):
        second = dict(instance(),id="unit-other",tp=4)
        first=self.plan["instances"][0]
        first.update(tp=4)
        first["allocations"][0]["cards"]=[0,1,2,3]
        self.plan["instances"].append(second)
        second["allocations"][0]["cards"]=[4,5,6,7]
        with self.assertRaisesRegex(Problem,"引擎"):
            validate(self.plan)
        second.update(engine="1")
        self.assertEqual(validate(self.plan),self.plan)
        second["allocations"][0]["cards"]=[0,4,5,6]
        with self.assertRaisesRegex(Problem,"重复分配"):
            validate(self.plan)

    def test_weights_and_multi_host_unit(self):
        item = self.plan["instances"][0]
        item["pp"] = 4
        item["allocations"] += [instance(i)["allocations"][0] for i in (2,3,4)]
        self.assertEqual(summary(validate(self.plan))["allocated_gpus"],32)
        for node in self.plan["nodes"]:
            node["weight"]=0
        with self.assertRaises(Problem):
            validate(self.plan)
        self.plan["nodes"][-1]["weight"]=16
        validate(self.plan)

    def test_json_and_file_boundary(self):
        for raw in (b'{"cluster":"first","cluster":"second"}', b"NaN",b"{"*2000,b"[]\xff",b"0 1"):
            with self.assertRaises(Problem):
                decode(raw)
        alt=self.root/"link"
        alt.symlink_to(self.path)
        with self.assertRaises(OSError):
            load(alt)
        os.link(self.path,self.root/"hard")
        with self.assertRaises(Problem):
            load(self.path)

    def test_compare_and_swap(self):
        registry=web.Registry(self.path,self.obs)
        draft=self.root/"draft.json"
        updated=dict(self.plan,generation=2)
        save(draft,updated)
        accepted=cluster.apply(self.path,draft,1)
        self.assertEqual(load(self.path),accepted)
        self.assertEqual(registry.read()["plan"],updated)
        with self.assertRaises(Problem):
            cluster.apply(self.path,draft,1)
        for change in (self.plan, dict(updated,instances=[]),dict(updated,domain="other",generation=3)):
            save(self.path, change, replace=True)
            self.assertEqual(registry.read()["configuration"],"conflict")
            self.assertIsNone(registry.read()["plan"])
        self.path.write_text("{")
        self.assertEqual(registry.read()["configuration"],"invalid")
        save(self.path,updated,replace=True)
        self.assertEqual(registry.read()["configuration"],"configured")

    def test_empty_mode_no_fallback(self):
        none=web.Registry(None,None).read()
        self.assertEqual(none["configuration"],"unconfigured")
        self.assertIsNone(none["plan"])
        self.assertNotIn("observations",none)
        self.assertFalse(none["execution_allowed"])
        self.assertEqual(snapshot(self.plan,None)["directory"]["state"],"disabled")
        with self.assertRaises(Problem):
            web.Registry(None,self.obs)
        link=self.root/"link"
        link.symlink_to(self.obs)
        with self.assertRaises(OSError):
            web.Registry(self.path,link)


class Readiness(Files):
    def test_management_readiness_is_bounded_and_never_promotes_unknown(self):
        result = snapshot(self.plan, self.obs, now=self.end)
        report = result["readiness"]
        self.assertEqual(report["schema"], "tachy.console.readiness.v1")
        self.assertEqual(report["contract"], "tachy.cell-readiness/v1")
        self.assertEqual(report["mode"], "management")
        self.assertFalse(report["synthetic"])
        self.assertEqual(report["subject"]["kind"], "cell")
        self.assertIn(report["state"], {"pending", "ready"})
        self.assertFalse(report["execution_allowed"])
        self.assertFalse(report["external_reuse"])
        self.assertLessEqual(len(report["reasons"]), 16)
        self.assertEqual(set(report["counts"]), {"planned_members", "observed_members", "instances", "ranks", "requests"})
        self.assertEqual(report["scope"], "local-compute")
        self.assertEqual(report["domain"], "local-kv")
        self.assertEqual(report["generation"], 1)
        self.assertEqual(report["observed_at_ms"], self.end)
        self.assertEqual(report["expires_at_ms"], self.end + 60000)
        self.assertEqual(report["source_revision"], "unknown")
        self.assertEqual(report["source"]["kind"], "console")
        self.assertEqual(report["source"]["revision"], "unknown")
        self.assertEqual(report["source_state"], "unknown")
        self.assertEqual(report["counts"]["planned_members"], 6)
        self.assertEqual(report["counts"]["observed_members"], 0)
        # An empty observation directory cannot create a live member or request.
        self.assertNotIn("ready", report["reasons"])
        self.assertEqual(set(result["observations"]["files"]), {"missing"})


class Measurements(Files):
    def test_exact_window_and_expiry(self):
        self.record("live.unit-1.json",self.live)
        self.assertEqual(self.view()["counts"]["output_tps"],120)
        self.assertEqual(self.view(self.end+60000)["counts"]["tps_per_gpu"],15)
        for offset, code in ((60001,"stale"),(-1,"rejected")):
            obs=self.view(self.end+offset)
            self.assertIsNone(obs["counts"]["output_tps"])
            self.assertEqual(obs["engines"][0]["live"]["state"],code)
            self.assertNotIn("data",obs["engines"][0]["live"])
        self.assertEqual(throughput(1,16000,8),.008)
        self.assertEqual(throughput(1,2000,8),.063)

    def test_invalid_windows_are_opaque(self):
        for key,value in (("generation",True),("gpus",4),("source","prometheus_file"),("end_ms",self.end+1),
                          ("node","gpu-02"),("model","GLM-5.3"),("cluster","restricted"),
                          ("domain","other"),("engine","00"),("path","private-id"),("metrics",None),
                          ("instance","unit-2"),("start_ms",self.end-999),("schema","x")):
            result=inspect(dict(self.live,**{key:value}),"live",instance(),self.plan,self.end)
            self.assertEqual(result["state"],"rejected")
            self.assertNotIn("data",result)
            self.assertNotIn("private-id",json.dumps(result))
        bad=[("ttft_ms",[None,2,None]),("ttft_ms",[5,2,7]),("tpot_ms",[1,0]),
             ("output_tokens",1),("kv_usage",1.1),("running",True),("prefix_hits",101),
             ("prefix_queries",None),("external_queries",False),("tps_per_gpu",15.01),
             ("requests",-1),("output_tps",float("inf")),("failed",1.0)]
        for key,value in bad:
            data=dict(self.live,metrics=dict(self.live["metrics"],**{key:value}))
            self.assertEqual(inspect(data,"live",instance(),self.plan,self.end)["state"],"rejected",key)

    def test_error_and_recovery(self):
        name="live.unit-1.json"
        for record,state in [(self.live,"current"),(dict(self.live,error="restart",metrics=None,
                                                        start_ms=0,end_ms=0),"error"),(self.live,"current")]:
            self.record(name,record)
            self.assertEqual(self.view()["engines"][0]["live"]["state"],state)
        (self.obs/name).unlink()
        self.assertIsNone(self.view()["counts"]["output_tps"])

    def test_receive_one_owner_per_stream(self):
        from io import BytesIO
        from management_import import receive
        def line(doc):
            return json.dumps(doc).encode() + b"\n"
        stream=BytesIO(line(self.live)*2 + line(observation(self.end+5)) + line(dict(self.live,instance="other")))
        rows=receive(self.path,self.obs,"live","unit-1",stream)
        self.assertTrue(next(rows)["changed"])
        self.assertFalse(next(rows)["changed"])
        self.assertTrue(next(rows)["changed"])
        with self.assertRaises(Problem):
            next(rows)
        for bad in (b"",line(self.live)[:-1],b" "*4097+b"\n",line(dict(self.live,prompt="private")),
                    line(dict(observation(self.end+7),source="prometheus_file"))):
            with self.assertRaises(Problem):
                list(receive(self.path,self.obs,"live","unit-1",BytesIO(bad)))
        self.assertEqual([p.name for p in self.obs.iterdir()],["live.unit-1.json"])
        self.assertEqual(self.view(self.end+5)["engines"][0]["live"]["timestamp"],self.end+5)

    def test_receive_stops_at_inventory_change(self):
        from io import BytesIO
        from management_import import receive
        host=dict(schema="tachy.warp.host.v1",cluster=self.plan["cluster"],domain=self.plan["domain"],
                  generation=1,node="kvbox-02",role="kvbox",observed_at_ms=self.end,
                  gpu_error=None,gpus=None,ram={"total_bytes":1000,"available_bytes":10})
        records=[host,dict(host,observed_at_ms=self.end+1,generation=2)]
        stream=BytesIO(b"".join(json.dumps(h).encode()+b"\n" for h in records))
        rows=receive(self.path,self.obs,"host","kvbox-02",stream)
        self.assertEqual(next(rows)["file"],"host.kvbox-02.json")
        save(self.path,dict(self.plan,generation=2),replace=True)
        with self.assertRaises(Problem):
            next(rows)
        self.assertEqual(json.loads((self.obs/"host.kvbox-02.json").read_text()),host)

    def test_capacity_covers_all_sessions_including_zero_weight_members(self):
        plan=inventory()
        def read():
            return snapshot(validate(plan),None)["connector_budget"]
        plan["nodes"][0]["weight"]=0
        base=read()
        self.assertEqual(base["per_worker_gpu_bytes"],1_612_210_176)
        self.assertEqual(base["per_scheduler_host_bytes"],103_179_878_784)
        self.assertIsNone(base["assigned"])
        plan["instances"]=[instance(n) for n in range(1,5)]
        self.assertEqual(read()["assigned"],dict(workers=32,schedulers=4,sessions_per_member=36,
                          sessions=216,gpu_bytes=51_590_725_632,host_bytes=412_719_515_136))
        allocations=[i["allocations"][0] for i in plan["instances"]]
        plan["instances"]=[dict(instance(),tp=8,pp=4,allocations=allocations)]
        self.assertEqual(read()["assigned"]["sessions"],198)
        self.assertEqual(read()["assigned"]["host_bytes"],103_179_878_784)
        plan["nodes"].pop()
        self.assertIsNone(read())

    def test_live_failures_clear_immediately_and_cannot_replay(self):
        source=self.root/"input"
        def send(r):
            source.write_text(json.dumps(r))
            return ingest(self.path,self.obs,str(source))
        self.assertTrue(send(self.live)["changed"])
        failed=dict(self.live,start_ms=0,end_ms=0,metrics=None,error="unavailable",observed_at_ms=self.end+3)
        for stamp in (self.end,self.end-1,self.end+2000):
            with self.assertRaises(Problem):
                send(dict(failed,observed_at_ms=stamp))
        self.assertEqual(send(failed)["state"],"error")
        self.assertFalse(send(failed)["changed"])
        for stale in (self.live,dict(self.live,observed_at_ms=self.end+10),
                      dict(failed,observed_at_ms=self.end+8,source="prometheus_file")):
            with self.assertRaises(Problem):
                send(stale)
        view=self.view(self.end+3)
        self.assertIsNone(view["counts"]["output_tps"])
        self.assertEqual(view["engines"][0]["live"]["reason"],"unavailable")
        self.assertEqual(self.view(self.end+60004)["engines"][0]["live"]["state"],"stale")
        self.assertTrue(send(observation(self.end+4))["changed"])
        with self.assertRaises(Problem):
            send(failed)
        self.assertEqual(self.view(self.end+4)["counts"]["output_tps"],120)

    def test_queue_and_bench_fields_remain_source_specific(self):
        def state(d, kind):
            return inspect(d,kind,instance(),self.plan,self.end)["state"]
        live=deepcopy(self.live)
        live["metrics"]["queue_ms"]=[500,950,990]
        self.assertEqual(state(live,"live"),"current")
        self.assertEqual(state(dict(live,source="prometheus_file"),"offline"),"historical")
        live["metrics"]["queue_ms"]=[500,None,990]
        self.assertEqual(state(live,"live"),"rejected")
        client=dict(qualified_requests=2,input_tokens=200,request_rate="inf",max_concurrency=None)
        other=dict(self.live,source="bench_serve",metrics=dict(self.live["metrics"],client=client,
              requests=3,failed=1,running=None,waiting=None,kv_usage=None,prefix_queries=None,
              prefix_hits=None,external_queries=None,external_hits=None,ttft_ms=[10,None,30]))
        self.assertEqual(state(other,"bench"),"historical")
        self.assertEqual(state(dict(other,source="prometheus"),"live"),"rejected")
        for key,value in (("qualified_requests",4),("input_tokens",True),("max_concurrency",0),
                          ("request_rate",0),("request_rate","unknown"),("private","hidden")):
            bad=deepcopy(other)
            bad["metrics"]["client"][key]=value
            self.assertEqual(state(bad,"bench"),"rejected")
        client.update(qualified_requests=None, input_tokens=None,request_rate=1.2,max_concurrency=4)
        self.assertEqual(state(other,"baseline"),"historical")
        other["metrics"]["queue_ms"]=[500,950,990]
        self.assertEqual(state(other,"bench"),"rejected")

    def test_history_cannot_be_live(self):
        record=dict(self.live,source="bench_serve")
        record["metrics"].update(running=None,waiting=None,kv_usage=None,prefix_queries=None,
                                 prefix_hits=None,external_queries=None,external_hits=None,ttft_ms=[10,None,30])
        for key in ("baseline","bench","live"):
            self.record(key+".unit-1.json",record)
        obs=self.view(self.end+10**8)
        self.assertIsNone(obs["counts"]["output_tps"])
        for key in ("baseline","bench"):
            self.assertEqual(obs["engines"][0][key]["state"],"historical")

    def test_aggregation_is_all_or_none(self):
        self.plan["instances"].append(instance(2))
        self.record("live.unit-1.json",self.live)
        self.assertEqual(self.view()["counts"]["state"],"incomplete")
        self.record("live.unit-2.json",observation(self.end-1,2))
        self.assertEqual(self.view()["counts"]["state"],"unaligned")
        self.record("live.unit-2.json",observation(self.end,2))
        self.assertEqual(self.view()["counts"]["output_tps"],240)
        self.plan["instances"][1]["model"]="GLM-5.3"
        self.record("live.unit-2.json",dict(observation(self.end,2),model="GLM-5.3"))
        self.assertEqual(self.view()["counts"]["state"],"mixed_models")
        self.assertIsNone(self.view()["counts"]["output_tps"])

    def test_host_partial_and_model(self):
        r=dict(cluster="local-compute",domain="local-kv",generation=1,node="gpu-01",
               observed_at_ms=self.end,role="nodev",schema="tachy.warp.host.v1",
               ram=dict(total_bytes=16,available_bytes=8),gpu_error=None)
        g=dict(name="RTX 6000D Blackwell",total_mib=100,used_mib=12,utilization_pct=0,temperature_c=None)
        for count,seen,state in ((8,8,"current"),(7,7,"partial"),(9,0,"rejected")):
            r["gpus"]=[dict(g,index=i) for i in range(count)]
            self.record("host.gpu-01.json",r)
            self.assertEqual(self.view()["counts"]["visible_gpus"],seen)
            self.assertEqual(self.view()["hosts"][0]["host"]["state"],state)
        r["gpus"]=[dict(g,index=i,name="Unknown") for i in range(8)]
        self.record("host.gpu-01.json",r)
        self.assertEqual(self.view()["hosts"][0]["host"]["reason"],"model")

    def test_pool_and_domain(self):
        sample=dict(cluster="local-compute",domain="local-kv",generation=1,observed_at_ms=self.end)
        stats=dict(psw=141,io_failures=False,ndev=0,shards=1,pool_slots=20,pool_used=2,evictions=0,
                   gets=10,puts=4,hits=8,misses=2,pool_hit=2)
        data=dict(**sample,schema="tachy.warp.pool.v1",node="gpu-01",role="nodev",stats=stats)
        self.record("pool.gpu-01.json",data)
        self.assertEqual(self.view()["counts"]["pools"],1)
        for changed in (dict(ndev=1),dict(psw=137),dict(pool_used=21),dict(gets=2**32),dict(pool_slots=0,pool_used=0)):
            self.record("pool.gpu-01.json",dict(data,stats=dict(stats,**changed)))
            self.assertEqual(self.view()["counts"]["pools"],0)
        report=dict(members(self.plan),schema="tachy.connector.domain.v1",observed_at_ms=self.end,
                    ring="consistent",external_reuse=False)
        self.record("domain.json",report)
        self.assertEqual(self.view()["domain"]["state"],"current")
        report["members"].reverse()
        self.record("domain.json",report)
        self.assertEqual(self.view()["domain"]["reason"],"members")

    def test_connector_facts_do_not_grant_reuse(self):
        base=dict(cluster="local-compute",domain="local-kv",generation=1,observed_at_ms=self.end,
                  model="DeepSeek-V4.1-Flash",external_reuse=False)
        model=dict(base,schema="tachy.connector.model.v1",config_dtype="BF16",quantized=True,layers=40,
                   features=["compressed_kv","shared_kv"],weights_bytes=None)
        fields=dict(base,node="gpu-01",instance="unit-1",mode="local_only")
        candidate=dict(fields,schema="tachy.connector.candidate.v1",candidate_tokens=32,within_bound=True)
        preflight=dict(fields,schema="tachy.connector.preflight.v1",vllm="verified",sdk="linked")
        for key,doc,target in (("candidate",candidate,instance()),("connector",preflight,instance()),
                               ("model",model,self.plan["models"][0])):
            self.assertIn(inspect(doc,key,target,self.plan,self.end)["state"],("current","static"))
            for bad in (dict(doc,external_reuse=True),dict(doc,ip="host-secret"),dict(doc,generation=0)):
                self.assertEqual(inspect(bad,key,target,self.plan,self.end)["state"],"rejected")
        for bad in (dict(candidate,candidate_tokens=None),dict(candidate,candidate_tokens=2**24)):
            self.assertEqual(inspect(bad,"candidate",instance(),self.plan,self.end)["state"],"rejected")
        self.assertEqual(inspect(model,"model",target,self.plan,self.end+86400000)["state"],"static")

    def test_bounded_directory_and_files(self):
        name="live.unit-1.json"
        file=self.obs/name
        private=self.obs/"secret-not-a-label.json"
        private.write_text(json.dumps(self.live))
        file.symlink_to(private)
        self.assertEqual(self.view()["engines"][0]["live"]["reason"],"file")
        self.assertNotIn("secret",json.dumps(self.view()))
        file.unlink()
        os.mkfifo(file)
        self.assertEqual(self.view()["engines"][0]["live"]["state"],"rejected")
        file.unlink()
        file.write_bytes(b" " * 4097)
        self.assertEqual(self.view()["engines"][0]["live"]["state"],"rejected")
        with patch("management_observations.MAX_ENTRIES",1):
            self.assertEqual(self.view()["engines"][0]["live"]["state"],"over_limit")

    def test_import_monotone_and_private(self):
        source=self.root/"tmp"
        source.write_text(json.dumps(self.live))
        self.assertTrue(ingest(self.path,self.obs,str(source))["changed"])
        self.assertFalse(ingest(self.path,self.obs,str(source))["changed"])
        file=self.obs/"live.unit-1.json"
        self.assertEqual(stat.S_IMODE(file.stat().st_mode),0o600)
        for older in (observation(self.end-1),observation(self.end-90000),dict(self.live,domain="other"),
                      dict(self.live,prompt="secret"),dict(self.live,generation=2)):
            source.write_text(json.dumps(older))
            with self.assertRaises(Problem):
                ingest(self.path,self.obs,str(source))
            self.assertEqual(json.loads(file.read_text()),self.live)
        source.write_text(json.dumps(observation(self.end+1)))
        self.assertTrue(ingest(self.path,self.obs,str(source))["changed"])
        self.assertEqual(json.loads(file.read_text())["end_ms"],self.end+1)


class HTTP(Files):
    def setUp(self):
        super().setUp()
        handler=web.make_handler(self.path,self.obs)
        self.service=ThreadingHTTPServer(("127.0.0.1",0),handler)
        self.port=self.service.server_port
        thread=threading.Thread(target=self.service.serve_forever,kwargs={"poll_interval":.01})
        thread.start()
        self.addCleanup(self.service.server_close)
        self.addCleanup(thread.join)
        self.addCleanup(self.service.shutdown)
        mock=patch.object(web.Services,"current",return_value=[])
        mock.start()
        self.addCleanup(mock.stop)
        self.key=self.call("GET","/api/mode")[1]["X-Console-Session"]

    def call(self, method, path, body=None, headers=None):
        conn=HTTPConnection("127.0.0.1",self.port,timeout=3)
        try:
            conn.request(method,path,body,headers or {})
            r=conn.getresponse()
            return r.status,r.headers,r.read()
        finally:
            conn.close()

    def test_no_demo_routes(self):
        for path in ("/app.js","/styles.css","/token.js","/factory.js","/tenancy","/api/lab/snapshot",
                     "/api/overview","/api/generate","/api/preflight","/index.html?demo=1",
                     "/management/../app.js","/api/management/snapshot?demo=1","/api/mode?mode=demo"):
            self.assertEqual(self.call("GET",path)[0],404,path)
        for path in ("/api/lab/apply","/api/node/enrollment/register","/api/generate","/api/plan/validate"):
            self.assertEqual(self.call("POST",path,b"{}")[0],404)
        self.assertEqual(json.loads(self.call("GET","/api/mode")[2]),{"mode":"management"})
        self.assertEqual(json.loads(self.call("GET","/healthz")[2])["port"],self.port)
        self.assertEqual(len(self.key),16)

    def test_local_assets(self):
        for path in web.ASSETS:
            status,headers,raw=self.call("GET",path)
            self.assertEqual(status,200,path)
            self.assertIn("no-store",headers["Cache-Control"])
            self.assertIn("script-src 'self'",headers["Content-Security-Policy"])
            self.assertEqual(self.call("HEAD",path)[2],b"")
            for forbidden in ("T001","甲租户","本机演示投影","/api/lab","localStorage","/api/generate"):
                self.assertNotIn(forbidden,raw.decode())
        for headers in ({"Host":"other.invalid"},{"Origin":"null"},{"Sec-Fetch-Site":"cross-site"}):
            self.assertEqual(self.call("GET","/api/management/snapshot",headers=headers)[0],403)
        record=json.loads(self.call("GET","/api/management/snapshot")[2])
        self.assertEqual(record["plan"],self.plan)
        self.assertFalse(record["execution_allowed"])

    def test_manual_navigation_is_not_a_data_request(self):
        manual = {"Sec-Fetch-Site":"cross-site","Sec-Fetch-User":"?1",
                  "Sec-Fetch-Mode":"navigate","Sec-Fetch-Dest":"document"}
        self.assertEqual(self.call("GET","/",headers=manual)[0],200)
        self.assertEqual(self.call("GET","/api/management/snapshot",headers=manual)[0],403)
        self.assertEqual(self.call("GET","/",headers={**manual,"Sec-Fetch-Dest":"iframe"})[0],403)
        self.assertEqual(self.call("GET","/api/management/snapshot",
                                   headers={"X-Console-Session":"previous"})[0],409)

    def test_status_is_a_public_projection(self):
        def summary():
            status,_,body = self.call("GET", "/api/management/status")
            self.assertEqual(status,200)
            self.assertNotIn(b"gpu-01",body)
            self.assertNotIn(b"local-compute",body)
            return json.loads(body)
        observed = summary()
        self.assertEqual(observed["summary"],dict(generation=1,hosts=6,gpus=32,nodev=4,kvbox=2,
            visible_gpus=0, instances=1, observed_instances=0, aggregate="incomplete", output_tps=None))
        self.assertFalse(observed["execution_allowed"])
        self.record("live.unit-1.json",self.live)
        self.assertEqual(summary()["summary"]["output_tps"],120)
        self.path.unlink()
        self.assertIsNone(summary()["summary"])
        self.assertEqual(summary()["configuration"],"invalid")

    def test_preview_never_changes_files(self):
        path="/api/management/validate"
        before=self.path.read_bytes()
        headers={"Content-Type":"application/json","X-Console-Session":self.key}
        h={"Content-Type":"application/json"}
        data=json.dumps(dict(self.plan,generation=2)).encode()
        self.assertEqual(self.call("POST",path,data,h)[0],409)
        self.assertEqual(self.call("POST",path,data,{**headers,"X-Console-Session":"old"})[0],409)
        self.assertEqual(self.call("POST",path,data,{**headers,"Content-Type":"text/plain"})[0],400)
        self.assertEqual(self.call("POST",path,b" "*131073,headers)[0],400)
        for body in (b'{"private_host":"must_not_echo"}',b'{"a":1,"a":2}', b"null", b" "):
            status,_,reply=self.call("POST",path,body,headers)
            self.assertEqual(status,422)
            self.assertNotIn(b"must_not_echo",reply)
        status,_,reply=self.call("POST",path,data,headers)
        self.assertEqual(status,200)
        result=json.loads(reply)
        self.assertFalse(result["applied"])
        self.assertFalse(result["execution_allowed"])
        self.assertEqual(result["inventory"],members(json.loads(data)))
        self.assertEqual(before,self.path.read_bytes())
        self.assertEqual(list(self.obs.iterdir()),[])

    def test_preflight_is_manual_and_projected(self):
        path="/api/management/preflight"
        with patch.object(web, "_probe",return_value={"state":"responding"}), \
                patch.object(web.http.client, "HTTPConnection") as connect:
            response=connect.return_value.getresponse.return_value
            response.status=200
            self.assertEqual(self.call("GET",path)[0],409)
            connect.assert_not_called()
            for mode in ("demo","management"):
                response.read.return_value=json.dumps(dict(mode=mode,ok=True,gate="joint-control-plane-preflight",
                    production_gates=dict(permissions="blocked",completion="private",extra="private"),
                    services=dict(untouched="private"))).encode()
                status,_,reply=self.call("GET",path,headers={"X-Console-Session":self.key})
                self.assertEqual(status,200)
                self.assertNotIn(b"private",reply)
                result=json.loads(reply)
                self.assertFalse(result["execution_allowed"])
                if mode=="management":
                    self.assertEqual(result["gates"]["permissions"],"blocked")
                    self.assertEqual(result["gates"]["completion"],"unknown")
                else:
                    self.assertEqual(result["state"],"unavailable")

    def test_probe_has_only_local_metadata(self):
        with patch.object(web.http.client,"HTTPConnection") as connect:
            response=connect.return_value.getresponse.return_value
            response.status=200
            for mode,status in (("demo","wrong_mode"),("management","responding")):
                response.read.return_value=json.dumps(dict(mode=mode,control_only=True,port=7311,
                                                          service="tachy-console",ok=True,secret="private")).encode()
                result=web._probe(web.HEALTH[0])
                self.assertEqual(result,dict(service="tachy-console",port=7311,state=status))
            connect.assert_called_with("127.0.0.1",7311,timeout=.5)


if __name__=="__main__":
    unittest.main()
