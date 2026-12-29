import assert from 'node:assert/strict'
import {spawnSync} from 'node:child_process'
import {existsSync,mkdirSync,mkdtempSync,readFileSync,readdirSync,rmSync} from 'node:fs'
import {join,resolve} from 'node:path'
import test from 'node:test'
import {binary,mcp,read,save,sha,source} from './memory_fixture.mjs'
import {toolNames} from '../.agents/skills/pm-studio/scripts/setup.mjs'

const setup=resolve('.agents/skills/pm-studio/scripts/setup.mjs')
test('独立模式只依赖通用工具，仍拒绝验收、任务、文档或知识能力缺失与重复名称',()=>{
  const cli=spawnSync(binary,['tools'],{encoding:'utf8'})
  assert.equal(cli.status,0,cli.stderr)
  const result=JSON.parse(cli.stdout)
  const tools=(result.tools??result).filter(t=>!t.name.startsWith('workbench_'))
  assert.equal(toolNames(tools,'CLI',true).size,tools.length)
  assert.throws(()=>toolNames(tools,'CLI',false),/workbench_/)
  assert.throws(()=>toolNames([...tools,tools[0]],'CLI',true),/重复/)
  for(const required of ['artifact_check','task_resume','doc_edit','context_search','method_read','task_finish'])
    assert.throws(()=>toolNames(tools.filter(t=>t.name!==required),'CLI',true),new RegExp(required))
})

function project(t){
  const output=resolve('.tmp/evals/standalone')
  mkdirSync(output,{recursive:true})
  const root=mkdtempSync(join(output,'独立 Agent '))
  t.after(()=>rmSync(root,{recursive:true,force:true}))
  const env={...process.env,PM_STUDIO_HOME:join(root,'local-home')}
  const argv=['--root',root]
  const install=(script,hosts,...args)=>spawnSync(process.execPath,[script,...argv,'--hosts',hosts,...args],{env,encoding:'utf8',timeout:30000})
  const parse=run=>{assert.ifError(run.error);assert.equal(run.status,0,run.stderr);return JSON.parse(run.stdout)}
  return {root,env,argv,install,parse}
}

test('独立安装在写入前拒绝混用宿主与专用选项',t=>{
  const {root,install}=project(t)
  for(const args of [['standalone,codex'],['standalone','--workbuddy-config',root],['standalone','--deepseek-native']]){
    const result=install(setup,...args,'--binary',binary)
    assert.equal(result.status,1)
    assert.equal(JSON.parse(result.stderr).code,'SETUP_FAILED')
    assert.deepEqual(readdirSync(root),[])
  }
})

test('通用 Bot 独立安装、命令行建任务、重装后用新 MCP 会话接续，不触碰宿主配置',async t=>{
  const {root,env,argv,install,parse}=project(t)
  const notes={'AGENTS.md':'# 自有工作约定','CLAUDE.md':'自有路由','.mcp.json':'保留原样','.codex/config.toml':'自有配置'}
  for(const [name,text] of Object.entries(notes))save(join(root,name),text)
  const report=parse(install(setup,'standalone','--binary',binary))
  assert.deepEqual(report.hosts,[])
  assert.equal(report.activation_ready,false)
  assert.equal(report.verification.cli,'passed')
  assert.equal(report.verification.mcp,'passed')
  assert.equal(report.verification.method_steps,true)
  const adapter=report.standalone
  assert.deepEqual(adapter,{command:report.binary,args:[...argv,'serve'],skill:join(root,'.agents/skills/pm-studio/SKILL.md'),hook:'explicit_cli_required'})
  assert.equal(read(adapter.skill),read(resolve('.agents/skills/pm-studio/SKILL.md')))
  assert.match(read(join(root,'.pm-studio/START.md')),/--hosts standalone --check/)
  const call=(name,input={})=>parse(spawnSync(adapter.command,[...argv,'call',name,'--input','-'],{input:JSON.stringify(input),env,encoding:'utf8',timeout:10000}))
  const first=call('project_open')
  assert.equal(first.root,root)
  const query='写撤单的产品需求文档', method=call('method_search',{query,limit:3}).methods[0]
  assert.equal(method.id,'spec-plan')
  const digest=call('method_read',{id:method.id}).digest
  const words='F01 撤单只退一次，原流水保留。'
  call('changes_prepare',{expected_revision:first.revision,operation_id:'source',reason:'合成原话',records:[source('request',words)],auto_apply:true})
  const id='refund', contract={goal:'门店撤单',context_refs:['request'],interaction:'discuss',scope:'project',strategy:'model_first',
    acceptance:['保留原流水'],authorization_basis:'本地合成样例',artifacts:[]}
  const initial=call('task_start',{operation_id:'start',expected_revision:call('project_open').revision,input:{id,contract}})
  assert.deepEqual(initial.request_trace.sources.request.feature_ids_to_review,['F01'])
  const installed=join(root,'.agents/skills/pm-studio/scripts/setup.mjs')
  for(const args of [[],['--check']])assert.deepEqual(parse(install(installed,'standalone',...args)).standalone,adapter)
  assert.equal(sha(readFileSync(adapter.command)),sha(readFileSync(binary)))
  await mcp({env,argv},async invoke=>{
    assert.equal((await invoke('method_read',{id:method.id})).digest,digest)
    const combined=await invoke('method_search',{query,limit:3,include_steps:true})
    assert.equal(combined.methods[0].steps.digest,digest)
    assert.deepEqual(combined,call('method_search',{query,limit:3,include_steps:true}))
    const result=await invoke('task_resume',{id})
    assert.equal(result.context.hits[0].record.body,words)
    assert.deepEqual(result.request_trace,initial.request_trace)
    assert.equal(result.whole_delivery,false)
  },adapter.command)
  for(const [name,text] of Object.entries(notes))assert.equal(read(join(root,name)),text)
  for(const name of ['.claude','.codebuddy','.workbuddy','.zcode','.codex/hooks.json','.pm-studio/runtime/deepseek-desktop'])assert.ok(!existsSync(join(root,name)))
  const hook=join(root,'.pm-studio/runtime/hook.mjs')
  const checked=spawnSync(process.execPath,[hook,...argv,'--binary',adapter.command,'--host','cli','--task',id],{env,encoding:'utf8',timeout:10000})
  assert.equal(checked.status,2,checked.stderr)
  assert.equal(JSON.parse(checked.stdout).passed,false)
})
