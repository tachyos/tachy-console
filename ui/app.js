const draft = document.querySelector('#draft');
const message = document.querySelector('#validation');
const fields = { nodes: document.querySelector('#nodes'), policy: document.querySelector('#policy'), author: document.querySelector('#author') };
function validate() {
  try {
    const value = JSON.parse(draft.value);
    const required = ['draft_id','tenant_id','author','instruction_refs','data_spec_refs','model_artifact_ref','target_nodes','requested_profile','policy_revision','idempotency_key','expires_at_ms'];
    const allowed = new Set(required);
    const missing = required.filter((key) => !(key in value));
    if (missing.length) throw new Error(`缺少字段 ${missing.join(', ')}`);
    const unknown = Object.keys(value).filter((key) => !allowed.has(key));
    if (unknown.length) throw new Error(`未知字段 ${unknown.join(', ')}`);
    if (!value.instruction_refs.length || !value.data_spec_refs.length || !value.target_nodes.length) throw new Error('说明、数据规范和目标节点不能为空');
    if (!Number.isInteger(value.expires_at_ms) || value.expires_at_ms <= Date.now()) throw new Error('expires_at_ms 必须晚于当前时间');
    message.textContent = '校验通过，等待人工审批'; message.className = 'message ok';
    fields.nodes.textContent = value.target_nodes.join(' · '); fields.policy.textContent = value.policy_revision; fields.author.textContent = value.author;
  } catch (error) { message.textContent = error.message; message.className = 'message bad'; }
}
document.querySelector('#validate').addEventListener('click', validate);
document.querySelector('#format').addEventListener('click', () => { try { draft.value = JSON.stringify(JSON.parse(draft.value), null, 2); } catch (_) { validate(); } });
document.querySelector('#generate').addEventListener('click', async () => {
  const status = document.querySelector('#model-status');
  const response = document.querySelector('#response');
  try {
    const value = JSON.parse(draft.value);
    status.textContent = '正在调用本机 qwen2.5:0.5b'; status.className = 'message';
    const result = await fetch('/api/generate', { method: 'POST', headers: {'Content-Type': 'application/json'}, body: JSON.stringify({draft: value, prompt: document.querySelector('#prompt').value}) });
    const body = await result.json();
    if (!result.ok || !body.ok) throw new Error(body.error || '模型请求失败');
    response.textContent = `${body.response}\n\n审计摘要\n${JSON.stringify(body.audit, null, 2)}`;
    status.textContent = '已完成，本机模型输出已生成审计摘要'; status.className = 'message ok';
  } catch (error) { response.textContent = error.message; status.textContent = '模型请求失败'; status.className = 'message bad'; }
});
validate();
