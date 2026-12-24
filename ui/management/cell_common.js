// Read-only Cell views. Labels translate component decisions, never recompute them.
import {badge, esc, jump, num, section, time} from './format.js';

const reasons = {
  unknown:'来源未知', stale:'来源过期', not_registered:'未登记',
  member_unavailable:'成员不可用或未采集', count_missing:'缺少服务端数量',
  count_incompatible:'成员计数不相容', generation_mismatch:'代次不一致',
  layout_mismatch:'布局指纹不匹配', state_incomplete:'必要状态未齐',
  budget_exceeded:'资源预算超限', waiting_release:'等待资源释放',
  consumption_unobserved:'未观测真实消费', execution_not_authorized:'未获执行授权',
  local_fallback_only:'仅允许本地回退',
  agent_missing:'缺少节点心跳', agent_expired:'节点心跳过期', process_binding:'进程与清单不符',
  process_missing:'缺少进程登记', process_changed:'进程或环境换代', engine_down:'引擎未运行',
  member_busy:'成员繁忙', member_offline:'成员离线', member_unknown:'成员状态未知',
  ring_order:'成员顺序或权重不符', duplicate_owner:'成员身份重复', ring_epoch:'成员环版本不符',
  nodev_missing:'未登记 nodev', nodev_changed:'nodev 换代', nodev_down:'nodev 未运行', role_mismatch:'成员角色不符',
  session_unbound:'未见对应连接', shard_unknown:'服务端计数未知', shard_short:'两端会话计数不符',
  owner_changed:'成员身份或启动代次变化', shard_missing:'端口或分片缺失', ring_unverified:'成员环未核验',
  link_missing:'未见会话', link_stale:'会话过期', link_unknown:'会话未知', link_failed:'连接失败',
  handshake:'握手中', queued:'排队中', sessions_incomplete:'会话待核对', peer_stale:'进程采样过期',
  group_missing:'缺少必要状态', target_expired:'登记已过期', unregistered:'未注册', extent_unknown:'目标容量待核对',
  reservation_overlap:'并发预留超出容量',
  topology_missing:'缺少节点拓扑实测', topology_changed:'拓扑与登记代次不符', topology_conflict:'主机资源或亲和待核实',
  numa_unknown:'NUMA 观测不全', numa_ordinary:'普通内存额度超限', numa_huge:'巨页额度超限',
  cpu_offline:'CPU 离线或归属不符', affinity_unknown:'亲和或状态未知', affinity_mismatch:'NUMA 归属不符',
  port_inactive:'端口未激活',
  physical_unknown:'物理容量待核实', physical_exceeded:'额度超过实测容量',
  budget_pending:'共处预算未通过核对', budget_missing:'待录入预算', budget_epoch:'缺少同代心跳',
  budget_invalid:'预算输入不符', over_budget:'存在超限', fits:'预算内', memory:'普通内存',
  huge_pages:'巨页', locked:'锁页额度', device:'显存', sessions:'客户端连接数', topology:'拓扑不符',
  cpu:'CPU 核冲突', device_set:'卡位不符', missing_pool:'缺少 nodev 池', port_affinity:'端口亲和不符',
  pool_mismatch:'池大小不符', overflow:'数值越界', participant_missing:'缺少参与节点',
  participant_stale:'参与节点采样过期', participant_inactive:'参与节点未激活', participant_count:'参与节点数量不符',
  not_committed:'部署未提交', deployment_expired:'部署已过期', grant_missing:'缺少有效许可',
  deployment_missing:'待采集整组决定', deployment_mismatch:'部署或布局换代', runtime_missing:'待采集运行状态',
  requirements_missing:'缺少有效的批准布局', requirements_invalid:'批准布局与模型要求不符',
  requirements_deployment:'批准布局与部署决定不符', requirements_mismatch:'实际装载与批准布局不符',
  model_unknown:'无此模型的状态清单', model_layout:'模型布局或精度不符', mapping_unconfirmed:'卡位映射未确认',
  kernel_unknown:'算子待验证', numerics_unknown:'数值待验证', alias_unconfirmed:'共享关系待验证',
  rank_count:'rank 数量不符', rank_binding:'rank 位置不符', rank_missing:'缺少 rank',
  rank_incomplete:'目标未齐', group_count:'组数不符', target_missing:'登记不完整', device_unknown:'卡位未核实',
  not_loaded:'权重未确认加载', cold_only:'仅本地计算', diagnostic_only:'仅诊断', connector_missing:'缺少接入检查',
  unsupported:'当前适配不支持', identity:'缺少有效版本标识', tp_heads:'TP 与头数不兼容',
  stage_mismatch:'流水线边界不符', expert_layout:'专家布局不符', data_parallel:'DP 布局未支持',
  page_size:'页长不符', index_topk:'稀疏索引参数不符', backend_bf16_only:'后端仅支持 BF16 计算',
  backend_kv:'后端 KV 类型不符', precision_mismatch:'目标精度不兼容', approximate_replay:'近似重放',
  multimodal:'多模态未核对', mtp:'MTP 需单独验证', local_unverified:'本地计算条件未确认',
  scope_unknown:'运营窗口未匹配', usage_missing:'缺少框架回调', usage_order:'读取与消费顺序不符',
  forward_invalid:'实际前向区间与计数冲突',
  lookup_window:'前缀与读取时序不符', lookup_invalid:'前缀组记录不完整或冲突',
  lookup_unknown:'缺少完整的前缀查询证据', lookup_conflict:'使用量超出已证前缀或计数不符',
  callback_stale:'回调已过期或换代', usage_invalid:'消费计数不符', target_unverified:'目标证据不完整',
  handoff_missing:'缺少必要 P/D 交接', receipt_invalid:'接收或释放记录冲突', receipt_missing:'缺少接收证据',
  delivery_mismatch:'交付与任务记录不符', source_changed:'来源实例换代或不兼容', attempt_stale:'尝试已过期',
  missing:'缺少绑定', rebound:'目标换代', cancelled:'已取消', expired:'已过期', partial:'未收齐',
  in_flight:'传输未终止', not_visible:'设备不可见', no_reader:'尚未读取',
  inactive:'实例未就绪', authorization:'未获许可', no_slot:'无可用槽', missing_handoff:'缺少交接',
  no_local_estimate:'缺少重算估计', component:'组件未通过核对', limit:'超出读取上限'
};

export const why = key => reasons[key] || '待核对';
export const group = id => ({
  kda_recurrent:'KDA 递归', kda_convolution:'KDA 卷积', mla:'MLA', rope:'RoPE',
  sparse_index:'稀疏索引', scales:'量化尺度', ced_boundary:'CED 边界',
  csa2_kv:'CSA2 KV', swa:'滑动窗口', engram_history:'Engram 历史',
})[id] || '未知组';

export const present = s => s.cell?.state==='available';
export const detail = (key,caption,body,open=false) =>
  `<details class="ce-detail" data-fold="${esc(key)}"${open?' open':''}>
    <summary>${caption}</summary><div>${body}</div></details>`;
export const facts = list => `<div class="ce-facts">${list.map(([k,v]) =>
  `<div><small>${esc(k)}</small><b>${v}</b></div>`).join('')}</div>`;
export const short = t => Number.isFinite(t)
  ? `<time class="ce-time" title="${time(t)}">${time(t,true)}.${String(t%1000).padStart(3,'0')}</time>` : '—';
export const count = (n,max) => Number.isFinite(n) ? num(n)+' / '+num(max) : '—';
export const chip = (reason,ok) => reason?badge(why(reason),/missing|unknown|unverified/.test(reason)?'':'warn'):badge(ok,'ok');
export const note = body => `<div class="ce-note">${body}</div>`;
export const unavailable = s => s.cell?section('计算 Cell · 联合核对',note(s.cell.state==='over_limit'?
  '本地核对支持每实例至多 32 卡，清单合计至多 128 卡、32 个实例。请分开查看。':
  '本地计算核对程序暂不可用。主机与原始观测仍可单独查看。'),jump('接入说明','sources/cell')):'';
export const box = (title,body,links='',help='') => section(title,body,links,help,'ce-panel');
export const chips = tags => `<div class="ce-tags">${tags.join('')}</div>`;
export function rowFor(s,id) {
  return s.cell?.instances?.find(row=>row.instance===id);
}
