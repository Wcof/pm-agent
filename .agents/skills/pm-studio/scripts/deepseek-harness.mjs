// DeepSeek Harness 的 Cordis 适配器。任务判定、重试计数和观测统一交给 hook.mjs。
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { existsSync, realpathSync } from 'node:fs';
import path from 'node:path';

export const name = 'pm-studio-harness';
export const inject = ['workingDirectory', 'tools'];

// 桌面上的同一插件可收到其他项目、远程执行主机和内嵌项目的事件。
function projectDirectory(workingDirectory, session, root) {
  if (!session || workingDirectory.host(session)) return;
  let cwd;
  try { cwd = realpathSync(workingDirectory.get(session)); }
  catch { return; }
  const relative = path.relative(root, cwd);
  if (relative === '..' || relative.startsWith(`..${path.sep}`) || path.isAbsolute(relative)) return;
  for (let dir = cwd; dir !== root; dir = path.dirname(dir)) {
    if (existsSync(path.join(dir, '.pm-studio/project.json'))) return;
  }
  return cwd;
}

// 独立文件插件无法从项目目录导入宿主私有模块，按 DSH UserMessage 协议发送。
function contextMessage(text) {
  return Object.freeze({
    id: randomUUID(), role: 'user', source: Object.freeze({ kind: 'pm-studio' }),
    content: Object.freeze([Object.freeze({ type: 'text', text })]),
  });
}

async function runHook(config, session, cwd, event, signal) {
  const { root, binary, node } = config;
  const args = [path.join(root, '.pm-studio/runtime/hook.mjs'), '--root', root, '--binary', binary, '--host', 'deepseek-harness'];
  const input = { hook_event_name: event, session_id: session.id, cwd };
  const output = await new Promise((resolve, reject) => {
    const child = execFile(node, args, { cwd: root, signal, timeout: 35000, maxBuffer: 1024 * 1024 }, (error, stdout) => {
      if (error) reject(new Error(`PM Studio ${event} 执行失败，请检查项目安装和 diagnostics`));
      else resolve(stdout);
    });
    child.stdin.on('error', reject);
    child.stdin.end(JSON.stringify(input));
  });
  signal.throwIfAborted();
  const result = JSON.parse(output);
  if (result.systemMessage) throw new Error(result.systemMessage);
  return result;
}

export function apply(ctx, config) {
  const { root, serverName, managedServer } = config;
  const directory = session => projectDirectory(ctx.workingDirectory, session, root);
  const prefix = `mcp__${serverName}__`;
  ctx.tools.guard(exec => {
    if (exec.name.startsWith(prefix) && !directory(exec.agent?.session)) {
      return '当前会话不在此 PM Studio 服务绑定的本机项目中。';
    }
  });
  // 桌面插件跟随本地组合包启停。Web 和 headless 的 MCP 由各自的 overlay 挂载。
  if (managedServer) ctx.mcpManager.register(serverName, managedServer);

  const turns = new WeakMap();
  // 同一项目内可以更换子目录，不能沿用其他会话或其他项目的基线。
  function currentDirectory(agent, state) {
    if (turns.get(agent) !== state) return;
    if (agent.session === state.session && agent.session.id === state.sessionId) {
      const cwd = directory(state.session);
      if (cwd) return cwd;
    }
    turns.delete(agent);
  }

  async function runCurrentHook(agent, state, event, signal) {
    const cwd = currentDirectory(agent, state);
    if (!cwd) return;
    try {
      return await runHook(config, state.session, cwd, event, signal);
    } catch (error) {
      if (!currentDirectory(agent, state)) return;
      turns.delete(agent);
      throw error;
    }
  }

  ctx.on('agent/pre-step', async ({ agent, messages, turn, signal }, next) => {
    const session = agent.session;
    const previous = turns.get(agent);
    if (previous && currentDirectory(agent, previous) && previous.turn === turn) return next();
    if (session.header.origin === 'subagent' || !messages.some(message => message.source.kind === 'user')) return next();
    if (!directory(session)) return next();
    // 在等待其他中间件前占用本轮，过期回调不能覆盖新轮次或向其他项目发消息。
    const state = { session, sessionId: session.id, turn, ready: false };
    turns.set(agent, state);
    try {
      const decision = await next();
      if (decision.kind !== 'enter') return decision;
      const result = await runCurrentHook(agent, state, 'UserPromptSubmit', signal);
      if (!result || !currentDirectory(agent, state)) return decision;
      state.ready = true;
      const text = result.hookSpecificOutput?.additionalContext;
      if (!text) return decision;
      return { ...decision, messages: [...decision.messages, contextMessage(text)] };
    } finally {
      if (!state.ready && turns.get(agent) === state) turns.delete(agent);
    }
  });

  ctx.on('agent/turn-stopping', async ({ agent, turn, signal }) => {
    const state = turns.get(agent);
    if (!state?.ready || state.turn !== turn) return;
    const result = await runCurrentHook(agent, state, 'Stop', signal);
    if (!result || !currentDirectory(agent, state)) return;
    if (result.decision === 'block') agent.steer(contextMessage(result.reason));
    else turns.delete(agent);
  });
}
