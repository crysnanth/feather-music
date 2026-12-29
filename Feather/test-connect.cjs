const vm=require('node:vm'),assert=require('node:assert/strict')
const page=require('fs').readFileSync(__dirname+'/src/connect.html','utf8')
const js=page.split('<script>')[1].split('</script>')[0]
async function check(mode,event,exit,likedSaved=true,saved={}){
 const calls=[],bodies={},listeners={},button={}
 const el={'#sair':button},library=[]
 const id=c=>c.repeat(22)
 let ping,token,level=.8,paused=false,ticking=false
 const node=()=>({setAttribute(k,v){this[k]=v},children:[],append(...nodes){this.children.push(...nodes)},replaceChildren(){this.children=[]}})
 const handlers={}
 const ctx={navigator:{mediaSession:{setActionHandler:(action,fn)=>handlers[action]=fn}},encodeURIComponent,performance,URLSearchParams,location:{hash:'#'+mode+':key'},history:{replaceState(){}},document:{createElement:node,querySelector:s=>el[s]??=node()},window:{},addEventListener:(e,f)=>listeners[e]=f,clearTimeout,setTimeout,setInterval:(f,ms)=>ms===30000?(ping=f):(ticking=true,1),clearInterval(id){if(id===1)ticking=false},fetch:async (p,o)=>{assert.equal(o.headers['X-Feather'],'key');if(p.startsWith('/library?')){
 const args=new URLSearchParams(p.split('?')[1])
 const view=args.get('view'),first=args.get('offset')==='0'
 library.push(view+'@'+args.get('offset')+(args.has('auto')?' auto':'')+(args.has('suggest')?' suggest':''))
 if(args.has('auto')&&!likedSaved)return {ok:false,status:401}
 const items=view==='list'?[{id:id('p'),name:'Minha lista',playable:false}]:[{id:id(first?'a':'b'),name:view+' '+args.get('q'),artists:'Artist',duration:189000,playable:true,image:'https://i.scdn.co/a'},{id:id('x'),name:'Fora',artists:'',playable:false}]
 return {ok:true,json:async()=>({items,next:first&&view!=='list'?50:null})}
 }
 bodies[p]=o.body&&JSON.parse(o.body)
 if(p==='/state')return {ok:true,json:async()=>saved}
 if(p==='/save')return {ok:true}
 calls.push(p);return {status:p==='/ping'&&exit==='close'?202:200,ok:exit!=='lost'||p!='/ping',text:async()=>'fake'}},Spotify:{Player:class{
 constructor(o){token=o.getOAuthToken;level=o.volume}
 addListener(e,fn){listeners[e]=fn}
 async connect(){await token(t=>assert.equal(t,'fake'));await listeners[event]({device_id:'test'});return true}
 async activateElement(){}
 async seek(ms){calls.push(ms)}
 async pause(){paused=true}
 async resume(){paused=false}
 async nextTrack(){calls.push('next')}
 async previousTrack(){calls.push('back')}
 async getVolume(){return level}
 async setVolume(x){level=x}
 disconnect(){calls.push('disconnect')}
 }}}
 vm.runInNewContext(js,ctx)
 await ctx.window.onSpotifyWebPlaybackSDKReady()
 if(mode==='online'){
 assert.deepEqual(calls,['/token','/ready/test'])
 const rows=()=>el['#tracks'].children
 if(saved.track){
  // Volume e última música voltam, sem tocar nada antes do clique.
  assert.equal(level,.35)
  assert.equal(el['#volume'].value,35)
  assert.equal(el['#song'].textContent,'Guardada')
  assert.equal(el['#clock'].textContent,'1:05 / 3:12')
  assert.equal(el['#pause'].title,'Retomar')
  assert.equal(rows()[0].className,'tocando')
  assert(!el['#pause'].disabled)
  for(const control of ['#forward','#back','#seek','#shuffle','#repeat'])assert(el[control].disabled)
  listeners.player_state_changed(null)
  assert.equal(el['#song'].textContent,'Guardada')
  // Fechar sem tocar mantém o que estava guardado.
  await ping()
  assert.deepEqual(bodies['/ping'],saved)
  await el['#pause'].onclick()
  assert.deepEqual(calls.splice(2),['/ping','/control','/resume'])
  const track={...saved.track,id:id('z'),linked_from:{id:id('a')}}
  listeners.player_state_changed({paused:true,duration:192000,position:70000,track_window:{current_track:track}})
  assert(!el['#forward'].disabled)
  listeners.player_state_changed(null)
  listeners.pagehide()
  assert.deepEqual(bodies['/stop'],{...saved,position:70000})
  return
 }
 assert.equal(level,1)
 assert.equal(el['#song']?.textContent,undefined)
 // Playlists e músicas aparecem sem nenhum clique.
 assert.equal(el['#app'].hidden,false)
 assert.equal(el['#lista'].children[0].children[0].children[1].children[0].textContent,'Minha lista')
 assert.equal(rows().length,2)
 if(!likedSaved){
  assert.deepEqual(library,['list@0','liked@0 auto',id('p')+'@0'])
  assert.equal(el['#heading'].textContent,'Minha lista')
  assert.equal(el['#lista'].children[0].children[0]['aria-current'],'true')
  return
 }
 assert.deepEqual(library,['list@0','liked@0 auto'])
 assert.equal(rows()[0].children[0].children[2].textContent,'3:09')
 assert.equal(rows()[0].children.length,1)
 assert(!/<a\b|open\.spotify\.com/.test(js+page))
 assert(rows()[1].children[0].disabled)
 await rows()[0].children[0].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+id('a')])
 // A página seguinte continua a fila, sem contar as faixas indisponíveis.
 assert(!el['#more'].hidden)
 await el['#more'].onclick()
 assert(el['#more'].hidden)
 assert.equal(rows().length,4)
 await rows()[2].children[0].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/1/'+id('b')])
 const old=rows()[0].children[0]
 await el['#lista'].children[0].children[0].onclick()
 assert.equal(el['#heading'].textContent,'Minha lista')
 assert.equal(el['#liked']['aria-current'],'false')
 await old.onclick()
 assert.deepEqual(calls.splice(2),[])
 el['#query'].value='A & B'
 await el['#search'].onsubmit({preventDefault(){}})
 assert.match(el['#heading'].textContent,/A & B/)
 await rows()[0].children[0].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+id('a')])
 // As sugestões aparecem após uma pausa na digitação e não mudam a lista aberta.
 library.length=0
 const field=el['#query'],press=key=>field.onkeydown({key,preventDefault(){}})
 for(field.value of ['j','ja','jazz'])field.oninput()
 await new Promise(done=>setTimeout(done,400))
 assert.deepEqual(library,['search@0 suggest'])
 assert.equal(el['#suggestions'].hidden,false)
 assert.equal(el['#suggestions'].children.length,1)
 assert.match(el['#heading'].textContent,/A & B/)
 press('ArrowDown')
 assert.equal(field['aria-activedescendant'],'suggestion0')
 await press('Enter')
 assert(el['#suggestions'].hidden)
 assert.match(el['#heading'].textContent,/jazz/)
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+id('a')])
 field.value='jazz'
 field.oninput()
 assert.equal(el['#suggestions'].hidden,false)
 press('Escape')
 assert(el['#suggestions'].hidden)
 // Durante uma consulta, vale o último clique.
 library.length=0
 const first=el['#liked'].onclick()
 el['#list'].onclick()
 el['#lista'].children[0].children[0].onclick()
 await first
 assert.deepEqual(library,['liked@0',id('p')+'@0'])
 const change=listeners.player_state_changed
 change(null)
 assert.equal(el['#pause'].disabled,true)
 const track={type:'track',id:'a'.repeat(22),name:'Teste',artists:[{name:'Artista'}]}
 change({paused:false,duration:192000,track_window:{current_track:track}})
 assert(ticking)
 ctx.document.hidden=true
 listeners.visibilitychange()
 assert(!ticking)
 ctx.document.hidden=false
 listeners.visibilitychange()
 assert(ticking)
 assert.equal(el['#song'].textContent,'Teste')
 assert.equal(rows()[0].className,'tocando')
 assert.equal(el['#pause'].disabled,false)
 await handlers.pause()
 assert(paused)
 change({paused:true,duration:192000,position:65000,track_window:{current_track:track}})
 assert(!el['#pause'].disabled)
 assert.equal(el['#pause'].title,'Retomar')
 await handlers.play()
 assert(!paused)
 await el['#forward'].onclick()
 await el['#back'].onclick()
 assert.deepEqual(calls.splice(2),['next','back'])
 assert.equal(el['#clock'].textContent,'1:05 / 3:12')
 assert.equal(el['#seek'].value,65000)
 assert(!ticking)
 el['#seek'].value='90000'
 el['#seek'].oninput()
 assert.equal(el['#clock'].textContent,'1:30 / 3:12')
 await el['#seek'].onchange()
 await el['#shuffle'].onclick()
 await el['#repeat'].onclick()
 assert.deepEqual(calls.splice(2),[90000,'/control','/shuffle/true','/control','/repeat/context'])
 for(const [mode,target] of [[1,'track'],[2,'off']]){
  change({paused:true,repeat_mode:mode,shuffle:true,track_window:{current_track:track}})
  assert.equal(el['#repeat'].title,'Repetir: '+['não','fila','faixa'][mode])
  assert.equal(el['#shuffle'].className,'modo ativo')
  await el['#repeat'].onclick()
  assert.deepEqual(calls.splice(2),['/control','/repeat/'+target])
 }
 el['#volume'].value='35'
 await el['#volume'].onchange()
 assert.equal(level,.35)
 assert.equal(bodies['/save'].volume,35)
 assert.equal(bodies['/save'].track.name,'Teste')
 change({paused:true,disallows:{skipping_next:true},track_window:{current_track:track,next_tracks:[track]}})
 assert(el['#forward'].disabled)
 await handlers.nexttrack()
 assert.equal(calls.length,2)
 change({paused:false,track_window:{current_track:track}})
 await handlers.nexttrack()
 await handlers.previoustrack()
 assert.deepEqual(calls.splice(2),['next','back'])
 change({paused:true,disallows:{skipping_next:true},track_window:{current_track:track,next_tracks:[track]}})
 assert.equal(el['#upcoming'].children[0].textContent,'Teste — Artista')
 change(null)
 assert(Object.values(handlers).every(h=>h===null))
 assert(el['#queue'].hidden)
 assert.equal(el['#song'].textContent,'Nada tocando')
 assert.equal(rows()[0].className,'')
 assert(el['#seek'].disabled)
 await token(()=>{})
 await ping()
 if(exit==='close')assert.equal(el['#update'].textContent,'Versão fake pronta. Será instalada ao fechar.')
 else assert(!el['#update']?.textContent)
 if(exit==='button')el['#disconnect'].onclick()
 else listeners.pagehide()
 assert.deepEqual(calls,['/token','/ready/test','/token','/ping','disconnect',exit==='lost'?'/error':'/stop'])
 }else assert.deepEqual(calls,['/token','disconnect',event==='ready'?'/ready':'/auth'])
}
Promise.all([check('test','ready'),check('test','authentication_error'),...['button','close','lost'].map(e=>check('online','ready',e)),check('online','ready','button',false),check('online','ready','button',true,{volume:35,track:{type:'track',id:'a'.repeat(22),name:'Guardada',explicit:false,duration_ms:192000,artists:[{name:'Artista'}],album:{images:[]}},position:65000})]).then(()=>console.log('OK'))
