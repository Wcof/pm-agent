import fs from 'node:fs';
import path from 'node:path';
import { randomUUID } from 'node:crypto';
import { codedError } from './source.mjs';

const LOCK_BUDGET_MS = 3000;
const STALE_DAMAGED_LOCK_MS = 30_000;
const STALE_PID_REUSE_MS = 120_000;

function validGroupId(id) {
  return typeof id === 'string' && /^[a-zA-Z0-9][a-zA-Z0-9._-]{0,63}$/.test(id);
}

function atomic(file, content) {
  fs.mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  const tmp = path.join(path.dirname(file), '.' + randomUUID());
  const mode = fs.lstatSync(file, { throwIfNoEntry: false })?.mode ?? 0o600;
  const fd = fs.openSync(tmp, 'wx', mode);
  try {
    fs.writeFileSync(fd, content);
    fs.fsyncSync(fd);
  } finally {
    fs.closeSync(fd);
  }
  fs.renameSync(tmp, file);
}

function tryOpenLockFile(lockPath, token) {
  const fd = fs.openSync(lockPath, 'wx', 0o600);
  try {
    const payload = JSON.stringify({
      pid: process.pid,
      started_at: Date.now(),
      token,
    });
    fs.writeFileSync(fd, payload);
    fs.fsyncSync(fd);
  } finally {
    fs.closeSync(fd);
  }
}

function releaseLockFile(lockPath, token) {
  try {
    const raw = fs.readFileSync(lockPath, 'utf8');
    const parsed = JSON.parse(raw);
    if (parsed?.token === token) fs.unlinkSync(lockPath);
  } catch {
    /* lock already removed or superseded */
  }
}

function isPidDead(pid) {
  try {
    process.kill(pid, 0);
    return false;
  } catch (err) {
    return err.code === 'ESRCH';
  }
}

function tryReclaimStaleLock(lockPath) {
  let stat;
  try {
    stat = fs.lstatSync(lockPath);
  } catch (err) {
    return err.code === 'ENOENT';
  }
  let raw = '';
  try {
    raw = fs.readFileSync(lockPath, 'utf8');
  } catch (err) {
    return err.code === 'ENOENT';
  }
  const now = Date.now();
  let parsed = null;
  try {
    parsed = raw ? JSON.parse(raw) : null;
  } catch {
    parsed = null;
  }
  if (parsed && Number.isInteger(parsed.pid) && parsed.pid > 0 && typeof parsed.token === 'string') {
    const dead = isPidDead(parsed.pid);
    const pidReused = !dead && Number.isFinite(parsed.started_at) && now - parsed.started_at > STALE_PID_REUSE_MS;
    if (!dead && !pidReused) return false;
    try {
      const stat2 = fs.lstatSync(lockPath);
      const parsed2 = JSON.parse(fs.readFileSync(lockPath, 'utf8'));
      if (stat2.ino === stat.ino && parsed2?.token === parsed.token) {
        fs.unlinkSync(lockPath);
        return true;
      }
    } catch (err) {
      if (err.code === 'ENOENT') return true;
    }
    return false;
  }
  if (now - stat.mtimeMs > STALE_DAMAGED_LOCK_MS) {
    try {
      const stat2 = fs.lstatSync(lockPath);
      if (stat2.ino === stat.ino) {
        fs.unlinkSync(lockPath);
        return true;
      }
    } catch (err) {
      if (err.code === 'ENOENT') return true;
    }
  }
  return false;
}

const syncSleepBuffer = new Int32Array(new SharedArrayBuffer(4));
function sleepSync(ms) {
  if (ms <= 0) return;
  Atomics.wait(syncSleepBuffer, 0, 0, ms);
}

function acquireLockSync(lockPath, budgetMs = LOCK_BUDGET_MS) {
  const token = randomUUID();
  const deadline = Date.now() + budgetMs;
  let delay = 15;
  while (true) {
    try {
      tryOpenLockFile(lockPath, token);
      return token;
    } catch (err) {
      if (err.code !== 'EEXIST') throw err;
      if (tryReclaimStaleLock(lockPath)) continue;
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw codedError('WORKSPACE_BUSY', '画布正在被其他操作写入，请稍后重试');
      }
      sleepSync(Math.min(delay, remaining));
      delay = Math.min(60, delay * 2);
    }
  }
}

async function acquireLockAsync(lockPath, budgetMs = LOCK_BUDGET_MS) {
  const token = randomUUID();
  const deadline = Date.now() + budgetMs;
  let delay = 15;
  while (true) {
    try {
      tryOpenLockFile(lockPath, token);
      return token;
    } catch (err) {
      if (err.code !== 'EEXIST') throw err;
      if (tryReclaimStaleLock(lockPath)) continue;
      const remaining = deadline - Date.now();
      if (remaining <= 0) {
        throw codedError('WORKSPACE_BUSY', '画布正在被其他操作写入，请稍后重试');
      }
      const waitMs = Math.min(delay, remaining);
      await new Promise((resolve) => setTimeout(resolve, waitMs));
      delay = Math.min(60, delay * 2);
    }
  }
}

export { LOCK_BUDGET_MS, acquireLockAsync, acquireLockSync, atomic, releaseLockFile, validGroupId };
