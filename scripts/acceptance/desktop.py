"""Exercise the built, unmodified Web bundle using a Tauri IPC test double, not a native smoke."""
from pathlib import Path
from http.server import ThreadingHTTPServer, SimpleHTTPRequestHandler
from playwright.sync_api import sync_playwright
import os, sys, threading

BRIDGE = """
window.isTauri = true
window.__TAURI_EVENT_PLUGIN_INTERNALS__ = {unregisterListener(){}}
window.calls = []
let serial = 0
const locals = {uid:'local1',name:'Local fixture',type:'local', file:'local1.yaml', option:{}}
const remote = {uid:'remote1',name:'Remote fixture',type:'remote',file:'remote1.yaml',url:'https://fixture.invalid/demo',option:{}}
const profiles = {current:'local1',items:[locals,remote]}
const caps = { udp:true, xudp:false, tfo:false, mptcp:false, smux:false, history:[] }
const nodes = ['Alpha QA','Beta QA'].map((name,i)=>({...caps,recordId:'n'+i, name, type:'Http', source:{kind:'core',proxyName:name}}))
const group = {...caps,name:'Manual QA',type:'Selector',now:nodes[0].name,members:nodes.map(({name,recordId})=>({kind:'node',name,recordId}))}
const proxies = {schemaVersion:1, orderSource:'runtime',providerState:'ready',global:null,direct:null,groups:[group],records:{n0:nodes[0],n1:nodes[1]},standalone:['n0','n1'], providers:[]}
const values = {
 get_verge_config: {language:'en',theme_mode:'light',enable_tun_mode:false, enable_auto_check_update:false, enable_system_proxy:false},
 get_runtime_state: {mode:'Sidecar',service:'unknown',sidecarAllowed:true, isAdmin:false, opInFlight:false,serviceUsable:false,tunCapable:false,serviceNeedsAttention:false},
 get_pending_failures: [], get_clash_info: {'mixed-port':7777}, get_clash_mode:'rule',
 get_runtime_config: {mode:'rule','mixed-port':7777}, get_runtime_logs:{}, get_proxy_view:proxies,
 get_profiles:profiles, get_network_interfaces_info:[],get_network_interfaces:[], get_sys_proxy:{enable:false},get_app_dir:'/fake',
 'plugin:app|version':'2.6.0-rc', 'plugin:app|name':'Jing', 'plugin:window|is_focused':true,
 'plugin:window|inner_size':{width:1200,height:850}, 'plugin:window|scale_factor':1, 'plugin:window|theme':'light',
 'plugin:window|is_maximized':false, 'plugin:window|is_visible':true,'plugin:window|is_fullscreen':false,
 'plugin:window|is_minimized':false, 'plugin:window|is_decorated':true, 'plugin:window|is_resizable':true,
 'plugin:mihomo|get_rules':{rules:[]}, 'plugin:mihomo|get_rule_providers':{providers:{}},
 'plugin:mihomo|get_base_config':{mode:'rule','mixed-port':7777}, 'plugin:mihomo|get_version':{version:'fixture'},
 'plugin:mihomo|get_proxy_providers':{providers:{}}
}
window.__TAURI_INTERNALS__ = {
 metadata:{currentWindow:{label:'main'},currentWebview:{label:'main',windowLabel:'main'}},
 transformCallback(){return ++serial}, unregisterCallback(){}, convertFileSrc(path){return path},
 async invoke(cmd,arg={}) {
   calls.push([cmd,arg])
   if(cmd==='plugin:event|listen') return ++serial
   if(cmd==='ai_preview'){
     return {profileId:profiles.current,revision:'initial',targets:['DIRECT','REJECT'],nodes:[],
             ruleCount:0,providers:[{providerId:'default',origin:'https://fixture.invalid',model:'fixture'}]}
   }
   if(cmd==='ai_propose')return {
      profileId:profiles.current,revision:'initial',proposalId:'ticket',summary:'Direct internal domain',
      rules:[{kind:'DOMAIN',value:'work.example.org',target:'DIRECT'}],warnings:[],
      diff:{position:'prepend',beforeCount:0,afterCount:1,added:['DOMAIN,work.example.org,DIRECT']}}
   if(cmd==='ai_apply'){
      values['plugin:mihomo|get_rules'].rules=[{type:'Domain',payload:'work.example.org',proxy:'DIRECT'}]
      return {revision:'next',rollbackId:'receipt'}
   }
   if(cmd==='ai_rollback'){
      values['plugin:mihomo|get_rules'].rules=[]
      return {revision:'restored'}
   }
   if(cmd==='patch_profiles_config'){profiles.current=arg.profiles.current; return {status:'valid'}}
   if(cmd==='import_profile'){profiles.items.push({...remote,uid:'imported',name:'Imported QA',url:arg.url});return null}
   if(cmd==='switch_proxy_node'){group.now=arg.proxyName; return null}
   if(cmd==='get_next_update_time')return 0
   return structuredClone(values[cmd]??null)
 }
}
"""
BASE = Path(sys.argv[1]).resolve()
class Files(SimpleHTTPRequestHandler):
    def log_message(self,*args):
        pass
    def do_GET(self):
        if self.path in ('/profile','/proxies','/rules','/settings'):
            self.path='/index.html'
        self.directory=str(BASE)
        return super().do_GET()

with ThreadingHTTPServer(('127.0.0.1',0),Files) as server, sync_playwright() as p:
    threading.Thread(target=server.serve_forever,daemon=True).start()
    url=f'http://127.0.0.1:{server.server_port}'
    browser=p.chromium.launch(headless=True, executable_path=os.getenv('CHROMIUM','/usr/bin/chromium'),args=['--no-sandbox','--disable-dev-shm-usage'])
    page=browser.new_page(locale='en-US',viewport={'width':1200,'height':850})
    page.set_default_timeout(7000)
    page.add_init_script(BRIDGE)
    page.route('**/*',lambda route: route.continue_() if route.request.url.startswith(url+'/') else route.abort())
    errors=[]
    page.on('pageerror',lambda e: errors.append(str(e)))
    page.on('console',lambda msg: print('console',msg.text[:220]) if msg.type=='error' else None)
    for target in sys.argv[2:] or ('profile','proxies'):
        try:
            page.goto(url+'/'+target)
            if target=='profile':
                page.get_by_text('Remote fixture',exact=True).first.click()
                page.wait_for_function("calls.some(([k,a]) => k==='patch_profiles_config' && a.profiles.current==='remote1')")
                page.locator('input').filter(visible=True).first.fill('https://fixture.invalid/new.yaml')
                page.get_by_role('button',name='Import',exact=True).last.click()
                page.wait_for_function("calls.some(([k,a]) => k==='import_profile' && a.url==='https://fixture.invalid/new.yaml')")
                page.get_by_text('Imported QA',exact=True).first.wait_for()
            if target=='proxies':
                page.get_by_text('Manual QA',exact=True).first.wait_for()
                node=page.get_by_text('Beta QA',exact=True).filter(visible=True).first
                if not node.is_visible():
                    page.get_by_text('Manual QA',exact=True).filter(visible=True).first.click()
                node.click()
                page.wait_for_function("calls.some(([k,a]) => k==='switch_proxy_node' && a.proxyName==='Beta QA' && a.groupName==='Manual QA')")
            if target=='rules':
                def btn(text):
                    return page.get_by_role('button',name=text,exact=True)
                def ai_calls():
                    return page.evaluate("calls.filter(([name])=>name.startsWith('ai_'))")
                btn('AI rules').click()
                text = 'Connect directly to work.example.org'
                page.locator('textarea:not([aria-hidden])').fill(text)
                btn('Preview changes').click()
                page.get_by_role('heading',name='Review changes',exact=True).wait_for()
                page.locator('details > summary').click()
                assert page.locator('details pre').inner_text() == '+ DOMAIN,work.example.org,DIRECT'
                commands = ai_calls()
                assert commands[0] == ['ai_preview',{'request':{}}]
                request = commands[1][1]['request']
                profile = request['profileId']
                assert commands[1:] == [['ai_propose', {'request': {
                    'instruction': text, 'revision':'initial','profileId':profile,
                    'providerId':'default', 'includeEndpoints':False}}]]
                btn('Apply changes (+1)').click()
                btn('Undo').wait_for()
                assert ai_calls()[2:] == [['ai_apply',{'request':{
                    'profileId':profile,'revision':'initial','proposalId':'ticket'}}]]
                btn('Undo').click()
                page.get_by_text('Previous rules restored',exact=True).wait_for()
                assert ai_calls()[3:] == [['ai_rollback',{'request':{
                    'profileId':profile,'revision':'next','rollbackId':'receipt'}}]]
                print('PASS desktop IPC test double: preview, exact review, explicit apply, rollback')
            if errors: raise RuntimeError(errors[:3])
            print('PASS chromium desktop Web bundle + IPC test double:',target)
        except Exception as e:
            print('errors:',errors[:4])
            print('body:',page.locator('body').inner_text()[:1200])
            print('ipc:',page.evaluate('[...new Set(calls.map(c=>c[0]))]'))
            print('FAILED:',target,str(e)[:280])
            raise

    # The Android entry mounts AndroidHome instead of DesktopLayout. A DOM
    # text assertion alone is insufficient: the app may sit under a splash.
    page.close()
    for locale,width,scenario in [
        ('en-US',320,'ready'), ('zh-CN',390,'ready'),
        ('en-US',390,'error'), ('en-US',320,'pending'),
    ]:
        page=browser.new_page(locale=locale,is_mobile=True,has_touch=True,
            viewport={'width':width,'height':760},
            user_agent='Mozilla/5.0 (Linux; Android 15; wv) AppleWebKit/537.36 Chrome/128.0.0.0 Mobile Safari/537.36')
        page.add_init_script(BRIDGE + f"\nconst scenario='{scenario}';" + '''
          let connected = false;
          const desktopInvoke=window.__TAURI_INTERNALS__.invoke;
          window.__TAURI_INTERNALS__.invoke=async (name,args={}) => {
            if (!name.startsWith('android_vpn_')) return desktopInvoke(name,args);
            calls.push([name,args]);
            if(name==='android_vpn_status' && scenario==='error') throw new Error('Status unavailable');
            if(name==='android_vpn_status' && scenario==='pending') return new Promise(()=>{});
            if (name==='android_vpn_start') connected=true;
            if (name==='android_vpn_stop') connected=false;
            return {state:connected?'running':'idle',profile:'direct'};
          };
        ''')
        page.route('**/*',lambda route: route.continue_() if route.request.url.startswith(url+'/') else route.abort())
        page.set_default_timeout(6000)
        page.goto(url+'/index.html')
        button=page.get_by_role('button',name='启动 VPN' if locale=='zh-CN' else 'Start VPN')
        button.wait_for()
        page.locator('#initial-loading-overlay').wait_for(state='detached')
        assert page.evaluate("!calls.some(([name])=>name==='android_vpn_start')")
        if scenario!='ready':
            assert button.is_disabled()
            if scenario=='error':
                page.get_by_text('Status unavailable',exact=False).wait_for()
            page.get_by_role('button',name='Proxies').tap()
            page.get_by_text('Start the VPN to view the active configuration.').wait_for()
            assert page.evaluate("!calls.some(([name])=>name==='android_vpn_start')")
            print('PASS Android Web entry: no blocked navigation or implicit start:',scenario)
            page.close()
            continue
        button.tap()
        page.get_by_role('button',name='停止 VPN' if locale=='zh-CN' else 'Stop VPN').wait_for()
        assert page.evaluate("calls.filter(([name])=>name==='android_vpn_start').length===1")
        print('PASS Android Web entry: initial overlay gone, real tap reached IPC double:',locale)
        page.close()
    browser.close()
