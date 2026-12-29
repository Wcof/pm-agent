// 合成委托只测宿主的确定性工作，业务预期、修稿内容和反例预先给定。
import assert from 'node:assert/strict'
import {mkdirSync,mkdtempSync,readFileSync} from 'node:fs'
import {resolve,join} from 'node:path'
import {performance} from 'node:perf_hooks'

const [base,updated,count='10']=process.argv.slice(2)
const rounds=Number(count)
assert.ok(base&&updated&&Number.isSafeInteger(rounds)&&rounds>0,
  'node evals/agent-task.mjs BEFORE AFTER [ROUNDS]')
const programs=[base,updated].map(p=>resolve(p))
const output=resolve('.tmp/evals/agent-task')
mkdirSync(output,{recursive:true})
const dir=mkdtempSync(join(output,'run-'))
process.env.PM_STUDIO_MEMORY_OUTPUT=dir
process.env.PM_STUDIO_BIN=programs[1]
const {fixture,root,source,save,read,sha,specRule,verifySpec,mcp}=await import('../tests/memory_fixture.mjs')
const signatures=programs.map(path=>sha(readFileSync(path)))
assert.notEqual(...signatures)
const id='proofread',path=root+'spec.md',other=root+'other.md',anchor='part-spec'
const goal='校对门店办理说明中的错别字',criterion='说明文案无错别字'
const words='请把“收银台办里”更正为“收银台办理”。只改门店办理说明，其他章节和排班说明保持原样。'
const expected='请到收银台办理。',mistake='请到收银台办里。'
const prefix='# 门店办理说明\n## [intro] 背景\n请携带原凭证。\n## [part-spec] 目前口径\n'
const untouched='# 排班说明\n跨日班次另行确认。\n'
const contract={goal,interaction:'deliver',scope:'project',strategy:'model_first',change_tier:'ui_local',
  artifacts:['spec'],acceptance:[criterion],context_refs:['request'],authorization_basis:'本地合成校对样例'}
const report={programs,signatures,rounds,node:process.version,words,contract,expected,observations:[[],[]]}
console.log(dir)

async function attempt(index){
  const program=programs[index],end=[]
  const {a,init,dir:sample}=fixture({diagnostic(){},after:fn=>end.push(fn)},'version-'+index,program)
  init()
  // 起点为已给定标准文案、待纠正原稿的既有项目。计时从读取委托开始。
  a.change('prior',[source('request',words)],{artifacts:[{path,content:prefix+mistake+'\n'},
    {path:other,content:untouched},{path:root+'spec.rules.json',content:JSON.stringify([specRule('spec','request',expected)])}]})
  const start=performance.now()
  assert.equal(a.get('request').record.body,words)
  const selection=performance.now()
  const query='写门店的产品需求文档',args={query,limit:3}
  const hits=a.call('method_search',index?{...args,include_steps:true}:args)
  const best=hits.methods[0]
  assert.equal(best.id,'spec-plan')
  const steps=index?best.steps:a.call('method_read',{id:best.id,version:best.version,heading:'业务步骤',mode:'section',max_chars:2400})
  assert.equal(steps.truncated,false)
  assert.match(steps.content,/正反用例/)
  const methodMs=performance.now()-selection
  const responseBytes=Buffer.byteLength(JSON.stringify(hits))+(index?0:Buffer.byteLength(JSON.stringify(steps)))
  const started=a.write('task_start','start',{id,contract})
  assert.equal(started.task.stage,'delivery')
  assert.equal(started.context.hits.find(h=>h.id==='request').record.body,words)
  a.call('change_impact',{anchor})
  const initial=a.call('doc_read',{path,mode:'section',anchors:[anchor]})
  assert.ok(JSON.stringify(initial).includes(mistake))
  const edit=(content,expected_digest)=>a.call('doc_edit',{action:'replace_section',anchor,path,expected_digest,content})
  edit(expected,initial.file_digest)
  assert.equal(read(a.file(path)).trimEnd(),prefix+expected)
  verifySpec(a,'spec',['request'],expected,'review',criterion)
  const checkpoint=(stage,summary,acceptance=[])=>{
    const current=a.resume(id)
    assert.equal(current.task.stage,stage)
    a.write('task_checkpoint',stage,{id,task_revision:current.task.revision,stage,result:{summary,source_refs:['request'],evidence:[],unresolved:[],acceptance}})
  }
  checkpoint('delivery','校对门店办理说明。')
  checkpoint('validation','核对原文引句和受影响章节。',[{criterion,evidence_refs:['artifact:spec']}])
  const ready=a.resume(id)
  assert.equal(ready.review_policy.required,false,JSON.stringify(ready.review_policy))
  a.write('task_finish','finish',{id,task_revision:ready.task.revision})
  let completed
  await mcp(a,async call=>{completed=await call('task_resume',{id})},program)
  const elapsed=performance.now()-start
  assert.equal(completed.whole_delivery,true)
  assert.equal(completed.delivery_status.spec.state,'verified')
  if(index)assert.equal(completed.request_trace.sources.request.rule_links[0].success_case,'text-spec')
  assert.equal(read(a.file(other)),untouched)
  const delivered=sha(readFileSync(a.file(path)))
  // 再改同长度原稿，保留历史完成记录，当前整轮和证据均须失效。
  edit(mistake,a.call('doc_read',{path,mode:'outline'}).file_digest)
  const drift=a.resume(id)
  assert.equal(drift.task.status,'completed')
  assert.equal(drift.whole_delivery,false)
  const status=a.call('artifact_status',{id:'spec',verbose:true})
  assert.equal(drift.delivery_status.spec.state,'pending')
  assert.deepEqual(drift.delivery_status.spec.stale_inputs,[path])
  assert.ok(drift.completion_issues.includes('DELIVERY_INCOMPLETE: spec'))
  assert.equal(status.current,false)
  assert.equal(status.passed,false)
  assert.deepEqual(status.stale_inputs,[path])
  if(index)assert.equal(drift.request_trace.sources.request.rule_links[0].artifact_state,'stale')
  // 在计时外核对每版完整正文与实际命中切片，显式限定本轮改过的两处方法说明。
  const full=a.call('method_read',{id:best.id,version:best.version})
  assert.equal(steps.digest,sha(full.method.body))
  assert.equal(steps.version,best.version)
  assert.ok(full.method.body.includes(steps.content.trimEnd()))
  const comparable=index?steps.content
    .replace('按用户目标选择规格视图和深度，已有任务时核对 TaskContract。','从 TaskContract 选择当前需要的规格视图和深度。')
    .replace('增量先运行 change_impact','增量先运行 impact'):steps.content
  if(index) {
    assert.equal(full.method.body,read(resolve('methods/spec-plan/method.md')))
    assert.match(steps.content,/已有任务时核对 TaskContract/)
    assert.match(steps.content,/增量先运行 change_impact/)
  }
  save(join(sample,'steps.json'),steps)
  for(const finish of end)finish()
  save(join(sample,'delivery.json'),completed)
  save(join(sample,'drift.json'),drift)
  save(join(sample,'drift-status.json'),status)
  return {sample,elapsed,methodMs,responseBytes,delivered,version:best.version,method:steps.digest,steps:sha(steps.content),comparable:sha(comparable)}
}

for(let round=0;round<=rounds;round++){
  const pair=[]
  for(const index of round%2?[1,0]:[0,1])pair[index]=await attempt(index)
  for(const key of ['delivered','comparable'])assert.equal(pair[0][key],pair[1][key],key)
  if(round)pair.forEach((item,i)=>report.observations[i].push(item))
  save(join(dir,'report.json'),report)
}
report.results=report.observations.map(rows=>Object.fromEntries(['elapsed','methodMs','responseBytes'].map(name=>{
  const values=rows.map(r=>r[name]).sort((a,b)=>a-b)
  return [name,{p50:values[Math.ceil(rounds*.5)-1],p95:values[Math.ceil(rounds*.95)-1]}]
})))
assert.deepEqual(programs.map(p=>sha(readFileSync(p))),signatures)
save(join(dir,'report.json'),report)
console.log(JSON.stringify(report.results))
