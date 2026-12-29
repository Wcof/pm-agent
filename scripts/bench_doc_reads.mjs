// 在同一份合成项目上交替运行两个本地发布版。计时包含 CLI 启动与输出传输。
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { performance } from 'node:perf_hooks'

const [before, after, count = '20'] = process.argv.slice(2)
const rounds = Number(count)
assert.ok(before && after && Number.isSafeInteger(rounds) && rounds > 0,
  'node scripts/bench_doc_reads.mjs BEFORE AFTER [ROUNDS]')
const binaries = [before, after].map(path => resolve(path))
const sha = bytes => createHash('sha256').update(bytes).digest('hex')
const hashes = binaries.map(path => sha(readFileSync(path)))
assert.notEqual(hashes[0], hashes[1], '对照程序内容相同，请先核对两个发布版')
const output = resolve('.tmp/evals/doc-reads')
mkdirSync(output, { recursive: true })
const dir = mkdtempSync(join(output, 'run-'))
const env = { ...process.env, PM_STUDIO_HOME: join(dir, 'home') }
const path = 'pm/artifacts/prd.md'
const report = { binaries, hashes, rounds, platform: process.platform, arch: process.arch, cases: {} }
console.log(dir, hashes)

function call(bin, root, command, input) {
  const options = { env, timeout: 60000, maxBuffer: 64 * 1024 * 1024, input: JSON.stringify(input) }
  const start = performance.now()
  const run = spawnSync(bin, ['--root', root, 'call', command, '--input', '-'], options)
  const ms = performance.now() - start
  assert.ifError(run.error)
  assert.equal(run.status, 0, run.stderr.toString())
  return { ms, bytes: run.stdout }
}

function sample(root, name, command, input) {
  const run = i => call(binaries[i], root, command, input)
  // 两边都预热，首次打开时创建的对比基线不计时。
  run(0)
  const expected = run(1).bytes
  const times = [[], []]
  for (let round = 0; round < rounds; round++) {
    for (const i of round % 2 ? [1, 0] : [0, 1]) {
      const { ms, bytes } = run(i)
      assert.ok(expected.equals(bytes), name + ' 输出不一致')
      times[i].push(ms)
    }
  }
  const percentiles = times.map(values => {
    const sorted = [...values].sort((a, b) => a - b)
    return [0.5, 0.75, 0.95].map(p => sorted[Math.ceil(rounds * p) - 1])
  })
  const factor = percentiles[0][0] / percentiles[1][0]
  report.cases[name] = { command, input, outputSha256: sha(expected), times, percentiles, factor }
  console.log(name, percentiles.map(row => row.map(ms => ms.toFixed(2))), factor.toFixed(2))
  writeFileSync(join(dir, 'report.json'), JSON.stringify(report, null, 2))
}

function project(name, body) {
  const root = join(dir, name)
  mkdirSync(root)
  call(binaries[0], root, 'project_open', { initialize: {
    schema_version: 1, id: name, name, mode: 'project', data_root: 'pm',
  } })
  mkdirSync(join(root, 'pm/artifacts'), { recursive: true })
  writeFileSync(join(root, path), '# 门店撤单\n## [returns] 退款流程\n<!-- pm:board=return.html -->\n同一订单只退一次。\n' + body)
  return root
}

const repeat = (n, fn) => Array.from({ length: n }, (_, i) => fn(i)).join('')
const cases = (n, unique) => repeat(n, i => '## 异常处理' + (unique ? i : '') + '\n订单 ' + i + ' 重试时沿用原凭证。\n')
const slice = { path, mode: 'slice', board: 'return.html' }
const mixed = project('mixed', repeat(24, i => [
  '## 页面 ' + i, '<!-- pm:board=order-' + i + '.html -->',
  '提交撤单前按 R' + (100 + i) + ' 核对原凭证。',
  '### [R' + (100 + i) + '-return] 处理重复申请',
  '- status: decided', '- source_refs: store', '- actor: 收银员',
  '- precondition: 已支付', '- decision: 同一订单只退一次',
  '- effect: 生成退款凭证', '- failure: 重复申请时展示原凭证', '',
].join('\n')))
sample(mixed, 'mixed-slice', 'doc_read', { ...slice, board: 'order-12.html' })
sample(mixed, 'mixed-context', 'context_search', { query: '优化退款流程', limit: 8, budget: 4000 })
for (const [name, size, unique] of [['short', 12, true], ['unique', 2200, true], ['repeated', 2200, false]]) {
  const root = project(name, cases(size, unique))
  sample(root, name + '-slice', 'doc_read', slice)
}
const tables = project('tables', repeat(1200, i => '\n用例 ' + i + '\n\n| 操作 | 预期 |\n|---|---|\n| 重试 | 保留原凭证 |\n') +
  '\n| ID | 端 | 功能 | 关联 |\n|---|---|---|---|\n| F01 | Web | 退款 | prd:#returns |\n')
sample(tables, 'tables-open', 'project_open', {})
sample(tables, 'tables-features', 'doc_read', { path, mode: 'features' })
sample(tables, 'tables-context', 'context_search', { query: '优化退款流程', limit: 8, budget: 4000 })
sample(tables, 'tables-impact', 'change_impact', { feature_id: 'F01' })
assert.deepEqual(binaries.map(path => sha(readFileSync(path))), hashes)
