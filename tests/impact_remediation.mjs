// G3. 每个入口独立创建门店项目，保存三份状态与原始 CLI、stdio 回执。
import assert from 'node:assert/strict'
import { spawn, spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { once } from 'node:events'
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { createInterface } from 'node:readline'
import test from 'node:test'
import { createRequire } from 'node:module'
import { pathToFileURL } from 'node:url'

const binary = resolve(process.env.PM_STUDIO_BIN || 'target/debug/pm-studio')
const output = resolve(process.env.PM_STUDIO_G3_OUTPUT || '.tmp/evals/g3')
const hash = path => createHash('sha256').update(readFileSync(path)).digest('hex')
const save = (path, value) => writeFileSync(path, JSON.stringify(value, null, 2) + '\n')
const directory = 'pm/artifacts/prototype'
const feature = 'pm/artifacts/feature-list.md'
const flow = 'pm/artifacts/flow.md'
const prd = 'pm/artifacts/prd.md'
const rules = 'pm/artifacts/prd.rules.json'
const shift = 'pm/artifacts/shift.md'
const page = directory + '/return.html'
const queries = {
  feature: { feature_id: 'F01' },
  flow: { flow_id: 'checkout', node_id: 'pay' },
  prd: { doc_path: prd, anchor: 'sec-return' },
  prototype: { target_pages: ['return'], selector: '#unknown' },
}
const expectedChanges = { feature: [feature], flow: [flow], prd: [prd, rules], prototype: [page] }
const expectedLinks = [
  'feature:F01', 'feature:F02', 'feature:F03', 'feature:F04', 'node:checkout:pay', 'flow:checkout',
  'rule:R01-return', 'section:sec-return', 'page:return', 'case:spec:refund-once', 'case:spec:refund-failed',
]
const examples = [
  { id: 'refund-once', field: 'effect', expected: '原流水不改，新增一条返还流水' },
  { id: 'refund-failed', field: 'failure', expected: '支付未撤销时不得新增流水' },
]
const oldDiagram = '### 交接班旧图\n```mermaid\nflowchart LR\n  A[交班] --> B[接班]\n```\n'
const checkout = [
  '```mermaid', 'flowchart LR', '  %% pm:node=enter',
  '  %% pm:node=pay features=F01,F02,F03 rules=R01-return boards=return.html',
  '  %% pm:node=ghost features=F04', '  enter[进店] --> pay[结算]', '```', '',
].join('\n')
const ruleBody = [
  '- status: decided', '- source_refs: store', '- actor: 收银员', '- precondition: 已支付',
  '- decision: 7 天内撤单退回已消费积分', '- effect: 原流水不改，新增一条返还流水',
  '- failure: 支付未撤销时不得新增流水', '',
].join('\n')
const materials = {
  [feature]: `---
doc_type: feature-list
template: feature-list
---
# 门店
## 功能清单
| ID | 端 | 模块 | 功能 / 子功能 | 一句话说明 | 优先级 | 关联 | 状态 |
| --- | --- | --- | --- | --- | --- | --- | --- |
| F01 | Web | 收银 | 撤单返积分 | 取消支付 | P0 | board:return.html; rules:R01-return; prd:#sec-return; node:checkout:pay; next:F02 | 本期 |
| F02 | Web | 库存 | 库存回补 | 恢复库存 | P0 | next:F03 | 本期 |
| F03 | 通用 | 积分 | 退回积分 | 退回抵付 | P0 | next:F04 | 本期 |
| F04 | 通用 | 财务 | 记账 | 只新增一条流水 | P0 | prev:F02; node:checkout:ghost | 本期 |
| F99 | Web | 排班 | 员工排班 | 调班 | P1 | board:return.html | 本期 |
`,
  [flow]: '---\ndoc_type: business-flow\ntemplate: business-flow\n---\n# 门店流程\n## [all] 营业\n' +
    '### [checkout] 收银\n' + checkout + oldDiagram,
  [prd]: '---\ndoc_type: prd\nrule_contract_path: pm/artifacts/prd.rules.json\n---\n# 门店\n' +
    '## [sec-return] 撤单\n<!-- pm:board=return.html -->\n撤单执行 `R01-return`。\n## [R01-return] 退回积分\n' + ruleBody,
  [shift]: '# 排班\n## [roster] 排班交接 <!-- pm:locked -->\n店长复核后交班。\n',
}
const sources = {
  'index.html': '<title>首页</title><a href="return.html">退货</a>',
  'return.html': '<html><head><title>退货页</title></head><body><a href="index.html">返回首页</a>' +
    '<button id="cancel">撤单返积分</button><span id="locked" style="--pm-locked:1">交接班</span></body></html>',
  'shift.html': '<title>排班</title><h1>店长复核</h1>',
}

function fixture(entry) {
  mkdirSync(output, { recursive: true })
  const dir = mkdtempSync(join(output, entry + '-'))
  const project = join(dir, 'project')
  const source = join(dir, 'source')
  mkdirSync(project)
  mkdirSync(source)
  for (const [name, body] of Object.entries(sources)) writeFileSync(join(source, name), body)
  const file = path => join(project, path)
  const read = path => readFileSync(file(path), 'utf8')
  const log = event => appendFileSync(join(dir, 'events.jsonl'), JSON.stringify(event) + '\n')
  const argv = ['--root', project]
  const sha256 = hash(binary)
  save(join(dir, 'identity.json'), { binary, sha256, node: process.version, test: hash(new URL(import.meta.url)) })
  save(join(dir, 'oracle.json'), { query: queries[entry], changes: expectedChanges[entry], expectedLinks,
    excludeFromRequired: 'feature:F99', missing: 'node:checkout:ghost', examples, passed: [true, false, true] })
  function call(tool, input = {}, failure) {
    const args = [...argv, 'call', tool, '--input', '-']
    const { status, stdout, stderr, error } = spawnSync(binary, args, {
      input: JSON.stringify(input), encoding: 'utf8', timeout: 15000, maxBuffer: 8 * 1024 * 1024,
    })
    log({ args, input, status, stdout, stderr })
    assert.ifError(error)
    if (failure) {
      assert.notEqual(status, 0, tool + ' 应阻止无权或过期写入')
      const value = JSON.parse(stderr)
      assert.match(value.code, failure, stderr)
      return value
    }
    assert.equal(status, 0, tool + ' ' + stderr)
    return JSON.parse(stdout)
  }
  let op = 0
  const revision = () => call('project_open').revision
  const write = (tool, input) => call(tool, { operation_id: 'write-' + ++op, expected_revision: revision(), input })
  const status = () => call('artifact_status', { id: 'spec', verbose: true })
  function digests() {
    const files = [...Object.keys(materials), rules, ...Object.keys(sources).map(name => directory + '/' + name)]
    return Object.fromEntries([
      ...files.map(path => [path, hash(file(path))]),
      ...Object.keys(sources).map(name => ['source/' + name, hash(join(source, name))]),
    ])
  }
  return { dir, source, file, read, call, revision, write, status, digests, log, argv, sha256 }
}

async function withMcp(f, check) {
  const proc = spawn(binary, [...f.argv, 'serve'], { stdio: ['pipe', 'pipe', 'pipe'] })
  const exit = once(proc, 'exit')
  proc.stderr.on('data', bytes => f.log({ stderr: bytes.toString() }))
  const lines = createInterface({ input: proc.stdout })[Symbol.asyncIterator]()
  let id = 0
  async function send(method, params, notify = false) {
    const request = { jsonrpc: '2.0', id: notify ? undefined : ++id, method, params }
    f.log({ request })
    proc.stdin.write(JSON.stringify(request) + '\n')
    if (notify) return
    const { value } = await lines.next()
    const response = JSON.parse(value)
    f.log({ response })
    assert.equal(response.id, id)
    assert.equal(response.error, undefined)
    return response.result
  }
  const timeout = setTimeout(() => proc.kill(), 60000)
  try {
    const init = await send('initialize', { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'g3', version: '1' } })
    assert.equal(init.serverInfo.name, 'pm-studio')
    await send('notifications/initialized', {}, true)
    await check(async (name, input) => {
      const result = await send('tools/call', { name, arguments: input })
      assert.notEqual(result.isError, true, result.content[0].text)
      return JSON.parse(result.content[0].text)
    })
  } finally {
    proc.stdin.end()
    const [code] = await exit
    clearTimeout(timeout)
    assert.equal(code, 0)
    assert.equal(hash(binary), f.sha256, '本轮程序发生变化，需重跑')
  }
}

function setup(f) {
  f.call('project_open', { initialize: {
    schema_version: 1, id: 'shop', name: '门店', mode: 'project', data_root: 'pm', personal_roots: [],
  } })
  f.call('project_adopt_scan', { action: 'bind', mode: 'html_prototype', source_root: f.source })
  f.call('project_adopt_scan', { action: 'ingest_html' })
  const body = '隔离门店假设，7 天内撤单退回已消费积分，失败不记流水。'
  writeFileSync(f.file('store.md'), body)
  f.call('changes_prepare', {
    operation_id: 'setup', expected_revision: f.revision(), reason: '撤单返积分对照材料', auto_apply: true,
    artifacts: Object.entries(materials).map(([path, content]) => ({ path, content })),
    records: [{ schema_version: 1, id: 'store', title: '门店合成样例', kind: 'source', status: 'proposed',
      source_refs: [], relations: [], rationale: '', revisit_when: null, body,
      source: { kind: 'project_document', locator: 'store.md', captured_at: '2026-12-26', published_at: null, access_status: 'obtained' },
    }],
  })
  const compile = f.call('doc_compile_contract', { path: prd, write: true })
  assert.equal(compile.rule_count, 1)
  assert.equal(compile.path, rules)
  f.write('artifact_register', {
    id: 'spec', kind: 'document', path: prd, inputs: ['store'], checks: [], rule_contract: rules,
    input_digests: { store: f.call('context_read', { id: 'store' }).digest }, supporting_files: [feature, flow, page],
    business_rules: [{ id: 'R01-return', source_refs: ['store'], status: 'decided', actor: '收银员', precondition: '已支付',
      decision: '7 天内撤单退回已消费积分', effect: '原流水不改，新增一条返还流水', failure: '支付未撤销时不得新增流水',
      success_case: 'refund-once', failure_case: 'refund-failed', no_failure_reason: null }],
    verification_cases: examples.map(({ id, field, expected }) => ({ id, check: 'business_review',
      procedure: '在 PRD 对照撤单规则的 ' + field + ' 字段', covers: ['rule:R01-return'], expected: { value: true },
      assertions: [{ id: 'value', pointer: '/value', operator: 'equal', operand: { kind: 'literal', value: expected } }],
    })),
  })
}

function verifyDocument(f, phase) {
  const dir = 'pm/artifacts/.evidence/spec/' + phase
  mkdirSync(f.file(dir), { recursive: true })
  const { artifact_digest, verification_digest } = f.status().manifest
  const identity = { target_digest: artifact_digest, verification_digest, executor: 'g3-document-read' }
  const check = 'business_review'
  const results = examples.map(({ id, field, expected }) => {
    const prefix = '- ' + field + ': '
    const quote = f.read(prd).split('\n').find(line => line.startsWith(prefix))
    const value = quote.slice(prefix.length)
    const observations = { value, citations: [{ path: prd, quote }], rationale: '对照隔离项目的预设条文，逐字核对正反两种处理。' }
    const path = dir + '/' + id + '.json'
    save(f.file(path), { schema_version: 1, ...identity, case_id: id, observations, errors: [], attachments: [] })
    assert.equal(value, expected)
    return { case_id: id, actual: { value: value === expected }, evidence: [path] }
  })
  const report = dir + '/report.json'
  save(f.file(report), { schema_version: 2, ...identity, check, results })
  f.write('artifact_check', { id: 'spec', reports: [{ target_digest: artifact_digest, check, executor: identity.executor,
    status: 'passed', evidence: [report], limitations: ['仅验证合成文档条文，不代表整轮交付、独立评审、浏览器或人工验收'] }] })
}

function editDocument(f, entry) {
  const path = expectedChanges[entry][0]
  const model = f.call('doc_read', { path, mode: entry === 'feature' ? 'features' : 'outline' })
  const change = {
    feature: { action: 'edit_table_cell', anchor: model.feature_anchor, table_index: model.feature_table_index,
      row: 0, column: 4, value: '取消支付并退积分' },
    flow: { action: 'replace_section', anchor: 'all', content: oldDiagram + '### [checkout] 收银复核\n' +
      checkout.replace('pay[结算]', 'pay[结算] --> audit[复核返还]') },
    prd: { action: 'replace_section', anchor: 'R01-return', content: ruleBody.replace('7 天', '15 天') },
  }[entry]
  const input = { path, expected_digest: model.file_digest, ...change }
  const result = f.call('doc_edit', input)
  assert.equal(result.changed, true)
  if (entry === 'prd') {
    assert.equal(result.contract_sync.synced, true)
    assert.equal(JSON.parse(f.read(rules))[0].decision, '15 天内撤单退回已消费积分')
  }
  assert.ok(f.read(path).includes({ feature: '取消支付并退积分', flow: 'audit[复核返还]', prd: '15 天内撤单' }[entry]))
  const current = f.digests()
  const stale = entry === 'feature' ? { value: '并发覆盖' } : { content: '并发覆盖' }
  f.call('doc_edit', { ...input, ...stale }, /^REVISION_CONFLICT$/)
  assert.deepEqual(f.digests(), current)
  return () => {
    const undo = f.call('doc_edit', { path, action: 'undo' })
    assert.equal(undo.undone, true)
    if (entry === 'prd') assert.equal(undo.contract_sync.synced, true)
  }
}

function editPage(f) {
  const file = 'return.html'
  const { revision, fingerprint, hash } = f.call('design_read', { directory, file })
  const input = { directory, schema_version: 1, revision, fingerprint }
  const edit = { action: 'edit', file, selector: '#cancel', text: '撤单并退还抵付积分', hash }
  f.call('design_edit', { ...input, change: { ...edit, selector: '#locked' } }, /^ELEMENT_LOCKED$/)
  const result = f.call('design_edit', { ...input, change: { action: 'batch', ops: [edit] } })
  assert.equal(result.rollback_available, true)
  assert.match(f.read(page), /撤单并退还抵付积分/)
  const current = f.digests()
  // M7 在宿主全局修订和文件摘要校验中均使用 INVALID_INPUT，必须区分相应的并发原因。
  const conflict = f.call('design_edit', { ...input, change: { ...edit, text: '并发覆盖' } }, /^INVALID_INPUT$/)
  assert.match(conflict.message, /已有其他修改，请刷新后重试/)
  const stale = f.call('design_edit', { directory, schema_version: 1, scope: 'file', file_hashes: { [file]: hash },
    change: { ...edit, text: '过期摘要覆盖' } }, /^INVALID_INPUT$/)
  assert.match(stale.message, /原稿已变化，请重新选择元素/)
  assert.deepEqual(f.digests(), current)
  return () => {
    const undo = f.call('design_edit', { directory, schema_version: 1,
      revision: result.revision, fingerprint: result.fingerprint,
      change: { action: 'undoGroup', group_id: result.group_id } })
    assert.equal(undo.undone_group, result.group_id)
  }
}

function checkLinks(impact, entry) {
  const links = [...impact.required, ...impact.direct, ...impact.indirect]
  assert.equal(new Set(links).size, links.length)
  for (const link of expectedLinks) assert.ok(links.includes(link), '未追到 ' + link)
  assert.ok(!impact.required.includes('feature:F99'))
  assert.ok(impact.warnings.some(item => item.includes(feature) && item.includes('node:checkout:ghost')))
  assert.ok(impact.coverage)
  const reached = new Set(impact.required)
  for (const { from, to, source } of impact.paths) {
    assert.ok(reached.has(from) && !reached.has(to) && source, '无出处或重复的路径 ' + from + ' → ' + to)
    reached.add(to)
  }
  assert.deepEqual(reached, new Set(links))
  if (entry === 'prototype') {
    assert.equal(impact.selection_scope, 'page')
    assert.ok(impact.warnings.some(item => item.includes('选区')))
  }
  const imported = impact.source_pages.find(item => item.page === 'return')
  assert.equal(imported.registered, false)
  assert.match(imported.status, /未登记/)
}

async function capture(f, mcp, entry, phase) {
  const revision = f.revision()
  const impact = f.call('change_impact', queries[entry])
  const status = f.status()
  const files = f.digests()
  const { diagrams } = f.call('doc_read', { path: flow, mode: 'flows' })
  const { features } = f.call('doc_read', { path: feature, mode: 'features' })
  const shiftRow = features.find(item => item.id === 'F99')
  const snapshot = { revision, files, impact, status, diagrams, shiftRow }
  save(join(f.dir, phase + '.json'), snapshot)
  assert.deepEqual(await mcp('change_impact', queries[entry]), impact)
  assert.deepEqual(await mcp('artifact_status', { id: 'spec', verbose: true }), status)
  assert.equal(f.revision(), revision)
  assert.equal(status.current, phase !== 'changed')
  assert.equal(status.passed, phase !== 'changed')
  checkLinks(impact, entry)
  assert.deepEqual(impact.verification_cases.map(item => item.artifact_id + ':' + item.id).sort(),
    ['spec:refund-failed', 'spec:refund-once'])
  const decision = impact.business_rules.find(rule => rule.id === 'R01-return').decision
  assert.equal(decision, entry === 'prd' && phase === 'changed' ? null : '7 天内撤单退回已消费积分')
  assert.equal(impact.source_pages.find(item => item.page === 'return').source_sha256, files['source/return.html'])
  const index = entry === 'flow' && phase === 'changed' ? 1 : 0
  const old = diagrams[1 - index]
  assert.equal(old.granularity, 'section')
  assert.equal(old.flow_id, null)
  assert.deepEqual(old.nodes, [])
  const active = diagrams[index]
  assert.equal(active.flow_id, 'checkout')
  assert.equal(active.granularity, 'node')
  assert.equal(active.title, index ? '收银复核' : '收银')
  const enter = active.nodes.find(item => item.key === 'checkout:enter')
  assert.equal(enter.exists, true)
  assert.deepEqual(enter.boards || [], [])
  const pay = active.nodes.find(item => item.key === 'checkout:pay')
  assert.equal(pay.stable, true)
  assert.deepEqual(pay.features, ['F01', 'F02', 'F03'])
  assert.deepEqual(pay.rules, ['R01-return'])
  assert.equal(active.nodes.find(item => item.id === 'ghost').exists, false)
  assert.equal(shiftRow.name, '员工排班')
  return snapshot
}

const memoryQuery=(f,query,extra={})=>f.call('context_search',{query,limit:15,budget:3000,...extra})
const memoryRecord=(id,kind,body,source_refs,relations=[],status='accepted')=>({
  schema_version:1,id,title:body,body,kind,status,source_refs,relations,rationale:'门店项目合成业务材料',
})
const remember=(f,operation_id,records)=>f.call('changes_prepare',{
  operation_id,expected_revision:f.revision(),reason:'记录本次明确口径及范围',auto_apply:true,records,
})

test('K05、K13　无编号找到退款的原稿、决定和未决事项，四个入口各自反查', async t=>{
  const f=fixture('recall');t.diagnostic(f.dir);setup(f)
  // 业务原稿只使用“撤单”，显式保存项目术语，查询不用自行猜测两个词是否同义。
  remember(f,'meaning',[
    memoryRecord('glossary','concept','本店所说的退款指已结算订单撤单',['store']),
    memoryRecord('once','decision','每笔订单只退回一次会员积分',['store']),
    memoryRecord('expiry','decision','已过期积分是否退回仍需决定',['store'],[],'proposed'),
  ])
  const revision=f.revision()
  const query='优化退款流程', args={query,limit:15,budget:3000}
  const fresh=memoryQuery(f,query)
  const check=(result,root)=>{
    const {objects,matches,gaps,records}=result.navigation
    if(root)assert.ok(matches.includes(root),JSON.stringify(matches))
    for(const expected of expectedLinks)assert.ok(objects.includes(expected),expected+' 不在 '+JSON.stringify(objects))
    assert.ok(!matches.includes('feature:F99'));assert.ok(!objects.includes('feature:F99')||root==='page:return')
    assert.ok(gaps.some(g=>g.includes('ghost')))
    assert.equal(records.once.state,'accepted');assert.equal(records.expiry.state,'pending');assert.equal(records.store.basis,'observed')
  }
  check(fresh)
  save(join(f.dir,'cold.json'),fresh)
  await withMcp(f,async mcp=>{
    assert.deepEqual(await mcp('pm_tool_call',{name:'context_search',arguments:args}),fresh)
    for(const key of ['feature:F01','node:checkout:pay','rule:R01-return','section:sec-return','page:return']) {
      const result=memoryQuery(f,key);check(result,key)
      assert.deepEqual(await mcp('pm_tool_call',{name:'context_search',arguments:{...args,query:key}}),result)
    }
  })
  const small=memoryQuery(f,query,{limit:1,budget:256})
  assert.ok(small.truncated);assert.ok(small.navigation.unread.includes('expiry'))
  assert.equal(small.hits[0].id,'once');assert.equal(f.revision(),revision)
  const request=f.write('task_start',{id:'fresh',contract:{goal:query,interaction:'discuss',scope:'project',strategy:'model_first',
    artifacts:[],acceptance:['检查积分'],authorization_basis:'仅合成门店',context_refs:[]}})
  check(request.context);assert.deepEqual(request.task.inputs,{})
  check(f.call('task_resume',{id:'fresh'}).context)
})

for (const entry of Object.keys(queries)) {
  test('G3 ' + entry + ' 反查、局部修改、冲突、证据过期与恢复', async t => {
    const f = fixture(entry)
    t.diagnostic(f.dir)
    setup(f)
    verifyDocument(f, 'before')
    await withMcp(f, async mcp => {
      const before = await capture(f, mcp, entry, 'before')
      f.call('doc_edit', { path: shift, action: 'replace_section', anchor: 'roster', content: '删除复核' }, /^CLAUSE_LOCKED$/)
      assert.deepEqual(f.digests(), before.files)
      const undo = entry === 'prototype' ? editPage(f) : editDocument(f, entry)
      const changed = await capture(f, mcp, entry, 'changed')
      assert.notEqual(changed.revision, before.revision)
      assert.deepEqual(changed.shiftRow, before.shiftRow)
      const diff = Object.keys(before.files).filter(path => changed.files[path] !== before.files[path])
      assert.deepEqual(diff, expectedChanges[entry])
      undo()
      assert.deepEqual(f.digests(), before.files)
      verifyDocument(f, 'restored')
      const restored = await capture(f, mcp, entry, 'restored')
      assert.deepEqual(restored.files, before.files)
      assert.deepEqual(restored.impact, before.impact)
      assert.deepEqual(restored.shiftRow, before.shiftRow)
    })
  })
}

test('L4 改期限时中断、接续及定向撤回，保留并发编辑和锁定内容', async t => {
  const f = fixture('period')
  t.diagnostic(f.dir)
  const file = 'return.html'
  const pageSource = sources[file].replace('撤单返积分', '7 天内撤单返积分').replace('</body>', `
    <input type="number" id="days"><output id="result"></output>
    <script>document.querySelector('#cancel')?.addEventListener('click', e => {
      const limit = Number(e.target.textContent.split(' ')[0]);
      document.querySelector('#result').textContent = Number(document.querySelector('#days').value) <= limit ? '可撤单' : '已超期';
    })</script></body>`)
  writeFileSync(join(f.source, file), pageSource)
  const cases = { original: ['可撤单', '已超期', '已超期', '已超期'], extended: ['可撤单', '可撤单', '可撤单', '已超期'] }
  const days = [7, 8, 15, 16]
  save(join(f.dir, 'oracle.json'), { days, cases, unchanged: [feature, flow, shift], removed: '#cancel' })
  setup(f)
  verifyDocument(f, 'before')
  const period = (id,days,from,previous) => memoryRecord(id,'decision',days+' 天内撤单退回已消费积分',[from],
    previous?[{kind:'supersedes',target:previous}]:[])
  remember(f,'period-before',[period('period-7',7,'store')])
  const activePeriod = () => memoryQuery(f,'撤单期限').hits.filter(h=>h.record.kind==='decision').map(h=>h.id)
  assert.deepEqual(activePeriod(),['period-7'])
  const before = f.digests()
  const { chromium } = createRequire(import.meta.url)(process.env.PM_STUDIO_PLAYWRIGHT || 'playwright')
  const browser = await chromium.launch({ channel: process.env.PM_STUDIO_BROWSER || 'chromium' })
  t.after(() => browser.close())
  const tab = await browser.newPage()
  async function open() {
    await tab.goto(pathToFileURL(f.file(directory + '/index.html')).href)
    await tab.getByText('退货').click()
    assert.equal(await tab.locator('#locked').textContent(), '交接班')
  }
  async function check(stage, expected) {
    await open()
    const observed = []
    for (const day of days) {
      await tab.fill('#days', String(day))
      await tab.click('#cancel')
      observed.push(await tab.textContent('#result'))
    }
    save(join(f.dir, stage + '.json'), { observed, files: f.digests(), status: f.status() })
    assert.deepEqual(observed, expected)
  }
  const change = op => {
    const { revision, fingerprint, hash } = f.call('design_read', { directory, file })
    return f.call('design_edit', { directory, schema_version: 1, revision, fingerprint,
      change: { action: 'batch', ops: [{ action: 'edit', file, selector: '#cancel', hash, ...op }] } })
  }
  const section = (anchor, content) => f.call('doc_edit', { action: 'replace_section', path: prd,
    expected_digest: f.call('doc_read', { path: prd, mode: 'outline' }).file_digest, anchor, content })
  await check('before', cases.original)
  const risk = () => f.call('change_impact', { target_pages: ['return'], change_kind: 'ui_only' }).review_policy
  assert.equal(risk().state, 'unknown')
  const paint = change({ style: { color: '#123456' } })
  assert.deepEqual(Object.keys(before).filter(k => before[k] !== f.digests()[k]), [page])
  assert.equal(f.status().passed, false)
  await open()
  assert.equal(await tab.locator('#cancel').evaluate(el => getComputedStyle(el).color), 'rgb(18, 52, 86)')
  assert.equal(risk().state, 'exempt')
  f.call('design_edit', { directory, schema_version: 1, revision: paint.revision, fingerprint: paint.fingerprint,
    change: { action: 'undoGroup', group_id: paint.group_id } })
  assert.deepEqual(f.digests(), before)
  const original = f.read(prd)
  const request = {...memoryRecord('new-request','source','明确要求把撤单期限改为 15 天',[],[],'proposed'),
    source:{kind:'user_statement',locator:'fixture/period/extension',captured_at:'2026-12-26',access_status:'obtained'}}
  remember(f,'extend',[request,period('period-15',15,'new-request','period-7')])
  const periodImpact = f.call('change_impact', { changed_files: ['period-15'] })
  assert.deepEqual(periodImpact.artifacts, [])
  assert.deepEqual(periodImpact.rule_links, [])
  assert.deepEqual(periodImpact.source_candidates, [{ artifact_id: 'spec', kind: 'document', path: prd,
    rule_id: 'R01-return', success_case: 'refund-once', failure_case: 'refund-failed' }])
  assert.deepEqual(activePeriod(),['period-15'])
  assert.equal(f.call('context_read',{id:'period-7'}).record.status,'superseded')
  assert.ok(memoryQuery(f,'撤单期限',{include_history:true}).hits.some(h=>h.id==='period-7'))
  const latest = f.call('context_read',{id:'period-15'}).record
  const extended = ruleBody.replace('7 天内撤单退回已消费积分',latest.body).replace('source_refs: store','source_refs: new-request')
  assert.equal(section('R01-return', extended).contract_sync.synced, true)
  // 每次 call 均开启新进程。此刻已提交文档与规则，页面尚未提交。
  assert.equal(JSON.parse(f.read(rules))[0].decision, '15 天内撤单退回已消费积分')
  assert.equal(f.status().current, false)
  assert.deepEqual(activePeriod(),['period-15'])
  assert.deepEqual(JSON.parse(f.read(rules))[0].source_refs,latest.source_refs)
  await check('interrupted', cases.original)
  const comment = '营业结束后由店长复核。'
  section('sec-return', '<!-- pm:board=return.html -->\n撤单执行 `R01-return`。\n' + comment)
  assert.equal(section('R01-return', extended).changed, false)
  change({ text: '15 天内撤单返积分' })
  await check('changed', cases.extended)
  assert.equal(risk().required, true)
  assert.equal(f.status().passed, false)
  remember(f,'withdraw-extension',[period('period-restored',7,'store','period-15')])
  assert.deepEqual(activePeriod(),['period-restored'])
  section('R01-return', original.slice(original.indexOf('- status:')))
  change({ text: '7 天内撤单返积分' })
  await check('restored', cases.original)
  assert.equal(f.read(prd), original.replace('撤单执行 `R01-return`。', '撤单执行 `R01-return`。\n' + comment))
  assert.deepEqual(Object.keys(before).filter(k => before[k] !== f.digests()[k]), [prd])
  assert.equal(f.status().current, false)
  // 隔离样例指定移除操作入口。业务承诺的去留另由 L1 核对。
  const entryImpact = () => f.call('change_impact', {target_pages:['return'], selector:'#cancel', change_kind:'ui_only'})
  assert.deepEqual(entryImpact().control_gaps,[])
  change({ action: 'delete' })
  await open()
  assert.equal(await tab.locator('#cancel').count(), 0)
  assert.equal(await tab.getByRole('button', { name: /撤单/ }).count(), 0)
  assert.equal(await tab.textContent('#result'), '')
  const removed = entryImpact()
  assert.deepEqual(removed.control_gaps,[{page:'return', selector:'#cancel', state:'missing_in_source'}])
  assert.ok(removed.warnings.some(w=>w.includes('不代表取消功能')))
  assert.ok(removed.business_rules.some(r=>r.id==='R01-return'))
  assert.equal(f.digests()[shift], before[shift])
  assert.equal(f.digests()['source/' + file], before['source/' + file])
})

test('A5 同名对象跨项目不复用纠正，撤销后不再作为规则', t => {
  const f = fixture('points')
  const other = fixture('another-shop')
  for (const shop of [f, other]) {
    t.diagnostic(shop.dir)
    setup(shop)
    verifyDocument(shop, 'points')
  }
  const feedback = (command, input) => {
    const args = [...f.argv, 'studio-retro-' + command, '--input', '-']
    const { status, stdout, stderr } = spawnSync(binary, args, { input: JSON.stringify(input), encoding: 'utf8' })
    f.log({ args, input, status, stdout, stderr })
    assert.equal(status, 0, stderr)
    return JSON.parse(stdout)
  }
  const { id } = feedback('record', { title: '合成门店纠正', body: '会员积分只返还一次，保留原流水。', target: 'store' })
  const apply = (action, reason) => feedback('state', { id, action, reason }).state
  const recall = (shop, task) => shop.write('task_start', { id: task, contract: {
    goal: '作废这笔消费，如何恢复抵扣部分？', interaction: 'discuss', scope: 'project', strategy: 'model_first',
    artifacts: [], acceptance: ['给出处理口径'], authorization_basis: '隔离案例', context_refs: ['store'],
  } }).context.hits.some(hit => hit.id === id)
  assert.equal(apply('adopt', '合成案例的明确输入'), '已采用')
  assert.equal(recall(f, 'after-adopt'), true)
  assert.equal(recall(other, 'other-shop'), false)
  assert.equal(apply('verify', '核对本次单笔流水文档用例 case:spec:refund-once'), '已复验')
  assert.equal(recall(f, 'after-verify'), true)
  assert.equal(apply('revoke', '本次夹具撤销该口径'), '已撤销')
  assert.equal(recall(f, 'after-revoke'), false)
})

test('R4 首次加颜色只改样式，换用局部标签也不能掩盖业务变化', t => {
  const f = fixture('paint')
  t.diagnostic(f.dir)
  setup(f)
  f.write('task_start', { id: 'paint', contract: {
    goal: '仅改按钮配色', interaction: 'deliver', scope: 'project', strategy: 'model_first', change_tier: 'ui_local',
    artifacts: ['spec'], acceptance: ['配色调整'], authorization_basis: '隔离样例', context_refs: [],
  } })
  const edit = fields => {
    const file = 'return.html'
    const { revision, fingerprint, hash } = f.call('design_read', { directory, file })
    f.call('design_edit', { directory, schema_version: 1, revision, fingerprint,
      change: { action: 'edit', file, hash, selector: '#cancel', ...fields } })
    return f.call('task_resume', { id: 'paint' }).review_policy
  }
  assert.equal(edit({ style: { color: '#123456' } }).state, 'exempt')
  assert.equal(edit({ text: '15 天内办理' }).required, true)
  assert.equal(edit({ style: { color: '#112233' } }).required, true)
  const impact = f.call('change_impact', { target_pages: ['return'], change_kind: 'ui_only' })
  assert.equal(impact.review_required, true)
})
