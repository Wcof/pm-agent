// 跨进程交接、授权和检索。只使用临时工作区与合成材料，所有入口均指向同一程序。
import assert from 'node:assert/strict'
import {createHash} from 'node:crypto'
import {spawnSync,spawn} from 'node:child_process'
import {once} from 'node:events'
import {createInterface} from 'node:readline'
import {cpSync,existsSync,mkdirSync,mkdtempSync,readFileSync,readdirSync,statSync,writeFileSync} from 'node:fs'
import {dirname,join,resolve} from 'node:path'

const binary=resolve(process.env.PM_STUDIO_BIN || 'target/debug/pm-studio')
const output=resolve(process.env.PM_STUDIO_MEMORY_OUTPUT || '.tmp/evals/project-memory')
const sha=bytes=>createHash('sha256').update(bytes).digest('hex')
const signature=sha(readFileSync(binary))
const read=path=>readFileSync(path,'utf8')
const json=path=>JSON.parse(read(path))
const save=(path,value)=>{mkdirSync(dirname(path),{recursive:true});writeFileSync(path,typeof value==='string'||Buffer.isBuffer(value)?value:JSON.stringify(value,null,2))}
const source=(id,body,kind='user_statement')=>({schema_version:1,id,kind:'source',title:body,status:'proposed',source_refs:[],relations:[],rationale:'',body,
  source:{kind,locator:'fixture/'+id,captured_at:'2026-12-26',access_status:'obtained'}})
const item=(id,kind,body,refs,status='proposed',relations=[])=>({schema_version:1,id,kind,title:body,body,source_refs:refs,status,relations,rationale:'合成业务输入'})
const contract=(goal,refs=[])=>({goal,interaction:'discuss',scope:'project',strategy:'model_first',artifacts:[],acceptance:['核对来源'],authorization_basis:'仅限合成样例',context_refs:refs})
const ids=value=>value.hits.map(hit=>hit.id)
const allFiles=root=>readdirSync(root,{recursive:true}).map(f=>join(root,f)).filter(f=>statSync(f).isFile())
function fixture(t,name,program=binary) {
  mkdirSync(output,{recursive:true})
  const dir=mkdtempSync(join(output,name+'-'))
  t.diagnostic(dir)
  const hash=program===binary?signature:sha(readFileSync(program))
  t.after(()=>assert.equal(sha(readFileSync(program)),hash))
  save(join(dir,'identity.json'),{binary:program,signature:hash,node:process.version})
  const project=join(dir,'project')
  const vault=join(dir,'PRIVATE_PATH_MARKER')
  const home=join(dir,'private-A')
  mkdirSync(vault);mkdirSync(project)
  function client(root=project,profile=home) {
    const env={...process.env,PM_STUDIO_HOME:profile,PM_STUDIO_REVIEW_RECEIPTS:join(profile,'receipts')}
    const argv=['--root',root]
    const file=name=>join(root,name)
    function run(args,input={},failure) {
      const result=spawnSync(program,[...argv,...args],{env,input:JSON.stringify(input),encoding:'utf8',timeout:15000,maxBuffer:12*1024*1024})
      assert.ifError(result.error)
      if(failure) {
        assert.notEqual(result.status,0,'应拒绝 '+args.join(' '))
        assert.ok(!result.stderr.includes('PRIVATE_PATH_MARKER'),result.stderr)
        const error=JSON.parse(result.stderr);assert.match(error.code,failure,result.stderr);return error
      }
      assert.equal(result.status,0,args.join(' ')+' '+result.stderr)
      const value=JSON.parse(result.stdout)
      const visible=root===vault&&value.root===vault?JSON.stringify({...value,root:undefined}):result.stdout
      assert.ok(!visible.includes('PRIVATE_PATH_MARKER'),args.join(' ')+' 暴露本机路径')
      return value
    }
    const call=(name,input={},failure)=>run(['call',name,'--input','-'],input,failure)
    const local=(input,failure)=>run(['memory-local','--input','-'],input,failure)
    const authorize=(rights,directory=vault,failure)=>local({action:'authorize',libraries:[{directory,rights}]},failure)
    const open=()=>call('project_open')
    const revision=()=>open().revision
    const search=(query,options={})=>call('context_search',{query,limit:20,budget:4096,...options})
    const get=(id,options={},failure)=>call('context_read',{id,...options},failure)
    const write=(tool,operation_id,input,failure)=>call(tool,{operation_id,expected_revision:revision(),input},failure)
    const change=(operation_id,records=[],extra={},failure)=>call('changes_prepare',{operation_id,expected_revision:revision(),auto_apply:true,reason:'隔离材料',records,...extra},failure)
    const start=(id,goal,refs=[],failure)=>write('task_start','start-'+id,{id,contract:contract(goal,refs)},failure)
    const resume=id=>call('task_resume',{id})
    const protect=(input,failure)=>run(['protect','--input','-'],typeof input==='string'?{action:input}:input,failure)
    return {root,env,argv,file,run,call,local,authorize,open,revision,search,get,write,change,start,resume,protect}
  }
  const a=client()
  const config={schema_version:1,id:'shop',name:'门店',mode:'project',data_root:'business/pm'}
  const init=()=>a.call('project_open',{initialize:config})
  const copy=(name,profile)=>{
    const dest=join(dir,name)
    for(const path of ['.pm-studio/project.json','.pm-studio/runs','business/pm']) {
      mkdirSync(dirname(join(dest,path)),{recursive:true});cpSync(a.file(path),join(dest,path),{recursive:true})
    }
    return client(dest,profile)
  }
  return {dir,project,vault,home,client,a,config,init,copy}
}

async function mcp(client,check,program=binary) {
  const child=spawn(program,[...client.argv,'serve'],{env:client.env,stdio:['pipe','pipe','pipe']})
  const exit=once(child,'exit')
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  const timer=setTimeout(()=>child.kill(),30000)
  let seq=0
  const send=async(method,params,notify=false)=>{
    child.stdin.write(JSON.stringify({jsonrpc:'2.0',method,params,id:notify?undefined:++seq})+'\n')
    if(notify)return
    const response=JSON.parse((await lines.next()).value)
    assert.equal(response.id,seq);assert.equal(response.error,undefined);return response.result
  }
  try {
    await send('initialize',{protocolVersion:'2025-06-18',clientInfo:{name:'memory',version:'1'},capabilities:{}})
    await send('notifications/initialized',{},true)
    const {tools}=await send('tools/list',{})
    assert.ok(!tools.some(t=>t.name.includes('memory-local')))
    const call=async(name,args={},failure)=>{
      const r=await send('tools/call',{name:'pm_tool_call',arguments:{name,arguments:args}})
      const text=r.content[0].text
      if(failure){assert.match(text,failure);return}
      assert.notEqual(r.isError,true,text);return JSON.parse(text)
    }
    await check(call)
  } finally {child.stdin.end();const [code]=await exit;clearTimeout(timer);assert.equal(code,0)}
}

const root='business/pm/artifacts/'
const status=(a,id)=>a.call('artifact_status',{id,verbose:true})
function specRule(id,ref,expected) {
  return {id:'check-'+id,source_refs:[ref],status:'decided',actor:'收银员',precondition:'已打开说明',
    decision:expected,effect:'能按当前口径办理',failure:'口径不可用时暂停办理'}
}
function verifySpec(a,id,refs,expected,step,criterion) {
  const path=root+id+'.md', rule_contract=root+id+'.rules.json'
  const rule=specRule(id,refs[0],expected)
  const check='business_review',case_id='text-'+id
  const input_digests=Object.fromEntries(refs.map(ref=>[ref,a.get(ref).digest]))
  const covers=['rule:'+rule.id]
  if(criterion) covers.push('acceptance:'+criterion)
  const content=JSON.stringify([rule])
  if(!existsSync(a.file(rule_contract))||read(a.file(rule_contract))!==content)
    a.change('rule-'+step,[],{artifacts:[{path:rule_contract,content}]})
  a.write('artifact_register','register-'+step,{id,kind:'document',path,inputs:[refs[0]],checks:[],rule_contract,input_digests,
    business_rules:[{...rule,success_case:case_id,failure_case:null,no_failure_reason:'只比对一条已登记说明，反例另验来源失效与撤权'}],
    verification_cases:[{id:case_id,check,procedure:'逐字对照当前业务原稿',covers,expected:{value:true},
      assertions:[{id:'value',pointer:'/value',operator:'equal',operand:{kind:'literal',value:expected}}]}]})
  const {artifact_digest,verification_digest}=status(a,id).manifest
  const identity={target_digest:artifact_digest,verification_digest,executor:'fixture-document-read'}
  const dir=root+'.evidence/'+id+'/'+step+'/',observation=dir+'read.json',report=dir+'report.json'
  const quote=read(a.file(path)).trim().split('\n').at(-1)
  assert.equal(quote,expected)
  const observations={value:quote,citations:[{path,quote}],rationale:'读取当前原稿并逐字比对指定业务句子。'}
  save(a.file(observation),{schema_version:1,...identity,case_id,observations,errors:[],attachments:[]})
  save(a.file(report),{schema_version:2,...identity,check,results:[{case_id,actual:{value:quote===expected},evidence:[observation]}]})
  a.write('artifact_check','check-'+step,{id,reports:[{target_digest:artifact_digest,executor:identity.executor,check,status:'passed',evidence:[report],limitations:['合成原稿单项检查，不证明整轮交付或人工签收']}]})
  assert.equal(status(a,id).passed,true)
}
const document=(id,body)=>({path:root+id+'.md',content:'# 门店办理说明\n## [part-'+id+'] 目前口径\n'+body+'\n'})

export {binary,sha,read,json,save,source,item,ids,allFiles,fixture,mcp,root,status,verifySpec,specRule,document}
