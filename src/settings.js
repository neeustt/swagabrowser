let secondary=0,privateMode=false,prefs={},extNames=[],past=[],saved={},zoom=1
const sections={palette:'Палитра команд',manager:'Диспетчер вкладок',downloads:'Swaga Drop',power:'Game Mode и Shield',media:'Медиа',profiles:'Профили',look:'Внешний вид',tabs:'Вкладки',search:'Поиск',history:'История',marks:'Закладки',passwords:'Пароли и автозаполнение',data:'Данные',extensions:'Расширения',keys:'Клавиши',about:'О браузере'}
function init(priv,opts,names){
 privateMode=priv;prefs=opts;extNames=names
 flag.textContent=priv?'◐ Приватное':''
 apply()
}
function apply(){
 document.body.classList.toggle('vertical',!!prefs.vertical);document.body.classList.toggle('light',!!prefs.light)
 document.body.classList.toggle('still',!!prefs.still)
 query.placeholder='Введите адрес или запрос для '+(prefs.engine||'DuckDuckGo')
 document.documentElement.style.setProperty('--accent',prefs.color||'#8b9cff')
}
function change(k,v){prefs[k]=v;apply();send('prefs '+JSON.stringify(prefs))}
function el(parent,tag,text='',cls=''){
 const e=document.createElement(tag);e.className=cls;e.textContent=text;parent.append(e);return e
}
function hide(){sheet.hidden=true;sheet.replaceChildren()}
function percent(v){zoom=v;const z=document.getElementById('zoomValue');if(z)z.textContent=Math.round(100*v)+' %'}
function panel(key,history=past,v=zoom){
 past=history;zoom=v;sheet.replaceChildren();sheet.hidden=false
 sheet.className=key==='menu'?'menu':''
 sheet.onclick=e=>{if(e.target===sheet)send('dismiss')}
 if(key!=='menu'){
 const side=el(sheet,'aside');el(side,'strong','S    Настройки')
 const filter=el(side,'input');filter.placeholder='Найти настройки'
 for(const [k,name] of Object.entries(sections)){
 const b=el(side,'button',name,k===key?'on':'');b.onclick=()=>send('panel '+k)
 }
 filter.oninput=()=>side.querySelectorAll('button').forEach(b=>b.style.display=b.textContent.toLowerCase().includes(filter.value.toLowerCase())?'':'none')
 el(sheet,'button','×').onclick=()=>send('dismiss')
 }
 const a=el(sheet,'article');if(key!=='menu')el(a,'h2',sections[key])
 let box;const group=()=>box=el(a,'div','','card');group()
 const row=(name,action,shortcut='')=>{
 const b=el(box,'button',name,'row');if(shortcut)el(b,'kbd',shortcut)
 b.onclick=typeof action==='function'?action:()=>{if(!action.startsWith('panel '))send('dismiss');send(action)}
 return b}
 const note=text=>el(box,'p',text)
 const toggle=(name,k,def=false)=>{const label=el(box,'label',name,'row');const c=el(label,'input');c.type='checkbox';c.checked=prefs[k]??def;c.onchange=()=>change(k,c.checked)}
 const menu=[
 [['＋  Новая вкладка','home','Ctrl+T'],['Новое окно','window','Ctrl+N'],['Приватное окно','private','Ctrl+Shift+N'],['Открыть закрытую вкладку','restore','Ctrl+Shift+T']],
 [['Палитра команд','panel palette','Ctrl+K'],['Диспетчер вкладок','panel manager'],['Game Mode и Shield','panel power'],['Мини-плеер и громкость','panel media'],['Вкладки и разделение окна','panel tabs'],['Пароли и автозаполнение','panel passwords'],['История','panel history','Ctrl+H'],['Закладки','panel marks'],['Swaga Drop','panel downloads','Ctrl+J'],['Расширения','panel extensions'],['Очистить данные','panel data','Ctrl+Shift+Del']],
 [['Печать','print','Ctrl+P'],['Найти на странице',()=>{const q=prompt('Найти на странице');if(q){send('dismiss');send('find '+q)}},'Ctrl+F'],['Полный экран','full','F11']],
 [['Настройки','panel look'],['Справка','panel keys'],['Закрыть окно','quit','Alt+F4']]]
 if(key==='menu'||key==='keys'){
 if(key==='keys')note('СКМ или Ctrl+W — закрыть вкладку. Ctrl+Tab и Ctrl+Shift+Tab — переключить. Ctrl+1…9 — выбрать. Ctrl+L — адрес. Ctrl+D — закладка. Alt+← / → — назад и вперёд. Esc — закрыть панель.')
 menu.forEach((items,i)=>{if(i)group();if(i===2){const z=el(box,'section','Масштаб');el(z,'button','−').onclick=()=>send('zoom -');let value=el(z,'button');value.id='zoomValue';value.onclick=()=>send('zoom reset');percent(v);el(z,'button','+').onclick=()=>send('zoom +')}
 for(const args of items)row(...args)})
 }else if(key==='look'){
 toggle('Вертикальные вкладки','vertical');toggle('Светлая тема','light');toggle('Отключить анимации','still')
 note('Цвет акцента')
 for(const color of ['#8b9cff','#77d3ae','#ef9fc5','#e7b46b']){let b=el(box,'button','●');b.style.color=color;b.style.fontSize='22px';b.onclick=()=>change('color',color)}
 }else if(key==='search'){
 note('Поисковая система адресной строки');const s=el(box,'select')
 for(const name of ['DuckDuckGo','Google','Bing'])el(s,'option',name)
 s.value=prefs.engine||'DuckDuckGo';s.onchange=()=>change('engine',s.value);if(typeof extrasPanel==='function')extrasPanel('search',box,row,note)
 }else if(key==='tabs'){
 row('Новая вкладка','home','Ctrl+T');row('Восстановить закрытую','restore','Ctrl+Shift+T')
 if(current&&ids.length>1)row(secondary?'Отключить разделение':'Показать рядом ещё одну вкладку','split')
 else note('Для разделения откройте два сайта и выберите один из них.')
 if(ids.length)row('Сохранить открытые вкладки',()=>{const name=prompt('Название подборки');if(name){change('groups',[...(prefs.groups||[]),{name,links:ids.map(i=>urls[i]).filter(Boolean)}]);panel(key)}})
 for(const [i,set] of (prefs.groups||[]).entries()){
 row('Открыть подборку · '+set.name,()=>{for(const u of set.links){send('home');send('go '+u)}})
 row('Удалить подборку · '+set.name,()=>{change('groups',prefs.groups.filter((_,j)=>i!==j));panel(key)})}
 group();const f=el(box,'input');f.placeholder='Найти вкладку'
 const rows=ids.map(i=>row(urls[i]||'…','switch '+i));f.oninput=()=>rows.forEach(b=>b.style.display=b.textContent.toLowerCase().includes(f.value.toLowerCase())?'':'none')
 }else if(key==='history'){
 if(!past.length)note(privateMode?'В приватном окне история отключена.':'История пока пуста.')
 for(const u of [...past].reverse())row(u,'go '+u)
 }else if(key==='marks'){
 row('Импорт HTML или JSON',()=>document.querySelector('input[type=file]').click())
 for(const [u,title] of Object.entries(saved))row(title||u,'go '+u).title=u
 }else if(key==='passwords'){
 if(privateMode)note('В приватном окне сохранение отключено.')
 else{toggle('Предлагать сохранение паролей WebView2','password',true);toggle('Автозаполнение форм','fill',true)}
  if(!privateMode){
 note('Отдельное хранилище Windows DPAPI. Импортированные пароли доступны для просмотра здесь, без автоматической подстановки. Исходный CSV содержит открытые пароли. Удалите его после проверки импорта.')
 const file=el(box,'input');file.type='file';file.accept='.csv';file.hidden=true
 file.onchange=async()=>{const f=file.files[0];if(!f)return;if(f.size>16*1024*1024){alert('Лимит 16 МБ');return}if(confirm('Добавить записи из выбранного CSV в этот профиль? Совпадающие сайт и логин будут пропущены.'))send('vaultImport '+await f.text());file.value=''}
 row('Импортировать пароли из CSV',()=>file.click())
 row('Показать список учётных записей',()=>send('vaultList'))
 el(box,'div').id='accounts'
 }
 }else if(key==='data'){
 if(!privateMode){
 const file=el(box,'input');file.type='file';file.accept='.json';file.hidden=true
 file.onchange=async()=>{const f=file.files[0];if(!f)return;if(f.size>16*1024*1024){alert('Лимит 16 МБ');return}send('historyImport '+await f.text());file.value=''}
 row('Импорт истории Google Takeout · JSON',()=>file.click())
 note('До 1000 последних посещений. Старые записи сверх лимита будут вытеснены.')
}
note('Очистка истории удалит также список недавно закрытых вкладок. Закладки и подборки останутся.')
 row('Очистить историю и данные сайтов',()=>{if(!ids.length){alert('Сначала откройте сайт для доступа к профилю WebView2.');return}if(confirm('Удалить историю и все данные WebView2, включая cookies, кэш и сохранённые пароли? Вы выйдете из аккаунтов.')){send('clear');past=[];send('dismiss')}})
 }else if(key==='extensions'){
 if(privateMode)note('В приватном окне расширения отключены.')
 else{
 row('Открыть Chrome Web Store ↗',()=>{send('home');send('go https://chromewebstore.google.com/')})
 note('На странице расширения нажмите «Установить» на верхней панели. После проверки подписи прочитайте разрешения. Поддерживаются совместимые расширения Manifest V3. Автообновления нет.')
 if(current){
 const input=el(box,'input');input.placeholder='Ссылка Chrome Web Store';input.style.width='100%'
 row('Установить по ссылке из магазина',()=>{if(input.value.trim()){msg.textContent='Проверяем пакет…';send('downloadStore '+input.value.trim())}})
 }
 if(storePage())row('Установить с текущей страницы',beginStore)
 row('Установленные расширения',()=>send('manageStore'))
 el(box,'div').id='storeList'
 row('Открыть папку распакованных расширений','ext')
 note('Локальные папки: '+(extNames.join(', ')||'нет'))}
 }else if(key==='manager'||key==='downloads'){
 if(typeof extrasPanel==='function')extrasPanel(key,box,row,note)
 }else if(key==='power'){
 toggle('Game Mode · усыплять фоновые вкладки','game')
 note('Активные страницы, вторая половина разделённого окна и вкладки с Coffee остаются доступными. WebView2 может отклонить усыпление.')
 toggle('Swaga Shield · блокировать рекламу и трекеры','shield',true)
 note('Блокировка сторонних ресурсов по встроенному списку доменов. Заблокировано в окне: '+hits+'. Для полного эффекта обновите страницу.')
 }else if(key==='media'){
 row('Переключить мини-плеер','mini')
 note('Компактное окно поверх остальных. Для возврата нажмите ту же кнопку. Громкость управляет элементами audio и video основной страницы.')
 for(const id of ids){
 const label=el(box,'label',urls[id]||'Вкладка','row');const range=el(label,'input');range.type='range';range.min=0;range.max=100;range.value=levels[id]??100
 const number=el(label,'span',range.value+'%')
 range.oninput=()=>{number.textContent=range.value+'%';send('volume '+id+' '+range.value)}
 }
 }else if(key==='profiles'){
 note(privateMode?'Приватное окно':'Активный профиль · '+profileName)
 if(!privateMode){
 const field=el(box,'input');field.placeholder='Название профиля'
 row('Создать или открыть в новом окне',()=>{let n=field.value.trim();if(!/^[\p{L}\p{N}_-]+$/u.test(n)||new TextEncoder().encode(n).length>40){alert('Буквы, цифры, дефис или подчёркивание, до 40 байт');return}send('profile '+n)})
 row('Открыть основной профиль','profile Default')
 for(const n of profileNames)row(n,'profile '+n)}
 }else if(key==='palette'){
 const field=el(box,'input');field.placeholder='Команда или вкладка';field.style.width='100%'
 const options=[...menu.flat().filter(x=>x[1]!=='panel palette'),...Object.entries(sections).filter(([k])=>k!=='palette').map(([k,t])=>[t,'panel '+k]),...ids.map(k=>[urls[k]||'Вкладка','switch '+k])]
 const rows=options.map(args=>row(...args));let pos=0,visible=rows
 function highlight(){rows.forEach(b=>b.classList.toggle('selected',b===visible[pos]));visible[pos]?.scrollIntoView({block:'nearest'})}
 field.oninput=()=>{pos=0;visible=rows.filter(b=>{const ok=b.textContent.toLowerCase().includes(field.value.toLowerCase());b.style.display=ok?'':'none';return ok});highlight()}
 field.onkeydown=e=>{if(e.key==='Enter')visible[pos]?.click();if(visible.length&&['ArrowUp','ArrowDown'].includes(e.key)){e.preventDefault();pos=(pos+visible.length+(e.key==='ArrowDown'?1:-1))%visible.length;highlight()}}
 field.focus();highlight() }else note('swagabrowser 0.3.0 · Windows x64 · Microsoft Edge WebView2')
}
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!sheet.hidden)send('dismiss')})
for(const dir of ['n','s','e','w','ne','nw','se','sw']){
 const edge=el(document.body,'div','','edge');edge.style.cursor=dir+'-resize'
 const corner=dir.length===2
 Object.assign(edge.style,{width:corner?'5px':/[ew]/.test(dir)?'3px':'100%',height:corner?'5px':/[ns]/.test(dir)?'3px':'100%',[dir.includes('s')?'bottom':'top']:0,[dir.includes('e')?'right':'left']:0})
 edge.onmousedown=()=>send('resize '+dir)
}


let hits=0,levels={},profileName='',profileNames=[]
function stats(h,v){hits=h;levels=v}
function setProfile(n,names=[]){profileName=n;profileNames=names}
function recovery(n){send(confirm('После сбоя осталось окон: '+n+'. Восстановить страницы? Отмена удалит снимки.')?'resumeSession':'forgetSession')}
function storePage(){try{const u=new URL(urls[current]);return !privateMode&&u.origin==='https://chromewebstore.google.com'&&/^\/detail\/(?:[^/]+\/)?[a-p]{32}\/?$/.test(u.pathname)}catch{return false}}
function beginStore(){send('panel extensions');send('downloadStore');msg.textContent='Проверяем пакет…'}
function notifyUser(text){clearTimeout(timer);msg.textContent=text;msg.title=text;timer=setTimeout(()=>msg.textContent='',9000);if(document.getElementById('storeList')&&/подтвердил|удалено/.test(text))send('manageStore')}
function review(d){
 msg.textContent=''
 const line=a=>a?.flat().join(', ')||'—'
 const promptText=[d.name+' · '+d.version,d.id,'Подпись Chrome Web Store проверена.','Разрешения: '+line(d.permissions),'Доступ к сайтам: '+line(d.sites),'Скрипты: '+line(d.scripts),'Дополнительно: '+line(d.optional)+' '+line(d.optional_hosts),'Установить расширение в этот профиль?'].join('\n')
  const dialog=el(document.body,'dialog');const content=el(dialog,'p',promptText)
 content.style.whiteSpace='pre-wrap';content.style.overflowWrap='anywhere'
 const reject=el(dialog,'button','Отмена');reject.onclick=()=>dialog.close('cancel')
 const accept=el(dialog,'button','Установить расширение');accept.onclick=()=>dialog.close('accept')
 dialog.onclose=()=>{send(dialog.returnValue==='accept'?'approveStore '+d.id:'cancelStore');dialog.remove()}
 dialog.showModal();reject.focus()
}
function installed(items){
 const host=document.getElementById('storeList');if(!host)return;host.replaceChildren()
 if(!items.length)el(host,'p','Нет активных установок')
 for(const it of items){const p=el(host,'p',it.name+(it.enabled?' · включено':' · отключено'))
 if(it.managed)el(p,'button','Удалить').onclick=()=>{if(confirm('Удалить '+it.name+'?'))send('manageStore '+it.id)}}
}
function showAccounts(items){
 const host=document.getElementById('accounts');if(!host)return;host.replaceChildren()
 if(!items.length)el(host,'p','Нет записей')
 items.forEach(([site,name],i)=>{el(host,'button',site+' · '+name,'row').onclick=()=>{if(confirm('Показать пароль этой записи на экране?'))send('vaultShow '+i)}})
}
function showEntry(value){if(document.getElementById('accounts'))alert(value)}
send('ready2');send('ready')
