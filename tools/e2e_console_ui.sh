#!/usr/bin/env bash
set -euo pipefail

BASE="${TACHY_UI_BASE:-http://127.0.0.1:7316}"
curl --fail --silent "$BASE/" | grep -q '集群概览'
curl --fail --silent "$BASE/" | grep -q '监控中心'
curl --fail --silent "$BASE/" | grep -q '模型仓库'
curl --fail --silent "$BASE/" | grep -q 'Data Layer'
curl --fail --silent "$BASE/" | grep -q 'AI 助手'
curl --fail --silent "$BASE/" | grep -q '数据层控制台'
curl --fail --silent "$BASE/" | grep -q '从受控仓库拉取模型'

for endpoint in overview monitor resources catalog model-sources factories runs data-layer audit; do
  curl --fail --silent "$BASE/api/$endpoint" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value.get("ok") is True'
done

curl --fail --silent -X POST "$BASE/api/model-pulls/preview" -H 'Content-Type: application/json' --data '{"source_id":"huggingface","repo_id":"Qwen/Qwen2.5-0.5B-Instruct","revision":"main","target_nodes":["m6-local"]}' | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["mode"] == "stage-preview"; assert value["execution"] == "no-download"'
if curl --silent --show-error -o /dev/null -w '%{http_code}' -X POST "$BASE/api/model-pulls/preview" -H 'Content-Type: application/json' --data '{"source_id":"huggingface","repo_id":"https://evil.example/model","revision":"main","target_nodes":["m6-local"]}' | grep -q '^200$'; then
  echo 'FAIL arbitrary model URL accepted' >&2
  exit 1
fi

curl --fail --silent -X POST "$BASE/api/node/enrollment/preview" -H 'Content-Type: application/json' --data '{"cluster_id":"local-dev","node_id":"spark","bootstrap_token":"tachy-bootstrap-demo-token-001","nonce":"0123456789abcdef","capabilities":{"cuda":"nvcc"}}' | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["accepted"] is True; assert value["issued"] is False'
if curl --silent --show-error -o /dev/null -w '%{http_code}' -X POST "$BASE/api/node/enrollment/preview" -H 'Content-Type: application/json' --data '{"cluster_id":"local-dev","node_id":"spark","bootstrap_token":"bad","nonce":"0123456789abcdef","capabilities":{}}' | grep -q '^200$'; then
  echo 'FAIL invalid enrollment token accepted' >&2
  exit 1
fi

DRAFT='{"draft_id":"ui-preview-001","tenant_id":"tenant-a","author":"human:operator","instruction_refs":["doc:deployment-runbook:v1"],"data_spec_refs":["spec:token-input:v1"],"model_artifact_ref":"catalog:model-small:v3","target_nodes":["m6-local"],"requested_profile":"profile:small-model:bf16","policy_revision":"policy-17","idempotency_key":"idem:ui-preview-001","expires_at_ms":4102444800000}'
curl --fail --silent -X POST "$BASE/api/placement/preview" -H 'Content-Type: application/json' --data "{\"draft\":$DRAFT}" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["decision"] == "candidate"; assert value["resource"]["reservation"] is False'

SPARK_DRAFT="${DRAFT/m6-local/spark}"
curl --fail --silent -X POST "$BASE/api/placement/preview" -H 'Content-Type: application/json' --data "{\"draft\":$SPARK_DRAFT}" | python3 -c 'import json,sys; value=json.load(sys.stdin); assert value["decision"] == "blocked"; assert value["resource"]["reservation"] is False'

printf '%s\n' 'PASS Tachy Console commercial UI read model and placement gates'
