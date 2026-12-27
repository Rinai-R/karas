import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { randomBytes } from 'node:crypto'
import { appendFile, mkdir, mkdtemp, readFile, rm, writeFile } from 'node:fs/promises'
import { createRequire } from 'node:module'
import { join, resolve } from 'node:path'
import { tmpdir } from 'node:os'
import { setTimeout as delay } from 'node:timers/promises'

const root = resolve(import.meta.dirname, '../../../native/karas')
const { chromium, webkit } = createRequire(join(root, 'package.json'))('playwright-core')
const dir = await mkdtemp(join(process.platform === 'darwin' ? '/tmp' : tmpdir(), 'karas-'))
const id = 'karas' + randomBytes(5).toString('hex')
const endpoint = join(dir, 'endpoint')
const env = {
  PATH: process.env.PATH,
  HOME: join(dir, 'home'),
  SHELL: '/bin/sh',
  LANG: 'en_US.UTF-8',
  TERM: 'xterm-256color',
  HC_SESSION: id,
  XDG_STATE_HOME: join(dir, 'state'),
  XDG_CONFIG_HOME: join(dir, 'config'),
  XDG_RUNTIME_DIR: join(dir, 'runtime'),
  OMP_SKIP_SETUP: '1',
  PI_CODING_AGENT_DIR: join(dir, 'home/.omp/agent'),
  KARAS_E2E_ENDPOINT: endpoint,
  KARAS_E2E_CWD: join(dir, 'workspace'),
  KARAS_DATA_HOME: join(dir, 'profile'),
  KARAS_BACKGROUND_LAUNCH: '1'
}
const serial = process.env.KARAS_ANDROID_SERIAL
const adb = (...args) => execFileSync(process.env.ADB || 'adb', ['-s', serial, ...args], {encoding:'utf8',timeout:20_000}).trim()
const faults = []
let browser, server, page, settings, address

async function until(probe, message, timeout = 12_000) {
  const deadline = Date.now() + timeout
  do {
    const value = await probe()
    if (value) return value
    if (faults.length) throw faults[0]
    await delay(100)
  } while (Date.now() < deadline)
  throw new Error(message)
}

const core = (...args)=>execFileSync('herdr-core',args,{env,stdio:['ignore','pipe','pipe'],timeout:10_000})
let external

const historyDir = join(env.KARAS_DATA_HOME,'transcripts/omp/history')
const historyLog = join(historyDir,'history.jsonl')
const imagePath = 'worktrees/karas__mygo/native/karas/dist/evidence/timeline-preview.png'
const testPath = 'worktrees/karas__mygo/tests/e2e/golden-journeys/golden-mygo.mjs'
const packagePath = 'worktrees/karas__mygo/native/karas/dist/Karas-debug.apk'
const quotePassage = '下面两张卡片可以分别提交。'
const asset = name=>readFile(join(root,'../../mobile/assets',name+'.png'))
const timeline = `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 240 160">
  <text x="100" y="20" text-anchor="middle">GPU 时间线</text>
  <g id="row"><rect x="10" width="180" height="30" fill="var(--surface)" stroke="var(--border)"/><text x="80" y="20">Token</text></g>
  <use href="#row" y="40"/><use href="#row" y="80"/><use href="#row" y="120"/>
  <g id="key"><rect x="210" width="20" height="30"/><text x="212" y="20">A</text></g>
  <use href="#key" y="40"/><use href="#key" y="80"/>
</svg>`

async function seedMarkdown() {
  const cwd = env.KARAS_E2E_CWD
  const source = historyDir
  const {address} = JSON.parse(core('run','--json','--no-parent','--no-notify','--bg',
    '--cwd',cwd,'--label','karas_session=history','--','/bin/sh','-c','stty -echo && exec cat > response.jsonl'))
  const {created_ms:created} = JSON.parse(core('get',address,'--json'))
  await mkdir(source,{recursive:true,mode:0o700})
  await mkdir(join(cwd,imagePath,'..'),{recursive:true})
  await mkdir(join(cwd,testPath,'..'),{recursive:true})
  await writeFile(join(cwd,imagePath),await asset('splash-icon'))
  await writeFile(join(cwd,'测试 图.png'),await asset('favicon'))
  await writeFile(join(cwd,testPath),'export const test = "workspace link"')
  await writeFile(join(cwd,packagePath),Buffer.from([0x50,0x4b,0x03,0x04,0]))
  const attachments = await Promise.all(['notification-icon','adaptive-icon','splash-icon'].map(async name=>({
    type:'image',mimeType:'image/png',data:(await asset(name)).toString('base64')
  })))
  const answer = [
    '- **中文标点：**正文和 `code`', '---', '这是**“加粗”**的内容。', '',
    '| 方法 | 结果 |','|---|---|','| 缓存 | 通过 |','| 归档 | 待检查 |','',
    '```js','const text = "<b>"','```','',
    '<button data-do="stop">Stop</button> [unsafe](javascript:alert(1))','',
    '```mermaid','flowchart LR','X[输入] --> F[Attention] --> Y[输出]','X -->|残差路径| Y','```','',
    '```svg',timeline,'```','',
    quotePassage,'',
    `<img src="${imagePath}" alt="修复后的 GPU 执行时间线" width="280">`,'',
    `以上三项都已加入 [golden-mygo.mjs](${testPath})。 [Android 最新版](${packagePath})`,'',
    '![编码路径](<测试 图.png>)','',
    '![外部图片](https://example.invalid/no-request.png) [escape](%2e%2e/secret.png)',
    '<img src="../secret.png" alt="outside"> <img src="bad.png" onload="alert(1)">',
    '`<img src="literal.png">`'
  ].join('\n')
  const reads = ['app.ts','settings.ts','chat.ts'].map(path=>({type:'toolCall',name:'read',id:path,arguments:{path}}))
  const records = [
    {type:'session',id:'history',cwd},
    {type:'message',message:{role:'user',content:[{type:'text',text:'**literal**'},attachments[0]]}},
    {type:'message',id:'reply',message:{role:'assistant',content:[{type:'text',text:answer}]}},
    {type:'message',id:'tools',message:{role:'assistant',content:[...reads,
      {type:'toolCall',name:'bash',id:'build',arguments:{command:'printf done'}}]}},
    ...reads.map(({id},i)=>({type:'message',message:{role:'toolResult',toolCallId:id,
      content:i<2?[attachments[i+1]]:'file contents'}}))
  ]
  await writeFile(historyLog,records.map(record=>JSON.stringify(record)+'\n').join(''))
  await writeFile(join(env.KARAS_DATA_HOME,'workspace.json'),JSON.stringify({
    id,workspaces:[{name:'workspace',path:cwd}],bots:[],
    sessions:[{id:'history',title:'History',workspace:'workspace',agent:'omp',address,created,source}]
  }))
}

async function previewReturn(p,trigger,{exit='Escape',keyboard=false,touch=false,visit}={}) {
  const scroll = p.locator('#scroll')
  const viewer = p.locator('dialog[open]')
  await trigger.evaluate(el=>el.scrollIntoView({block:'center'}))
  await trigger.locator('img:not([hidden])').waitFor()
  await trigger.evaluate(el=>el.scrollIntoView({block:'center'}))
  const top = await scroll.evaluate(el=>el.scrollTop)
  const sidebar = p.locator('#sidebar')
  const wasVisible = await sidebar.isVisible()
  if (keyboard) await trigger.press('Enter')
  else if (touch) await trigger.tap()
  else {
    await scroll.click({position:{x:4,y:24}})
    await trigger.click()
  }
  await viewer.locator('img:not([hidden])').waitFor()
  if (visit) await visit(viewer)
  if (exit==='button') await viewer.getByRole('button',{name:'Close preview'}).click()
  if (exit==='Escape') await p.keyboard.press('Escape')
  if (exit==='backdrop') await viewer.locator('.chat-photo,.diagram-stage').click({position:{x:4,y:4}})
  if (exit==='back') assert.equal(await p.evaluate(()=>window.dispatchEvent(new Event('karasback',{cancelable:true}))),false)
  await p.locator('dialog').waitFor({state:'detached'})
  await p.waitForFunction(()=>!document.querySelector('#sidebar').getAnimations().length)
  assert.equal(await sidebar.isVisible(),wasVisible,'Back also navigated the workspace')
  assert.equal(await scroll.evaluate(el=>el.scrollTop),top,`Lost reading position after ${exit}`)
  assert.equal(await scroll.evaluate(el=>el===document.activeElement),false,`Pane focused after ${exit}`)
  assert.equal(await scroll.evaluate(el=>getComputedStyle(el).outlineStyle),'none',`Chat frame after ${exit}`)
  assert.equal(await trigger.evaluate(el=>el.matches(':focus-visible')),keyboard,`Incorrect focus after ${exit}`)
}

async function mediaJourney() {
  const inline = page.locator('#flow .prose .inline-picture')
  await page.locator('[data-diagram=mermaid] .diagram-preview img').waitFor()
  await page.evaluate(()=>document.fonts.ready.then(()=>true))
  assert.deepEqual(await inline.locator('img').evaluateAll(images=>images.map(img=>img.alt)),['修复后的 GPU 执行时间线','编码路径'])
  assert.equal(await page.locator('#flow a[data-workspace-path]').count(),2)
  assert.equal(await page.locator('#flow img[onload], #flow img[src^="http"]').count(),0)
  await previewReturn(page,inline.first(),{visit:async viewer=>{
    const photo = viewer.locator('img')
    const width = await inline.first().locator('img').evaluate(img=>img.naturalWidth)
    assert.ok(width>0)
    assert.equal(await photo.evaluate(img=>img.naturalWidth),width)
    await photo.click()
    await viewer.locator('.chat-photo.zoomed').waitFor()
    await page.keyboard.press('ArrowRight')
    await viewer.locator('img:not([hidden])').waitFor()
    assert.notEqual(await photo.evaluate(img=>img.naturalWidth),width)
    await viewer.getByRole('button',{name:'Previous image'}).click()
    await viewer.locator('img:not([hidden])').waitFor()
    assert.equal(await photo.evaluate(img=>img.naturalWidth),width)
  }})
  await previewReturn(page,inline.last(),{exit:'button'})
  const user = page.locator('.bubble .chat-thumbnail')
  await previewReturn(page,user,{exit:'backdrop'})
  await previewReturn(page,user,{keyboard:true})
  await previewReturn(page,page.locator('.activity-run>.chat-images .chat-thumbnail').last(),{exit:'back'})
  for (const [name,selector,text] of [['golden-mygo.mjs','pre','export const test = "workspace link"'],['Android 最新版','h3','Karas-debug.apk']]) {
    await page.getByRole('link',{name,exact:true}).click()
    const body = page.locator('#dock .dock-body '+selector)
    await body.waitFor()
    assert.equal(await body.textContent(),text)
    await click('closePanel')
    await page.locator('#dock').waitFor({state:'hidden'})
  }
  const phone = await browser.newPage({viewport:{width:412,height:820},locale:'en-US',hasTouch:true,isMobile:true})
  try {
    await phone.goto(address)
    await phone.locator('#flow .activity-run').waitFor()
    await phone.locator('[data-diagram=mermaid] .diagram-preview img').waitFor()
    for(const selector of ['.bubble .chat-thumbnail','.prose .inline-picture','[data-diagram=mermaid] .diagram-preview',
      '[data-diagram=svg] .diagram-preview','.activity-run>.chat-images .chat-thumbnail']) {
      const trigger = phone.locator(selector).first()
      await trigger.waitFor()
      await previewReturn(phone,trigger,{touch:true,exit:'back'})
    }
  } finally { await phone.close() }
  console.log('PASS reply images, workspace files, safe markup, gallery switching and touch Back')
}

async function diagramJourney() {
  const scroll = page.locator('#scroll')
  const chart = page.locator('[data-diagram=mermaid]')
  const preview = chart.getByRole('button',{name:'Expand mermaid diagram'})
  const expand = chart.getByRole('button',{name:'Expand',exact:true})
  const viewer = page.locator('dialog.diagram-viewer')
  const position = ()=>scroll.evaluate(el=>el.scrollTop)
  await preview.waitFor()
  await page.locator('[data-diagram=svg] .diagram-preview img').waitFor()
  for (const close of ['Escape','button','backdrop','back']) {
    await previewReturn(page,preview,{exit:close,visit:box=>box.getByRole('button',{name:'Zoom in'}).click()})
  }
  await expand.evaluate(el=>el.scrollIntoView({block:'center'}))
  const top = await position()
  assert.ok(top>0,'Expected a scrolled transcript')
  await expand.press('Enter')
  await viewer.waitFor()
  await page.keyboard.press('Escape')
  await viewer.waitFor({state:'detached'})
  assert.ok(await expand.evaluate(el=>el.matches(':focus-visible')),'Keyboard focus did not return to Expand')
  assert.equal(await position(),top)

  const svg = page.locator('[data-diagram=svg]')
  await previewReturn(page,svg.locator('.diagram-preview'))
  const painted = await svg.locator('.diagram-preview img').evaluate(img=>{
    const canvas = document.createElement('canvas')
    canvas.width = img.naturalWidth
    canvas.height = img.naturalHeight
    const ctx = canvas.getContext('2d')
    ctx.drawImage(img,0,0)
    const px = ([x,y]) => Array.from(ctx.getImageData(x,y,1,1).data)
    return {
      painted: [[20,5],[20,45],[20,85],[20,125],[215,5]].map(p => px(p)[3]>0),
      surface: px([20,45])
    }
  })
  assert.deepEqual(painted.painted,[false,true,true,true,true],'Expected a clear heading, three rows and the original key')
  assert.ok(painted.surface[0]<100&&painted.surface[1]<100&&painted.surface[2]<100,'var(--surface) in SVG fell back to white text color')
  await svg.getByRole('button',{name:'Source'}).click()
  assert.equal((await svg.locator('pre code').innerText()).trim(),timeline)
  console.log('PASS Mermaid pointer and keyboard return, scroll position and SVG row reuse')
}

async function activityJourney() {
  const group = page.locator('#flow .activity-run')
  const summary = group.locator('.activity>summary')
  const visibleTools = ()=>group.locator('.tool-call>summary').evaluateAll(rows=>
    rows.filter(row=>row.checkVisibility()).map(row=>row.querySelector('b').innerText))
  await summary.waitFor()
  assert.deepEqual(await visibleTools(),[],'A collapsed running group exposed its last calls')
  await group.evaluate(el=>el.scrollIntoView({block:'end'}))
  await summary.click()
  await group.locator('.activity[open]').waitFor()
  await until(()=>group.evaluate(el=>{
    const pane = el.closest('#scroll').getBoundingClientRect()
    const last = el.querySelector('.tool-call:last-child>summary').getBoundingClientRect()
    return last.bottom<=pane.bottom+1 && last.bottom<=el.getBoundingClientRect().bottom+1 &&
      [...el.querySelectorAll('.activity .chat-thumbnail img')].every(img=>!img.hidden)
  }),'Tool rows hidden under the composer')
  assert.deepEqual(await visibleTools(),['Read','Read','Read','Bash'])
  await previewReturn(page,group.locator('.activity[open] .chat-thumbnail').first(),{exit:'Escape'})
  await summary.click()
  await group.locator('.activity[open]').waitFor({state:'detached'})
  assert.deepEqual(await visibleTools(),[],'Folding a running group must hide its rows')
  await appendFile(historyLog,JSON.stringify({type:'message',message:{role:'toolResult',toolCallId:'build',content:'done'}})+'\n')
  await summary.filter({hasText:'read 3 files'}).waitFor()
  assert.deepEqual(await visibleTools(),[],'Finishing the command reopened its group')
  console.log('PASS live tool group remains folded across a command result')
}

async function cardJourney() {
  const source = [
    '```openui',
    'root = Card("Review", [stats,analytics,results,views,form])',
    'stats = Grid(2, [KPI("Done", "42", "+6"), Badge("Passed", "success")])',
    'analytics = Grid(2, [LineChart("Daily", ["A","B"], [6,12]), BarChart("Open", ["Web","App"], [-1,2])])',
    'results = Table(["Team","Open"], [["Web",3],["App",1]])',
    'views = Tabs([Tab("Steps", [Steps(["Build","Test"], 2)]), Tab("Log", [Timeline([["09:00","Build ready"]])])])',
    'form = Form("review", [freq,team,note,agree], "Send review")',
    'freq = Choice("period", "Period", ["Weekly", "Monthly"], true)',
    'team = Select("team", "Team", ["Core", "Web"], true)',
    'note = Input("note", "Comment")',
    'agree = Checkbox("include", "Include results", true)'
  ].join('\n')
  const timestamp = Date.now()
  const live = {session:{file:'history.jsonl',id:'history',cwd:env.KARAS_E2E_CWD},pending:{timestamp,text:source}}
  await writeFile(join(historyDir,'live.json'), JSON.stringify(live))
  const card = page.locator('#flow [data-karas-openui]').first()
  const send = card.getByRole('button',{name:'Send review'})
  await send.waitFor()
  assert.equal(await send.isDisabled(),true)
  const reply = (id,text,ts)=>JSON.stringify({type:'message',id,message:{role:'assistant',timestamp:ts,content:[{type:'text',text}]}})+'\n'
  await appendFile(historyLog,reply('card',source+'\n```',timestamp))
  await until(()=>send.isEnabled(),'Completed card was not interactive')
  assert.equal(await page.locator('#flow [data-karas-openui]').count(),1,'Saved reply duplicated the streaming card')
  assert.equal(await card.locator('figure svg rect').count(),2)
  await card.locator('figure svg polyline').waitFor()
  await card.getByRole('row',{name:'Web 3'}).waitFor()
  await card.getByRole('tab',{name:'Log'}).click()
  await card.getByText('Build ready',{exact:true}).waitFor()
  await card.getByRole('textbox').fill('本周')
  await send.click()
  assert.equal(await card.getByRole('alert').count(),3)
  await card.getByRole('radio',{name:'Weekly'}).check()
  await card.getByRole('combobox').selectOption('Core')
  await card.getByRole('checkbox').check()
  await card.locator('[data-openui-view=source]').click()
  assert.equal((await card.locator('pre code').innerText()).trim(),source.slice(10))
  await card.locator('[data-openui-view=preview]').click()
  const received = ()=>readFile(join(env.KARAS_E2E_CWD,'response.jsonl'),'utf8')
  assert.equal(await received(),'')
  const second=await browser.newPage({viewport:{width:412,height:820},locale:'en-US',hasTouch:true,isMobile:true})
  await second.goto(address)
  const other=second.locator('#flow .openui-form')
  await other.getByRole('radio',{name:'Monthly'}).check()
  await other.getByRole('combobox').selectOption('Web')
  await other.getByRole('checkbox').check()
  await send.dblclick()
  await card.getByText('Submitted',{exact:true}).waitFor()
  await other.getByRole('button',{name:'Send review'}).tap()
  await second.getByText('Already submitted',{exact:true}).waitFor()
  await until(received,'No card response reached Herdr')
  const output = (await received()).trim()
  assert.match(output,/^OpenUI [^\n]+$/)
  assert.deepEqual(JSON.parse(output.slice(7)),{type:'openui.submit',messageId:'pi:'+timestamp,blockLine:1,
    form:'review',label:'Send review',values:{period:'Weekly',team:'Core',note:'本周',include:true}})
  await appendFile(historyLog,JSON.stringify({type:'message',id:'response',message:{role:'user',content:output}})+'\n')
  await second.getByText('本周',{exact:true}).waitFor()
  assert.equal(await other.getByRole('radio',{name:'Weekly'}).isChecked(),true)
  assert.equal(await other.getByRole('combobox').inputValue(),'Core')
  await delayedEchoJourney(second,timestamp+1)
  await second.close()
  await page.reload()
  const receipt = page.locator('#flow .bubble').filter({hasText:'Send review'})
  await receipt.getByText('本周',{exact:true}).waitFor()
  assert.deepEqual(await receipt.locator('dd').allTextContents(),['Weekly','Core','本周','true'])
  assert.doesNotMatch(await receipt.innerText(),/openui\.submit/)
  await card.getByText('Submitted',{exact:true}).waitFor()
  assert.equal(await send.isDisabled(),true,'Reopening the chat allowed a duplicate submission')
  assert.equal(await card.getByRole('radio',{name:'Weekly'}).isChecked(),true)
  assert.equal(await card.getByRole('combobox').inputValue(),'Core')
  assert.equal(await card.getByRole('textbox').inputValue(),'本周')
  assert.equal(await card.getByRole('checkbox').isChecked(),true)
  const invalid = ['root = Card("Bad", [UnknownWidget("X")])','root = Card("Loop", [root])','root = Card("Bad", [Button(window.open())])']
  await appendFile(historyLog,invalid.map((body,i)=>reply('invalid'+i,'```openui\n'+body+'\n```',timestamp+i+2)).join(''))
  await until(async()=>await page.locator('#flow [data-karas-openui] pre:visible').count()===invalid.length,'Unsafe card did not fall back to code')
  assert.deepEqual((await page.locator('#flow [data-karas-openui] pre:visible').allTextContents()).map(s=>s.trim()),invalid)
  assert.deepEqual((await received()).trim().split('\n'),[output,'Delayed <b>prompt</b>'])
  console.log('PASS streamed OpenUI, validation, one PTY submission across clients, restored fields and unsafe fallback')
  await independentFormsJourney(timestamp+8,received)
}

async function independentFormsJourney(timestamp,received) {
  const source=['```openui','root = Card("Release", [team, memo])',
    'team = Form("team", [Input("team", "Owner", true)], "Save owner")',
    'memo = Form("memo", [Input("memo", "Memo", true)], "Save memo")','```'].join('\n')
  const entry=(id,message)=>JSON.stringify({type:'message',id,message})+'\n'
  await appendFile(historyLog,entry('release',{role:'assistant',timestamp,content:source}))
  const team=page.locator('[data-openui-form=team]'),memo=page.locator('[data-openui-form=memo]')
  await team.getByRole('textbox').fill('Core')
  await memo.getByRole('textbox').fill('本周上线')
  await team.getByRole('button').click()
  await page.getByText('1 of 2 submitted',{exact:true}).waitFor()
  assert.equal(await memo.getByRole('textbox').isEnabled(),true)
  await memo.getByRole('button').click()
  const messages=await until(async()=>{
    const rows=(await received()).trim().split('\n').filter(x=>x.includes(`"messageId":"pi:${timestamp}"`))
    return rows.length===2&&rows
  },'Both forms must reach Herdr')
  assert.deepEqual(messages.map(x=>JSON.parse(x.slice(7)).values),[{team:'Core'},{memo:'本周上线'}])
  await appendFile(historyLog,messages.map((content,i)=>entry('form'+i,{role:'user',content})).join(''))
  await page.reload()
  await page.locator('#flow .card-receipt').filter({hasText:'Save memo'}).waitFor()
  assert.equal(await team.getByRole('textbox').inputValue(),'Core')
  assert.equal(await memo.getByRole('textbox').inputValue(),'本周上线')
  assert.equal(await team.getByRole('button').isDisabled(),true)
  assert.equal(await memo.getByRole('button').isDisabled(),true)
  console.log('PASS independent named forms on a single OpenUI card')
}

async function delayedEchoJourney(observer,timestamp) {
  const input = page.locator('#input')
  const prompt = 'Delayed <b>prompt</b>'
  await input.fill(prompt)
  await input.press('Enter')
  const pending = page.locator('#flow .bubble.pending')
  await pending.getByText(prompt,{exact:true}).waitFor()
  const live = {session:{file:'history.jsonl',id:'history',cwd:env.KARAS_E2E_CWD},pending:{timestamp,text:'Receiving output'}}
  await writeFile(join(historyDir,'live.json'),JSON.stringify(live))
  const clients = [page,observer]
  await Promise.all(clients.map(p=>p.getByText('Receiving output',{exact:true}).waitFor()))
  await appendFile(historyLog,[
    {type:'message',id:'late-user',message:{role:'user',content:prompt}},
    {type:'message',id:'late-reply',message:{role:'assistant',timestamp,content:'Finished output'}}
  ].map(item=>JSON.stringify(item)+'\n').join(''))
  for (const client of clients) {
    await client.getByText('Finished output',{exact:true}).waitFor()
    const tail = await client.locator('#flow .entry>.content').evaluateAll(rows=>rows.slice(-2).map(row=>row.textContent.trim()))
    assert.deepEqual(tail,[prompt,'Finished output'])
    assert.equal(await client.getByText(prompt,{exact:true}).count(),1)
  }
  assert.equal(await pending.count(),0)
  console.log('PASS delayed transcript echo before a live reply on sender and observer')
}

async function quoteJourney() {
  const append=(id,role,content)=>appendFile(historyLog,JSON.stringify({type:'message',id,message:{role,content}})+'\n')
  await append('repeat','assistant',quotePassage)
  const copies=page.locator('#flow .prose p').filter({hasText:quotePassage})
  await copies.nth(1).waitFor()
  const first=copies.first()
  const offset=()=>copies.evaluateAll(rows=>rows[0].getBoundingClientRect().top-document.querySelector('#scroll').getBoundingClientRect().top)
  const charts=()=>Promise.all(['mermaid','svg'].map(type=>page.locator(`[data-diagram=${type}] .diagram-preview img`).waitFor()))
  await charts()
  await first.evaluate(el=>el.scrollIntoView({block:'start',behavior:'instant'}))
  const before=await offset()
  await page.locator('#bar [data-do="view:terminal"]').click()
  await page.locator('#flow .console[data-attached=true]').waitFor()
  await page.locator('#bar [data-do="view:gui"]').click()
  await page.waitForFunction(()=>!document.querySelector('#flow').getAnimations().length)
  await charts()
  await until(async()=>Math.abs(await offset()-before)<1,'Diagrams moved the paragraph inside a long reply')
  await first.evaluate(el=>el.scrollIntoView({block:'center',behavior:'instant'}))
  const rect=await first.boundingBox()
  await page.mouse.move(rect.x+1,rect.y+rect.height/2)
  await page.mouse.down()
  await page.mouse.move(rect.x+rect.width-1,rect.y+rect.height/2,{steps:10})
  await page.mouse.up()
  assert.equal(await page.evaluate(()=>getSelection().toString().trim()),quotePassage)
  await first.locator('../..').getByRole('button',{name:'Quote',exact:true}).click()
  const chip=page.locator('#pending [data-do^="cite:"]')
  assert.equal(await chip.textContent(),quotePassage)
  const question='分别提交会发生什么？'
  await page.locator('#input').fill(question)
  await page.locator('#input').press('Enter')
  const expected=`> ${quotePassage}\n\n${question}`
  await until(async()=>(await readFile(join(env.KARAS_E2E_CWD,'response.jsonl'),'utf8')).trimEnd().endsWith(expected),'Quoted prompt did not reach Herdr')
  await append('answer-quote','user',expected)
  const quote=page.locator('#flow .bubble[data-message] .quoted')
  await quote.click()
  const height=await page.locator('#scroll').evaluate(el=>el.clientHeight)
  await until(async()=>{
    const y=await offset()
    return y>=0&&y+rect.height<=height
  },'A repeated quote jumped to the wrong passage')
  console.log('PASS paragraph position after diagram reload and selected quote source after PTY echo')
}

async function turnJourney() {
  const items=Array.from({length:520},(_,i)=>({type:'message',id:'turn-'+i,
    message:{role:i%2?'assistant':'user',content:`检查匹配 ${i}`}}))
  await appendFile(historyLog,items.map(item=>JSON.stringify(item)+'\n').join(''))
  await page.getByText('检查匹配 519',{exact:true}).waitFor()
  await page.reload()
  const first=page.getByRole('button',{name:/^Turn \d+ · 检查匹配 0$/})
  await first.waitFor()
  const prompt=page.locator('#flow').getByText('检查匹配 0',{exact:true})
  assert.equal(await prompt.count(),0)
  await page.keyboard.press('Control+f')
  await page.locator('#find input').fill('检查匹配')
  const selected=page.locator('#flow mark.active').locator('..')
  const target=await selected.innerText()
  await click('older')
  await until(async()=>await page.locator('#flow mark').count()===240,'Could not search older turns')
  assert.equal(await selected.innerText(),target,'Loading older messages moved the active search result')
  await page.locator('#find input').press('Escape')
  await first.click()
  await prompt.waitFor()
  await until(async()=>await first.getAttribute('aria-current')==='location','Lost selected turn after crossing pages')
  assert.ok(await prompt.evaluate(node=>{
    const rect=node.getBoundingClientRect(),pane=node.closest('#scroll').getBoundingClientRect()
    return rect.top>=pane.top && rect.bottom<=pane.bottom
  }))
  const scrollOffset = () => prompt.evaluate(node => node.getBoundingClientRect().top - node.closest('#scroll').getBoundingClientRect().top)
  const beforeSlide = await scrollOffset()
  await page.locator('#chrome [data-do=sidebar]').click()
  await page.waitForFunction(() => document.querySelector('#app').classList.contains('closed') && !document.querySelector('#app').classList.contains('side-moving'))
  const afterCollapse = await scrollOffset()
  assert.ok(Math.abs(afterCollapse - beforeSlide) < 3, `Reading position drifted after sidebar collapse: before=${beforeSlide}, collapse=${afterCollapse}`)
  await page.locator('#chrome [data-do=sidebar]').click()
  await delay(140)
  const midExpand = await scrollOffset()
  assert.ok(Math.abs(midExpand - beforeSlide) < 3, `Reading position jumped mid-sidebar expand: before=${beforeSlide}, mid=${midExpand}`)
  await page.waitForFunction(() => !document.querySelector('#app').classList.contains('closed') && !document.querySelector('#app').classList.contains('side-moving'))
  const afterExpand = await scrollOffset()
  assert.ok(Math.abs(afterExpand - beforeSlide) < 3, `Reading position drifted after sidebar expand: before=${beforeSlide}, after=${afterExpand}`)
  await page.locator('#bar .bar-tools [data-do="panel:Files"]').click()
  await page.locator('#dock .dock-body').waitFor()
  await delay(360)
  const afterDock = await scrollOffset()
  assert.ok(Math.abs(afterDock - beforeSlide) < 3, `Reading position drifted after opening right panel: before=${beforeSlide}, dock=${afterDock}`)
  await click('closePanel')
  await page.locator('#dock').waitFor({ state: 'hidden' })
  const afterClose = await scrollOffset()
  assert.ok(Math.abs(afterClose - beforeSlide) < 3, `Reading position drifted after closing right panel: before=${beforeSlide}, close=${afterClose}`)
  console.log('PASS reading position stays anchored across sidebar and panel slides')
  console.log('PASS full turn rail, jump across unloaded pages and stable search occurrence')
}

async function exitShellJourney() {
  const active=page.locator('#list .thread[aria-current=true]')
  const previous=await active.getAttribute('data-do')
  const marker=page.locator('#flow').getByText('检查匹配 0',{exact:true})
  const scroller=page.locator('#scroll')
  await page.locator('#input').fill('Keep the draft')
  await page.locator('[data-diagram=mermaid] .diagram-preview img').waitFor()
  await page.locator('[data-diagram=svg] .diagram-preview img').waitFor()
  const relativeTop=()=>marker.evaluate(node=>node.getBoundingClientRect().top-node.closest('#scroll').getBoundingClientRect().top)
  const originalRowTop=await relativeTop()
  const top=await scroller.evaluate(pane=>pane.scrollTop)
  await page.locator('#chrome [data-do=new]').click()
  await page.locator('#menu [data-do="start:Terminal"]').click()
  await page.locator('#flow .console[data-attached=true]').waitFor()
  assert.equal(await page.evaluate(()=>terminals.get(flow).term.options.fontFamily.includes('JetBrains Mono')),true,'Terminal did not default to regular JetBrains Mono')
  await page.evaluate(()=>{
    const v=terminals.get(flow)
    const line='\x1b[38;2;150;84;144m'+'\u{10eeee}\u030e\u0305'.repeat(24)+'\x1b[0m'
    const sample=new TextEncoder().encode([line,line,line,line,'CLEAN_AFTER_KITTY'].join('\r\n'))
    v.term.write(v.filter.feed(sample))
  })
  await until(async()=>(await page.locator('#flow .xterm-rows').innerText()).includes('CLEAN_AFTER_KITTY'),'Sanitized TUI stream lost text after Kitty placeholders')
  assert.equal((await page.locator('#flow .xterm-rows').innerText()).includes('\u{10eeee}'),false,'Raw Kitty U+10EEEE placeholder leaked onto TUI screen')
  const session=await active.getAttribute('data-do')
  assert.notEqual(session,previous)
  const exit=async parent=>{
    await page.locator(parent+' .xterm-helper-textarea').focus()
    await page.keyboard.type('exit')
    await page.keyboard.press('Enter')
  }
  await exit('#flow')
  await marker.waitFor()
  await until(async()=>await active.getAttribute('data-do')===previous,'Did not return to the previous chat')
  assert.equal(await page.locator('#input').inputValue(),'Keep the draft')
  await page.locator('[data-diagram=mermaid] .diagram-preview img').waitFor()
  await page.locator('[data-diagram=svg] .diagram-preview img').waitFor()
  await until(async()=>Math.abs(await relativeTop()-originalRowTop)<1,'The original message moved after returning from the terminal')
  assert.equal(await scroller.evaluate(pane=>pane.scrollTop),top)
  await page.locator('#input').fill('')
  await page.locator('#bar .bar-tools [data-do="panel:Terminal"]').click()
  await page.locator('#dock [data-do=newTerm]').click()
  const child=page.locator('#dock .session.active [data-do^="closeTerm:"]')
  await child.waitFor()
  await page.locator('#dock .console[data-attached=true]').waitFor()
  await exit('#dock')
  await child.waitFor({state:'detached'})
  await page.locator('#dock .session.active [data-do="termTab:history"]').waitFor()
  await click('closePanel')
  const saved=JSON.parse(await readFile(join(env.KARAS_DATA_HOME,'workspace.json'),'utf8'))
  assert.deepEqual(saved.sessions.map(s=>s.id),['history'])
  await page.reload()
  await page.locator('body[data-ready=true]').waitFor()
  assert.equal(await page.locator(`[data-do="${session}"]`).count(),0,'Exited shell reappeared after reload')
  console.log('PASS managed shell and dock exit, retained chat, earlier page, draft and persisted cleanup')
}

async function markdownJourney() {
  const prose = page.locator('#flow .prose')
  await prose.locator('table').waitFor()
  assert.deepEqual(await prose.locator('strong').allTextContents(),['中文标点：','“加粗”'])
  assert.deepEqual(await prose.locator('tbody td').allTextContents(),['缓存','通过','归档','待检查'])
  assert.equal(await prose.locator('hr').count(),1)
  assert.equal(await prose.locator('.code-block:not([data-diagram]) pre code').textContent(),'const text = "<b>"\n')
  assert.equal(await prose.locator('button[data-do=stop],pre b,a[href^="javascript:"]').count(),0)
  assert.equal(await page.locator('#flow .bubble .text-message').evaluate(el=>el.lastChild.textContent),'**literal**')
  await mediaJourney()
  await diagramJourney()
  await activityJourney()
  await cardJourney()
  await quoteJourney()
  await turnJourney()
  await exitShellJourney()
  await click('title')
  await page.locator('#menu [data-do="delete:history"]').click()
  await page.locator('#dialog form .primary').click()
  await page.locator('#list [data-id=history]').waitFor({state:'detached'})
  console.log('PASS loaded Markdown, CJK emphasis, table, code, escaped HTML and literal prompts')
}

async function runningJourney() {
  external = JSON.parse(core('run','--json','--no-parent','--no-notify','--bg','--name','already-live',
    '--cwd',env.KARAS_E2E_CWD,'--','/bin/sh','-c','printf "Herdr-%d\\n" 42; exec /bin/sh'))
  await seedMarkdown()
  await openHost()
  await markdownJourney()
  const row = page.locator('#list .thread').filter({hasText:'already-live'})
  await row.click()
  const text = page.locator('#flow .xterm-rows')
  await until(async()=> (await text.innerText()).includes('Herdr-42'),'Existing Herdr scrollback missing')
  await page.locator('#flow .xterm-helper-textarea').focus()
  await page.keyboard.type('echo Existing-$((8*7))')
  await page.keyboard.press('Enter')
  await until(()=>core('read',external.address).toString().includes('Existing-56'),'Input went to another terminal')
  const saved = JSON.parse(await readFile(join(env.KARAS_DATA_HOME,'workspace.json'),'utf8'))
  assert.equal(saved.sessions.length,0,'Reading the sidebar persisted a private terminal')
  core('kill',external.address)
  await row.waitFor({state:'detached'})
  console.log('PASS pre-existing Herdr terminal, original scrollback and input, automatic removal')
}

async function openHost() {
  const binary = join(dir, 'journey')
  execFileSync('go',['test','-c','-o',binary,'.'],{cwd:root,env:{...process.env,KARAS_BACKGROUND_LAUNCH:'1'}})
  server = spawn(binary, ['-test.run','^TestJourney$','-test.timeout=5m'], {cwd:root,env,stdio:'inherit'})
  address = await until(async()=>{
    if (server.exitCode !== null) throw Error('Test host exited before startup')
    return readFile(endpoint,'utf8').catch(()=>null)
  },'Local host did not start')
  const useWebKit = process.env.KARAS_E2E_WEBKIT==='1'
  browser = await (useWebKit?webkit:chromium).launch({
    headless:true,channel:useWebKit?undefined:'chrome',env:{...process.env,KARAS_BACKGROUND_LAUNCH:'1'}
  })
  page = await browser.newPage({viewport:{width:1280,height:800},locale:'en-US',deviceScaleFactor:1})
  page.on('pageerror',error=>faults.push(error))
  page.on('response',r=>{
    if (r.status()>=400) faults.push(Error(`${r.status()} ${r.request().postDataJSON()?.method || new URL(r.url()).pathname}`))
  })
  page.setDefaultTimeout(10_000)
  await page.goto(address)
  await page.locator('body[data-ready=true]').waitFor()
  settings = page.frameLocator('#preferences')
}
const click = action=>page.locator(`[data-do="${action}"]:visible`).first().click()
const pref = action=>settings.locator(`[data-cmd="${action}"]:visible`).first().click()
async function dismiss() {
  await pref('dismiss')
  await page.locator('#preferences').waitFor({state:'hidden'})
}
async function configJourney() {
  const editor = settings.locator('.quick-editor>.cm-editor .cm-content')
  const input = async text=>{
    await editor.click()
    await editor.press('ControlOrMeta+a')
    await page.keyboard.insertText(text)
    await pref('quick:versions')
    await settings.locator('#versions').waitFor()
  }
  const saved = ()=>readFile(join(env.KARAS_DATA_HOME,'settings.jsonc'),'utf8')
  const revision = settings.locator('#revision .cm-content .cm-line')
  const a = '{\n  // Preserve this comment\n  "sidebar": {"width": 245},\n}'
  const b = a.replace('245','286')
  await click('settings')
  await pref('settings:theme')
  await pref('quick:theme:ink')
  await pref('quick:theme:herdr')
  await pref('back')
  await pref('settings:config')
  await input(a)
  assert.equal(await saved(),a)
  await pref('quick:versions')
  await input('{"sidebar":{"width": 1}}')
  assert.equal(await editor.getAttribute('aria-invalid'),'true')
  assert.equal(await saved(),a)
  await pref('quick:versions')
  await input(b)
  await settings.locator('#versions button').first().click()
  assert.deepEqual(await revision.allTextContents(),a.split('\n'))
  assert.equal(await saved(),b)
  await pref('quick:restore')
  await until(async()=>await saved()===a,'Config restore lost the comment')
  await dismiss()
  await page.reload()
  await page.locator('body[data-ready=true]').waitFor()
  assert.equal((await page.locator('#sidebar').boundingBox()).width,245)
  await click('settings')
  await pref('settings:config')
  await pref('quick:versions')
  await settings.locator('#versions button').first().click()
  assert.deepEqual(await revision.allTextContents(),b.split('\n'))
  await pref('quick:cancel')
  await dismiss()
  await click('settings')
  await settings.locator('#settings-language').click()
  await settings.locator('[data-value="zh-CN"]').click()
  await dismiss()
  assert.equal(await page.evaluate(()=>document.documentElement.lang),'zh-CN')
  assert.equal((await page.locator('#host button').first().innerText()).trim(),'这台电脑')
  await page.locator('#chrome [data-do=new]').click()
  await page.locator('#menu[data-source=new] [data-do="start:Terminal"]').filter({hasText:'终端'}).waitFor()
  await page.locator('#chrome [data-do=new]').click()
  await page.locator('#menu').waitFor({state:'hidden'})
  await click('settings')
  await settings.locator('#settings-language').click()
  await settings.locator('[data-value="en"]').click()
  await dismiss()
  assert.equal((await page.locator('#host button').first().innerText()).trim(),'This computer')
  console.log('PASS live zh-CN/en i18n switch across sidebar, header and menus')
  console.log('PASS JSONC history, read-only preview, validation, restoration and reload')
}
async function agentJourney() {
  assert.deepEqual(
    await page.locator('#chrome button').evaluateAll(els=>els.map(el=>el.dataset.do)),
    ['sidebar','back','forward','search','new'],
    'Top chrome must match Alma 5-button floating cluster'
  )
  assert.equal(await page.locator('#sidebar [data-do=new],#bar [data-do=new]').count(),0,'Duplicate chrome buttons leaked into sidebar or header')
  assert.deepEqual(
    await page.locator('#sidefoot button').evaluateAll(els=>els.map(el=>el.dataset.do)),
    ['settings'],
    'Sidebar footer must contain only Settings'
  )
  assert.equal(await page.locator('#breadcrumb,#tools,#handle').count(),0,'Obsolete two-row header or floating rail remained')
  const openChrome=await page.locator('#chrome').boundingBox()
  await page.locator('#chrome [data-do=sidebar]').click()
  await delay(140)
  const mid=await page.evaluate(()=>{
    const c=document.querySelector('#chrome'),r=c.getBoundingClientRect(),b=document.querySelector('#bar .crumb')?.getBoundingClientRect()
    return {left:r.left,right:r.right,opacity:Number(getComputedStyle(c).opacity),crumbLeft:b?.left??Infinity}
  })
  assert.ok(mid.opacity===1&&mid.left>=15.5&&mid.left<=openChrome.x+1,'Chrome drifted into traffic-light area or faded mid-collapse')
  assert.ok(mid.right<mid.crumbLeft,'Chrome overlapped breadcrumb mid-collapse')
  await page.waitForFunction(()=>document.querySelector('#app').classList.contains('closed')&&!document.querySelector('#app').classList.contains('side-moving'))
  const closedChrome=await page.locator('#chrome').boundingBox()
  assert.ok(closedChrome.x>=15.5&&closedChrome.x<openChrome.x,'Collapsed chrome did not settle at rest')
  await page.locator('#chrome [data-do=sidebar]').click()
  await delay(120)
  await page.locator('#chrome [data-do=sidebar]').click()
  await page.waitForFunction(()=>document.querySelector('#app').classList.contains('closed')&&!document.querySelector('#app').classList.contains('side-moving'))
  assert.equal((await page.locator('#chrome').boundingBox()).x,closedChrome.x,'Mid-flight reversal displaced collapsed chrome')
  await page.locator('#chrome [data-do=sidebar]').click()
  await page.waitForFunction(()=>!document.querySelector('#app').classList.contains('closed')&&!document.querySelector('#app').classList.contains('side-moving'))
  await page.locator('#chrome [data-do=new]').click()
  await page.locator('#menu[data-source=new] [data-do="start:Terminal"]').waitFor()
  await page.locator('#menu[data-source=new] [data-do="start:omp"]').waitFor()
  assert.equal(await page.locator('#menu[data-source=new] .menu-item:disabled').count(),0,'Uninstalled agents leaked into new-session menu')
  assert.equal(await page.locator('#layer').isVisible(),false,'New session opened a modal instead of a popover menu')
  await page.locator('#chrome [data-do=new]').click()
  await page.locator('#menu').waitFor({state:'hidden'})
  await page.keyboard.press(process.platform==='darwin'?'Meta+n':'Control+n')
  await page.locator('#menu[data-source=new] [data-do="start:omp"]').click()
  await page.locator('#buttons [data-do=models]').waitFor()
  assert.equal(await page.locator('#bar .owner-link').count(),0)
  await click('newBot')
  await settings.locator('#bot-name').fill('Workspace')
  await settings.locator('#bot-prompt').fill('Keep answers short.')
  await settings.locator('#overlay .primary').click()
  await page.locator('#preferences').waitFor({state:'hidden'})
  const screen = page.locator('#flow .xterm-rows')
  await click('view:terminal')
  await until(async()=>/π >|to change thinking effort/.test(await screen.innerText()),'Bot terminal did not start',30_000)
  await click('view:gui')
  await page.locator('#flow .bot-intro h2').waitFor()
  await page.reload()
  await page.locator('body[data-ready=true]').waitFor()
  const overview = page.locator('#flow .bot-intro')
  assert.equal(await overview.locator('h2').innerText(),'Workspace')
  assert.equal(await overview.locator('p').innerText(),'Keep answers short.')
  assert.equal(await page.locator('#flow pre, #flow .xterm').count(),0,'An empty chat exposed the terminal screen')
  assert.equal(await page.locator('#scroll').evaluate(el=>el.scrollTop),0)
  await page.locator('#input').fill('!echo HOME-$((7*6))')
  await page.locator('#input').press('Enter')
  await until(async()=> (await page.locator('#flow .step pre').allTextContents()).some(t=>t.includes('HOME-42')),'First bot command missing from GUI')
  assert.equal(await overview.locator('h2').isVisible(),false)
  console.log('PASS empty bot GUI after Terminal switch, reload and first structured result')
  await page.locator('#flow [data-do^="newWorker:"]').click()
  await page.locator('#menu[data-source=newWorker] [data-do^="start:omp:"]').click()
  await click('view:terminal')
  await until(async()=>/π >|to change thinking effort/.test(await screen.innerText()),'omp prompt missing',30_000)
  await page.locator('#flow .xterm-helper-textarea').focus()
  await page.keyboard.type('!echo TUI-$((17*3))',{delay:10})
  await page.keyboard.press('Enter')
  await until(async()=>(await screen.innerText()).includes('TUI-51'),'Raw PTY input failed')
  await click('view:gui')
  const tools = page.locator('#flow .step pre')
  await until(async()=>(await tools.allTextContents()).some(s=>s.includes('TUI-51')),'Transcript did not identify the TUI command')
  await page.locator('#input').fill('!echo GUI-$((17*4))')
  await page.locator('#input').press('Enter')
  await until(async()=>(await tools.allTextContents()).some(s=>s.includes('GUI-68')),'GUI input did not reach omp')
  await click('view:terminal')
  await until(async()=>(await screen.innerText()).includes('GUI-68'),'New terminal view lost the GUI command')
  await click('view:gui')
  await page.locator('#list .bot-name').first().click()
  assert.equal(await page.evaluate(()=>document.querySelector('#flow').getAnimations().some(a=>a.effect?.getKeyframes?.().some(k=>k.translate))),false,'Switching sessions should not bounce the chat flow')
  await page.locator('#list .bot-children .thread').first().click()
  const rows = JSON.parse(await readFile(join(env.KARAS_DATA_HOME,'workspace.json'),'utf8'))
  assert.equal(rows.sessions.length,2)
  assert.equal(rows.sessions.filter(s=>s.home).length,1)
  assert.ok(rows.sessions.every(s=>s.owner===rows.bots[0].id))
  assert.equal(new Set(rows.sessions.map(s=>s.address)).size,2)
  console.log('PASS live omp, Terminal → GUI → Terminal, one PTY each for bot and worker')
}

async function android() {
  const name = 'cn.rinai.karas.mygo'
  adb('shell','am','start','-W','-n',name+'/.MainActivity')
  const pid = adb('shell','pidof',name)
  assert.match(pid,/^\d+$/)
  const port = adb('forward','tcp:0',`localabstract:webview_devtools_remote_${pid}`)
  const tab = await until(async()=>{
    const tabs = await fetch(`http://127.0.0.1:${port}/json/list`).then(r=>r.json()).catch(()=>[])
    return tabs.find(t=>t.url==='https://karas.local/index.html')
  },'Karas WebView unavailable')
  const ws = new WebSocket(tab.webSocketDebuggerUrl)
  await new Promise((resolve,reject)=>{ws.onopen=resolve;ws.onerror=reject})
  const pending = new Map()
  let seq = 0
  ws.onmessage = event=>{
    const {id,result,error,method,params} = JSON.parse(event.data)
    if (method==='Runtime.exceptionThrown') faults.push(Error(params.exceptionDetails.text))
    if (!id) return
    const call = pending.get(id)
    pending.delete(id)
    if (error || result.exceptionDetails) call.reject(Error(error?.message||result.exceptionDetails.text))
    else call.resolve(result)
  }
  const cmd = (method,params={})=>new Promise((resolve,reject)=>{
    pending.set(++seq,{resolve,reject})
    ws.send(JSON.stringify({id:seq,method,params}))
  })
  await cmd('Runtime.enable')
  const read = async expression=>(await cmd('Runtime.evaluate',{expression,returnByValue:true})).result.value
  const tap = async (selector,frame=false)=>{
    const target = frame ? `document.querySelector('#preferences').contentDocument` : 'document'
    const point = await until(()=>read(`(()=>{
      const doc=${target},el=doc?.querySelector(${JSON.stringify(selector)})
      if(!el?.getClientRects().length||el.disabled||el.closest('[inert]'))return
      if(doc.getAnimations().some(a=>['sidebar','overlay','menu','dialog'].includes(a.effect.target.id)&&a.playState==='running'))return
      const b=el.getBoundingClientRect(),x=b.left+b.width/2,y=b.top+b.height/2
      if(el.contains(doc.elementFromPoint(x,y)))return {x,y}
    })()`),'Unavailable control '+selector)
    await cmd('Input.dispatchTouchEvent',{type:'touchStart',touchPoints:[point]})
    await cmd('Input.dispatchTouchEvent',{type:'touchEnd',touchPoints:[]})
  }
  const type = async (selector,text)=>{
    await tap(selector)
    await until(()=>read(`document.activeElement===document.querySelector('${selector}')`),'Missing input focus')
    await cmd('Input.insertText',{text})
  }
  return {read,tap,type,close(){ws.close();adb('forward','--remove','tcp:'+port)}}
}
async function relayJourney(provider,port) {
  assert.match(port,/^\d{1,5}$/)
  const tcp = 'tcp:'+port
  const existing = adb('reverse','--list').split('\n').find(line=>line.split(' ')[1]===tcp)
  if(existing)assert.equal(existing.split(' ')[2],tcp)
  else adb('reverse','--no-rebind',tcp,tcp)
  let phone
  try {
    phone = await android()
    await until(()=>phone.read(`!!document.querySelector('#ticket')`),'Use a dedicated unpaired emulator')
    await click('computer')
    await pref('remote:provider:'+provider)
    await settings.locator(`[data-cmd="remote:provider:${provider}"].active`).waitFor()
    await settings.locator('#relay-url').fill(`http://127.0.0.1:${port}`)
    await pref('remote:toggle')
    await pref('remote:add')
    const link = await settings.locator('#pair-link').inputValue()
    await phone.type('#ticket',link)
    await phone.tap('#connect')
    const code = await until(()=>phone.read(`document.querySelector('#code')?.innerText`),'Phone did not receive an invitation')
    await settings.locator('#verify-code').fill(code)
    await settings.locator('#pair-code-form [type=submit]').click()
    await settings.locator('#peers button').waitFor()
    await dismiss()
    await until(()=>phone.read(`document.body.dataset.ready==='true' && document.querySelector('#link-screen').hidden`),'Workspace unavailable')
    if(await phone.read(`document.querySelector('#bar [data-do="view:terminal"][aria-pressed=true]')!==null`)) {
      await phone.tap('#bar [data-do="view:gui"]')
    }
    await phone.type('#input',`!echo ${provider}-$((17*5))`)
    await phone.tap('#send')
    await until(async()=>(await page.locator('#flow .step pre').allTextContents()).some(s=>s.includes(provider+'-85')),'Android command absent in desktop GUI')
    await phone.tap('#bar [data-do="view:terminal"]')
    const output = `document.querySelector('#flow .xterm-rows')?.innerText.includes('${provider}-85')`
    await until(()=>phone.read(output),'Remote PTY failed')
    phone.close();phone=null
    adb('shell','am','force-stop','cn.rinai.karas.mygo')
    phone = await android()
    await until(()=>phone.read(`document.body.dataset.ready==='true'`),'Secure pairing did not survive process restart',25_000)
    await until(()=>phone.read(output),'The active terminal or its scrollback did not survive process restart')
    await phone.tap('#chrome [data-do="sidebar"]')
    await phone.tap('#sidefoot [data-do="settings"]')
    await phone.tap('[data-cmd="settings:remote"]',true)
    await phone.tap('[data-cmd="remote:forget"]',true)
    await until(()=>phone.read(`!!document.querySelector('#ticket')`),'Unpair failed')
    await click('computer')
    await settings.locator('#peers button').waitFor()
    await pref('remote:remove:0')
    await pref('remote:revoke')
    await settings.locator('#peers:not(:has(button))').waitFor()
    await pref('remote:toggle')
    await settings.locator('[data-cmd="remote:toggle"][aria-checked=false]').waitFor()
    await dismiss()
    console.log(`PASS ${provider} Android pairing, remote input, live PTY, cold restart and revocation`)
  } finally {
    phone?.close()
    if(!existing)adb('reverse','--remove',tcp)
  }
}

try {
  for (const key of ['PI_CODING_AGENT_DIR','KARAS_E2E_CWD','XDG_RUNTIME_DIR','XDG_STATE_HOME','XDG_CONFIG_HOME']) await mkdir(env[key],{recursive:true,mode:0o700})
  await runningJourney()
  await configJourney()
  await agentJourney()
  if (serial) {
    assert.match(serial,/^emulator-\d+$/)
    assert.equal(adb('shell','getprop','ro.kernel.qemu'),'1')
    await relayJourney('dsh',process.env.KARAS_DSH_PORT || '18163')
    await relayJourney('alma',process.env.KARAS_ALMA_PORT || '18164')
  }
  assert.deepEqual(faults,[])
} finally {
  await browser?.close()
  if (address && server?.exitCode===null) {
    const u=new URL(address)
    await fetch(u.origin+'/rpc',{method:'POST',headers:{Authorization:'Bearer '+u.hash.slice(1)},body:JSON.stringify({method:'endTest'})}).catch(()=>{})
    if (server.exitCode===null && !server.signalCode) await new Promise(resolve=>{
      const timer=setTimeout(()=>server.kill(),5000)
      server.once('exit',()=>{clearTimeout(timer);resolve()})
    })
  } else server?.kill()
  if (address || external) {
    const {terminals}=JSON.parse(core('ls','--json'))
    for (const t of terminals) if(t.state==='live' && t.cwd===env.KARAS_E2E_CWD) core('kill',t.address)
    core('server','stop')
  }
  await rm(dir,{recursive:true,force:true})
}
