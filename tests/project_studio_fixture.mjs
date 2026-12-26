import { after } from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs';
import path from 'node:path';
import { createHash, randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { createInterface } from 'node:readline';
import { spawn, execFileSync } from 'node:child_process';

const repo = path.resolve(import.meta.dirname, '..');
const bin = process.env.PM_STUDIO_BIN || path.join(repo, 'target/debug/pm-studio');

function write(file, data) {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  fs.writeFileSync(file, typeof data === 'string' ? data : JSON.stringify(data));
}
function call(root, tool, input) {
  return JSON.parse(
    execFileSync(bin, ['--root', root, 'call', tool, '--input', '-'], {
      input: JSON.stringify(input),
      env: { PATH: process.env.PATH, PM_STUDIO_HOST: 'cli' },
    }),
  );
}
function install(root, name = '产品', mode = 'project') {
  call(root, 'project_open', {
    initialize: {
      schema_version: 1,
      id: 'project-' + randomUUID(),
      name,
      mode,
      data_root: 'pm',
      personal_roots: [],
    },
  });
  // 仿照安装器的目录及回执。测试目录中的程序不可执行，界面必须使用正在运行的核心。
  const binary = path.join(
    root,
    '.pm-studio/runtime/bin',
    process.platform === 'win32' ? 'pm-studio.exe' : 'pm-studio',
  );
  write(binary, 'project-local-binary');
  write(path.join(root, '.agents/skills/pm-studio/SKILL.md'), '---\nname: pm-studio\n---\n');
  write(path.join(root, '.pm-studio/setup.json'), {
    schema_version: 1,
    root,
    binary,
    version: 'pm-studio 2.3.2',
    provenance: { binary_sha256: createHash('sha256').update('project-local-binary').digest('hex') },
    verification: { cli: 'passed', mcp: 'passed' },
  });
}

// 产品会把位于 .tmp/ 的路径当作测试残留挡在最近列表与宿主发现之外（命令行显式指定除外）。
// 这里有一批用例专门验证「非显式指定」的最近列表与发现语义，所以夹具根放在 .tmp/ 之外；
// 仍然只写入独立的 PM_STUDIO_HOME，在全部用例结束后只清理当前进程创建的子目录。
const fixtureParent = path.join(repo, '.test-fixtures');
fs.mkdirSync(fixtureParent, { recursive: true });
const fixtures = fs.mkdtempSync(path.join(fixtureParent, 'project-studio-'));
after(() => fs.rmSync(fixtures, { recursive: true, force: true }));
async function start(t, isolate = false) {
  const tmp = path.join(fixtures, 'studio-projects/project-hub');
  fs.mkdirSync(tmp, { recursive: true });
  const dir = fs.mkdtempSync(path.join(tmp, 'case-'));
  const home = path.join(dir, 'recent'),
    root = path.join(dir, 'A 项目'),
    other = path.join(dir, 'B');
  for (const item of [root, other]) fs.mkdirSync(item);
  const launcher = isolate ? path.join(dir, path.basename(bin)) : bin;
  if (isolate) fs.copyFileSync(bin, launcher);
  const child = spawn(launcher, ['studio', '--no-open'], {
    cwd: dir,
    env: {
      ...process.env,
      ...(isolate ? { TMPDIR: dir, TMP: dir, TEMP: dir } : {}),
      HOME: dir,
      USERPROFILE: dir,
      CODEX_HOME: path.join(dir, '.codex'),
      CLAUDE_CONFIG_DIR: path.join(dir, '.claude'),
      PM_STUDIO_HOME: home,
      PM_STUDIO_HOST: 'workbuddy',
      PM_STUDIO_PURPOSE: 'setup_probe',
      PM_STUDIO_TASK_ID: 'foreign',
      PM_STUDIO_RUN_ID: 'foreign',
    },
    stdio: ['ignore', 'pipe', 'inherit'],
  });
  t.after(async () => {
    if (child.exitCode === null && child.signalCode === null) {
      const exit = once(child, 'exit');
      child.kill();
      await exit;
    }
    fs.rmSync(dir, { force: true, recursive: true });
  });
  const { studio } = JSON.parse((await once(createInterface({ input: child.stdout }), 'line'))[0]);
  assert.match(studio, /^http:\/\/127\.0\.0\.1:\d+\/$/);
  const post = async (method, input = {}, status = 200, origin = studio.slice(0, -1)) => {
    const response = await fetch(studio + 'api/' + method, {
      method: 'POST',
      headers: { origin, 'Content-Type': 'application/json' },
      body: JSON.stringify(input),
    });
    const value = await response.json();
    assert.equal(response.status, status, JSON.stringify(value).slice(0, 240));
    return value;
  };
  return { studio, root, other, home, post, launcher, dir, child };
}

export { bin, repo, write, call, install, start, fixtures };
