import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import test from 'node:test'
import {fixture,mcp,source,save,sha,document,verifySpec} from './memory_fixture.mjs'

const vital=['invalidated_inputs','original_issues','unresolved','completion_issues','delivery_status','basis','request_trace','state','status_reason','execution','review','whole_delivery','unverified_artifacts','rule_consumers','next_action','review_policy','autopilot','project_revision']
const brief=(a,id,extra={})=>a.call('task_resume',{id,view:'brief',...extra})

test('独立接续摘要保留当前契约和全部诊断，历史按需展开，CLI 与新 MCP 会话一致',async t=>{
  const {a,init}=fixture(t,'session-brief');init()
  const body='先查订单，再核对退款。😀'.repeat(1200)
  a.change('source',[{...source('request',body),title:'退款操作原话'}])
  const initial=a.start('refund','核对退款文案',['request'])
  const contract=initial.task.contract
  // 使用真实检查点和修订积累历史，避免直接伪造任务文件。
  for(let n=0;n<4;n++){
    const current=a.resume('refund').task
    const stage=current.stage
    a.write('task_checkpoint','checkpoint-'+n,{id:'refund',task_revision:current.revision,stage,
      result:{summary:'合成阶段记录。'.repeat(1400),source_refs:['request'],evidence:[],unresolved:['退款文案待核实']}})
    a.write('task_revise','revise-'+n,{id:'refund',task_revision:a.resume('refund').task.revision,contract})
  }
  const full=a.resume('refund')
  assert.deepEqual(a.call('task_resume',{id:'refund',view:'full'}),full)
  const revision=a.revision(),result=brief(a,'refund')
  for(const key of vital)assert.deepEqual(result[key],full[key],key)
  assert.equal(result.view,'brief')
  assert.deepEqual(result.task.contract,full.task.contract)
  assert.equal(result.task.history,undefined)
  assert.equal(result.details.omitted.history,full.task.history.length)
  assert.deepEqual(a.call(result.details.tool,result.details.arguments),full)
  assert.equal(result.context.records[0].id,'request')
  assert.equal(result.context.records[0].partial,true)
  assert.equal(result.context.records[0].excerpt.length>0,true)
  assert.ok(result.context.records.reduce((n,r)=>n+[...r.excerpt].length,0)<=2000)
  const read=result.context.records[0].read
  assert.equal(a.call(read.tool,read.arguments).record.body,body)
  assert.ok(Buffer.byteLength(JSON.stringify(result))<Buffer.byteLength(JSON.stringify(full))/3)
  const taskBytes=readFileSync(a.file('.pm-studio/runs/refund.json'))
  await mcp(a,async call=>{
    assert.deepEqual(await call('task_resume',{id:'refund',view:'brief'}),result)
    const schema=await call('pm_tool_search',{names:['task_resume','task_list'],include_schema:true})
    assert.ok(JSON.stringify(schema).includes('context_budget'))
  })
  assert.equal(a.revision(),revision)
  assert.equal(sha(readFileSync(a.file('.pm-studio/runs/refund.json'))),sha(taskBytes))
  t.diagnostic(JSON.stringify({full_bytes:Buffer.byteLength(JSON.stringify(full)),brief_bytes:Buffer.byteLength(JSON.stringify(result))}))
})

test('接续正文预算按 Unicode 字符截断，失效来源与未决问题在摘要中完整保留',t=>{
  const {a,init}=fixture(t,'session-stale');init()
  const body='订单退款😀'.repeat(1200)
  a.change('source',[{...source('request',body),title:'退款原话'}])
  a.start('refund','核对退款文案',['request'])
  const task=a.resume('refund').task
  a.write('task_status','wait',{id:'refund',task_revision:task.revision,status:'waiting_input',reason:'退款截止时间待用户决定'})
  for(const context_budget of [256,2000,20000]){
    const result=brief(a,'refund',{context_budget})
    assert.ok(result.context.records.reduce((n,r)=>n+[...r.excerpt].length,0)<=context_budget)
    assert.ok(result.context.records.every(r=>!r.excerpt.includes('�')))
    assert.equal(result.status_reason,'退款截止时间待用户决定')
    assert.equal(result.state,'等待决定')
  }
  a.change('changed',[{...source('request',body+'新期限'),title:'退款原话'}])
  const full=a.resume('refund'),result=brief(a,'refund',{context_budget:256})
  assert.deepEqual(result.invalidated_inputs,['request'])
  for(const key of vital)assert.deepEqual(result[key],full[key],key)
  assert.equal(result.whole_delivery,false)
})

test('任务列表先筛选再分页，跨会话覆盖全部任务，损坏记录明确报告',async t=>{
  const {a,init}=fixture(t,'session-list');init()
  for(const id of ['c','a','b'])a.start(id,'核对'+id)
  const current=a.resume('b').task
  a.write('task_status','cancel-b',{id:'b',task_revision:current.revision,status:'cancelled',reason:'用户取消本次委托'})
  const before=a.revision()
  const first=a.call('task_list',{limit:2})
  assert.deepEqual(first.tasks.map(t=>t.id),['a','b'])
  assert.equal(first.total,3)
  assert.equal(first.truncated,true)
  const rest=a.call('task_list',{limit:2,offset:first.next_offset})
  assert.deepEqual(rest.tasks.map(t=>t.id),['c'])
  assert.equal(rest.next_offset,null)
  assert.equal(rest.truncated,false)
  assert.deepEqual(a.call('task_list',{status:'running',limit:1,offset:1}).tasks.map(t=>t.id),['c'])
  assert.deepEqual(a.call('task_list',{status:'cancelled'}).tasks.map(t=>t.id),['b'])
  assert.equal(a.call('task_list',{offset:99}).tasks.length,0)
  assert.equal(a.call('task_list',{}).tasks.length,3)
  assert.equal(a.resume('b').state,'已取消')
  assert.equal(brief(a,'b').state,'已取消')
  assert.equal(brief(a,'b').status_reason,'用户取消本次委托')
  assert.equal(brief(a,'b').next_action.terminal,true)
  assert.equal(a.revision(),before)
  // 损坏的是本用例创建的记录，只读列表必须报告，不能伪装成空项目。
  save(a.file('.pm-studio/runs/broken.json'),'{')
  const damaged=a.call('task_list',{status:'running',limit:1})
  assert.equal(damaged.total,2)
  assert.equal(damaged.read_issues.total,1)
  assert.equal(damaged.read_issues.items[0].path,'.pm-studio/runs/broken.json')
  await mcp(a,async call=>assert.deepEqual(await call('task_list',{status:'running',limit:1}),damaged))
})

test('默认任务列表有界，下一页明确列出余项',t=>{
  const {a,init}=fixture(t,'session-list-bound');init()
  a.start('task-000','核对普通文案')
  const original=JSON.parse(readFileSync(a.file('.pm-studio/runs/task-000.json')))
  // 规模测试复用合法结构，不把夹具写入行为计为业务验收。
  for(let n=1;n<53;n++){const id='task-'+String(n).padStart(3,'0');save(a.file('.pm-studio/runs/'+id+'.json'),{...original,id})}
  const result=a.call('task_list')
  assert.equal(result.tasks.length,50)
  assert.equal(result.total,53)
  assert.equal(result.next_offset,50)
  assert.equal(result.truncated,true)
  assert.equal(a.call('task_list',{offset:result.next_offset}).tasks.length,3)
})

test('接续与列表拒绝未知参数、非法视图、预算及分页',t=>{
  const {a,init}=fixture(t,'session-input');init();a.start('task','核对文案')
  for(const extra of [{view:'unknown'},{context_budget:255},{context_budget:20001},{context_budget:1.5},{context_budget:-1},{extra:true}])
    a.call('task_resume',{id:'task',...extra},/INVALID_INPUT/)
  for(const input of [{status:'missing'},{limit:0},{limit:101},{limit:1.5},{offset:-1},{extra:true}])
    a.call('task_list',input,/INVALID_INPUT/)
})

test('已完成文档改稿后，摘要保留完整的失效产物与完成问题',async t=>{
  const {a,init}=fixture(t,'session-evidence');init()
  const expected='请在收银台办理。'
  a.change('source',[source('request','只校正文案错字，其他规则不变。')],{artifacts:[document('spec',expected)]})
  verifySpec(a,'spec',['request'],expected,'first','核对来源')
  const contract={goal:'只校正文案错字',interaction:'deliver',scope:'project',strategy:'model_first',
    change_tier:'scoped_change',artifacts:['spec'],acceptance:['核对来源'],authorization_basis:'合成文案委托',context_refs:['request']}
  a.write('task_start','start',{id:'copy',contract})
  for(const stage of ['delivery','validation']){
    const task=a.resume('copy').task
    a.write('task_checkpoint','checkpoint-'+stage,{id:'copy',task_revision:task.revision,stage,
      result:{summary:'已读取原稿并核对当前文案',source_refs:['request'],evidence:[],unresolved:[],
        acceptance:stage==='validation'?[{criterion:'核对来源',evidence_refs:['artifact:spec']}]:[]}})
  }
  a.write('task_finish','finish',{id:'copy',task_revision:a.resume('copy').task.revision})
  assert.equal(brief(a,'copy').whole_delivery,true)
  a.change('edit',[],{artifacts:[document('spec','已被再次修改的文案。')]})
  const full=a.resume('copy'),result=brief(a,'copy',{context_budget:256})
  assert.equal(result.whole_delivery,false)
  assert.deepEqual(result.unverified_artifacts,['spec'])
  assert.ok(result.completion_issues.length>0)
  for(const key of vital)assert.deepEqual(result[key],full[key],key)
  await mcp(a,async call=>assert.deepEqual(await call('task_resume',{id:'copy',view:'brief',context_budget:256}),result))
})

test('等待能力、执行失败和恢复的原因按当前状态返回',t=>{
  const {a,init}=fixture(t,'session-reasons');init();a.start('copy','校正文案')
  for(const [status,state,reason] of [
    ['waiting_capability','等待能力','浏览器暂不可用'],
    ['failed','执行失败','原稿无法读取'],
    ['running','进行中','已恢复读取能力'],
  ]){
    a.write('task_status',status,{id:'copy',task_revision:a.resume('copy').task.revision,status,reason})
    const full=a.resume('copy'),result=brief(a,'copy')
    assert.equal(result.state,state)
    assert.equal(result.status_reason,status==='running'?null:reason)
    for(const key of vital)assert.deepEqual(result[key],full[key],key)
  }
})
