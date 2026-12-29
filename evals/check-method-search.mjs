// 只向 CLI 传入原始问题。历史标签仅用于事后对照，不进入检索请求。
import { execFileSync } from 'node:child_process';
import { readFileSync, readdirSync } from 'node:fs';
import { join, resolve } from 'node:path';

const root = resolve(import.meta.dirname, '..');
const binary = process.env.PM_STUDIO_BIN || join(root, 'target/debug/pm-studio');
const registry = JSON.parse(readFileSync(join(root, 'methods/registry.json'), 'utf8'));
const aliases = new Map();
for (const method of registry) {
  for (const alias of method.inputs.filter(input => input.startsWith('pm-'))) {
    if (aliases.has(alias)) throw new Error('重复的方法别名 ' + alias);
    aliases.set(alias, method.id);
  }
}

const scenarios = [];
const labels = new Map();
for (const file of readdirSync(import.meta.dirname).filter(name => name.startsWith('pm-') && name.endsWith('.json')).sort()) {
  for (const { id, skills, query } of JSON.parse(readFileSync(join(import.meta.dirname, file), 'utf8'))) {
    const expected = skills.map(skill => aliases.get(skill)).sort();
    if (!query?.trim() || !expected.length || expected.includes(undefined)) throw new Error('无效问题或未映射场景 ' + file + '#' + id);
    if (!labels.has(query)) labels.set(query, new Set());
    labels.get(query).add(JSON.stringify(expected));
    scenarios.push({ file, id, query, expected });
  }
}
if (!scenarios.length) throw new Error('没有找到评估场景');

const seen = new Set(labels.keys());
function questions(file) {
  return JSON.parse(readFileSync(join(import.meta.dirname, file), 'utf8')).map(([query, method], index) => {
    if (!query?.trim() || seen.has(query) || !registry.some(entry => entry.id === method)) {
      throw new Error(file + ' 问题重复或预期方法无效 #' + (index + 1));
    }
    seen.add(query);
    return { file, id: index + 1, query, expected: [method] };
  });
}

function evaluate({ file, id, query, expected }) {
  const response = execFileSync(binary, ['call', 'method_search', '--input', '-'], {
    cwd: root, input: JSON.stringify({ query, limit: 5 }), encoding: 'utf8', timeout: 10000,
  });
  const hits = JSON.parse(response).methods.map(method => method.id);
  return { file, id, expected, hits, ambiguous: (labels.get(query)?.size ?? 1) > 1 };
}
const rows = scenarios.map(evaluate);
const independentRows = questions('method-intents.json').map(evaluate);
const paraphraseRows = questions('method-paraphrases.json').map(evaluate);
const pairedRows = questions('method-pairs.json').map(evaluate);
if (!pairedRows.length || pairedRows.length % 2) throw new Error('对照题需按两条一组提供');
let bothFirst = 0;
for (let i = 0; i < pairedRows.length; i += 2) {
  const pair = pairedRows.slice(i, i + 2);
  if (pair[0].expected[0] === pair[1].expected[0]) throw new Error('同组应要求不同产出 #' + (i / 2 + 1));
  if (pair.every(row => row.hits[0] === row.expected[0])) bothFirst++;
}

function summarize(group) {
  return {
    total: group.length,
    top1: group.filter(row => row.expected.includes(row.hits[0])).length,
    top5: group.filter(row => row.expected.some(id => row.hits.includes(id))).length,
    empty: group.filter(row => row.hits.length === 0).length,
  };
}

console.log(JSON.stringify({
  version: execFileSync(binary, ['--version'], { encoding: 'utf8' }).trim(),
  all: summarize(rows), distinctLabels: summarize(rows.filter(row => !row.ambiguous)),
  conflictingLabels: summarize(rows.filter(row => row.ambiguous)), rows,
  independent: summarize(independentRows), independentRows,
  paraphrases: summarize(paraphraseRows), paraphraseRows,
  pairs: { ...summarize(pairedRows), groups: pairedRows.length / 2, bothFirst }, pairedRows,
}, null, 2));
