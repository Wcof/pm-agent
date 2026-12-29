// 对照两版实际接续结果。每个委托独立建档，旧版漏项照实记录，新版逐项断言。
import assert from 'node:assert/strict'
import {mkdirSync,mkdtempSync,readFileSync} from 'node:fs'
import {join,resolve} from 'node:path'

const programs=process.argv.slice(2).map(path=>resolve(path))
assert.equal(programs.length,2,'node evals/agent-continuity.mjs BEFORE AFTER')
const output=resolve('.tmp/evals/agent-continuity')
mkdirSync(output,{recursive:true})
const dir=mkdtempSync(join(output,'run-'))
console.log(dir)
process.env.PM_STUDIO_MEMORY_OUTPUT=dir
process.env.PM_STUDIO_BIN=programs[1]
const {fixture,source,item,mcp,sha,save}=await import('../tests/memory_fixture.mjs')
const signatures=programs.map(p=>sha(readFileSync(p)))
assert.notEqual(...signatures)
const report={programs,signatures,results:[]}
const initial='撤单成功返还积分', repeat='同一订单再次撤单不重复返还', failure='写入失败时余额与流水不变'
const words='F01 撤单后返还积分。'+repeat+'。'+failure+'。'
const base={interaction:'deliver',scope:'project',strategy:'model_first',artifacts:['spec'],authorization_basis:'合成门店样例'}

for(const [index,program] of programs.entries()){
  const end=[]
  const {a,init,dir:sample}=fixture({diagnostic(){},after:fn=>end.push(fn)},'version-'+index,program)
  init()
  const notes=Array.from({length:20},(_,i)=>source('n'+i,'门店说明'))
  a.change('seed',[source('order',words),...notes,item('opt','decision','备选处理方式。',['order']),
    item('chosen','decision','按门店处理方式执行。',[...notes.map(n=>n.id),'order'],'accepted')])
  const simple={...base,goal:'门店说明改错字',acceptance:['文案无错字'],change_tier:'ui_local'}
  const results=[]
  function record(name,expected,observed){
    results.push({name,expected,observed,matched:JSON.stringify(expected)===JSON.stringify(observed)})
  }
  const start=(id,ref)=>a.write('task_start','open-'+id,{id,contract:{...simple,context_refs:[ref]}})
  record('仅候选决定不扩大范围',false,start('candidate','opt').review_policy.required)
  const risk=start('via','chosen')
  record('已采纳决定关联的第 21 份原话应审',true,risk.review_policy.required)
  a.write('task_revise','reword',{id:'via',task_revision:risk.task.revision,contract:{...simple,context_refs:['n0']}})
  await mcp(a,async call=>{
    const current=await call('task_resume',{id:'via'})
    save(join(sample,'risk.json'),current)
    record('删掉引用并换会话仍应审',true,current.review_policy.required)
  },program)
  record('直接引用重大变更应审',true,start('direct','order').review_policy.required)
  const id='refund',run_id='refund-run'
  const contract={...base,goal:'撤单',autopilot:true,run_id,context_refs:['order'],acceptance:[initial]}
  a.call('task_start',{operation_id:'begin',expected_revision:a.revision(),_trace:{task_id:id,run_id},input:{id,contract}})
  for(const [step,acceptance,missing] of [['add',[initial,repeat,failure],[]],['remove',[initial],[repeat,failure]],
    ['partial',[initial,failure],[repeat]],['restore',[initial,repeat,failure],[]]]){
    a.write('task_revise',step,{id,task_revision:a.resume(id).task.revision,contract:{...contract,acceptance}})
    await mcp(a,async call=>{
      const current=await call('task_resume',{id})
      assert.equal(current.whole_delivery,false)
      save(join(sample,step+'.json'),current)
      record(step,missing,current.autopilot.scope_removed_without_basis)
    },program)
  }
  for(const finish of end)finish()
  report.results.push({sample,matched:results.filter(row=>row.matched).length,results})
  save(join(dir,'report.json'),report)
  console.log(JSON.stringify(results))
  if(index)for(const row of results)assert.deepEqual(row.observed,row.expected,row.name)
}
