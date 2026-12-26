import fs from 'node:fs';
import path from 'node:path';

export const repo = path.resolve(import.meta.dirname, '..');
export const tmp = path.join(repo, '.tmp/canvas-tests');
fs.mkdirSync(tmp, { recursive: true });
export function setup(t) {
  const dir = fs.mkdtempSync(path.join(tmp, 'run-'));
  fs.cpSync(path.join(repo, 'examples/room-booking'), path.join(dir, 'rooms'), { recursive: true });
  t.after(() => fs.rmSync(dir, { recursive: true }));
  return dir;
}
