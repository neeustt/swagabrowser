// Browser chrome only. No site or history URLs are sent for icon lookups.
const extraIcons=new Map()
function extraFavicon([host,png]){
 if(extraIcons.size>=150)extraIcons.delete(extraIcons.keys().next().value)
 extraIcons.set(host,'data:image/png;base64,'+png)
}
let coffeeState={},transferRows=[],extraSort={tabs:['id',1],processes:['ram',-1]}
const extraSite=u=>{try{return new URL(u).hostname.replace(/^www\./,'')}catch{return ''}}
const extraPanelNode=id=>document.getElementById('extra-'+id)
const extraButton=(parent,label,fn)=>{const b=el(parent,'button',label);b.onclick=fn;return b}
function extrasRender(){
 for(const [id,b] of nodes){
  b.classList.toggle('coffeeOn',Object.hasOwn(coffeeState,id))
  b.oncontextmenu=e=>{
   e.preventDefault();send('overlay');sheet.hidden=false;sheet.className='extraCover';sheet.replaceChildren()
   const menu=el(sheet,'div','','extraPop')
   menu.style.left=Math.max(2,Math.min(innerWidth-248,e.clientX-12))+'px'
   menu.style.top=Math.max(0,Math.min(innerHeight-285,e.clientY-42))+'px'
   el(menu,'strong','Swaga Coffee ☕')
   const finish=action=>{send('dismiss');send(action);send('coffeeTick')}
   for(const [duration,label] of [['15','Не усыплять 15 минут'],['60','Не усыплять час'],['always','До отключения'],['off','Отключить Coffee']])
    extraButton(menu,label,()=>finish('coffee '+id+' '+duration))
   extraButton(menu,'Закрыть вкладку',()=>finish('close '+id))
   sheet.onclick=ev=>{if(ev.target===sheet)send('dismiss')}
  }
 }
}
function coffeeUpdate(state){coffeeState=state;extrasRender()}
function extrasPanel(key,box,row,note){
 if(key==='search'){
  const label=el(box,'label','Сетевые подсказки OpenSearch','row')
  const check=el(label,'input');check.type='checkbox';check.checked=!privateMode&&!!prefs.webHints;check.disabled=privateMode
  check.onchange=()=>change('webHints',check.checked)
  note('Только вводимый текст запроса отправляется в русскую Википедию. История и адреса сайтов остаются на устройстве. В приватных окнах запросы отключены.')
 }else if(key==='manager'){
  note('Ресурсы указаны по процессам WebView2. Один процесс может обслуживать несколько вкладок. CPU считается от мощности всей системы. Для Coffee нажмите правой кнопкой на вкладку.')
  el(box,'div','','extraList').id='extra-manager';send('managerTick')
 }else if(key==='downloads'){
  row('Открыть папку загрузок','downloads')
  el(box,'div','','extraList').id='extra-downloads';send('dropTick')
 }
}
const extraSize=n=>n<0||n==null?'—':n<1024?n+' Б':n<1048576?(n/1024).toFixed(1)+' КБ':(n/1048576).toFixed(1)+' МБ'
function managerUpdate(tabs,procs){
 const host=extraPanelNode('manager');if(!host||host.matches(':active'))return
 host.replaceChildren()
 function table(name,rows,keys,labels){
  const [sort,order]=extraSort[name]
  const grid=el(host,'div','','extraGrid '+name)
  for(const [i,key] of keys.entries())extraButton(grid,labels[i]+(sort===key?(order===1?' ↑':' ↓'):''),()=>{
   extraSort[name]=[key,key===sort?-order:1];managerUpdate(tabs,procs)
  })
  if(name==='tabs')el(grid,'span')
  rows.sort((a,b)=>a[sort]==null?1:b[sort]==null?-1:order*(typeof a[sort]==='number'?a[sort]-b[sort]:String(a[sort]).localeCompare(String(b[sort]),'ru')))
  for(const r of rows){
   for(const k of keys){
    let s=r[k]??'—'
    if(k==='ram')s=extraSize(r[k]);if(k==='cpu'&&r[k]!=null)s=r[k].toFixed(1)+' %'
    if(k==='title')s=(Object.hasOwn(coffeeState,r.id)?'☕ ':'')+(s||r.site)
    const cell=el(grid,'span',s);cell.title=String(s)
    if(k==='title'){cell.onclick=()=>send('switch '+r.id);cell.style.cursor='pointer'}
   }
   if(name==='tabs'){
    const c=el(grid,'div');const sleeping=r.state==='Спит'
    if(r.id!==current&&r.id!==secondary)extraButton(c,sleeping?'Разбудить':'Усыпить',()=>send((sleeping?'switch ':'tabSleep ')+r.id))
    extraButton(c,'×',()=>send('close '+r.id)).title='Закрыть'
   }
  }
 }
 tabs.forEach(r=>r.site=extraSite(r.url))
 if(!tabs.length)el(host,'p','Нет открытых вкладок')
 else table('tabs',tabs,['title','site','state'],['Вкладка','Сайт','Статус'])
 el(host,'h3','Процессы')
 table('processes',procs,['pid','kind','ram','cpu'],['PID','Тип','RAM','CPU'])
}
function dropUpdate(rows){
 transferRows=rows
 const host=extraPanelNode('downloads');if(!host||host.matches(':active'))return
 host.replaceChildren()
 if(!rows.length)el(host,'p','Загрузок пока нет')
 for(let i=rows.length-1;i>=0;i--){
  const r=rows[i],line=el(host,'div','','extraFile')
  const file=r.path.split(/[\\/]/).pop()||extraSite(r.url)
  el(line,'strong',file).title=r.path
  if(r.status==='running'||r.status==='paused'){
   const bar=el(line,'progress');if(r.total>0){bar.max=r.total;bar.value=r.bytes}
  }
  const bytes=extraSize(r.bytes)+(r.total>0?' из '+extraSize(r.total):'')
  const eta=r.rate>0&&r.total>r.bytes?' · осталось '+Math.ceil((r.total-r.bytes)/r.rate)+' с':''
  el(line,'small',bytes+' · '+({running:r.rate?extraSize(Math.round(r.rate))+'/с'+eta:'Загрузка…',paused:'Пауза',stopped:'Прервана',done:'Готово'})[r.status])
  const action=(code,text)=>extraButton(line,text,()=>{
   if(code==='open'&&!confirm('Открыть файл через Windows?\n'+r.path))return
   if(code==='retry'&&!confirm('Повторить переход по ссылке загрузки?\n'+extraSite(r.url)))return
   send('dropAction '+i+' '+code);send('dropTick')
  })
  if(r.status==='running')action('pause','Пауза')
  if(r.resume)action('resume','Продолжить')
  if(r.status==='running'||r.status==='paused')action('cancel','Отмена')
  if(r.status==='done'){action('open','Открыть');action('folder','Папка')}
  if(r.status==='stopped'||r.status==='done')action('retry','Повторить')
 }
}
setInterval(()=>{
 if(extraPanelNode('manager'))send('managerTick')
 if(extraPanelNode('downloads')||transferRows.some(r=>r.status==='running'))send('dropTick')
 if(Object.keys(coffeeState).length)send('coffeeTick')
},1100)
function rankHints(q,history,marks,open,titles){
 const needle=q.toLowerCase(),items=new Map()
 function add(url,label,kind,id,index){
  const site=extraSite(url);if(!site)return
  const path=url.replace(/^https?:\/\/(www\.)?/,'')
  if(!(path+' '+label).toLowerCase().includes(needle))return
  const prev=items.get(url)
  const score=(site.startsWith(needle)?90:site.includes(needle)?30:0)+(kind==='Вкладка'?36:kind==='Закладка'?22:0)+index
  items.set(url,{label:label||prev?.label||site,url,kind,id,score:Math.max(prev?.score||0,score),count:(prev?.count||0)+(kind==='История'?1:0)})
 }
 history.forEach((url,i)=>add(url,'','История',0,30*(i+1)/history.length))
 Object.entries(marks).forEach(([url,title])=>add(url,title,'Закладка',0,0))
 Object.entries(open).forEach(([id,url])=>add(url,titles[id]||'','Вкладка',id,0))
 return [...items.values()].sort((a,b)=>b.score-a.score+30*Math.log2((1+b.count)/(1+a.count))).slice(0,6)
}
let hintVersion=0,hintWeb=[],hintLocal=[],hintIndex=-1,hintTimer,hintRows=[],hintPending=false
const hintBox=el(document.body,'div','','extraPop hints');hintBox.hidden=true
function endHints(){
 clearTimeout(hintTimer);hintVersion++;hintPending=false
 if(!hintBox.hidden){hintBox.hidden=true;send('dismiss')}
}
function localHints(history,marks,titles){
 if(!hintPending||document.activeElement!==bar)return
 const q=bar.value.trim()
 hintLocal=rankHints(q,history,marks,Object.fromEntries(ids.map(id=>[id,urls[id]])),titles)
 showHints()
}
function webHintResult([id,words]){
 if(id===hintVersion&&hintPending&&!privateMode&&prefs.webHints){hintWeb=words.map(label=>({label,kind:'OpenSearch'}));showHints()}
}
function useHint(i){
 const h=hintRows[i];if(!h)return
 endHints();bar.blur()
 if(h.id)send('switch '+h.id)
 else{bar.value=h.url||h.label;send('go '+bar.value)}
}
function markHint(container,text,q){
 const at=text.toLowerCase().indexOf(q.toLowerCase())
 if(at<0){container.textContent=text;return}
 container.append(text.slice(0,at));el(container,'mark',text.slice(at,at+q.length));container.append(text.slice(at+q.length))
}
function showHints(){
 const q=bar.value.trim();if(!q||!hintPending||document.activeElement!==bar)return
 if(hintBox.hidden){send('overlay');hintBox.hidden=false}
 hintBox.style.right=Math.max(8,innerWidth-bar.getBoundingClientRect().right)+'px'
 hintBox.replaceChildren();hintRows=[...hintLocal,...hintWeb.slice(0,4)]
 if(!hintRows.length)hintRows.push({label:q,kind:'Открыть'})
 hintRows.forEach((h,i)=>{
  const b=extraButton(hintBox,'',()=>useHint(i));b.onmousedown=e=>e.preventDefault()
  const icon=el(b,'span',h.url?extraSite(h.url)[0]?.toUpperCase():'⌕','extraIcon')
  if(h.url){const png=extraIcons.get(new URL(h.url).hostname);if(png){icon.textContent='';el(icon,'img').src=png}}
  const content=el(b,'div');markHint(el(content,'div'),h.label,q)
  if(h.url)markHint(el(content,'small'),h.url,q)
  el(b,'kbd',h.kind)
  if(i===hintIndex)b.className='chosen'
 })
}
bar.addEventListener('input',()=>{
 clearTimeout(hintTimer);const q=bar.value.trim();const version=++hintVersion
 hintIndex=-1;hintWeb=[];hintLocal=[];hintRows=[]
 if(!q){endHints();return}
 hintPending=true;send('localHints')
 if(!privateMode&&prefs.webHints&&q.length>=2)hintTimer=setTimeout(()=>send('webHints '+version+' '+q),420)
})
bar.addEventListener('keydown',e=>{
 if(e.key==='Escape'){endHints();bar.value=urls[current]||'';return}
 if(hintBox.hidden)return
 if(['ArrowDown','ArrowUp'].includes(e.key)&&hintRows.length){
  e.preventDefault();hintIndex=hintIndex<0?(e.key==='ArrowDown'?0:hintRows.length-1):(hintIndex+(e.key==='ArrowDown'?1:-1)+hintRows.length)%hintRows.length
  showHints();hintBox.children[hintIndex].scrollIntoView({block:'nearest'})
 }
 if(e.key==='Enter'&&hintIndex>=0){e.stopImmediatePropagation();e.preventDefault();useHint(hintIndex)}
 else if(e.key==='Enter')endHints()
},true)
bar.addEventListener('blur',endHints)

