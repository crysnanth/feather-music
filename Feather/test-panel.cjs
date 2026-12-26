const vm=require('node:vm'),assert=require('node:assert/strict')
const code=require('fs').readFileSync(__dirname+'/painel/extension.js','utf8')
const signals={},win={get_title:()=> 'Feather Music · Spotify Connect',get_wm_class:()=> 'Brave-browser'}
let visible,activated,click
const ctx={Extension:class{},St:{Icon:class{}},PanelMenu:{Button:class{
 add_child(){} show(){visible=true} hide(){visible=false} destroy(){}
 connect(_,fn){click=fn}
}},Main:{panel:{addToStatusArea(){}},activateWindow:w=>activated=w},
global:{get_window_actors:()=>[],window_manager:{
 connect:(name,fn)=>{signals[name]=fn;return name},disconnect:name=>delete signals[name]
}}}
const ext=vm.runInNewContext(code.replace(/^import .*$/gm,'').replace('export default ','')+'\nnew FeatherPanel()',ctx)
ext.enable()
const actor={get_meta_window:()=>win}
signals.minimize(null,{get_meta_window:()=>({get_title:()=> 'Outra janela'})})
assert.equal(visible,false)
signals.minimize(null,actor)
assert(visible)
click()
assert.equal(activated,win)
signals.unminimize(null,actor)
assert(!visible)
signals.minimize(null,actor)
signals.destroy(null,actor)
assert(!visible)
ext.disable()
assert.deepEqual(signals,{})
