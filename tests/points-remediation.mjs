import test from 'node:test';
import assert from 'node:assert/strict';
import fs from 'node:fs/promises';
import path from 'node:path';
import { createHash } from 'node:crypto';
import { fileURLToPath } from 'node:url';
import { execFileSync } from 'node:child_process';
import { runBrowserVerification, runAllBrowserVerifications } from '../.agents/skills/pm-studio/scripts/verify-browser.mjs';

const repositoryRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
const evidenceRoot = process.env.PM_STUDIO_POINTS_OUTPUT || path.join(repositoryRoot, '.tmp/evals/store-cancellation');
const hash = value => createHash('sha256').update(value).digest('hex');
const equal = (id, pointer, value) => ({ id, pointer, operator: 'equal', operand: { kind: 'literal', value } });
const click = selector => ({ action: 'click', selector });
const observe = id => ({ action: 'observe', id, selector: '#result', storage_key: 'points' });

// This is a deliberately small, isolated cash-register product. The expectation comes from
// remediation G2 and the historical store-cancellation case, rather than its own output.
function cashierPage({ implementation, expiryPolicy, integrated = false }) {
  return `<!doctype html>
<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>门店撤单积分</title>
<style>
body{margin:0;background:#f3f5f8;color:#243353;font:17px system-ui}
main{max-width:560px;margin:8vh auto;padding:34px;background:white;border:1px solid #d7dee7;border-radius:14px}
h1{font-size:24px;margin:0 0 28px} h2{font-size:16px} strong{font-size:40px}
section{padding:18px 22px;background:#edf6f5;border-radius:10px} label{margin-right:20px}
button{background:#176157;color:white;border:0;border-radius:10px;width:100%;font:inherit;padding:13px;margin-top:20px}
li{padding:8px 0} #status{color:#176157}
</style>
<main data-trace-page="cashier"><h1 data-trace-ref="store">门店撤单积分</h1>
<section>当前余额　<strong id="balance"></strong> 积分</section>
<h2>本单流水</h2><ol id="ledger"></ol>
${integrated ? '<label><input id="failure" type="checkbox">模拟写入失败</label><label><input id="expired" type="checkbox">过期积分</label>' : ''}
<button id="cancel">撤销订单</button><p id="status" role="status"></p><span hidden id="result"></span></main>
<script>
const implementation = ${JSON.stringify(implementation)};
const initial = {
  member_id: 'member-1', balance: 20, expiry_policy: ${JSON.stringify(expiryPolicy)}, stage: 'ready',
  orders: { 'order-1': { member_id: 'member-1', used_points: 100, cancelled: false } },
  refund_count: 0,
  ledger: [{ id: 'original-redemption', order_id: 'order-1', member_id: 'member-1', delta: -100, kind: 'redeem' }],
};
let state = JSON.parse(localStorage.getItem('points') || JSON.stringify(initial));
function publish(text) {
  document.querySelector('#balance').textContent = state.balance;
  document.querySelector('#status').textContent = ({ ready: '订单已支付', cancelled: '撤单成功，积分已返还',
    'reversal-failed': '撤单失败，积分未变动', 'already-cancelled': '订单已撤销，无需重复操作',
    'expiry-decision-required': '过期积分的退还方式待确认，积分尚未变动' })[text];
  document.querySelector('#ledger').replaceChildren(...state.ledger.map(line => {
    const li = document.createElement('li');
    li.textContent = line.kind === 'redeem' ? '支付抵扣　' + line.delta : '撤单返还　+' + line.delta;
    return li;
  }));
  document.querySelector('#result').textContent = text;
  localStorage.setItem('points', JSON.stringify(state));
}
document.querySelector('#cancel').onclick = () => {
  const order = state.orders['order-1'];
  if (state.expiry_policy === 'pending' && document.querySelector('#expired')?.checked !== false) {
    state.stage = 'partial';
    return publish('expiry-decision-required');
  }
  if (implementation === 'independent-failure' || document.querySelector('#failure')?.checked) return publish('reversal-failed');
  if (implementation !== 'duplicate-credit' && order.cancelled) return publish('already-cancelled');
  order.cancelled = true;
  state.balance += order.used_points;
  state.refund_count += 1;
  state.ledger.push({
    id: 'cancellation-refund-' + state.refund_count,
    order_id: 'order-1', member_id: order.member_id, delta: order.used_points, kind: 'cancel-refund',
  });
  state.stage = 'completed';
  publish('cancelled');
};
publish('ready');
</script>`;
}

const standardCancellationCase = {
  id: 'cancel_once',
  check: 'browser_interaction',
  procedure: '收银员在已明确可退还的积分口径下，对同一订单连续执行两次撤单。',
  covers: ['journey:store-cancellation', 'rule:one-refund-per-order'],
  steps: [
    { action: 'open', page: 'cashier' },
    click('#cancel'), observe('first'),
    click('#cancel'), observe('second'),
  ],
  assertions: [
    equal('first-cancelled', '/first/text', 'cancelled'),
    equal('returned-balance', '/first/storage/balance', 120),
    equal('original-ledger-kept', '/first/storage/ledger/0/id', 'original-redemption'),
    equal('original-ledger-amount-kept', '/first/storage/ledger/0/delta', -100),
    equal('refund-line-added', '/first/storage/ledger/1/kind', 'cancel-refund'),
    equal('refund-amount', '/first/storage/ledger/1/delta', 100),
    equal('same-member', '/first/storage/ledger/1/member_id', 'member-1'),
    equal('one-new-ledger-line', '/first/storage/ledger/length', 2),
    equal('one-refund-after-first', '/first/storage/refund_count', 1),
    equal('duplicate-is-idempotent', '/second/text', 'already-cancelled'),
    equal('duplicate-keeps-balance', '/second/storage/balance', 120),
    equal('duplicate-keeps-ledger', '/second/storage/ledger/length', 2),
    equal('duplicate-keeps-one-refund', '/second/storage/refund_count', 1),
  ],
};

const failedCancellationCase = {
  id: 'reversal_failure_isolated',
  check: 'browser_interaction',
  procedure: '在独立初始状态模拟撤单写入失败。',
  covers: ['rule:failed-cancellation-has-no-side-effect'],
  steps: [{ action: 'open', page: 'cashier' }, click('#cancel'), observe('failure')],
  assertions: [
    equal('failure-reported', '/failure/text', 'reversal-failed'),
    equal('failure-keeps-balance', '/failure/storage/balance', 20),
    equal('failure-keeps-original-ledger', '/failure/storage/ledger/0/id', 'original-redemption'),
    equal('failure-adds-no-ledger-line', '/failure/storage/ledger/length', 1),
    equal('failure-adds-no-refund', '/failure/storage/refund_count', 0),
  ],
};

const pendingExpiryCase = {
  id: 'expiry_pending_is_partial',
  check: 'browser_interaction',
  procedure: '过期积分规则尚未由人确定时，执行撤单并观察可继续的部分完成状态。',
  covers: ['decision:expired-points'],
  steps: [{ action: 'open', page: 'cashier' }, click('#cancel'), observe('pending')],
  assertions: [
    equal('pending-decision-requested', '/pending/text', 'expiry-decision-required'),
    equal('pending-is-not-completed', '/pending/storage/stage', 'partial'),
    equal('pending-keeps-balance', '/pending/storage/balance', 20),
    equal('pending-adds-no-ledger-line', '/pending/storage/ledger/length', 1),
    equal('pending-adds-no-refund', '/pending/storage/refund_count', 0),
  ],
};

async function runFixture(name, configuration, verificationCases) {
  await fs.mkdir(evidenceRoot, { recursive: true });
  const root = await fs.mkdtemp(path.join(evidenceRoot, `${name}-`));
  const html = cashierPage(configuration);
  await fs.mkdir(path.join(root, 'pm/artifacts'), { recursive: true });
  await fs.writeFile(path.join(root, 'pm/artifacts/cashier.html'), html);
  const manifest = {
    schema_version: 3,
    verification_digest: hash(`g2-independent-oracle:${name}`),
    id: 'store-cancellation',
    kind: 'prototype',
    path: 'pm/artifacts/cashier.html',
    artifact_digest: hash(html),
    file_digests: { 'pm/artifacts/cashier.html': hash(html) },
    prototype_pages: { cashier: 'pm/artifacts/cashier.html' },
    prototype_plan: {
      pages: [{ id: 'cashier' }],
      viewports: [{ id: 'desktop', width: 1280, height: 720, source_ref: null }],
    },
    verification_cases: verificationCases.map(item => ({
      ...item,
      expected: Object.fromEntries(item.assertions.map(assertion => [assertion.id, true])),
    })),
  };
  await fs.writeFile(path.join(root, 'manifest.json'), JSON.stringify(manifest, null, 2));
  await fs.writeFile(path.join(root, 'g2-oracle.json'), JSON.stringify({
    requirement: '20 + 100 = 120；保留原流水并只新增一笔 +100；重复不重复入账；失败保持 20；过期未决定仅部分完成。',
    configuration,
    expected_case_ids: verificationCases.map(item => item.id),
  }, null, 2));
  const result = await runBrowserVerification({
    root,
    manifestPath: 'manifest.json',
    outputDir: 'pm/artifacts/.evidence/store-cancellation/browser',
    check: 'browser_interaction',
    playwrightModule: process.env.PM_STUDIO_PLAYWRIGHT,
    channel: process.env.PM_STUDIO_BROWSER || 'chrome',
    prune: false,
  });
  const reportData = JSON.parse(await fs.readFile(path.join(root, result.report.evidence[0]), 'utf8'));
  await fs.writeFile(path.join(root, 'run-result.json'), JSON.stringify({
    status: result.report.status,
    failures: result.failures,
    errors: result.errors,
    report: result.report,
  }, null, 2));
  return { root, result, reportData };
}

test('G2：明确口径下撤单返还 100，保留原流水且重复操作不重复入账', async () => {
  const outcome = await runFixture('explicit-policy', { implementation: 'fixed', expiryPolicy: 'refund' }, [standardCancellationCase]);
  assert.equal(outcome.result.report.status, 'passed', outcome.root);
  assert.deepEqual(outcome.result.failures, []);
});

test('G2：独立失败不写入，过期口径待定只记录部分完成', async () => {
  const outcome = await runFixture('failure-and-pending', { implementation: 'independent-failure', expiryPolicy: 'refund' }, [failedCancellationCase]);
  assert.equal(outcome.result.report.status, 'passed', outcome.root);

  const pending = await runFixture('pending-policy', { implementation: 'fixed', expiryPolicy: 'pending' }, [pendingExpiryCase]);
  assert.equal(pending.result.report.status, 'passed', pending.root);
});

test('G2：故意重复入账沿用原断言失败，修复后不改预期地重测通过', async () => {
  const broken = await runFixture('duplicate-defect', { implementation: 'duplicate-credit', expiryPolicy: 'refund' }, [standardCancellationCase]);
  assert.equal(broken.result.report.status, 'failed', broken.root);
  assert.ok(broken.result.failures.some(item => item.assertion_id === 'duplicate-keeps-balance'));
  assert.ok(broken.result.failures.some(item => item.assertion_id === 'duplicate-keeps-one-refund'));

  const repaired = await runFixture('duplicate-repaired', { implementation: 'fixed', expiryPolicy: 'refund' }, [standardCancellationCase]);
  assert.equal(repaired.result.report.status, 'passed', repaired.root);
  assert.deepEqual(repaired.result.failures, []);
});

// Use the released public tools and the generated manifest. The CLI interprets JSON pointers,
// so compare complete ledger arrays, including their lengths and all original fields.
const original = { id: 'original-redemption', order_id: 'order-1', member_id: 'member-1', delta: -100, kind: 'redeem' };
const returned = { id: 'cancellation-refund-1', order_id: 'order-1', member_id: 'member-1', delta: 100, kind: 'cancel-refund' };
const cashierOpen = { action: 'open', page: 'cashier' };
const checkBox = selector => ({ action: 'check', selector });
function browserCases(pending) {
  const accepted = {
    ...standardCancellationCase,
    procedure: '执行正常撤单并再试一次，确认流水和余额。',
  };
  const failed = {
    ...failedCancellationCase,
    steps: [cashierOpen, checkBox('#failure'), click('#cancel'), observe('failure')],
  };
  const expired = pending ? {
    ...pendingExpiryCase,
    steps: [cashierOpen, checkBox('#expired'), click('#cancel'), observe('pending')],
  } : {
    ...standardCancellationCase, id: 'expiry_refund_explicit',
    steps: [cashierOpen, checkBox('#expired'), ...standardCancellationCase.steps.slice(1)],
    assertions: [...standardCancellationCase.assertions, equal('explicit-finished', '/second/storage/stage', 'completed')],
  };
  const business = [accepted, failed, expired].map(item => {
    const refunded = item === accepted || (item === expired && !pending);
    const message = refunded ? '订单已撤销，无需重复操作' : item === failed ? '撤单失败，积分未变动' : '过期积分的退还方式待确认，积分尚未变动';
    return {
      ...item, covers: ['rule:one-refund-per-order', 'journey:store-cancellation', 'acceptance:撤单返还积分且不重复入账'],
      steps: [...item.steps, { action: 'observe', id: 'balance', selector: '#balance' },
        { action: 'observe', id: 'message', selector: '#status', screenshot: true }],
      assertions: [...item.assertions.map(a => a.pointer.endsWith('/ledger/length')
        ? equal(a.id, a.pointer.slice(0, -7), a.operand.value === 1 ? [original] : [original, returned]) : a),
      equal('shown-balance', '/balance/text', refunded ? '120' : '20'), equal('message-visible', '/message/visible', true),
      equal('shown-message', '/message/text', message)],
    };
  });
  const button = { action: 'observe', id: 'button', selector: '#cancel' };
  const checks = [
    ['business_content', [cashierOpen, observe('initial')], [equal('opening-balance', '/initial/storage/balance', 20),
      equal('debit', '/initial/storage/ledger', [original])]],
    ['accessibility', [cashierOpen, { action: 'press', selector: '#cancel', key: 'Enter' }, button, observe('keyboard')],
      [equal('label', '/button/text', '撤销订单'), equal('in-view', '/button/in_viewport', true), equal('keyboard-works', '/keyboard/text', 'cancelled')]],
    ['layout', [], [equal('screens', '/measured', 1)]],
    ['visual', [], [equal('screen', '/visual_reviews/0/page', 'cashier')]],
  ].map(([check, steps, assertions]) => ({ id: check, check, steps, assertions, covers: ['page:cashier'], procedure: '核对门店撤单页的 ' + check }));
  return [...business, ...checks].map(item => ({ ...item, expected: Object.fromEntries(item.assertions.map(a => [a.id, true])) }));
}

async function registeredCashier(pending) {
  const binary = process.env.PM_STUDIO_BIN || path.join(repositoryRoot, 'target/debug/pm-studio');
  await fs.mkdir(evidenceRoot, { recursive: true });
  const root = await fs.mkdtemp(path.join(evidenceRoot, pending ? 'cli-pending-' : 'cli-explicit-'));
  const save = (name, data) => fs.writeFile(path.join(root, name + '.json'), JSON.stringify(data, null, 2));
  const call = (tool, input) => JSON.parse(execFileSync(binary, ['--root', root, 'call', tool, '--input', '-'],
    { input: JSON.stringify(input), encoding: 'utf8', stdio: 'pipe' }));
  let op = 0;
  const envelope = () => ({ operation_id: 'g2-' + ++op, expected_revision: call('project_open', {}).revision });
  const write = (tool, input) => call(tool, { ...envelope(), input });
  const id = 'cashier';
  const file = 'pm/artifacts/store/cashier.html';
  const rulePath = 'pm/artifacts/store.rules.json';
  const policy = pending ? '过期积分可否返还尚待决定，不执行入账。' : '本例明确允许过期积分退回。';
  const body = '合成门店条件。余额 20，撤单后为 120，只新增一笔返还 100 的流水，重复无副作用，失败保持 20。' + policy;
  await fs.writeFile(path.join(root, 'store.md'), body);
  await save('test-version', { binary: hash(await fs.readFile(binary)), inputs: browserCases(pending) });
  call('project_open', { initialize: { schema_version: 1, id: 'store', name: '撤单积分单项验证', mode: 'project', data_root: 'pm', personal_roots: [] } });
  const source = { schema_version: 1, id: 'store', title: '门店合成材料', kind: 'source', status: 'proposed', source_refs: [], relations: [],
    rationale: '', revisit_when: null, body, source: { kind: 'project_document', locator: 'store.md', captured_at: '2026-12-26', published_at: null, access_status: 'obtained' } };
  const records = [source];
  if (pending) records.push({ ...source, id: 'expiry', title: '过期积分是否返还', template: 'decision-card', rationale: '未确定部分暂停入账',
    source: { ...source.source, kind: 'model_inference', locator: 'fixture/expiry' }, body: '仅适用于已过期积分。', decision_card: {
      level: 'L3', question: '过期积分撤单时返还吗？', blocking: true, status: 'open', rationale: '涉及已过期权益，需确定范围。',
      impact_scope: { pages: ['cashier'] }, options: [{ id: 'yes', label: '返还' }, { id: 'no', label: '不返还' }], recommended: 'yes',
    } });
  if (!pending) records.push(
    { ...source, id: 'request', title: '撤单原话', body: 'F01 每笔订单只退一次。写入失败不改余额和流水。',
      source: { ...source.source, kind: 'user_statement', locator: 'fixture/refund' } },
    { schema_version: 1, id: 'refund', kind: 'decision', status: 'accepted', title: '原单撤销', body: '按原单返还一次，失败不扣不加。',
      source_refs: ['request'], relations: [], rationale: '合成撤单场景' });
  const refs = pending ? ['store'] : ['store', 'refund'];
  const rule = { id: 'one-refund-per-order', source_refs: refs, status: 'decided', actor: '收银员', precondition: '已支付且原订单使用 100 积分',
    decision: '每笔可撤订单仅返还一次。' + policy, effect: '保留扣减并追加一笔返还', failure: '撤销失败时不写流水、不改余额' };
  call('changes_prepare', { ...envelope(), reason: '保存本次隔离样例与预期', auto_apply: true, records,
    artifacts: [{ path: rulePath, content: JSON.stringify([rule]) }] });
  const feedback = (command, input) => JSON.parse(execFileSync(binary, ['--root', root, 'studio-retro-' + command, '--input', '-'],
    { input: JSON.stringify(input), encoding: 'utf8', stdio: 'pipe' }));
  const correction = feedback('record', { target: 'store', title: '撤单重复返积分纠正', body: '同一订单只新增一笔返还，重复操作仍为 120。' });
  const adopted = feedback('state', { id: correction.id, action: 'adopt', reason: '隔离样例中确认重复操作不入账' });
  assert.equal(adopted.state, '已采用');
  const raw = call('context_read', { id: correction.id });
  assert.equal(raw.record.status, 'accepted');
  assert.deepEqual(raw.record.source_refs, [correction.source_ref]);
  const applied = [correction.id, correction.source_ref];
  write('task_start', { id, contract: { goal: '门店撤单与积分返还', interaction: 'deliver', scope: 'project', strategy: 'model_first',
    artifacts: [id], acceptance: ['撤单返还积分且不重复入账'], authorization_basis: '限本地合成材料', context_refs: [...refs, ...(pending ? ['expiry'] : []), correction.id], run_id: 'g2-store' } });
  const resume = () => call('task_resume', { id });
  const recovered = resume();
  assert.equal(recovered.context.navigation.records[correction.id].state, 'accepted');
  const trace = artifact_state => ({ sources: pending ? {} : { request: { feature_ids_to_review: ['F01'], rule_links: artifact_state ? [{
    artifact_id: 'cashier', rule_id: 'one-refund-per-order', via_decision: 'refund', success_case: 'cancel_once',
    failure_case: 'reversal_failure_isolated', artifact_state,
  }] : [] } }, truncated: false });
  assert.deepEqual(recovered.request_trace, trace());
  const versions = Object.fromEntries([...refs, ...(pending ? [] : ['request']), ...applied].map(ref => [ref, call('context_read', { id: ref }).digest]));
  for (const ref of applied) assert.equal(recovered.task.inputs[ref], versions[ref]);
  await save('recovered-correction', recovered);
  const registration = {
    id, kind: 'prototype', path: file, rule_contract: rulePath, inputs: [...refs, correction.id], input_digests: versions,
    checks: [], prototype_pages: { cashier: file }, verification_cases: browserCases(pending),
    business_rules: [{ ...rule, success_case: 'cancel_once', failure_case: 'reversal_failure_isolated', no_failure_reason: null }],
    prototype_plan: { design_basis: '桌面收银单页', design_refs: ['store'], tokens: { text: '#000' }, state_model: '同一原单关联会员及撤单流水',
      pages: [{ id, audience: '收银员', layout: '静态标题与操作按钮', primary_job: '撤单', trace_refs: ['store'], required_text: ['门店撤单积分', '撤销订单'], actions: ['撤销订单'], states: ['ready'] }],
      journeys: [{ id: 'store-cancellation', actor: '收银员', object: 'order-1', precondition: '已支付', steps: [{ page: id, action: '撤销订单', state: 'ready' }], outcome: '返还 100，失败无副作用' }] },
  };
  let previous;
  for (const implementation of pending ? ['fixed'] : ['duplicate-credit', 'fixed']) {
    const active = resume().context.hits.find(h => h.id === correction.id);
    assert.equal(active.record.body, '同一订单只新增一笔返还，重复操作仍为 120。');
    const html = cashierPage({ implementation, integrated: true, expiryPolicy: pending ? 'pending' : 'refund' });
    call('changes_prepare', { ...envelope(), reason: '撤单页面 ' + implementation, records: [], auto_apply: true, artifacts: [{ path: file, content: html }] });
    if (previous) {
      assert.equal(call('artifact_status', { id }).current, false);
      assert.deepEqual(resume().request_trace, trace('stale'));
    }
    write('artifact_register', registration);
    if (previous) {
      assert.equal(call('artifact_status', { id }).manifest.verification_digest, previous.digest);
      assert.throws(() => write('artifact_check', { id, reports: previous.reports }), error => /STALE|INVALID_EVIDENCE/.test(String(error.stderr)));
    }
    const result = await runAllBrowserVerifications({ root, manifestPath: 'pm/manifests/cashier.json', prune: false,
      playwrightModule: process.env.PM_STUDIO_PLAYWRIGHT, channel: process.env.PM_STUDIO_BROWSER || 'chrome' });
    await save(implementation + '-browser', result);
    write('artifact_check', { id, reports: result.reports });
    const status = call('artifact_status', { id, verbose: true });
    await save(implementation + '-status', status);
    assert.deepEqual(resume().request_trace, trace('pending'));
    for (const ref of applied) assert.equal(status.manifest.input_digests[ref], versions[ref]);
    const broken = implementation === 'duplicate-credit';
    assert.equal(status.manifest.reports.find(r => r.check === 'browser_interaction').status, broken ? 'failed' : 'passed');
    assert.equal(status.passed, false, '独立视觉复核未执行');
    assert.equal(status.whole_delivery, 'unverified');
    assert.deepEqual(status.missing_or_failed_checks.sort(), broken ? ['browser_interaction', 'visual'] : ['visual']);
    if (broken) {
      assert.ok(result.failed_assertions.some(a => a.assertion_id === 'duplicate-keeps-balance'));
      previous = { reports: result.reports, digest: status.manifest.verification_digest };
    } else assert.deepEqual(result.failed_assertions, []);
  }
  const resumed = call('task_resume', { id });
  await save('task', resumed);
  assert.equal(resumed.whole_delivery, false);
  assert.equal(resumed.review_policy.required, true);
  if (pending) {
    assert.equal(resumed.state, '等待决定');
    assert.equal(resumed.basis.expiry.state, 'inferred');
  } else {
    assert.equal(resumed.review_policy.state, 'pending_review');
    const replacement = { ...records.find(record => record.id === 'refund'), id: 'replacement', source_refs: ['extension'],
      body: '撤销订单后改为经复核再返还积分。', relations: [{ kind: 'supersedes', target: 'refund' }] };
    call('changes_prepare', { ...envelope(), reason: '核实返还时点变更影响', auto_apply: true, artifacts: [], records: [
      { ...source, id: 'extension', body: replacement.body, source: { ...source.source, kind: 'user_statement', locator: 'fixture/extension' } }, replacement,
    ] });
    const impact = call('change_impact', { changed_files: ['extension'] });
    await save('decision-impact', impact);
    assert.deepEqual(impact.artifacts, [id]);
    assert.deepEqual(impact.tasks, [id]);
    assert.deepEqual(impact.rule_links, [{ artifact_id: id, kind: 'prototype', path: file, rule_id: rule.id,
      success_case: 'cancel_once', failure_case: 'reversal_failure_isolated' }]);
    assert.equal(call('artifact_status', { id }).current, false);
    const byPage = () => call('change_impact', { target_pages: ['cashier'], change_kind: 'interaction' });
    assert.deepEqual(byPage().control_gaps, []);
    assert.equal(byPage().business_rules.find(r => r.id === rule.id).decision, null);
    const content = (await fs.readFile(path.join(root, file), 'utf8')).replace('id="cancel"', 'id="renamed"');
    call('changes_prepare', { ...envelope(), reason: '模拟改名后用例仍定位原按钮', records: [], auto_apply: true, artifacts: [{ path: file, content }] });
    assert.deepEqual(byPage().control_gaps, [{ page: 'cashier', selector: '#cancel', state: 'missing_in_source' }]);
  }
}

test('G2：正式登记后拦截重复入账与过期证据，修正后按原用例复验，保留独立评审与人工边界', async () => {
  const binary = process.env.PM_STUDIO_BIN || path.join(repositoryRoot, 'target/debug/pm-studio');
  const before = hash(await fs.readFile(binary));
  await registeredCashier(false);
  await registeredCashier(true);
  assert.equal(hash(await fs.readFile(binary)), before, '运行期间程序已变化，需复验');
});

