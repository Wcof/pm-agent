#!/usr/bin/env node
// 宿主事件适配。业务状态只通过 PM Studio CLI 读取，Hook 不写任务完成状态。
import fs from 'node:fs';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { spawnSync } from 'node:child_process';
import { parseArgs } from 'node:util';

const { values } = parseArgs({ options: { root: { type: 'string' }, binary: { type: 'string' }, host: { type: 'string' }, task: { type: 'string' } } });
const startedAt = Date.now();
const deadline = startedAt + 30000;
let stopState;
const invocationId = `hook-${randomUUID()}`;
let sessionId = null, observedEvent = 'InvalidInput', baselineSaved = false;
const runId = process.env.PM_STUDIO_RUN_ID || null;
// v5.1：默认单一轻量模式；仅回归测试显式设置该变量时保留旧式全量基线阻断分支。
const strictHook = process.env.PM_STUDIO_STRICT_HOOK === '1';
const SNAPSHOT_MODE = 'unified';
let checkedTaskIds = [];

/** 元数据经 Rust 唯一入口保存；记录失败不改变业务检查结论。 */
function observe(outcome, decision = 'none', issueCount = 0, errorCode = null) {
  const result = spawnSync(values.binary, ['--root', values.root, 'observe-hook', '--input', '-'], {
    cwd: values.root, encoding: 'utf8', timeout: 1500, maxBuffer: 64 * 1024,
    input: JSON.stringify({ invocation_id: invocationId, host: values.host, session_id: sessionId,
      task_id: values.task ?? null, run_id: values.task ? runId : null, event: observedEvent, outcome, decision, issue_count: issueCount,
      checked_task_ids: checkedTaskIds,
      error_code: errorCode, baseline_saved: baselineSaved, duration_ms: Math.max(0, Date.now() - startedAt) }),
  });
  if (result.error || result.status !== 0) console.error('PM_STUDIO_OBSERVATION_FAILED：Hook 观测未保存，请检查 diagnostics 与 stderr');
}

/** 复用领域 API 的错误、输入失效和产物检查，不自行推断通过。 */
function call(tool, input = {}, taskId = null) {
  const remaining = deadline - Date.now();
  if (remaining <= 0) throw new Error('PM Studio Hook 检查超时，请执行显式检查');
  const result = spawnSync(values.binary, ['--root', values.root, 'call', tool, '--input', JSON.stringify(input)], {
    cwd: values.root, encoding: 'utf8', timeout: Math.min(15000, remaining), maxBuffer: 4 * 1024 * 1024,
    env: { ...process.env, PM_STUDIO_PURPOSE: 'hook_check', PM_STUDIO_HOST: values.host, PM_STUDIO_SESSION_ID: sessionId ?? '',
      PM_STUDIO_TASK_ID: taskId ?? '', PM_STUDIO_RUN_ID: taskId && values.task === taskId ? runId ?? '' : '', PM_STUDIO_HOOK_INVOCATION_ID: invocationId },
  });
  if (result.error || result.status !== 0) throw new Error(`${tool} 检查失败：${result.error?.message ?? result.stderr.slice(-1500)}`);
  return JSON.parse(result.stdout);
}

function countPendingRequests(root) {
  try {
    const file = path.join(root, '.pm-studio/workbench/requests.json');
    const stat = fs.lstatSync(file);
    if (!stat.isFile() || stat.size > 4 * 1024 * 1024) return 0;
    const value = JSON.parse(fs.readFileSync(file, 'utf8'));
    const requests = Array.isArray(value) ? value : Array.isArray(value?.requests) ? value.requests : [];
    return requests.filter((item) => item?.status === 'pending').length;
  } catch {
    return 0;
  }
}

/** 只读语义快照：状态/修订/阶段是唯一判据，mtime 不参与，避免无关读取引发误判。 */
function snapshotFullDeliveryTasks(root) {
  const snapshot = Object.create(null);
  try {
    const directory = path.join(root, '.pm-studio/runs');
    for (const name of fs.readdirSync(directory)) {
      if (!name.endsWith('.json')) continue;
      try {
        const file = path.join(directory, name);
        const stat = fs.lstatSync(file);
        if (!stat.isFile() || stat.size > 4 * 1024 * 1024) throw new Error('任务不可读');
        const task = JSON.parse(fs.readFileSync(file, 'utf8'));
        if (!task || task.id !== name.slice(0, -5) || !task.contract || !task.status) throw new Error('任务损坏');
        if ((task.contract?.change_tier ?? 'full_delivery') !== 'full_delivery') continue;
        const id = task.id;
        snapshot[id] = { status: task.status, revision: task.revision, stage: task.stage };
      } catch { snapshot[name.slice(0, -5)] = { unreadable: true }; }
    }
  } catch (error) { if (error.code !== 'ENOENT') throw error; }
  return snapshot;
}

function changedFullDeliveryTaskIds(snapshot, baseline) {
  const previous = baseline && typeof baseline === 'object' && !Array.isArray(baseline) ? baseline : {};
  return [...new Set([...Object.keys(snapshot), ...Object.keys(previous)])]
    .filter(id => snapshot[id]?.unreadable || JSON.stringify(snapshot[id]) !== JSON.stringify(previous[id]));
}

function readState(file) {
  try {
    const value = JSON.parse(fs.readFileSync(file, 'utf8'));
    return value && typeof value === 'object' && !Array.isArray(value) ? value : null;
  } catch {
    return null;
  }
}

/** 对完成记录核对实际输入及文件；等待、取消和失败保持原状态。 */
function inspect(onlyIds = null) {
  const targets = values.task ? [values.task] : onlyIds;
  const tasks = [];
  const result = Object.create(null);
  let revision;
  if (targets) {
    if (targets.length > 128) throw new Error('本轮任务超过 128 项，请通过 --task 显式检查');
    for (const id of targets) {
      checkedTaskIds.push(id);
      try {
        const resumed = call('task_resume', { id, view: 'brief' }, id);
        if (resumed.task.id !== id || !resumed.project_revision) throw new Error('任务或项目版本缺失');
        revision ??= resumed.project_revision;
        if (revision !== resumed.project_revision) throw new Error('检查期间项目已更新');
        tasks.push({ ...resumed.task, resumed });
      } catch (error) {
        result[id] = { status: 'unreadable', issues: [`任务 ${id} 无法完成检查：${error.message}`] };
      }
    }
  } else {
    let offset = 0;
    for (;;) {
      const page = call('task_list', { offset, limit: 50 });
      revision ??= page.project_revision;
      if (!revision || revision !== page.project_revision) throw new Error('分页期间项目已变化，请重试');
      if (page.read_issues?.total !== 0) throw new Error('任务记录损坏或读取失败，请检查 task_list');
      if (page.total > 128) throw new Error('任务超过 128 项，请通过 --task 显式检查当前任务');
      tasks.push(...page.tasks);
      if (page.next_offset === null && tasks.length === page.total) break;
      if (page.next_offset !== tasks.length || tasks.length <= offset || tasks.length > 128)
        throw new Error('任务分页不完整，无法完成检查');
      offset = page.next_offset;
    }
  }
  for (const summary of tasks) {
    if (!targets) checkedTaskIds.push(summary.id);
    const issues = [];
    if (summary.status === 'running') issues.push(`任务 ${summary.id} 尚未完成（${summary.stage}）；继续推进，或用 pm_tool_call(task_status) 保存等待原因`);
    if (summary.status === 'completed') {
      try {
        const resumed = summary.resumed ?? call('task_resume', { id: summary.id, view: 'brief' }, summary.id);
        if (resumed.project_revision !== revision) throw new Error('检查期间项目已更新，请重新核对');
        issues.push(...resumed.completion_issues);
        if (resumed.invalidated_inputs.length) issues.push(`任务 ${summary.id} 的输入已失效：${resumed.invalidated_inputs.join(', ')}`);
        for (const id of resumed.task.contract.artifacts) {
          if (resumed.delivery_status?.[id]?.state === 'verified') continue;
          try {
            const artifact = call('artifact_status', { id }, summary.id);
            if (!artifact.passed) issues.push(`产物 ${id} 未通过当前检查；过期项：${artifact.stale_inputs.join(', ')}；缺少或失败：${artifact.missing_or_failed_checks.join(', ')}；协议问题：${artifact.verification_issues.join(', ')}`);
          } catch (error) { issues.push(`产物 ${id} 无法完成检查：${error.message}`); }
        }
      } catch (error) { issues.push(`任务 ${summary.id} 无法完成检查：${error.message}`); }
    }
    result[summary.id] = { revision: summary.revision, status: summary.status, issues };
  }

  return result;
}

/** 原子保存每个宿主会话的回合起点及重试计数。 */
function save(file, value) {
  const temporary = `${file}.${randomUUID()}.tmp`;
  const fd = fs.openSync(temporary, 'wx', 0o600);
  try { fs.writeFileSync(fd, `${JSON.stringify(value)}\n`); fs.fsyncSync(fd); }
  finally { fs.closeSync(fd); }
  try { fs.renameSync(temporary, file); }
  finally { if (fs.existsSync(temporary)) fs.unlinkSync(temporary); }
}

function block(reason) {
  // Buddy 的 continue:false 不设置 blocking，宿主因此不会续跑。
  return ['codebuddy', 'workbuddy'].includes(values.host)
    ? { hookSpecificOutput: { hookEventName: 'Stop', permissionDecision: 'deny', permissionDecisionReason: reason }, reason }
    : { decision: 'block', reason };
}

/** 业务检查失败和运行异常共用上限，防止没有内置上限的宿主无限续跑。 */
function reportStopFailure(reason, errorCode = 'CHECK_FAILED', issueCount = 1) {
  const { file, baseline } = stopState;
  const fingerprint = createHash('sha256').update(reason).digest('hex');
  baseline.failures = baseline.fingerprint === fingerprint ? baseline.failures + 1 : 1;
  baseline.fingerprint = fingerprint; save(file, baseline);
  if (baseline.failures > 3) {
    observe('failed', 'retry_exhausted', issueCount, errorCode);
    console.error(reason);
    console.log(JSON.stringify({ systemMessage: `${reason}。相同问题已拦截 3 次，自动重试结束，任务仍未完成。` }));
  } else { observe('failed', 'block_requested', issueCount, errorCode); console.log(JSON.stringify(block(reason))); }
}

/** L3 精简阻断：按阻断类型附带下一步精准工具提示。 */
function hintsForIssue(issue) {
  const hints = [];
  if (issue.includes('尚未完成')) hints.push('running → 继续推进，或用 pm_tool_call(task_status) 保存等待原因');
  if (/过期项：\s*[^；\s]/.test(issue)) hints.push('stale_inputs → 调 pm_tool_call(artifact_register, {refresh_digests:true}) 刷新摘要');
  if (/缺少或失败：\s*[^；\s]/.test(issue)) hints.push('missing_or_failed_checks → 补齐检查并调 pm_tool_call(artifact_check) 重报');
  if (/协议问题：\s*[^；\s]/.test(issue)) hints.push('verification_issues → 调 pm_tool_call(artifact_status, {verbose:true}) 查看逐项详情');
  if (issue.includes('输入已失效')) hints.push('invalidated_inputs → 重新读取失效输入并复核受影响产物');
  if (issue.includes('无法完成检查')) hints.push('调 pm_tool_call(artifact_status) 查看详情');
  return hints;
}

function summarizeIssues(issues) {
  const top = issues.slice(0, 3).join('；');
  let reason = `PM Studio 完成检查未通过：${top}`;
  if (issues.length > 3) reason += `（另有 ${issues.length - 3} 项，调用 pm_tool_call(artifact_status) 查看详情）`;
  const hints = [...new Set(issues.flatMap(hintsForIssue))].slice(0, 3);
  if (hints.length) reason += `。下一步：${hints.join('；')}。`;
  return reason;
}

async function main() {
  if (!values.root || !values.binary || !values.host) throw new Error('Hook 需要 --root、--binary 和 --host');
  if (!['codex', 'claude-code', 'codebuddy', 'workbuddy', 'zcode', 'deepseek-harness', 'cli'].includes(values.host)) throw new Error('不支持的 Hook 宿主');
  const root = fs.realpathSync(values.root);
  if (values.task) {
    observedEvent = 'ExplicitCheck'; observe('started');
    const tasks = inspect(), issues = Object.values(tasks).flatMap(task => task.issues);
    observe(!issues.length && tasks[values.task].status === 'completed' ? 'success' : 'failed', 'none', issues.length, issues.length ? 'CHECK_FAILED' : null);
    console.log(JSON.stringify({ passed: !issues.length && tasks[values.task].status === 'completed', tasks, issues }));
    if (issues.length || tasks[values.task].status !== 'completed') process.exitCode = 2;
    return;
  }
  let raw = '';
  for await (const chunk of process.stdin) {
    raw += chunk;
    if (raw.length > 1024 * 1024) throw new Error('Hook 输入超过 1 MiB');
  }
  const input = JSON.parse(raw);
  if (!['UserPromptSubmit', 'Stop'].includes(input.hook_event_name)) throw new Error('不支持的 Hook 事件');
  if (typeof input.session_id !== 'string' || !input.session_id || typeof input.cwd !== 'string') throw new Error('Hook 缺少 session_id 或 cwd');
  sessionId = input.session_id; observedEvent = input.hook_event_name;
  const cwd = fs.realpathSync(input.cwd);
  if (cwd !== root && !cwd.startsWith(`${root}${path.sep}`)) { observe('skipped', 'none', 0, 'OUTSIDE_PROJECT'); console.log('{}'); return; }
  if (!fs.existsSync(path.join(root, '.pm-studio/project.json'))) { observe('skipped', 'none', 0, 'PROJECT_NOT_INITIALIZED'); console.log('{}'); return; }
  let directory = root;
  for (const part of ['.pm-studio', 'runtime', 'hook-state']) {
    directory = path.join(directory, part);
    if (fs.existsSync(directory) && fs.lstatSync(directory).isSymbolicLink()) throw new Error('Hook 状态目录不能是符号链接');
    fs.mkdirSync(directory, { recursive: true });
  }
  const key = createHash('sha256').update(`${values.host}\0${input.session_id}`).digest('hex');
  const file = path.join(directory, `${key}.json`);
  if (fs.existsSync(file) && fs.lstatSync(file).isSymbolicLink()) throw new Error('Hook 会话文件不能是符号链接');
  const state = readState(file);

  if (input.hook_event_name === 'UserPromptSubmit') {
    // 仅清理本工具拥有的过期会话快照；限制增长而不触碰其他文件。
    const snapshots = fs.readdirSync(directory).filter(name => /^[a-f0-9]{64}\.json$/.test(name));
    for (const name of snapshots) {
      const old = path.join(directory, name), stat = fs.lstatSync(old);
      if (stat.isFile() && Date.now() - stat.mtimeMs > 7 * 86400000) fs.unlinkSync(old);
    }
    if (fs.readdirSync(directory).length >= 256 && !fs.existsSync(file)) throw new Error('Hook 会话快照已达到 256 项，请清理过期会话后重试');
    const pendingCount = countPendingRequests(root);
    const previousPending = Number.isSafeInteger(state?.pending_count) ? state.pending_count : 0;
    if (!strictHook) {
      const fullTasks = snapshotFullDeliveryTasks(root);
      const previousFullTasks = state?.mode === SNAPSHOT_MODE && state.full_tasks && typeof state.full_tasks === 'object' ? state.full_tasks : {};
      const changedRunning = changedFullDeliveryTaskIds(fullTasks, previousFullTasks).filter((id) => fullTasks[id]?.status === 'running');
      // L0 零打扰：非首轮、模式未变、无新增变更篮、无本轮新增/变更的 running full_delivery —— 0 子进程、{} 退出。
      if (state && state.mode === SNAPSHOT_MODE && pendingCount <= previousPending && changedRunning.length === 0) {
        // 静默路径也必须把本轮真实起点写回（快照或待处理数有变化时），保证下一轮 Stop 的对比基准正确。
        if (pendingCount !== previousPending || JSON.stringify(fullTasks) !== JSON.stringify(previousFullTasks))
          save(file, { ...state, pending_count: pendingCount, full_tasks: fullTasks });
        console.log('{}');
        return;
      }
      // L1 轻指针：首轮 / 模式切换 / 新增待处理派单；不调用 inspect 扫历史任务。
      save(file, { mode: SNAPSHOT_MODE, announced: true, pending_count: pendingCount, tasks: null, full_tasks: fullTasks, failures: 0, fingerprint: '' });
      observe('success', 'none', 0);
      let line = `[PM Studio] 原型/PRD/产品迭代路由见 ${path.join(root, '.agents/skills/pm-studio/SKILL.md')}；日常改图直写静态多页 HTML 或用 design_edit，过程自由、结果负责。`;
      if (pendingCount > 0) line += ` 工作台有 ${pendingCount} 条待处理变更篮派单，如需处理请调 workbench_requests(action:"list")。`;
      if (changedRunning.length) line += ` 本轮新增或变更的 full_delivery 任务：${changedRunning.join('、')}；请按合同推进，完成后任务仍需通过 task_finish 与产物校验。`;
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'UserPromptSubmit', additionalContext: line } }));
      return;
    }
    const tasks = inspect();
    save(file, { mode: 'strict', announced: true, pending_count: pendingCount, tasks, failures: 0, fingerprint: '' });
    baselineSaved = true;
    observe('success', 'none', Object.values(tasks).reduce((count, task) => count + task.issues.length, 0));
    const fresh = !state || state.mode !== 'strict' || pendingCount > previousPending;
    if (fresh) {
      let line = `[PM Studio · 严格交付模式] 当前为严格交付模式，正式任务完成前需通过 task_finish 与产物校验。路由见 ${path.join(root, '.agents/skills/pm-studio/SKILL.md')}。`;
      if (pendingCount > 0) line += ` 工作台有 ${pendingCount} 条待处理变更篮派单，如需处理请调 workbench_requests(action:"list")。`;
      console.log(JSON.stringify({ hookSpecificOutput: { hookEventName: 'UserPromptSubmit', additionalContext: line } }));
    } else console.log('{}');
    return;
  }

  if (!strictHook) {
    // 只检查本轮新建或 status/revision/stage 发生变化的 full_delivery 任务；历史遗留未触碰的记录不再阻断。
    const fullTasks = snapshotFullDeliveryTasks(root);
    const previousFullTasks = state?.mode === SNAPSHOT_MODE && state.full_tasks && typeof state.full_tasks === 'object' ? state.full_tasks : {};
    const changed = changedFullDeliveryTaskIds(fullTasks, previousFullTasks);
    if (!changed.length) { console.log('{}'); return; }
    stopState = { file, baseline: state ?? { mode: SNAPSHOT_MODE, announced: true, pending_count: 0, tasks: null, full_tasks: previousFullTasks, failures: 0, fingerprint: '' } };
    if (!Number.isSafeInteger(stopState.baseline.failures) || stopState.baseline.failures < 0) stopState.baseline.failures = 0;
    const current = inspect(changed);
    const issues = Object.values(current).flatMap(task => task.issues);
    if (!issues.length) { observe('success', 'allow'); console.log('{}'); return; }
    reportStopFailure(summarizeIssues(issues), 'CHECK_FAILED', issues.length);
    return;
  }

  stopState = { file, baseline: state ?? { tasks: null, failures: 0, fingerprint: '' } };
  const baseline = stopState.baseline;
  if (!state || !Number.isSafeInteger(baseline.failures) || baseline.failures < 0) {
    throw new Error('缺少有效的本轮 Hook 起点，请重新提交需求，或对当前任务执行显式 --task 检查');
  }
  baselineSaved = true;
  const current = inspect();
  let issues;
  if (baseline.tasks && typeof baseline.tasks === 'object' && !Array.isArray(baseline.tasks)) {
    issues = Object.entries(current).filter(([id, task]) => JSON.stringify(task) !== JSON.stringify(baseline.tasks[id])).flatMap(([, task]) => task.issues);
  } else if (baseline.mode === SNAPSHOT_MODE) {
    // 仅测试环境中途开启旧式严格 Hook：没有本轮基线，回退检查所有 running 任务。
    issues = Object.entries(current).filter(([, task]) => task.status === 'running').flatMap(([, task]) => task.issues);
  } else {
    throw new Error('缺少有效的本轮 Hook 起点，请重新提交需求，或对当前任务执行显式 --task 检查');
  }
  if (!issues.length) { observe('success', 'allow'); console.log('{}'); return; }
  reportStopFailure(summarizeIssues(issues), 'CHECK_FAILED', issues.length);
}

main().catch(error => {
  const reason = `PM Studio Hook 无法完成检查：${error.message}`;
  console.error(reason);
  if (values.task) { observe('error', 'none', 1, 'HOOK_CHECK_ERROR'); console.log(JSON.stringify({ passed: false, issues: [reason] })); process.exitCode = 2; }
  else if (stopState) {
    try { reportStopFailure(reason, 'HOOK_CHECK_ERROR'); }
    catch (stateError) {
      console.error(`Hook 重试状态无法保存：${stateError.message}`);
      observe('error', 'none', 1, 'HOOK_STATE_ERROR');
      console.log(JSON.stringify({ systemMessage: `${reason}。无法保存重试状态，请修复 Hook 后重新检查；本次未验证通过。` }));
      process.exitCode = 1;
    }
  } else {
    if (values.root && values.binary && values.host) observe('error', 'none', 1, 'HOOK_INPUT_ERROR');
    // 无法识别会话或保存状态时只能报错，不能要求宿主无界续跑。
    console.log(JSON.stringify({ systemMessage: `${reason}。本次未验证通过，请修复 Hook 后重试。` }));
    process.exitCode = 1;
  }
});
