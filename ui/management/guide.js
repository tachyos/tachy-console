import {esc, num, time, label, badge, jump, heading, section, table} from './format.js';
import {cli, command} from './setup.js';

const link = (title,page) => jump(title,page,'btn');
const sub = (title,body,buttons='') => `<div class="help-block"><h3>${esc(title)}</h3><p>${body}</p>
  ${buttons?`<div class="actions">${buttons}</div>`:''}</div>`;
let interval=5, density='normal';
let report, check=0;

export function clearGuide() {
  check++;
  report=null;
}

export function initGuide(schedule, read) {
  const page=document.querySelector('#page');
  page.addEventListener('change',event=>{
    if (event.target.id==='density') {
      density=event.target.value==='compact'?'compact':'normal';
      document.body.dataset.density=density;
    }
    if (event.target.id==='interval') {
      const value=Number(event.target.value);
      if ([5,10,15,30].includes(value)) {
        interval=value;
        schedule(value);
      }
    }
  });
  page.addEventListener('click',async event=>{
    const btn=event.target.closest('#inspect-api');
    if(!btn) return;
    const serial=++check;
    btn.disabled=true;
    try {
      const res=await read('/api/management/preflight');
      if (serial!==check) return;
      report=res;
    } catch {
      if (serial!==check) return;
      report={state:'unavailable'};
    } finally {
      btn.disabled=false;
    }
    const out=document.querySelector('#gate-details');
    if(out) out.innerHTML=gateReport();
  });
}

function gateReport() {
  if(!report) return '<div class="empty">核对身份、资源隔离、幂等、完成回执和回退条件。检查只读取本机控制接口。</div>';
  if(report.state!=='observed') return '<div class="empty">控制 API 未响应、模式不匹配或返回了无法识别的结果。请检查 7311。</div>';
  const gates={data_safety:'数据安全',identity_and_mtls:'身份与双向 TLS',permissions:'授权',tenant_isolation:'租户隔离',
    calculation_correctness:'计算正确性',versions:'组件版本',ports:'端口',epochs:'环境代次',fencing:'旧实例隔离',
    idempotency_store:'操作幂等',completion:'完成回执',rollback:'回退机制'};
  return `<p class="check-time">上次检查 · ${time(report.checked_ms)}，此页不授予执行权限。</p>`+
    table(['核对项','接口报告'],Object.entries(gates).map(([k,name])=>[
      name,report.gates[k]==='blocked'?badge('未通过','warn'):report.gates[k]==='passed'?badge('已通过','ok'):badge('未知')]));
}

export function session(s) {
  const api=s.services.find(r=>r.port===7311);
  return heading('独立会话与权限','检查当前管理会话能看到的范围，以及尚未满足的执行条件。',link('接入检查','sources'))+
    section('当前会话',table(['对象','可用范围','边界'],[
      ['管理页面',badge('本机回环','info'),'使用本机操作员提供的脱敏文件'],
      ['控制 API · 7311',api?badge(label(api.state),api.state==='responding'?'ok':'warn'):badge('未知'),'进程健康不能证明用户已登录'],
      ['集群',esc(s.plan?.cluster||'未配置'),s.plan?'部署代次 '+s.plan.generation:'请指定清单'],
      ['运营记录',esc(s.operations?.data?.issuer||'尚未接入'),'来源必须在交付前完成授权与脱敏'],
      ['生产身份与权限',badge('尚未接入','warn'),'项目筛选不改变权限，未签发租户访问令牌'],
    ]),'<a href="#session" target="_blank" rel="noopener noreferrer" class="link">在独立窗口查看 ↗</a>',
      '独立窗口使用同一个本地数据范围。共享主机上的操作员应先隔离本机账号和访问环境。')+
    section('联合预检',`<div id="gate-details">${gateReport()}</div>`,
      '<button type="button" id="inspect-api" class="btn primary">检查控制接口</button>',
      '按需读取 Console 的联合预检结果。任一条件未核实均不能由本页面启动、迁移或撤销真实服务。');
}

const option=(v,name,current)=>`<option value="${v}"${v===current?' selected':''}>${name}</option>`;
export function settings(s) {
  return heading('设置','管理本页的显示偏好，核对当前集群和本地接入。',link('操作指南','guide'))+
    section('显示与刷新',`<div class="prose fields">
      <label>自动刷新<select id="interval">${[5,10,15,30].map(i=>option(i,i+' 秒',interval)).join('')}</select></label>
      <label>信息密度<select id="density">${option('normal','标准',density)}${option('compact','紧凑',density)}</select></label></div>`,
      badge('仅本标签页','info'),'切换页面保留显示偏好，重新加载后恢复标准值。实时数据的有效期仍为 60 秒。')+
    section('集群与来源',`<div class="pair">
      ${sub('集群清单',s.plan?`${esc(s.plan.cluster)} · 第 ${s.plan.generation} 代 · ${num(s.plan.nodes.length)} 台物理主机`:'尚未指定集群。',link('查看和编辑','config'))}
      ${sub('数据目录',s.directory?.state==='configured'?'已指定本地观测目录。请逐个核对来源和采集时间。':'未接入有效的观测目录。',link('数据接入','sources'))}
      ${sub('会话范围','浏览器可以查看当前来源、核对草稿并导出。审批和执行由授权系统处理。',link('查看权限','session'))}
      ${sub('标准端口','Console Web 固定使用 7316，API 使用 7311。升级后刷新浏览器即可。',link('监控中心','monitor'))}
    </div>`)+section('控制服务',table(['接口','端口','响应'],s.services.map(r=>[r.service,r.port,label(r.state)])));
}

export function guide(s) {
  return heading('操作指南','从首台主机接入，到按实际工作负载核对时延和产出。',link('查看设置','settings'))+
    section('首次接入',`<div class="pair">
      ${sub('01　核对清单','先逐台核对物理主机、GPU 型号和池角色。GPU 主机上的 nodev 只作为第二种职责登记。',link('集群清单','config')+link('计算节点','nodes'))}
      ${sub('02　核对模型','用本地配置和权重索引检查精度与布局。模板和卡位草稿只描述意图。',link('模型仓库','models')+link('计划工作台','studio'))}
      ${sub('03　接收观测','确认采集端已获授权，使用专属通道传递脱敏输出。先看每个成员的内存、设备和池统计，再看共享域。',link('采集命令','sources')+link('KV 共享域','data-layer'))}
      ${sub('04　核对引擎','每个引擎只登记一个观测入口。部署变更后提升代次并重采，旧服务的数据不能沿用。',link('部署与 Profile','deployments')+link('监控中心','monitor'))}
    </div>`)+section('Token 工厂验收',`<div class="pair">
      ${sub('先测本地基线','按同一模型修订、输入输出长度和请求速率保存基线与对照。区分首词元、排队、后续生成和每卡吞吐。',link('TTFT 与吞吐','performance')+link('调度分析','scheduling'))}
      ${sub('再核验共享效果','核对同域身份、完整状态与计算结果，再对比冷启动、重复前缀、跨主机与重算回退。仅命中元数据不代表完成消费。',link('存储与网络','storage')+link('Data Layer','data-layer'))}
      ${sub('按交付核算','结合归属明确的任务记录与费用凭据。引擎产出、交付和质量达标分别计数，不能用请求达标率估算合格词元量。',link('工厂视图','factories')+link('Token 运营','token'))}
      ${sub('按记录复核','只导入获准的运营窗口。任务、提议与审计按代号交叉检查，本地复核不会向节点发令。',link('任务追踪','runs')+link('审批与提议','approvals'))}
    </div>`)+section('管理机核对',`<div class="prose">
      ${command('管理状态','tachyctl --json management status','与当前页面核对计划 GPU 数、可见卡数、实例窗口及同窗输出。')}
      ${command('离线检查清单',cli+' check --cluster cluster.json',s.plan?'本页清单为 '+s.plan.cluster+'，请按实际路径执行。':'请指定已核实的清单。')}
      </div>`);
}
