import assert from 'node:assert/strict'
import {join} from 'node:path'
import test from 'node:test'
import {save,source,item,ids,fixture,mcp,status,verifySpec,document} from './memory_fixture.mjs'

test('旧称和旧材料编号只导航到现行决定，局部撞词不跨业务召回',async t=>{
  const {a,init}=fixture(t,'period-name');init()
  const words='网点售后退款期限统一为 7 天。'
  a.change('prior',[source('initial',words),item('seven','decision',words,['initial'],'accepted')])
  a.change('replace',[source('latest','改成两周'),item('extended','decision','支付日起算 14 日内允许退费。',['latest'],'accepted',[{kind:'supersedes',target:'seven'}])])
  assert.deepEqual(ids(a.search('初始排班期限')),[])
  assert.deepEqual(ids(a.search('initial')),['extended','latest'])
  await mcp(a,async call=>{
    const result=await call('context_search',{query:'帮我调整退款期限',limit:8,budget:4096})
    assert.deepEqual(ids(result),['extended','latest'])
    assert.ok(!JSON.stringify(result.hits).includes('7 天'))
  })
})

test('新决定跨两次替代找到旧稿和衍生规则，隔离共用原话的排班与旁引',async t=>{
  const {a,init,dir}=fixture(t,'period-impact');init()
  const old='付款后 7 天内允许退款。', shift='店长确认排班。'
  const rule=(id,body,from,prior)=>item(id,'decision',body,[from],'accepted',prior?[{kind:'supersedes',target:prior}]:[])
  a.change('first',[source('notes',old+shift),rule('seven',old,'notes'),rule('roster',shift,'notes'),
    source('policy','售后执行细则'),item('derived','constraint',old,['policy'],'accepted',[{kind:'derived_from',target:'seven'}]),
    item('other','requirement',shift,['policy'],'proposed',[{kind:'references',target:'seven'}])],
    {artifacts:[document('spec',old),document('guide',old),document('schedule',shift)]})
  verifySpec(a,'spec',['seven','notes'],old,'spec')
  verifySpec(a,'guide',['derived','policy','seven','notes'],old,'guide')
  verifySpec(a,'schedule',['roster','notes'],shift,'schedule')
  a.start('refund','退款期限',['derived']);a.start('unrelated','排班',['roster','other'])
  for(const [id,previous,days] of [['ten','seven',10],['fifteen','ten',15]]){
    const text='支付后 '+days+' 天内可以申请退费。'
    a.change('extend-'+id,[source('request-'+id,text),rule(id,text,'request-'+id,previous)])
  }
  const revision=a.revision(),query={changed_files:['./'+a.get('request-fifteen').path,'fifteen']}
  const result=a.call('change_impact',query)
  save(join(dir,'impact.json'),result)
  assert.deepEqual(result.records,['derived','fifteen','request-fifteen','seven','ten'])
  assert.deepEqual(result.tasks,['refund']);assert.deepEqual(result.artifacts.sort(),['guide','spec'])
  assert.equal(result.truncated,false)
  assert.deepEqual(result.rule_links.map(x=>[x.artifact_id,x.rule_id,x.success_case,x.failure_case]).sort(),
    [['guide','check-guide','text-guide',null],['spec','check-spec','text-spec',null]])
  assert.deepEqual(a.call('impact',{changed:['fifteen']}).rule_links,result.rule_links)
  const rules=a.call('change_impact',{rule_ids:['check-guide','check-spec','check-schedule']}).business_rules
  assert.deepEqual(Object.fromEntries(rules.map(r=>[r.id,r.decision])),{'check-guide':null,'check-spec':null,'check-schedule':shift})
  assert.deepEqual(a.call('change_impact',{...query,change_kind:'logic_data'}).knowledge_impact.rule_links,result.rule_links)
  assert.deepEqual(a.call('change_impact',{changed_files:['seven']}).records,['derived','seven'])
  assert.deepEqual(a.call('change_impact',{changed_files:['missing/notes.md']}).unresolved,['missing/notes.md'])
  await mcp(a,async call=>{
    assert.deepEqual(await call('change_impact',query),result)
    assert.deepEqual((await call('task_resume',{id:'refund'})).invalidated_inputs,['seven'])
  })
  assert.equal(status(a,'schedule').passed,true);assert.deepEqual(a.resume('unrelated').invalidated_inputs,[])
  assert.equal(a.revision(),revision)
})

test('旧决定可追溯，但任务新建、修订、检查点和交付复验不能重新绑定它',async t=>{
  const {a,init}=fixture(t,'period-rebind');init()
  const words='售后退款期为 7 天。', goal='检查退款期限'
  a.change('first',[source('request',words),item('seven','decision',words,['request'],'accepted'),
    item('indirect','constraint','原规则',['request'],'accepted',[{kind:'depends_on',target:'seven'}])],{artifacts:[document('spec',words)]})
  verifySpec(a,'spec',['seven','request'],words,'before')
  const task=a.start('existing',goal,['seven']).task
  const reports=status(a,'spec').manifest.reports.filter(r=>r.check==='business_review')
  a.change('extend',[source('latest','延长至 15 天'),item('fifteen','decision','15 天',['latest'],'accepted',[{kind:'supersedes',target:'seven'}])])
  const revision=a.revision()
  a.start('again',goal,['seven'],/^STALE_INPUT$/)
  a.start('through',goal,['indirect'],/^STALE_INPUT$/)
  a.write('task_revise','bad-revise',{id:task.id,task_revision:task.revision,contract:task.contract},/^STALE_INPUT$/)
  a.write('artifact_check','replay',{id:'spec',reports},/^STALE_INPUT$/)
  assert.equal(a.revision(),revision)
  assert.equal(a.get('seven').record.status,'superseded')
  const contract={...task.contract,context_refs:['fifteen']}
  a.write('task_revise','refresh',{id:task.id,task_revision:task.revision,contract})
  const stage={id:task.id,task_revision:task.revision+1,stage:'context'}
  const result={summary:'已核实期限',source_refs:['indirect'],evidence:[],unresolved:[]}
  a.write('task_checkpoint','old-checkpoint',{...stage,result},/^STALE_INPUT$/)
  a.write('task_checkpoint','new-checkpoint',{...stage,result:{...result,source_refs:['fifteen']}})
  await mcp(a,async call=>{
    const resumed=await call('task_resume',{id:task.id})
    assert.deepEqual(Object.keys(resumed.task.inputs),['fifteen','latest'])
    assert.deepEqual(resumed.invalidated_inputs,[])
    assert.deepEqual(Object.keys(resumed.request_trace.sources),['latest'])
  })
})

test('间接依赖旧决定时只提示现行候选，修正前保留历史并隔离旁引',async t=>{
  const {a,init}=fixture(t,'derived');init()
  const policy=(id,target,kind,days)=>item(id,'constraint','退款申请入口 '+days+' 天关闭。',['note'],'accepted',[{target,kind}])
  const rules=(decision,days)=>[policy('derived',decision,'derived_from',days),policy('leaf','derived','depends_on',days)]
  a.change('first',[source('memo','退款期限 7 天'),source('note','售后会议纪要'),item('seven','decision','7 天内退款',['memo'],'accepted'),
    ...rules('seven',7),item('staff','decision','培训排班',['note'],'accepted',[{kind:'references',target:'seven'}])])
  a.start('refund','退款申请入口',['leaf'])
  const leaf=a.get('leaf')
  a.change('extend',[source('latest','延长至 15 天'),item('fifteen','decision','15 天内退费',['latest'],'accepted',[{kind:'supersedes',target:'seven'}])])
  const revision=a.revision()
  assert.deepEqual(a.open().summary.memory.items.map(h=>h.id),['fifteen','staff'])
  assert.deepEqual(a.call('knowledge_health').findings,[
    {code:'SUPERSEDED_REFERENCE',record:'derived',target:'seven'},
    {code:'SUPERSEDED_REFERENCE',record:'leaf',target:'derived'}])
  assert.deepEqual(ids(a.search('退款申请入口')),['fifteen','latest'])
  assert.equal(a.get('leaf').digest,leaf.digest)
  assert.deepEqual(a.get('leaf').record,leaf.record)
  const history=a.search('leaf',{include_history:true}).navigation.records.leaf
  assert.equal(history.state,'history');assert.equal(history.basis,'stale')
  await mcp(a,async call=>{
    const resumed=await call('task_resume',{id:'refund'})
    for(const result of [resumed.context,await call('context_search',{query:'leaf',limit:8,budget:4096})]){
      assert.deepEqual(ids(result),['fifteen','latest'])
      assert.ok(result.navigation.gaps.some(g=>g.includes('leaf') && g.includes('核对')))
    }
    assert.equal(resumed.basis.leaf.state,'stale');assert.equal(resumed.basis.derived.state,'stale')
    assert.equal(resumed.basis.seven.state,'superseded')
    assert.equal((await call('context_read',{id:'leaf'})).basis.state,'stale')
  })
  assert.equal(a.revision(),revision)
  a.change('refresh',rules('fifteen',15))
  assert.deepEqual(a.call('knowledge_health').findings,[])
  assert.equal(a.search('leaf').navigation.records.leaf.state,'accepted')
  assert.ok(a.resume('refund').invalidated_inputs.includes('leaf'))
  a.start('fresh','退款申请入口',['leaf'])
})
