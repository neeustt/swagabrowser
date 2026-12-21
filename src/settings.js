let secondary=0,privateMode=false,prefs={},extNames=[],past=[],saved={},zoom=1
const sections={look:'Внешний вид',tabs:'Вкладки',search:'Поиск',history:'История',marks:'Закладки',passwords:'Пароли и автозаполнение',data:'Данные',extensions:'Расширения',keys:'Клавиши',about:'О браузере'}
function init(priv,opts,names){
 privateMode=priv;prefs=opts;extNames=names
 flag.textContent=priv?'◐ Приватное':''
 apply()
}
function apply(){
 document.body.classList.toggle('light',!!prefs.light)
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
 [['Вкладки и разделение окна','panel tabs'],['Пароли и автозаполнение','panel passwords'],['История','panel history','Ctrl+H'],['Закладки','panel marks'],['Папка загрузок','downloads','Ctrl+J'],['Расширения','panel extensions'],['Очистить данные','panel data','Ctrl+Shift+Del']],
 [['Печать','print','Ctrl+P'],['Найти на странице',()=>{const q=prompt('Найти на странице');if(q){send('dismiss');send('find '+q)}},'Ctrl+F'],['Полный экран','full','F11']],
 [['Настройки','panel look'],['Справка','panel keys'],['Закрыть окно','quit','Alt+F4']]]
 if(key==='menu'||key==='keys'){
 if(key==='keys')note('СКМ или Ctrl+W — закрыть вкладку. Ctrl+Tab и Ctrl+Shift+Tab — переключить. Ctrl+1…9 — выбрать. Ctrl+L — адрес. Ctrl+D — закладка. Alt+← / → — назад и вперёд. Esc — закрыть панель.')
 menu.forEach((items,i)=>{if(i)group();if(i===2){const z=el(box,'section','Масштаб');el(z,'button','−').onclick=()=>send('zoom -');let value=el(z,'button');value.id='zoomValue';value.onclick=()=>send('zoom reset');percent(v);el(z,'button','+').onclick=()=>send('zoom +')}
 for(const args of items)row(...args)})
 }else if(key==='look'){
 toggle('Светлая тема','light');toggle('Отключить анимации','still')
 note('Цвет акцента')
 for(const color of ['#8b9cff','#77d3ae','#ef9fc5','#e7b46b']){let b=el(box,'button','●');b.style.color=color;b.style.fontSize='22px';b.onclick=()=>change('color',color)}
 }else if(key==='search'){
 note('Поисковая система адресной строки');const s=el(box,'select')
 for(const name of ['DuckDuckGo','Google','Bing'])el(s,'option',name)
 s.value=prefs.engine||'DuckDuckGo';s.onchange=()=>change('engine',s.value)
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
 note('Настройки действуют в локальном профиле WebView2. Синхронизация Chrome и импорт паролей не подключены.')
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
 else{row('Открыть папку Extensions','ext');note('Поместите в неё распакованную папку с manifest.json и перезапустите браузер. Используйте только доверенные расширения. Прямая установка из магазина недоступна.')
 row('Каталог Chrome Web Store ↗',()=>{send('home');send('go https://chromewebstore.google.com/')})
 note('Обнаружено в папке — '+extNames.length);for(const n of extNames)note(n)}
 }else note('swagabrowser 0.3.0 · Windows x64 · Microsoft Edge WebView2')
}
document.addEventListener('keydown',e=>{if(e.key==='Escape'&&!sheet.hidden)send('dismiss')})
for(const dir of ['n','s','e','w','ne','nw','se','sw']){
 const edge=el(document.body,'div','','edge');edge.style.cursor=dir+'-resize'
 const corner=dir.length===2
 Object.assign(edge.style,{width:corner?'5px':/[ew]/.test(dir)?'3px':'100%',height:corner?'5px':/[ns]/.test(dir)?'3px':'100%',[dir.includes('s')?'bottom':'top']:0,[dir.includes('e')?'right':'left']:0})
 edge.onmousedown=()=>send('resize '+dir)
}
send('ready2');send('ready')
