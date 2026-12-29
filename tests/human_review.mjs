// Protocol tests with a simulated MCP client. No real user confirmation is recorded.
import assert from 'node:assert/strict'
import { spawn } from 'node:child_process'
import { once } from 'node:events'
import { createInterface } from 'node:readline'
import test from 'node:test'
import { binary, fixture, source, document, verifySpec, json, save } from './memory_fixture.mjs'

async function request(a, args, reply, {enabled=true, capabilities={elicitation:{form:{}}}, direct=false}={}) {
  const child=spawn(binary,[...a.argv,'serve',...(enabled?['--human-review']:[])],{env:a.env})
  const done=once(child,'exit')
  const timer=setTimeout(()=>child.kill(),15000)
  const lines=createInterface({input:child.stdout})[Symbol.asyncIterator]()
  const next=async()=>JSON.parse((await lines.next()).value)
  const send=data=>child.stdin.write(JSON.stringify({jsonrpc:'2.0',...data})+'\n')
  try {
    send({id:10,method:'initialize',params:{protocolVersion:'2025-11-25',clientInfo:{name:'fixture',version:'1'},capabilities}})
    assert.ok((await next()).result)
    send({method:'notifications/initialized'})
    const params={name:'human_review',arguments:args}
    send({id:11,method:'tools/call',params:direct?params:{name:'pm_tool_call',arguments:params}})
    let msg=await next()
    if(reply) {
      assert.equal(msg.method,'elicitation/create',JSON.stringify(msg))
      assert.deepEqual(msg.params.requestedSchema.required,['choice'])
      send({id:msg.id,result:reply(msg.params)})
      msg=await next()
    }
    assert.equal(msg.id,11,JSON.stringify(msg))
    const data=JSON.parse(msg.result.content[0].text)
    assert.equal(Boolean(msg.result.isError),Boolean(data.code),JSON.stringify(data))
    return data
  } finally {
    child.stdin.end()
    await done
    clearTimeout(timer)
  }
}

const select={kind:'decision',id:'expiry'}
const accept=(choice,comment='')=>()=>({action:'accept',content:{choice,comment}})
test('only an explicit, valid response to a current decision card is committed',async t=>{
  const {a,init}=fixture(t,'decision-form')
  init()
  const card={...source('expiry','过期积分处理','model_inference'),template:'decision-card',rationale:'待定',
    decision_card:{level:'L3',question:'过期积分返还吗？',blocking:true,status:'open',rationale:'确认范围',
      impact_scope:{pages:['cashier']},options:[{id:'yes',label:'返还'},{id:'no',label:'不返还'}]}}
  a.change('card',[card])
  const original=a.revision()
  a.call('human_review',select,/HUMAN_CHANNEL_REQUIRED/)
  for(const opts of [{enabled:false},{capabilities:{}},{capabilities:{elicitation:{url:{}}}}])
    assert.equal((await request(a,select,null,opts)).code,'HUMAN_CHANNEL_REQUIRED')
  for(const extra of [{approved:true},{answer:'yes'},{actor:'human'},{scope:'artifact'}])
    assert.equal((await request(a,{...select,...extra})).code,'INVALID_INPUT')
  for(const action of ['cancel','decline'])
    assert.equal((await request(a,select,()=>({action,content:{choice:'yes'}}))).code,'HUMAN_REVIEW_PENDING')
  for(const reply of [accept('missing'),accept('custom'),()=>({action:'accept',content:{choice:'yes',actor:'human'}})])
    assert.equal((await request(a,select,reply)).code,'INVALID_INPUT')
  assert.equal(a.revision(),original)
  const conflict=await request(a,select,form=>{
    assert.match(form.message,/过期积分返还吗/)
    assert.deepEqual(form.requestedSchema.properties.choice.enum,['yes','no','custom'])
    a.change('new-info',[source('new-info','新增业务依据')])
    return accept('yes')()
  })
  assert.equal(conflict.code,'REVISION_CONFLICT')
  assert.equal(a.get('expiry').record.decision_card.status,'open')
  const result=await request(a,select,accept('no','按原规则'),{direct:true})
  assert.equal(result.decision_card.answer,'no')
  assert.equal(a.get('expiry').record.decision_card.answered_by,'human')
  assert.equal((await request(a,select)).replayed,true)
})

test('partial review, rejection, approval, replay and invalidation share the versioned record',async t=>{
  const {a,init}=fixture(t,'artifact-form')
  init()
  const body='保留原流水。', file=document('refund',body)
  a.change('draft',[source('user',body)],{artifacts:[file]})
  verifySpec(a,'refund',['user'],body,'one')
  const artifact={kind:'artifact',id:'refund'}
  const history=()=>json(a.file('business/pm/signoffs/refund.json'))
  assert.equal((await request(a,{...artifact,scope:'rule:unknown'})).code,'INVALID_INPUT')
  assert.equal((await request(a,artifact,accept('rejected'))).code,'INVALID_INPUT')
  const scope='rule:check-refund'
  const part=await request(a,{...artifact,scope},accept('approved'))
  assert.equal(part.scope,scope,JSON.stringify(part))
  assert.equal(history().overall,null)
  assert.equal((await request(a,artifact,accept('rejected','补充退回条件'))).decision,'rejected')
  assert.equal(history().overall.comment,'补充退回条件')
  assert.equal((await request(a,artifact,accept('approved'))).decision,'approved')
  assert.equal((await request(a,artifact)).replayed,true)
  save(a.file(file.path),file.content+'新版本\n')
  assert.equal((await request(a,artifact)).code,'SIGNOFF_VERSION_CONFLICT')
  assert.equal(history().history.length,3)
})
