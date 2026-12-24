#!/usr/bin/env bash
set -euo pipefail

BASE="${TACHY_UI_BASE:-http://127.0.0.1:7316}"
request() {
  curl --noproxy '*' --max-time 5 "$@"
}
mode="$(request --fail --silent "$BASE/api/mode" | python3 -c 'import json,sys; print(json.load(sys.stdin)["mode"])')"
page="$(request --fail --silent "$BASE/")"
if [[ "$mode" == management ]]; then
  [[ "$page" == *'管理模式'* && "$page" == *'/management/app.js'* && "$page" != *'演示模式'* ]]
  request --fail --silent "$BASE/api/management/snapshot" |
    python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["schema"]=="tachy.console.management.v1" and v["mode"]=="management" and v["execution_allowed"] is False'
  request --fail --silent "$BASE/api/management/status" |
    python3 -c 'import json,sys; v=json.load(sys.stdin); assert v["schema"]=="tachy.console.status.v1" and v["mode"]=="management" and v["execution_allowed"] is False'
  for path in /app.js /api/generate /api/overview '/api/lab/snapshot?scope=platform'; do
    [[ "$(request --silent -o /dev/null -w '%{http_code}' "$BASE$path")" == 404 ]]
  done
  echo 'PASS Console management Web, status and demo exclusion'
  exit 0
fi
[[ "$mode" == demo && "$page" == *'演示模式'* ]]
[[ "$(request --silent -o /dev/null -w '%{http_code}' "$BASE/api/management/snapshot")" == 404 ]]
for label in 集群概览 监控中心 模型仓库 'Data Layer' 'AI 助手' 数据层控制台 从受控仓库拉取模型; do
  [[ "$page" == *"$label"* ]]
done

for endpoint in overview monitor resources catalog model-sources factories runs data-layer audit; do
  request --fail --silent "$BASE/api/$endpoint" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value.get("ok") is True'
done

request --fail --silent -X POST "$BASE/api/model-pulls/preview" -H 'Content-Type: application/json' --data '{"source_id":"huggingface","repo_id":"Qwen/Qwen2.5-0.5B-Instruct","revision":"main","target_nodes":["m6-local"]}' | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["mode"] == "stage-preview"; assert value["execution"] == "no-download"'
if request --silent --show-error -o /dev/null -w '%{http_code}' -X POST "$BASE/api/model-pulls/preview" -H 'Content-Type: application/json' --data '{"source_id":"huggingface","repo_id":"https://evil.example/model","revision":"main","target_nodes":["m6-local"]}' | grep -q '^200$'; then
  echo 'FAIL arbitrary model URL accepted' >&2
  exit 1
fi

request --fail --silent -X POST "$BASE/api/node/enrollment/preview" -H 'Content-Type: application/json' --data '{"cluster_id":"local-dev","node_id":"spark","bootstrap_token":"tachy-bootstrap-demo-token-001","nonce":"0123456789abcdef","capabilities":{"cuda":"nvcc"}}' | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["accepted"] is True; assert value["issued"] is False'
if request --silent --show-error -o /dev/null -w '%{http_code}' -X POST "$BASE/api/node/enrollment/preview" -H 'Content-Type: application/json' --data '{"cluster_id":"local-dev","node_id":"spark","bootstrap_token":"bad","nonce":"0123456789abcdef","capabilities":{}}' | grep -q '^200$'; then
  echo 'FAIL invalid enrollment token accepted' >&2
  exit 1
fi

DRAFT='{"draft_id":"ui-preview-001","tenant_id":"tenant-a","author":"human:operator","instruction_refs":["doc:deployment-runbook:v1"],"data_spec_refs":["spec:token-input:v1"],"model_artifact_ref":"catalog:model-small:v3","target_nodes":["m6-local"],"requested_profile":"profile:small-model:bf16","policy_revision":"policy-17","idempotency_key":"idem:ui-preview-001","expires_at_ms":4102444800000}'
request --fail --silent -X POST "$BASE/api/placement/preview" -H 'Content-Type: application/json' --data "{\"draft\":$DRAFT}" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert (value["decision"] == "candidate" or (value["decision"] == "blocked" and value["evidence"] == ["model:unverified"])); assert value["resource"]["reservation"] is False'

SPARK_DRAFT="${DRAFT/m6-local/spark}"
request --fail --silent -X POST "$BASE/api/placement/preview" -H 'Content-Type: application/json' --data "{\"draft\":$SPARK_DRAFT}" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["decision"] == "blocked"; assert value["resource"]["reservation"] is False'

printf '%s\n' 'PASS Tachy Console commercial UI read model and placement gates'
