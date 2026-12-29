import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {readFileSync,existsSync} from 'node:fs'
import {resolve} from 'node:path'
import test from 'node:test'
import {fixture,binary,mcp,source,item,save} from './memory_fixture.mjs'

const hookPath=resolve('.agents/skills/pm-studio/scripts/hook.mjs')
function hook(a,event='Stop',extra=[],environment={}){
  const process=spawnSync(globalThis.process.execPath,[hookPath,'--root',a.root,'--binary',binary,'--host','cli',...extra],{
    env:{...a.env,...environment},encoding:'utf8',timeout:30000,
    input:JSON.stringify({hook_event_name:event,session_id:'independent-execution',cwd:a.root})})
  assert.ifError(process.error)
  return {status:process.status,value:JSON.parse(process.stdout),stderr:process.stderr}
}
function oldTasks(a,count=52){
  a.start('task-000','核对普通文案')
  a.write('task_status','cancel-seed',{id:'task-000',task_revision:a.resume('task-000').task.revision,status:'cancelled',reason:'隔离数据准备'})
  const seed=JSON.parse(readFileSync(a.file('.pm-studio/runs/task-000.json')))
  // 使用合法任务结构生成规模夹具，不以这些副本证明业务流程完成。
  for(let index=1;index<count;index++){const id='task-'+String(index).padStart(3,'0');save(a.file('.pm-studio/runs/'+id+'.json'),{...seed,id})}
}

test('自动收尾检查第一页之后的新任务，不能因分页漏检',t=>{
  const {a,init}=fixture(t,'execution-late');init();oldTasks(a)
  assert.equal(hook(a,'UserPromptSubmit').status,0)
  a.start('z-current','核对退款流程')
  const result=hook(a)
  assert.equal(result.status,0,result.stderr)
  assert.equal(result.value.decision,'block')
  assert.match(result.value.reason,/z-current.*尚未完成/)
})

test('显式任务检查直接定位任务，项目超过 128 项也不受全量扫描限制',t=>{
  const {a,init}=fixture(t,'execution-explicit');init();oldTasks(a,132)
  a.start('z-current','核对退款流程')
  const result=hook(a,'Stop',['--task','z-current'])
  assert.equal(result.status,2,result.stderr)
  assert.equal(result.value.passed,false)
  assert.deepEqual(Object.keys(result.value.tasks),['z-current'])
  assert.match(result.value.issues.join(' '),/z-current.*尚未完成/)
  assert.ok(!result.value.issues.join(' ').includes('不存在'))
})

test('旧式完整检查分页读取并保留 128 项边界，读取问题明确失败',t=>{
  const {a,init}=fixture(t,'execution-pages');init();oldTasks(a)
  a.start('z-current','核对退款流程')
  const environment={PM_STUDIO_STRICT_HOOK:'1'}
  assert.equal(hook(a,'UserPromptSubmit',[],environment).status,0)
  a.write('task_status','updated',{id:'z-current',task_revision:a.resume('z-current').task.revision,status:'running',reason:'继续核对'})
  assert.match(hook(a,'Stop',[],environment).value.reason,/z-current.*尚未完成/)
  save(a.file('.pm-studio/runs/broken.json'),'{')
  const broken=hook(a,'UserPromptSubmit',[],environment)
  assert.equal(broken.status,1)
  assert.match(broken.value.systemMessage,/读取|损坏/)
})

test('已记录的任务损坏后自动收尾必须报告失败',t=>{
  const {a,init}=fixture(t,'execution-corrupt');init();a.start('current','核对退款流程')
  assert.equal(hook(a,'UserPromptSubmit').status,0)
  save(a.file('.pm-studio/runs/current.json'),'{')
  const result=hook(a)
  assert.equal(result.value.decision,'block')
  assert.match(result.value.reason,/current.*无法完成检查/)
})

test('项目查询一次取得相关现行依据和方法，CLI 与 MCP 一致且不改项目修订',async t=>{
  const {a,init}=fixture(t,'execution-focus');init()
  const text='订单退款需核对原流水，重复退款不能重复入账。'
  a.change('sources',[source('refund-request',text),item('refund-period','decision','退款期限为 15 天',['refund-request'],'accepted'),source('shift','排班由店长审批。')])
  const query='写订单退款的产品需求文档',budget=512,before=a.revision()
  const result=a.call('project_open',{query,context_budget:budget})
  const search=a.call('context_search',{query,limit:8,budget})
  const methods=a.call('method_search',{query,limit:3,include_steps:true})
  assert.equal(result.revision,before)
  assert.equal(result.focus.query,query)
  assert.deepEqual(result.focus.methods,methods)
  assert.deepEqual(result.focus.context.records.map(r=>r.id),search.hits.map(r=>r.id))
  assert.equal(result.focus.context.total,search.total)
  assert.deepEqual(result.focus.context.navigation,search.navigation)
  for(const [index,record] of result.focus.context.records.entries()){
    assert.equal(record.excerpt,search.hits[index].record.body)
    assert.equal(record.digest,search.hits[index].digest)
    assert.equal(a.call(record.read.tool,record.read.arguments).digest,record.digest)
  }
  assert.ok(result.focus.context.records.reduce((total,r)=>total+[...r.excerpt].length,0)<=budget)
  assert.ok(!result.focus.context.records.some(r=>r.id==='shift'))
  assert.equal(a.call('project_open').focus,undefined)
  await mcp(a,async call=>assert.deepEqual(await call('project_open',{query,context_budget:budget}),result))
  assert.equal(a.revision(),before)
})

test('新决定替代旧口径后项目查询不推荐旧版，仍保留原件追溯',t=>{
  const {a,init}=fixture(t,'execution-current-basis');init()
  a.change('first',[source('request','退款期限 7 天。'),item('seven','decision','退款期限 7 天',['request'],'accepted')])
  a.change('second',[source('feedback','退款期限延长到 15 天。'),item('fifteen','decision','退款期限 15 天',['feedback'],'accepted',[{kind:'supersedes',target:'seven'}])])
  const result=a.call('project_open',{query:'退款期限'})
  assert.ok(result.focus.context.records.some(r=>r.id==='fifteen'))
  assert.ok(!result.focus.context.records.some(r=>r.id==='seven'))
  assert.equal(a.get('seven').record.body,'退款期限 7 天')
})

test('项目摘要的截断与任务读取问题有明确提示',t=>{
  const {a,init}=fixture(t,'execution-summary');init();oldTasks(a,10)
  for(let index=0;index<10;index++){
    const id='task-'+String(index).padStart(3,'0'),path=a.file('.pm-studio/runs/'+id+'.json')
    const task=JSON.parse(readFileSync(path));save(path,{...task,status:'running'})
  }
  for(let index=0;index<14;index++)a.change('doc-'+index,[],{artifacts:[{path:'business/pm/artifacts/doc-'+String(index).padStart(2,'0')+'.md',content:'# 合成说明'}]})
  save(a.file('.pm-studio/runs/broken.json'),'{')
  const summary=a.call('project_open').summary
  assert.equal(summary.active_tasks.length,8)
  assert.equal(summary.active_task_count,10)
  assert.equal(summary.task_read_issues.total,1)
  assert.equal(summary.docs.length,12)
  assert.equal(summary.doc_count,14)
  assert.equal(summary.truncated,true)
  assert.equal(summary.read_more.tasks.tool,'task_list')
})

test('项目查询在任何初始化写入前拒绝非法输入',t=>{
  const {a,config}=fixture(t,'execution-invalid')
  for(const request of [{query:''},{query:'  '},{query:'字'.repeat(513)},{context_budget:500},{query:'退款',context_budget:255},{query:'退款',context_budget:20001},{initialize:config,query:'退款'}]){
    a.call('project_open',request,/INVALID_INPUT/)
    assert.equal(existsSync(a.file('.pm-studio/project.json')),false)
  }
})
