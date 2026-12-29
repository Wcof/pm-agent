// 同一批门店原稿，分版本实际写入、跨进程查询和改稿。只评可观察结果，不评模型生成。
import assert from 'node:assert/strict'
import {mkdirSync,mkdtempSync,readFileSync} from 'node:fs'
import {join,resolve} from 'node:path'
import {isDeepStrictEqual} from 'node:util'

const programs=process.argv.slice(2).map(p=>resolve(p))
assert.equal(programs.length,2,'node evals/agent-decisions.mjs BEFORE AFTER')
const output=resolve('.tmp/evals/agent-decisions')
mkdirSync(output,{recursive:true})
const dir=mkdtempSync(join(output,'run-'))
console.log(dir)
process.env.PM_STUDIO_MEMORY_OUTPUT=dir
process.env.PM_STUDIO_BIN=programs[1]
const {fixture,source,item,document,verifySpec,status,root,save,sha,mcp}=await import('../tests/memory_fixture.mjs')
const signatures=programs.map(p=>sha(readFileSync(p)))
assert.notEqual(...signatures)
const initial='售后退款期限为付款后 7 天。', revised='支付后 15 天内允许退费。'
const home='首页展示营业中的门店。', roster='排班由店长确认。'
const expected={artifacts:['detail'],tasks:['order'],cases:['detail/check-detail/text-detail'],
  oldRule:null,unchangedRule:roster,recalled:['extended'],resumedDecisions:['extended'],stale:['seven'],
  preservedHome:true,changedDetail:true,reverifiedDetail:true,wholeDelivery:false}
const report={programs,signatures,expected,results:[]}

for (const [i,program] of programs.entries()) {
  const after=[]
  const {a,init,dir:sample}=fixture({diagnostic(){},after:f=>after.push(f)},'version-'+i,program)
  init()
  a.change('initial',[source('notes',initial+roster),source('front',home),
    item('seven','decision',initial,['notes'],'accepted'),item('shift','decision',roster,['notes'],'accepted')],
    {artifacts:[document('home',home),document('detail',initial),document('roster',roster)]})
  verifySpec(a,'home',['front'],home,'home')
  verifySpec(a,'detail',['seven','notes'],initial,'before')
  verifySpec(a,'roster',['shift','notes'],roster,'roster')
  const homeVersion=status(a,'home').manifest.artifact_digest
  const before=status(a,'detail').manifest.artifact_digest
  const contract={goal:'核对首页和订单详情',interaction:'deliver',scope:'project',strategy:'model_first',
    artifacts:['home','detail'],acceptance:['按门店口径核对期限'],authorization_basis:'本地合成样例',context_refs:['front','seven']}
  const order=a.write('task_start','start-order',{id:'order',contract})
  a.start('staff','核对排班',['shift'])
  const feedback=source('feedback','首页这一版可以，订单详情只改期限。'+revised)
  feedback.source.locator='fixture/home/'+homeVersion+'/detail/'+before
  a.change('correct',[feedback,item('extended','decision',revised,['feedback'],'accepted',[{kind:'supersedes',target:'seven'}])])
  const revision=a.revision()
  assert.ok(a.search('notes').hits.some(hit=>hit.id==='shift'),'点名原会议时保留其排班决定')
  assert.ok(a.search('售后退款期限',{include_history:true}).hits.some(hit=>hit.id==='seven'))
  const impact=a.call('change_impact',{changed_files:['extended']})
  const observed={artifacts:impact.artifacts,tasks:impact.tasks,
    cases:impact.rule_links?.map(l=>[l.artifact_id,l.rule_id,l.success_case].join('/'))??[]}
  await mcp(a,async call=>{
    const query=await call('change_impact',{rule_ids:['check-detail','check-roster']})
    const search=await call('context_search',{query:'售后退款期限',limit:8,budget:4096})
    const resumed=await call('task_resume',{id:'order'})
    assert.deepEqual(await call('change_impact',{changed_files:['extended']}),impact)
    observed.oldRule=query.business_rules.find(r=>r.id==='check-detail').decision
    observed.unchangedRule=query.business_rules.find(r=>r.id==='check-roster').decision
    observed.recalled=search.hits.filter(h=>h.record.kind==='decision').map(h=>h.id)
    observed.resumedDecisions=resumed.context.hits.filter(h=>h.record.kind==='decision').map(h=>h.id)
    observed.stale=resumed.invalidated_inputs
    save(join(sample,'before-edit.json'),{impact,query,search,resumed})
  },program)
  assert.equal(a.revision(),revision)
  a.write('task_revise','use-current',{id:'order',task_revision:order.task.revision,contract:{...contract,context_refs:['front','extended']}})
  const path=root+'detail.md'
  a.call('doc_edit',{action:'replace_section',path,expected_digest:a.call('doc_read',{path,mode:'outline'}).file_digest,
    anchor:'part-detail',content:revised})
  verifySpec(a,'detail',['extended','feedback'],revised,'after')
  await mcp(a,async call=>{
    const homeStatus=await call('artifact_status',{id:'home',verbose:true})
    const detail=await call('artifact_status',{id:'detail',verbose:true})
    const resumed=await call('task_resume',{id:'order'})
    observed.preservedHome=homeStatus.current && homeStatus.manifest.artifact_digest===homeVersion
    observed.changedDetail=detail.manifest.artifact_digest!==before && detail.manifest.business_rules[0].decision===revised
    observed.reverifiedDetail=detail.current && detail.passed
    observed.wholeDelivery=resumed.whole_delivery
    assert.notEqual(resumed.state,'已签收')
    save(join(sample,'after-edit.json'),{homeStatus,detail,resumed})
  },program)
  for (const verify of after) verify()
  const mismatches=Object.keys(expected).filter(key=>!isDeepStrictEqual(observed[key],expected[key]))
  report.results.push({sample,observed,mismatches})
  save(join(dir,'report.json'),report)
  console.log(i,{mismatches})
}
assert.deepEqual(signatures,programs.map(p=>sha(readFileSync(p))))
assert.deepEqual(report.results[1].observed,expected)
