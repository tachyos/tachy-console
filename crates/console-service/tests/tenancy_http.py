#!/usr/bin/env python3
"""Exercise built preview binaries on a private loopback port, without services or GPUs.

cargo build --locked --offline -p tachy-console-service -p tachyctl
python3 crates/console-service/tests/tenancy_http.py [--browser]
"""
import argparse
import http.client
import json
import os
from pathlib import Path
import subprocess
import tempfile
import time

ROOT = Path(__file__).resolve().parents[3]
BIN = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "debug"
SERVICE = BIN / "tachy-console-service"
CTL = BIN / "tachyctl"
SAMPLE = ROOT / "examples" / "plan-draft.json"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port", default=17621, type=int)
    parser.add_argument("--browser", action="store_true")
    args = parser.parse_args()
    port = args.port
    if not 1025 <= port <= 65535 or "4" in str(port) or port in (*range(7311,7317),8520,8521,8522):
        raise SystemExit("choose a dedicated loopback test port")
    host = f"127.0.0.1:{port}"
    url = f"http://{host}"
    env = dict(os.environ, TACHY_CONSOLE_BIND="127.0.0.1", TACHY_CONSOLE_PORT=str(port))
    key_env = "TACHY_CONSOLE_SYNTHETIC_SESSION_FILE"
    env.pop(key_env, None)

    def call(endpoint, status=200, body=None, token=None, extra=()):
        conn = http.client.HTTPConnection(host, timeout=8)
        try:
            path = "/v1/scoped/" + endpoint if not endpoint.startswith("/") else endpoint
            data = json.dumps(body) if isinstance(body,dict) else body
            conn.putrequest("GET" if data is None else "POST",path)
            if data is not None:
                conn.putheader("Content-Type","application/json")
                conn.putheader("Content-Length",str(len(data.encode())))
            if token:
                conn.putheader("Authorization","Bearer " + token)
            for k,v in extra:
                conn.putheader(k,v)
            conn.endheaders(None if data is None else data.encode())
            result = conn.getresponse()
            assert result.status == status,(endpoint,result.status,status)
            assert "no-store" in result.getheader("Cache-Control","")
            raw = result.read().decode()
            assert not token or token not in raw
            if status >= 400:
                assert all(key not in raw for key in ("tenant-a","tenant-b","plan_id","scope_digest","authorization_digest","project_id","resource_usage","quality_revision","qualified_tasks","rows"))
            return json.loads(raw) if result.getheader("Content-Type").startswith("application/json") else raw
        finally:
            conn.close()

    def ready(process):
        for _ in range(100):
            assert process.poll() is None, "local preview failed to start"
            try:
                assert call("/healthz")["port"] == port
                return
            except ConnectionRefusedError:
                time.sleep(0.03)
        raise AssertionError("preview service did not become ready")

    with tempfile.TemporaryDirectory(prefix="ct0-console-") as tmp:
        path=Path(tmp)/"preview-session.json"
        def cli(*args, success=True):
            output=subprocess.run([CTL,"--json","--session-file",path,*args],capture_output=True,text=True,timeout=10)
            assert (output.returncode==0)==success, "unexpected CLI status"
            assert token not in output.stdout+output.stderr
            return json.loads(output.stdout) if success else output.stderr

        db = Path(tmp) / "demo.db"
        demo = [SERVICE, "--demo-db", db]
        for flags in (["--demo-db"], ["--demo-db",db], ["--demo"], ["--demo-db",db,"--demo-db",db]):
            assert subprocess.run([SERVICE,*flags],env=env,capture_output=True,timeout=5).returncode
        assert not db.exists()
        db.write_bytes(b"foreign")
        assert subprocess.run(demo,env=env,capture_output=True,timeout=5).returncode
        assert db.read_bytes()==b"foreign"
        db.unlink()
        subprocess.run(["python3","-IB",ROOT/"tools/demo_database.py","--demo-db",db],check=True)
        env[key_env]=str(path)  # A stale variable must not turn on fixtures.
        with subprocess.Popen([SERVICE],env=env) as process:
            try:
                ready(process)
                call("session",403)
                call("quality",403,{"generation":0})
                call("/tenancy",404)
                old=call("/v1/plan/preview",body=json.loads(SAMPLE.read_text()))
                assert not old["execution_allowed"] and not old["resource_lease"]
                for endpoint in ("cluster","nodes","providers","routing/decisions","completions","audit-events"):
                    assert call("/v1/"+endpoint,503)=={"ok":False,"mode":"management","error":"read_model_unavailable"}
                assert call("/healthz")["mode"]=="management"
            finally:
                process.terminate()
        assert not path.exists()
        env[key_env]=str(path)
        for invalid in ({key_env:"relative-file"}, {"TACHY_CONSOLE_BIND":"0.0.0.0"},
                        *({"TACHY_CONSOLE_PORT":raw} for raw in ("",f"0{port}",f"+{port}","７３１１",b"\xff"))):
            assert subprocess.run(demo,env=env|invalid,capture_output=True,timeout=3).returncode
            assert not path.exists()
        with subprocess.Popen(demo,env=env) as process:
            try:
                ready(process)
                assert call("/healthz")["mode"]=="demo"
                for endpoint in ("cluster","nodes","providers","routing/decisions","completions","audit-events"):
                    assert call("/v1/"+endpoint)["meta"]["authority"]=="reference-only"
                assert path.stat().st_mode & 0o777 == 0o600
                token=json.loads(path.read_text())["session_token"]
                call("session",403)
                call("session",403,token="0"*64)
                call("session",403,token=token,extra=[("Origin","http://invalid.example")])
                call("session",400,token=token,extra=[("X-Tenant-Id","tenant-a")])
                call("session",400,token=token,extra=[("authorization","Bearer other")])
                call("/v1/cluster",403,token=token)
                call("approve",403,{"approved":True,"subject":"human:reviewer-east"},token)
                call("session",400,token=token,extra=[("X-Role","reviewer")])
                assert "租户与项目" in call("/tenancy")
                call("quality",403,{"generation":0},token)
                call("quality",403,{"generation":0})
                scopes=cli("tenant","list")["scopes"]
                assert len(scopes)==3
                choice=scopes[0]["scope_digest"]
                selection={"scope_digest":choice,"generation":0}
                for raw in (json.dumps([0,choice]),{"generation":0},selection|{"verified":True},'{"generation":0,"generation":0,"scope_digest":"'+choice+'"}',""):
                    call("select",400,raw,token)
                call("select",403,selection|{"scope_digest":""},token)
                assert cli("tenant","list")["generation"]==0
                assert cli("--generation","0","tenant","select",choice)["generation"]==1
                for forged in [
                    '{"generation":1,"generation":1}', '[1]', {},
                    {"generation":1,"verdict":"qualified"},
                    {"generation":1,"quality_revision":8},
                    {"generation":1,"tenant_id":"tenant-b"},
                    {"generation":1,"resource_usage":{"gpu_millis":0}},
                    {"generation":1,"now_ms":0},
                ]:
                    call("quality",400,forged,token)
                first_quality=cli("--generation","1","quality","list")
                assert first_quality["execution_allowed"] is False
                assert first_quality["source"]=="loom-quality-ledger-synthetic"
                assert [q["status"] for q in first_quality["rows"]]==["qualified","pending"]
                assert [q["qualified_output_units"] for q in first_quality["rows"]]==[24,0]
                assert all(q["scope"]==scopes[0]["scope"] for q in first_quality["rows"])
                assert all(key not in json.dumps(first_quality) for key in ("intent_digest","history_digest","output_digest","run_id","subject_digest"))
                check=call("quality",200,{"generation":1},token)
                assert [q["resource_usage"] for q in first_quality["rows"]]==[q["resource_usage"] for q in check["rows"]]
                cli("--generation","1","--body-file",SAMPLE,"quality","list",success=False)
                cli("--generation","1","--limit","1","quality","list",success=False)
                first=cli("--generation","1","--limit","1","provider","list")["page"]
                assert first["total"]==2 and len(first["rows"])==1 and first["next_cursor"]
                query={"generation":1,"query":"providers","limit":1}
                call("query",400,query|{"tenant_id":"tenant-b"},token)
                call("query",400,query|{"query":"export"},token)
                call("query",403,query|{"cursor":""},token)
                request={"generation":1,"draft":json.loads(SAMPLE.read_text())}
                unknown=request|{"draft":request["draft"]|{"actor":"human:operator"}}
                call("plan/preview",400,unknown,token)
                call("plan/preview",400,request|{"draft":list(request["draft"].values())},token)
                repeated=json.dumps(request).replace('"tenant_id":','"tenant_id":"tenant-b","tenant_id":')
                call("plan/preview",400,repeated,token)
                plan=cli("--generation","1","--body-file",SAMPLE,"plan","preview")
                assert plan["execution_allowed"] is False and plan["resource_lease"] is False
                assert plan==call("plan/preview",200,request,token)
                changed=request|{"draft":request["draft"]|{"target_nodes":["m6-local"]}}
                call("plan/preview",409,changed,token)
                assert call("plan/preview",200,request,token)==plan
                call("select",200,{"scope_digest":scopes[1]["scope_digest"],"generation":1},token)
                call("quality",403,{"generation":1},token)
                cli("--generation","1","quality","list",success=False)
                second=cli("--generation","2","quality","list")["rows"]
                assert [q["status"] for q in second]==["withdrawn","qualified"]
                assert second[0]["resource_usage"]["gpu_millis"]>0 and second[0]["qualified_output_units"]==0
                assert second[1]["qualified_tasks"]==1
                assert all(q["scope"]==scopes[1]["scope"] for q in second)
                call("query",403,query,token)
                call("query",403,query|{"generation":2,"cursor":first["next_cursor"]},token)
                call("plan/preview",403,request,token)
                for kind in ("cluster","node","provider","route","completion","audit"):
                    page=cli("--generation","2",kind,"list")["page"]
                    assert all(row["scope"]==scopes[1]["scope"] for row in page["rows"])
                    assert "campus" not in json.dumps(page)
                cli("--url","http://localhost:17622","tenant","list",success=False)
                cli("--generation","2","--generation","1","provider","list",success=False)
                cli("--generation","2","--limit","","provider","list",success=False)
                cli("--generation","1","provider","list",success=False)
                if args.browser:
                    subprocess.run(["node",Path(__file__).with_name("tenancy_browser.cjs"),url,path],check=True,timeout=75)
            finally:
                process.terminate()
        before=path.read_bytes()
        assert subprocess.run(demo,env=env,capture_output=True,timeout=3).returncode
        assert path.read_bytes()==before
    print("PASS localhost synthetic session, scope isolation, generation, CLI, legacy compatibility")


if __name__=="__main__":
    main()
