(function(root){
'use strict';
function parseEnvelope(raw){
var e=(raw&&raw.result&&typeof raw.result==='object')?raw.result:(raw||{});
return{ok:Boolean(e.ok),code:typeof e.code==='string'?e.code:(e.ok?'OK':'INTERNAL_ERROR'),step_id:typeof e.step_id==='string'?e.step_id:null,retryable:Boolean(e.retryable),facts:e.facts&&typeof e.facts==='object'?e.facts:{},active_locale:typeof e.active_locale==='string'?e.active_locale:'en',direction:e.direction==='rtl'?'rtl':'ltr',message_key:typeof e.message_key==='string'?e.message_key:'',params:e.params&&typeof e.params==='object'?e.params:{},message:e.message!==undefined?e.message:'',next_action:e.next_action!==undefined?e.next_action:null,diagnostic:e.diagnostic!==undefined?e.diagnostic:null};
}
function createRouterRpc(o){
o=o||{};
var u=o.rpcUrl||'/rpc',tk=o.token||'',loc=o.locale||'system',nid=1,lsv=-1,cc={};
function call(m,p,ol){
cc[m]=(cc[m]||0)+1;
var req={jsonrpc:'2.0',id:nid++,method:m,params:p||{},locale:ol||loc},hd={'Content-Type':'application/json'};
if(tk){req.token=tk;hd['X-Flx-Token']=tk;}
return fetch(u,{method:'POST',headers:hd,body:JSON.stringify(req)}).then(function(r){return r.json();}).then(parseEnvelope);
}
function opt(m,l){return call(m,{},l).catch(function(){return null;});}
function syncIncremental(ff,ol){
var l=ol||loc;
return call('status',{},l).then(function(se){
if(!se.ok)return{changed:false,statusEnv:se};
var sv=typeof se.facts.state_version==='number'?se.facts.state_version:0;
if(!ff&&lsv>=0&&sv<=lsv)return{changed:false,stateVersion:sv,statusEnv:se};
return Promise.all([call('nodes.list',{},l),call('lease.list',{},l),call('isolated_proxy.list',{},l),call('audit.list',{},l),opt('mesh.status',l),opt('mesh.peers',l),opt('liquid.status',l),opt('rules.list',l),opt('sub.list',l),opt('circle.list',l),opt('group.list',l),opt('route.active_exits',l),opt('route.ladder_status',l),opt('dns.stats',l)]).then(function(r){
lsv=sv;
return{changed:true,stateVersion:sv,statusEnv:se,nodesEnv:r[0],leasesEnv:r[1],proxiesEnv:r[2],auditEnv:r[3],meshStatusEnv:r[4],meshPeersEnv:r[5],liquidStatusEnv:r[6],rulesEnv:r[7],subsEnv:r[8],circlesEnv:r[9],groupsEnv:r[10],activeExitsEnv:r[11],ladderEnv:r[12],dnsStatsEnv:r[13]};
});
});
}
return{setLocale:function(l){loc=l||'system';},call:call,syncIncremental:syncIncremental,getLastSyncedVersion:function(){return lsv;},getCallCounts:function(){return Object.assign({},cc);},parseEnvelope:parseEnvelope};
}
root.FlxRouterRpc={createRouterRpc:createRouterRpc,parseEnvelope:parseEnvelope};
})(window);
