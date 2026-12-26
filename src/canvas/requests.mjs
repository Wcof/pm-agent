import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { asset, directory, discover, ensure, obj, read } from './catalog.mjs';
import { codedError, extractTokens, getElementFields, sourceTree } from './source.mjs';
import { acquireLockSync, atomic, releaseLockFile, validGroupId } from './storage.mjs';

export function openRequests({ base, location, root, load }) {
  const requestsFile = path.join(base, location, 'requests.json');
  const requestsLockPath = path.join(base, location, 'requests.lock');

  // ── design_requests：画布内「人 → AI」指令队列 ─────────────────────────────
  const REQUEST_STATUSES = ['pending', 'claimed', 'done', 'rejected', 'cancelled'];
  const REQUEST_LEASE_MS = 5 * 60 * 1000;

  function readRequestsState() {
    if (!fs.existsSync(requestsFile)) return { version: 1, requests: [] };
    let parsed;
    try {
      parsed = JSON.parse(read(requestsFile, 4 * 1024 * 1024));
    } catch {
      throw Error('画布指令数据异常，请检查 requests.json 或从备份恢复');
    }
    ensure(
      obj(parsed) && parsed.version === 1 && Array.isArray(parsed.requests) && parsed.requests.length <= 200,
      '画布指令数据异常，请检查 requests.json',
    );
    return parsed;
  }

  function withRequestsLock(fn) {
    const home = directory(base, location, true);
    fs.mkdirSync(home, { recursive: true });
    const token = acquireLockSync(requestsLockPath, 3000);
    try {
      return fn();
    } finally {
      releaseLockFile(requestsLockPath, token);
    }
  }

  function saveRequestsState(state) {
    atomic(requestsFile, JSON.stringify(state));
  }

  function requestDefaults(now) {
    return {
      status: 'pending',
      lease_expires_at: null,
      group_id: null,
      resolution_note: null,
      run_id: null,
      actor: null,
      created_at: now,
    };
  }

  function createRequest(body) {
    return withRequestsLock(() => {
      const state = readRequestsState();
      ensure(state.requests.length < 200, '画布指令已达 200 条上限');
      const snapshotNow = discover(root, extractTokens);
      const file = typeof body.file === 'string' ? body.file : '';
      ensure(/\.html?$/i.test(file) && Object.hasOwn(snapshotNow.hashes, file) && !file.includes('/'), '无效的指令目标文件');
      const prompt = typeof body.prompt === 'string' ? body.prompt.trim() : '';
      ensure(prompt.length >= 1 && prompt.length <= 2000, '指令内容需为 1 至 2000 个字符');
      const snippet = typeof body.snippet === 'string' ? body.snippet : '';
      ensure(Buffer.byteLength(snippet) <= 4096, '指令片段不得超过 4096 字节');
      const targets = Array.isArray(body.targets) ? body.targets : [];
      ensure(targets.length >= 1 && targets.length <= 32, '指令需选择 1 至 32 个目标');
      const cleanTargets = targets.map((t) => {
        ensure(obj(t) && typeof t.selector === 'string' && t.selector.length <= 512 && t.selector.length > 0, '无效的目标选择器');
        const bounds = obj(t.bounds) && ['x', 'y', 'width', 'height'].every((k) => Number.isFinite(t.bounds[k]))
          ? { x: Math.round(t.bounds.x), y: Math.round(t.bounds.y), width: Math.round(t.bounds.width), height: Math.round(t.bounds.height) }
          : null;
        return {
          selector: t.selector,
          ...(Array.isArray(t.path) && t.path.length ? { path: t.path.map(Number) } : {}),
          ...(bounds ? { bounds } : {}),
        };
      });
      const boardId = typeof body.board_id === 'string' && body.board_id ? body.board_id : file;
      ensure(snapshotNow.boards.some((b) => b.id === boardId), '无效的指令画板');
      const record = {
        id: 'req-' + randomUUID().replace(/-/g, '').slice(0, 12),
        ...requestDefaults(Date.now()),
        file,
        board_id: boardId,
        file_hash: snapshotNow.hashes[file],
        targets: cleanTargets,
        prompt,
        snippet,
        actor: typeof body.actor === 'string' && body.actor.trim() ? body.actor.trim().slice(0, 80) : 'human',
      };
      state.requests.push(record);
      saveRequestsState(state);
      return record;
    });
  }

  function requestById(state, id) {
    const item = state.requests.find((r) => r.id === id);
    ensure(item, '找不到对应的画布指令：' + String(id));
    return item;
  }

  function resolveRequestTargets(html, target) {
    try {
      const fields = getElementFields(html, { selector: target.selector });
      return { selector: target.selector, ok: true, offset: fields.offset, tag: fields.tag, text: fields.text, locked: fields.locked };
    } catch {
      return { selector: target.selector, ok: false };
    }
  }

  function requestClaimView(record) {
    const snapshotNow = discover(root, extractTokens);
    const file = record.file;
    let html = '';
    try {
      html = read(asset(root, file));
    } catch {}
    const resolvedTargets = (record.targets || []).map((t) => resolveRequestTargets(html, t));
    const stale = resolvedTargets.some((t) => !t.ok) || snapshotNow.hashes[file] !== record.file_hash;
    let subtree = [];
    const first = (record.targets || [])[0];
    if (first && resolvedTargets[0]?.ok) {
      try {
        subtree = sourceTree(html, { selector: first.selector }).items || [];
      } catch {}
    }
    return {
      request: record,
      stale,
      resolved_targets: resolvedTargets,
      subtree,
      file_hash: snapshotNow.hashes[file] || null,
      revision: load().revision,
      fingerprint: snapshotNow.fingerprint,
      tokens: (snapshotNow.tokens || []).filter((t) => t.file === file),
    };
  }

  function requestsDispatch(input) {
    const action = typeof input?.action === 'string' ? input.action : 'list';
    if (action === 'create') return createRequest(input);
    if (action === 'list') return withRequestsLock(() => {
      const state = readRequestsState();
      const status = input.status;
      let list = state.requests;
      if (status) list = list.filter((r) => r.status === status);
      return { requests: list.toSorted((a, b) => (b.created_at || 0) - (a.created_at || 0)) };
    });
    if (action === 'claim') {
      ensure(typeof input.id === 'string' && typeof input.actor === 'string' && input.actor.trim(), 'claim 需要 id、actor 与 run_id');
      ensure(typeof input.run_id === 'string' && input.run_id.length > 0, 'claim 需要 run_id');
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        const now = Date.now();
        const expired = item.status === 'claimed' && now > (item.lease_expires_at || 0);
        if (!(item.status === 'pending' || expired)) throw codedError('REQUEST_ALREADY_CLAIMED', '该画布指令已被其他 Agent 认领');
        item.status = 'claimed';
        item.actor = input.actor.trim().slice(0, 80);
        item.run_id = input.run_id;
        item.lease_expires_at = now + REQUEST_LEASE_MS;
        saveRequestsState(state);
        return requestClaimView(item);
      });
    }
    if (action === 'renew') {
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        if (!(item.status === 'claimed' && item.run_id === input.run_id && Date.now() <= (item.lease_expires_at || 0))) throw codedError('REQUEST_NOT_OWNED', '只有当前认领者可以续期');
        item.lease_expires_at = Date.now() + REQUEST_LEASE_MS;
        saveRequestsState(state);
        return { request: item };
      });
    }
    if (action === 'release') {
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        ensure(item.status === 'claimed' || item.status === 'pending', 'REQUEST_NOT_CLAIMED');
        item.status = 'pending';
        item.run_id = null;
        item.lease_expires_at = null;
        saveRequestsState(state);
        return { request: item };
      });
    }
    if (action === 'cancel') {
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        ensure(item.status === 'pending' || item.status === 'claimed', 'REQUEST_ALREADY_FINISHED');
        item.status = 'cancelled';
        item.resolution_note = input.note || '已由用户取消';
        item.lease_expires_at = null;
        saveRequestsState(state);
        return { request: item };
      });
    }
    if (action === 'complete') {
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        if (item.status === 'cancelled') throw codedError('REQUEST_CANCELLED', '指令已被用户取消，不能完成');
        if (!(item.status === 'claimed' && item.run_id === input.run_id)) throw codedError('REQUEST_NOT_OWNED', '只有当前认领者可以完成该指令');
        ensure(typeof input.group_id === 'string' && validGroupId(input.group_id), 'complete 需要有效的 group_id');
        item.status = 'done';
        item.group_id = input.group_id;
        item.resolution_note = typeof input.note === 'string' ? input.note.slice(0, 2000) : null;
        item.lease_expires_at = null;
        saveRequestsState(state);
        return { request: item };
      });
    }
    if (action === 'reject') {
      return withRequestsLock(() => {
        const state = readRequestsState();
        const item = requestById(state, input.id);
        if (item.status === 'cancelled') throw codedError('REQUEST_CANCELLED', '指令已被用户取消');
        if (!(item.status === 'claimed' && item.run_id === input.run_id)) throw codedError('REQUEST_NOT_OWNED', '只有当前认领者可以驳回该指令');
        item.status = 'rejected';
        item.resolution_note = typeof input.reason === 'string' ? input.reason.slice(0, 2000) : (input.note || null);
        item.lease_expires_at = null;
        saveRequestsState(state);
        return { request: item };
      });
    }
    if (action === 'renewByRun') {
      // design_generation 同 run_id 自动续期（静默；不要求指令处于当前持有者状态）。
      return withRequestsLock(() => {
        const state = readRequestsState();
        let count = 0;
        for (const item of state.requests) {
          if (item.status === 'claimed' && item.run_id === input.run_id) {
            item.lease_expires_at = Date.now() + REQUEST_LEASE_MS;
            count++;
          }
        }
        if (count) saveRequestsState(state);
        return { renewed: count };
      });
    }
    throw Error('不支持的画布指令操作：' + action);
  }

  function requestCounts() {
    const state = readRequestsState();
    const out = { pending: 0, claimed: 0, done: 0, rejected: 0, cancelled: 0 };
    for (const r of state.requests) if (Object.hasOwn(out, r.status)) out[r.status]++;
    return out;
  }

  return { readRequestsState, requestsDispatch, createRequest, requestCounts };
}
