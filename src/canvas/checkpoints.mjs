import fs from 'node:fs';
import path from 'node:path';
import { actorColor, asset, digest, ensure, obj, read } from './catalog.mjs';
import { boardHasLockedElements, codedError } from './source.mjs';
import { atomic, validGroupId } from './storage.mjs';

const MAX_CHECKPOINTS = 16;
const MAX_SINGLE_CHECKPOINT_BYTES = 16 * 1024 * 1024;
const MAX_TOTAL_CHECKPOINTS_BYTES = 32 * 1024 * 1024;

export function openCheckpoints({ base, root, checkpointsDir, applyReplay, syncDerivedCursor }) {
  function ensureSafeSubdir(subdir, create = false) {
    let cur = base;
    for (const part of path.relative(base, subdir).split(path.sep)) {
      cur = path.join(cur, part);
      if (!fs.existsSync(cur)) {
        if (!create) return false;
        fs.mkdirSync(cur, { mode: 0o700 });
      }
      ensure(fs.lstatSync(cur).isDirectory(), '画布工作区目录不能包含符号链接');
    }
    return true;
  }

  function checkpointFile(groupId) {
    ensure(validGroupId(groupId), '无效的 group_id');
    return path.join(checkpointsDir, groupId + '.json');
  }

  function readAllCheckpoints() {
    if (!ensureSafeSubdir(checkpointsDir, false)) return [];
    const list = [];
    for (const name of fs.readdirSync(checkpointsDir).filter((n) => n.endsWith('.json')).sort()) {
      const full = path.join(checkpointsDir, name);
      try {
        const stat = fs.lstatSync(full);
        if (!stat.isFile() || stat.nlink !== 1 || stat.size > MAX_TOTAL_CHECKPOINTS_BYTES) continue;
        const cp = JSON.parse(fs.readFileSync(full, 'utf8'));
        if (obj(cp) && validGroupId(cp.group_id)) {
          list.push({ cp, full, size: stat.size });
        }
      } catch {
        /* skip malformed checkpoint */
      }
    }
    return list.sort((a, b) => (a.cp.updated_at || 0) - (b.cp.updated_at || 0));
  }

  function listCheckpointsSummary() {
    return readAllCheckpoints()
      .map(({ cp }) => ({
        group_id: cp.group_id,
        owner: cp.owner,
        actor_id: cp.actor_id,
        actor_name: cp.actor_name,
        actor_color: cp.actor_color,
        summary: cp.summary,
        files: Object.keys(cp.files || {}),
        created_at: cp.created_at,
        updated_at: cp.updated_at,
        undone: cp.undone === true,
        dismissed: cp.dismissed === true,
        rollback_available: cp.rollback_available === true,
        rollback_reason: cp.rollback_reason || null,
      }))
      .sort((a, b) => (b.updated_at || 0) - (a.updated_at || 0));
  }

  function validateCheckpointOwnershipBeforeRun(groupId, owner, actorId) {
    if (!groupId) return;
    ensure(validGroupId(groupId), '无效的 group_id');
    if (!ensureSafeSubdir(checkpointsDir, false)) return;
    const full = checkpointFile(groupId);
    if (!fs.existsSync(full)) return;
    const existing = JSON.parse(read(full, MAX_TOTAL_CHECKPOINTS_BYTES));
    if (existing.owner !== owner || (owner === 'ai' && existing.actor_id !== actorId)) {
      throw codedError('GROUP_OWNERSHIP_MISMATCH', 'group_id 归属不匹配，不能复用其他操作者的检查点');
    }
    if (existing.undone) {
      throw codedError('GROUP_OWNERSHIP_MISMATCH', '该 group_id 已撤回，请生成新的 group_id');
    }
  }

  function trimCheckpoint(cp) {
    for (const f of Object.values(cp.files)) {
      f.before = null;
      f.after = null;
      f.oversized = true;
    }
    cp.rollback_available = false;
    cp.rollback_reason = '超过检查点存储上限，本轮不可整轮撤回';
    return JSON.stringify(cp);
  }

  function storeCheckpoint(cp, groupId, full) {
    // 先淘汰超出 16 个槽位的旧检查点
    const existingList = readAllCheckpoints().filter((item) => item.cp.group_id !== groupId);
    while (existingList.length >= MAX_CHECKPOINTS) {
      const oldest = existingList.shift();
      fs.rmSync(oldest.full, { force: true });
    }

    let serialized = JSON.stringify(cp);
    let byteLen = Buffer.byteLength(serialized);
    if (byteLen > MAX_SINGLE_CHECKPOINT_BYTES) {
      serialized = trimCheckpoint(cp);
      byteLen = Buffer.byteLength(serialized);
    }

    let othersBytes = existingList.reduce((sum, item) => sum + item.size, 0);
    while (othersBytes + byteLen > MAX_TOTAL_CHECKPOINTS_BYTES && existingList.length > 0) {
      const oldest = existingList.shift();
      othersBytes -= oldest.size;
      fs.rmSync(oldest.full, { force: true });
    }
    if (othersBytes + byteLen > MAX_TOTAL_CHECKPOINTS_BYTES) {
      serialized = trimCheckpoint(cp);
    }

    atomic(full, serialized);
  }

  function recordCheckpoint(groupId, actor, summary, fileChanges, boardEntries) {
    ensureSafeSubdir(checkpointsDir, true);
    const actorId = (typeof actor?.id === 'string' && actor.id.trim()) || 'ai-default';
    const actorName = (typeof actor?.name === 'string' && actor.name.trim()) || actorId;
    const actorColorVal =
      typeof actor?.color === 'string' && /^#[a-f0-9]{6}$/i.test(actor.color)
        ? actor.color
        : actorColor(actorId);
    const full = checkpointFile(groupId);
    let cp;
    if (fs.existsSync(full)) {
      cp = JSON.parse(read(full, MAX_TOTAL_CHECKPOINTS_BYTES));
      if (cp.owner !== 'ai' || cp.actor_id !== actorId) {
        throw codedError('GROUP_OWNERSHIP_MISMATCH', 'group_id 归属不匹配');
      }
      cp.updated_at = Date.now();
      if (summary) cp.summary = String(summary).slice(0, 140);
    } else {
      cp = {
        schema_version: 1,
        group_id: groupId,
        owner: 'ai',
        actor_id: actorId,
        actor_name: actorName,
        actor_color: actorColorVal,
        summary: String(summary || actor?.label || 'AI 更新').slice(0, 140),
        created_at: Date.now(),
        updated_at: Date.now(),
        undone: false,
        dismissed: false,
        rollback_available: true,
        rollback_reason: null,
        files: {},
        board_entries: {},
      };
    }

    for (const fc of fileChanges) {
      const beforeHash = fc.before === null ? null : digest(fc.before);
      const afterHash = fc.after === null ? null : digest(fc.after);
      if (!Object.hasOwn(cp.files, fc.file)) {
        cp.files[fc.file] = {
          before: fc.before,
          after: fc.after,
          before_hash: beforeHash,
          after_hash: afterHash,
          interrupted: false,
        };
      } else {
        const prev = cp.files[fc.file];
        if (prev.after_hash !== beforeHash) {
          prev.interrupted = true;
          cp.rollback_available = false;
          cp.rollback_reason = `文件 ${fc.file} 在本轮中途被其他修改介入，不可整轮撤回`;
        }
        prev.after = fc.after;
        prev.after_hash = afterHash;
      }
    }

    for (const be of boardEntries) {
      if (!Object.hasOwn(cp.board_entries, be.file)) {
        cp.board_entries[be.file] = structuredClone(be);
      } else {
        cp.board_entries[be.file].after_page = structuredClone(be.after_page);
        cp.board_entries[be.file].after_links = structuredClone(be.after_links);
      }
    }

    storeCheckpoint(cp, groupId, full);
    return cp;
  }

  function readRollbackFiles(cp, fileEntries, allowLocked) {
    const originalDisk = new Map();
    for (const [file, record] of fileEntries) {
      if (record.interrupted || record.oversized) {
        throw codedError('UNDO_CONFLICT', cp.rollback_reason || `文件 ${file} 不可整轮撤回`);
      }
      const fullPath = path.join(root, file);
      const exists = fs.existsSync(fullPath);
      if (record.after_hash === null) {
        if (exists) {
          throw codedError('UNDO_CONFLICT', `文件已变化（${file} 在本轮后被重新创建），不可整轮撤回`);
        }
        originalDisk.set(file, null);
      } else {
        if (!exists) {
          throw codedError('UNDO_CONFLICT', `文件已变化（${file} 已被删除），不可整轮撤回`);
        }
        const diskText = /^components\//i.test(file) ? read(fullPath) : read(asset(root, file));
        if (digest(diskText) !== record.after_hash) {
          throw codedError('UNDO_CONFLICT', `文件已变化（${file} 在本轮后有新修改），不可整轮撤回`);
        }
        if (record.before === null && !allowLocked && /\.html?$/i.test(file) && boardHasLockedElements(diskText)) {
          throw codedError('ELEMENT_LOCKED', `画板 ${file} 内含已锁定元素，请先解锁再整轮撤回`);
        }
        originalDisk.set(file, diskText);
      }
    }
    return originalDisk;
  }

  function executeUndoGroup(data, body, allowLocked) {
    const groupId = body.group_id;
    ensure(validGroupId(groupId), '请提供有效的 group_id');
    ensureSafeSubdir(checkpointsDir, false);
    const full = checkpointFile(groupId);
    ensure(fs.existsSync(full), '找不到对应的轮次检查点：' + groupId);
    const cp = JSON.parse(read(full, MAX_TOTAL_CHECKPOINTS_BYTES));
    ensure(!cp.undone, '该轮次已撤回');
    if (!cp.rollback_available) {
      throw codedError('UNDO_CONFLICT', cp.rollback_reason || '该轮次不可整轮撤回');
    }

    const fileEntries = Object.entries(cp.files || {});
    const originalDisk = readRollbackFiles(cp, fileEntries, allowLocked);
    // 校验不会删光所有顶层画板
    const topAfterRollback = new Set(
      fs.readdirSync(root).filter((n) => /\.html?$/i.test(n)),
    );
    for (const [file, record] of fileEntries) {
      if (!file.includes('/') && /\.html?$/i.test(file)) {
        if (record.before === null) topAfterRollback.delete(file);
        else topAfterRollback.add(file);
      }
    }
    ensure(topAfterRollback.size >= 1, '不能撤回至零块画板');

    const files = fileEntries.map(([file, record]) => [file, record.before]);
    const boards = Object.entries(cp.board_entries || {}).map(([file, entry]) => ({
      file,
      page: entry.before_page ?? null,
      links: entry.before_links ?? [],
    }));
    applyReplay(root, files, boards, originalDisk);

    for (const h of data.history) {
      if (h.group_id === groupId) h.undone = true;
    }
    syncDerivedCursor(data);
    cp.undone = true;
    cp.updated_at = Date.now();
    atomic(full, JSON.stringify(cp));
    return {
      undone_group: groupId,
      affected: {
        action: 'update',
        files: fileEntries.map(([f]) => f),
        targets: [],
      },
    };
  }

  function executeDismissCheckpoint(body) {
    const groupId = body.group_id;
    ensure(validGroupId(groupId), '请提供有效的 group_id');
    if (!ensureSafeSubdir(checkpointsDir, false)) return;
    const full = checkpointFile(groupId);
    if (!fs.existsSync(full)) return;
    const cp = JSON.parse(read(full, MAX_TOTAL_CHECKPOINTS_BYTES));
    cp.dismissed = true;
    cp.updated_at = Date.now();
    atomic(full, JSON.stringify(cp));
  }

  return {
    listCheckpointsSummary, validateCheckpointOwnershipBeforeRun, recordCheckpoint,
    executeDismissCheckpoint, executeUndoGroup,
  };
}
