const vm=require('node:vm'),assert=require('node:assert/strict')
const js=require('fs').readFileSync(__dirname+'/src/connect.html','utf8').split('<script>')[1].split('</script>')[0]
async function check(mode,event,exit){
 const calls=[],listeners={},button={}
 const el={'#stop':button}
 let ping,token,level=.8,paused=false,ticking=false
 const node=()=>({setAttribute(k,v){this[k]=v},children:[],append(child){this.children.push(child)},replaceChildren(){this.children=[]}})
 const handlers={}
 const ctx={navigator:{mediaSession:{setActionHandler:(action,fn)=>handlers[action]=fn}},encodeURIComponent,performance,URLSearchParams,location:{hash:'#'+mode+':key'},history:{replaceState(){}},document:{createElement:node,querySelector:s=>el[s]??=node()},window:{},addEventListener:(e,f)=>listeners[e]=f,clearTimeout,setTimeout,setInterval:(f,ms)=>ms===30000?(ping=f):(ticking=true,1),clearInterval(id){if(id===1)ticking=false},fetch:async (p,o)=>{assert.equal(o.headers['X-Feather'],'key');if(p.startsWith('/library?')){
 const args=new URLSearchParams(p.split('?')[1])
 return {ok:true,json:async()=>({items:[{id:'a'.repeat(22),name:args.get('view'),artists:'Artist',duration:189000,playable:args.get('view')!=='list'}],more:args.get('offset')==='0'})}
 }
 calls.push(p);return {status:200,ok:exit!=='lost'||p!='/ping',text:async()=>'fake'}},Spotify:{Player:class{
 constructor(o){token=o.getOAuthToken}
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
 await el['#liked'].onclick()
 assert.match(el.ul.children[0].children[0].textContent,/liked.*3:09/)
 await el.ul.children[0].children[1].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+'a'.repeat(22)])
 await el['#list'].onclick()
 assert.equal(el.ul.children[0].children[0].textContent,'list')
 await el.ul.children[0].children[0].onclick()
 assert.match(el.ul.children[0].children[0].href,/spotify.com\/track\//)
 await el.ul.children[0].children[1].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+'a'.repeat(22)])
 await el['#next'].onclick()
 assert(el['#next'].disabled)
 el['#query']={value:'A & B'}
 await el.form.onsubmit({preventDefault(){}})
 assert.match(el['#heading'].textContent,/A & B/)
 await el.ul.children[0].children[1].onclick()
 assert.deepEqual(calls.splice(2),['/control','/play/0/'+'a'.repeat(22)])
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
 assert.equal(el.strong.textContent,'Teste')
 assert.equal(el['#pause'].disabled,false)
 await handlers.pause()
 assert(paused)
 change({paused:true,duration:192000,position:65000,track_window:{current_track:track}})
 assert(!el['#pause'].disabled)
 assert.equal(el['#pause'].textContent,'Retomar')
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
  await el['#repeat'].onclick()
  assert.deepEqual(calls.splice(2),['/control','/repeat/'+target])
 }
 el['#volume'].value='35'
 await el['#volume'].onchange()
 assert.equal(level,.35)
 change({paused:true,disallows:{skipping_next:true},track_window:{current_track:track,next_tracks:[track]}})
 assert(el['#forward'].disabled)
 await handlers.nexttrack()
 assert.equal(calls.length,2)
 change({paused:false,track_window:{current_track:track}})
 await handlers.nexttrack()
 await handlers.previoustrack()
 assert.deepEqual(calls.splice(2),['next','back'])
 change({paused:true,disallows:{skipping_next:true},track_window:{current_track:track,next_tracks:[track]}})
 assert.equal(el.ol.children[0].textContent,'Teste — Artista')
 change(null)
 assert(Object.values(handlers).every(h=>h===null))
 assert(el['#queue'].hidden)
 assert(el.a.hidden && el["#timeline"].hidden)
 await token(()=>{})
 await ping()
 if(exit==='button')button.onclick()
 else listeners.pagehide()
 assert.deepEqual(calls,['/token','/ready/test','/token','/ping','disconnect',exit==='lost'?'/error':'/stop'])
 }else assert.deepEqual(calls,['/token','disconnect',event==='ready'?'/ready':'/auth'])
}
Promise.all([check('test','ready'),check('test','authentication_error'),...['button','close','lost'].map(e=>check('online','ready',e))]).then(()=>console.log('OK'))
