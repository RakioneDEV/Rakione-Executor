// SPDX-License-Identifier: AGPL-3.0-or-later
#[cfg(target_os = "linux")]
pub(crate) mod blob;
#[cfg(target_os = "linux")]
pub(crate) mod owned;
#[cfg(target_os = "linux")]
pub(crate) mod stop;

use std::collections::VecDeque;
use std::os::unix::net::UnixStream;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct Script {
    pub prelude: Vec<u8>,
    pub blob: Vec<u8>,
    received: Instant,
    vm: usize,
    reply: Option<UnixStream>,
}

static STATUS: crate::core::ipc::status::Tracker = crate::core::ipc::status::Tracker::new();

fn now_ms() -> u64 {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed().as_millis() as u64 + 1
}

pub fn status() -> crate::core::ipc::status::Status {
    STATUS.query(now_ms())
}

pub(crate) fn ran(in_game: bool) {
    if in_game {
        STATUS.ran_in_game(now_ms());
    } else {
        STATUS.ran_elsewhere(now_ms());
    }
}

const PROBE_SRC: &str = "do local ok,pid=pcall(function() return game.PlaceId end); if (not ok) or pid==0 or (__rk_rawidentity and __rk_rawidentity()~=2) then if __rk_notgame then __rk_notgame() end; return end end; if __rk_gameok then __rk_gameok() end";

pub(crate) fn take_probe(vm: impl FnOnce() -> usize) -> Option<&'static [u8]> {
    static BLOB: std::sync::OnceLock<Option<Vec<u8>>> = std::sync::OnceLock::new();
    if !STATUS.armed() {
        return None;
    }
    let blob = BLOB.get_or_init(|| crate::core::luau::compiler::compile(PROBE_SRC).ok()).as_deref()?;
    let mut queue = PENDING.lock().ok()?;
    if !queue.scripts.is_empty() || !queue.claim(vm(), Instant::now()) {
        return None;
    }
    if !STATUS.take_probe() {
        queue.running = false;
        return None;
    }
    Some(blob)
}

pub(crate) fn probe_finished(vm: usize, wrong_vm: bool) {
    if let Ok(mut queue) = PENDING.lock() {
        queue.release(vm, wrong_vm, Instant::now());
    }
}

struct Queue {
    scripts: VecDeque<Script>,
    running: bool,
    wrong_vms: Vec<(usize, Instant)>,
}

static PENDING: Mutex<Queue> = Mutex::new(Queue { scripts: VecDeque::new(), running: false, wrong_vms: Vec::new() });
const RETRY: Duration = Duration::from_millis(250);
const MAX_WAIT: Duration = Duration::from_secs(60);

impl Queue {
    fn push(&mut self, prelude: Vec<u8>, blob: Vec<u8>, now: Instant) {
        self.scripts.push_back(Script { prelude, blob, received: now, vm: 0, reply: None });
    }

    fn take(&mut self, vm: usize, now: Instant) -> Option<Script> {
        if self.scripts.is_empty() || !self.claim(vm, now) {
            return None;
        }
        let mut script = self.scripts.pop_front()?;
        script.vm = vm;
        Some(script)
    }

    fn claim(&mut self, vm: usize, now: Instant) -> bool {
        self.wrong_vms.retain(|(_, t)| now.duration_since(*t) < RETRY);
        if self.running || self.wrong_vms.iter().any(|(v, _)| *v == vm) {
            return false;
        }
        self.running = true;
        true
    }

    fn release(&mut self, vm: usize, wrong_vm: bool, now: Instant) {
        self.running = false;
        if wrong_vm {
            self.wrong_vms.push((vm, now));
        }
    }

    fn finish(&mut self, script: Script, wrong_vm: bool, now: Instant) -> bool {
        self.release(script.vm, wrong_vm, now);
        if !wrong_vm {
            return true;
        }
        let keep = now.duration_since(script.received) < MAX_WAIT;
        if keep {
            self.scripts.push_front(script);
        }
        keep
    }
}

const SCRIPT_PRELUDE: &str = r#"pcall(function() if __rk_elevate then __rk_elevate() end end); pcall(function() if __rk_capsnap then __rk_capsnap("post_elevate") end end); do local ok,pid=pcall(function() return game.PlaceId end); pcall(function() if __rk_capsnap then __rk_capsnap("post_instance_access") end end); if (not ok) or pid==0 or (not __rk_vm_chosen and __rk_rawidentity and __rk_rawidentity()~=2) then if __rk_notgame then __rk_notgame() end; return end end; if __rk_gameok then local _,job=pcall(function() return game.JobId end); __rk_gameok(job) end; pcall(function() game:GetService("ScriptContext"):SetTimeout(90) end); if not __rk_ready then __rk_ready=true; pcall(function() if getgenv then local g=getgenv(); if g.gethui==nil then g.gethui=function() local cg; pcall(function() cg=game:GetService("CoreGui") end); if typeof(cg)~="Instance" then pcall(function() cg=game:FindService("CoreGui") end) end; if typeof(cg)~="Instance" then pcall(function() cg=game:GetService("Players").LocalPlayer:FindFirstChildOfClass("PlayerGui") end) end; if typeof(cg)~="Instance" then error("gethui: no CoreGui/PlayerGui available",2) end; return cloneref(cg) end end; if g.getinstances==nil then local heap=__rk_heap_instances; --[[ the Instances Lua refers to, parented or not, as other executors list them; not every descendant of game ]] g.getinstances=function() local r,seen={},{}; local function add(t) for _,v in ipairs(t) do if not seen[v] then seen[v]=true; r[#r+1]=v end end end; add({game}); add(heap(game)); return r end end; if g.getnilinstances==nil then g.getnilinstances=function() local r={}; local ok,all=pcall(function() return getgc(true) end); if ok and type(all)=="table" then for _,v in next,all do if typeof(v)=="Instance" and v~=game then local okp,par=pcall(function() return v.Parent end); if okp and par==nil then r[#r+1]=v end end end end; return r end end; if g.gethiddenproperty==nil then g.gethiddenproperty=function(inst,name) if typeof(inst)~="Instance" then error("invalid argument #1 to 'gethiddenproperty' (Instance expected, got "..typeof(inst)..")",2) end; if type(name)~="string" then error("invalid argument #2 to 'gethiddenproperty' (string expected, got "..typeof(name)..")",2) end; local ok,v=pcall(function() return inst[name] end); if not ok then error("gethiddenproperty: '"..name.."' is not a valid member of "..inst.ClassName,2) end; return v,false end end; if g.firesignal==nil and __rk_signal_handlers then local handlers,conns,op,spawn,defer=__rk_signal_handlers,__rk_connections,__rk_connection_op,task.spawn,task.defer; local function with(sig,f,...) local c=sig:Connect(function() end); local r=table.pack(pcall(f,c,...)); c:Disconnect(); if not r[1] then error(r[2],3) end; return table.unpack(r,2,r.n) end; local function check(name,sig) if typeof(sig)~="RBXScriptSignal" then error("invalid argument #1 to '"..name.."' (RBXScriptSignal expected, got "..typeof(sig)..")",3) end end; local foreign=__rk_fire_foreign; g.firesignal=function(sig,...) check("firesignal",sig); with(sig,foreign,...); for _,co in ipairs(with(sig,handlers)) do spawn(co,...) end end; local params=__rk_signal_parameters; g.getsignalarguments=function(sig) check("getsignalarguments",sig); return (params(sig)) end; g.getsignalargumentsinfo=function(sig) check("getsignalargumentsinfo",sig); local types,names=params(sig); local r={}; for i,t in ipairs(types) do r[i]={Name=names[i],Type=t} end; return r end; local replicates=cansignalreplicate; g.getsignalwhitelist=function() local r={}; for _,c in ipairs({{"Tool","Activated","Deactivated"},{"DragDetector","DragStart","DragContinue","DragEnd"}}) do local i=Instance.new(c[1]); for n=2,#c do local ok,yes=pcall(function() return replicates(i[c[n]]) end); if ok and yes then r[#r+1]={Event=c[n],Parent=c[1]} end end; i:Destroy() end; local ok,yes=pcall(function() return replicates(game:GetService("Players").LocalPlayer.Kill) end); if ok and yes then r[#r+1]={Event="Kill",Parent="Player"} end; return r end; local bindings=__rk_render_bindings; g.getrendersteppedlist=function() local f,r=bindings(game:GetService("RunService")),{}; for i=1,#f,4 do r[#r+1]={Name=f[i],Priority=f[i+1],Function=f[i+2],Thread=f[i+3]} end; return r end; g.getconnections=function(sig) check("getconnections",sig); local out={}; for i,c in ipairs(with(sig,conns)) do local id=c[1]; local o={LuaConnection=c[3],ForeignState=c[4],Function=c[5],Thread=c[6]}; o.Fire=function(_,...) for _,co in ipairs(with(sig,handlers,id)) do spawn(co,...) end end; o.Defer=function(_,...) for _,co in ipairs(with(sig,handlers,id)) do defer(co,...) end end; o.Disconnect=function() with(sig,op,id,"disconnect") end; o.Disable=function() with(sig,op,id,"disable") end; o.Enable=function() with(sig,op,id,"enable") end; --[[ Enabled is looked up on every read: a connection can end by itself. ]] out[i]=setmetatable(o,{__index=function(_,k) if k=="Enabled" then for _,n in ipairs(with(sig,conns)) do if n[1]==id then return n[2] end end; return false end end}) end; return out end end; if g.fireclickdetector==nil then g.fireclickdetector=function(cd,dist,ev) if typeof(cd)~="Instance" or not cd:IsA("ClickDetector") then error("invalid argument #1 to 'fireclickdetector' (ClickDetector expected)",2) end; if g.firesignal then local s=cd.MouseClick; if ev=="RightMouseClick" then s=cd.RightMouseClick elseif ev=="MouseHoverEnter" then s=cd.MouseHoverEnter elseif ev=="MouseHoverLeave" then s=cd.MouseHoverLeave end; pcall(g.firesignal,s,game:GetService("Players").LocalPlayer) end end end; if g.firetouchinterest==nil then g.firetouchinterest=function(a,b,t) if typeof(a)~="Instance" or not a:IsA("BasePart") then error("invalid argument #1 to 'firetouchinterest' (BasePart expected)",2) end; if typeof(b)~="Instance" or not b:IsA("BasePart") then error("invalid argument #2 to 'firetouchinterest' (BasePart expected)",2) end; if g.firesignal then local ev=(t==true or t==1) and "TouchEnded" or "Touched"; pcall(g.firesignal,a[ev],b); pcall(g.firesignal,b[ev],a) end end end end end); pcall(function() if getgenv then local g=getgenv(); if not __rk_fiber_elevate then __rk_fiber_elevate=true; local function re() if __rk_elevate then pcall(__rk_elevate) end end; if task then local ots,otd,otdl=task.spawn,task.defer,task.delay; task.spawn=function(fn,...) if type(fn)=="function" then local a={...}; return ots(function() re(); return fn(table.unpack(a)) end) end; return ots(fn,...) end; task.defer=function(fn,...) if type(fn)=="function" then local a={...}; return otd(function() re(); return fn(table.unpack(a)) end) end; return otd(fn,...) end; task.delay=function(t,fn,...) if type(fn)=="function" then local a={...}; return otdl(t,function() re(); return fn(table.unpack(a)) end) end; return otdl(t,fn,...) end end; if coroutine then local ocw,occ=coroutine.wrap,coroutine.create; coroutine.wrap=function(fn) return ocw(function(...) re(); return fn(...) end) end; coroutine.create=function(fn) return occ(function(...) re(); return fn(...) end) end end end end end); pcall(function() if getgenv then local g=getgenv(); if not __rk_idgate then __rk_idgate=true; local function idbump(fn) return function(...) local old={pcall(__rk_idbump)}; local res={pcall(fn,...)}; if old[1] then pcall(__rk_idrestore,table.unpack(old,2)) end; if not res[1] then error(res[2],0) end; return table.unpack(res,2) end end; if g.gethui then g.gethui=idbump(g.gethui); g.get_hidden_gui=g.gethui end; if g.firetouchinterest then g.firetouchinterest=idbump(g.firetouchinterest) end; if g.fireclickdetector then g.fireclickdetector=idbump(g.fireclickdetector) end; if g.fireproximityprompt then g.fireproximityprompt=idbump(g.fireproximityprompt) end end end end); pcall(function() if getgenv then local g=getgenv(); if rawget(g,"_G")==nil then rawset(g,"_G",{}) end; if rawget(g,"shared")==nil then rawset(g,"shared",{}) end end end); pcall(function() if not getgenv then return end; local g=getgenv(); if not __rk_renvprobe or __rk_renv then return end; __rk_renv=true; local n,busy=0,false; local onext,opairs,oipairs,orawget,orawlen=next,pairs,ipairs,rawget,rawlen; local function who() local o={}; for lv=3,5 do local ok,s,l=pcall(debug.info,lv,"sl"); if not ok or (s==nil and l==nil) then break end; o[#o+1]=tostring(s)..":"..tostring(l) end; return table.concat(o,"<") end; local function lg(m) if busy or n>=400 then return end; busy=true; n=n+1; pcall(print,"[renvprobe] "..m.." @"..who()..(n>=400 and " (log cap reached)" or "")); busy=false end; __rk_lg=lg; local function cnt(t) local c=0; for _ in onext,t do c=c+1 end; return c end; local reg=setmetatable({},{__mode="k"}); local function px(nm,real) local p=setmetatable({},{__index=function(_,k) local v=real[k]; lg(nm..".get "..tostring(k).." -> "..typeof(v)); return v end,__newindex=function(_,k,v) lg(nm..".set "..tostring(k).." "..typeof(v)); real[k]=v end,__len=function() lg(nm.." len"); return #real end,__iter=function() lg(nm.." iter"); return onext,real end}); reg[p]=real; return p end; pcall(function() g.pairs=function(t,...) local r=reg[t]; if r then lg("pairs()"); return onext,r end; return opairs(t,...) end; g.ipairs=function(t,...) local r=reg[t]; if r then lg("ipairs()"); return oipairs(r) end; return oipairs(t,...) end; g.next=function(t,k) local r=reg[t]; if r then lg("next()"); return onext(r,k) end; return onext(t,k) end; if orawget then g.rawget=function(t,k) local r=reg[t]; if r then lg("rawget "..tostring(k)); return orawget(r,k) end; return orawget(t,k) end end; if orawlen then g.rawlen=function(t) local r=reg[t]; if r then lg("rawlen"); return orawlen(r) end; return orawlen(t) end end end); local rG,rS={},{}; local rr=setmetatable({},{__index=g}); rawset(rr,"_G",px("renv._G",rG)); rawset(rr,"shared",px("renv.shared",rS)); local prr=px("renv",rr); local eG,eS=rawget(g,"_G"),rawget(g,"shared"); if type(eG)=="table" then rawset(g,"_G",px("env._G",eG)) end; if type(eS)=="table" then rawset(g,"shared",px("env.shared",eS)) end; local calls=0; g.getrenv=function() calls=calls+1; lg("getrenv() #"..calls.." keys renv="..cnt(rr).." renv._G="..cnt(rG).." renv.shared="..cnt(rS).." env._G="..(type(eG)=="table" and cnt(eG) or "?").." env.shared="..(type(eS)=="table" and cnt(eS) or "?")); return prr end end); --[[ WebSocket events: OnMessage/OnClose signals fed by polling TryRecv; polling starts on first use of either, so TryRecv-only scripts are unaffected ]] pcall(function() local W=getgenv().WebSocket; if type(W)~="table" or not iscclosure(W.connect) then return end; local connect=W.connect; W.connect=function(url) local ws=connect(url); local ev; return setmetatable(ws,{__index=function(_,k) if k~="OnMessage" and k~="OnClose" then return nil end; if not ev then ev={OnMessage=Instance.new("BindableEvent"),OnClose=Instance.new("BindableEvent")}; local recv=ws.TryRecv; task.spawn(function() task.wait(); while true do local m=table.pack(recv(ws)); if m.n==0 then task.wait() elseif m[1]==nil then ev.OnClose:Fire(); return else ev.OnMessage:Fire(m[1]) end end end) end; return ev[k].Event end}) end end); --[[ filtergc options the natives do not handle are applied here ]] pcall(function() local g=getgenv(); local f=g.filtergc; if not iscclosure(f) then return end; local extra={["function"]={Hash="string",Script="Instance"},table={KeyTypes="table"},userdata={Typeof="string",HasMetatable="boolean",MetatableKeys="table"}}; g.filtergc=function(kind,opts,one) local names=extra[kind]; if not names or type(opts)~="table" then return f(kind,opts,one) end; local rest,want,any={},{},false; for k,v in next,opts do local t=names[k]; if t then if typeof(v)~=t then error("filtergc: wrong type for option '"..k.."'",2) end; want[k]=v; any=true else rest[k]=v end end; if not any then return f(kind,opts,one) end; if want.KeyTypes then local keys={}; for _,k in next,rest.Keys or {} do keys[#keys+1]=k end; for k in next,want.KeyTypes do keys[#keys+1]=k end; rest.Keys=keys end; local hash,raw=g.getfunctionhash,g.getrawmetatable; local function fits(v) if want.Hash then if iscclosure(v) then return false end; local ok,h=pcall(hash,v); if not ok or h~=want.Hash then return false end end; if want.Script then local ok,e=pcall(getfenv,v); if iscclosure(v) or not ok or rawget(e,"script")~=want.Script then return false end end; if want.KeyTypes then if v==opts or v==want.KeyTypes then return false end; for k,t in next,want.KeyTypes do if typeof(rawget(v,k))~=t then return false end end end; if want.Typeof and typeof(v)~=want.Typeof then return false end; if want.HasMetatable~=nil or want.MetatableKeys then local mt=raw(v); if want.HasMetatable~=nil and (mt~=nil)~=want.HasMetatable then return false end; for _,k in next,want.MetatableKeys or {} do if type(mt)~="table" or rawget(mt,k)==nil then return false end end end; return true end; local r={}; for _,v in ipairs(f(kind,rest)) do if fits(v) then if one==true then return v end; r[#r+1]=v end end; if one==true then return nil end; return r end end); pcall(function() if getgenv then local g=getgenv(); if __rk_shim2 then return end; __rk_shim2=true; --[[ idbump: run fn at identity 8 then restore (same pattern as the gethui/fire* wrapper above) ]] local function ib(fn) return function(...) local old={pcall(__rk_idbump)}; local res={pcall(fn,...)}; if old[1] then pcall(__rk_idrestore,table.unpack(old,2)) end; if not res[1] then error(res[2],0) end; return table.unpack(res,2) end end; --[[ argchk: Instance + string argument validation shared by the property shims ]] local function argchk(n,i,nm) if typeof(i)~="Instance" then error("invalid argument #1 to '"..n.."' (Instance expected, got "..typeof(i)..")",3) end; if type(nm)~="string" then error("invalid argument #2 to '"..n.."' (string expected, got "..typeof(nm)..")",3) end end; --[[ isscriptable/setscriptable: per-instance property state table; unset entries fall back to a pcall read (true if readable, nil if not) ]] pcall(function() local flag=__rk_scriptable; if not flag then return end; g.isscriptable=function(i,nm) argchk("isscriptable",i,nm); return flag(i,nm) end; g.setscriptable=function(i,nm,v) argchk("setscriptable",i,nm); return flag(i,nm,v and true or false) end; local function access(fn,i,nm,f) argchk(fn,i,nm); local was=flag(i,nm); if was==nil then error(fn..": '"..nm.."' is not a property of "..i.ClassName,3) end; if not was then flag(i,nm,true) end; local ok,v=pcall(f); if not was then flag(i,nm,false) end; if not ok then error(fn..": "..tostring(v),3) end; return v,not was end; local raw=__rk_raw_property; g.gethiddenproperty=ib(function(i,nm) argchk("gethiddenproperty",i,nm); local ok,v=raw(i,nm); if ok then return v,true end; --[[ the Lua bridge cannot push a Color3uint8; BasePart.Color holds the same value ]] if nm=="Color3uint8" and i:IsA("BasePart") then return i.Color,true end; return access("gethiddenproperty",i,nm,function() return i[nm] end) end); g.sethiddenproperty=ib(function(i,nm,v) local _,hidden=access("sethiddenproperty",i,nm,function() i[nm]=v end); return hidden end) end); pcall(function() local req,get,set=require,getthreadidentity,setthreadidentity; g.require=newcclosure(function(m) local id=get(); if id<=2 then return req(m) end; set(2); local r=table.pack(pcall(req,m)); set(id); if not r[1] then error(r[2],0) end; return table.unpack(r,2,r.n) end) end); pcall(function() --[[ The engine only triggers prompts it shows, so show this one in front of the camera, on this client only, for as long as that takes. ]] g.fireproximityprompt=ib(function(p) if typeof(p)~="Instance" or not p:IsA("ProximityPrompt") then error("invalid argument #1 to 'fireproximityprompt' (ProximityPrompt expected)",2) end; local hold,probe=__rk_hold_duration,Instance.new("ProximityPrompt"); probe.HoldDuration=1234.5; --[[ written straight to memory: InputHoldBegin on a zero duration fires no hold events, and no Changed signal sees the write ]] local duration=hold(p,probe,0); local part=Instance.new("Part"); part.Anchored=true; part.CanCollide=false; part.CanTouch=false; part.CanQuery=false; part.Transparency=1; part.Size=Vector3.new(0.1,0.1,0.1); part.CFrame=workspace.CurrentCamera.CFrame*CFrame.new(0,0,-5); local shown,done=false,false; local c1=p.PromptShown:Connect(function() shown=true end); local c2=p.Triggered:Connect(function() done=true end); local old={}; local ok,e=pcall(function() for _,kv in ipairs({{"MaxActivationDistance",math.huge},{"RequiresLineOfSight",false},{"Exclusivity",Enum.ProximityPromptExclusivity.AlwaysShow},{"Enabled",true},{"Parent",part}}) do old[#old+1]={kv[1],p[kv[1]]}; p[kv[1]]=kv[2] end; part.Parent=workspace; local t=0; while not shown and t<1 do t=t+task.wait() end; p:InputHoldBegin(); p:InputHoldEnd(); t=0; while not done and t<0.25 do t=t+task.wait() end end); c1:Disconnect(); c2:Disconnect(); for n=#old,1,-1 do pcall(function() p[old[n][1]]=old[n][2] end) end; part:Destroy(); hold(p,probe,duration); probe:Destroy(); if not ok then error(e,0) end end) end); --[[ replicatesignal: delegates to firesignal when present, otherwise a quiet no-op ]] pcall(function() if g.replicatesignal==nil then local __rk_repl=__rk_replicatesignal; g.replicatesignal=function(sig,...) if typeof(sig)~="RBXScriptSignal" then error("invalid argument #1 to 'replicatesignal' (RBXScriptSignal expected, got "..typeof(sig)..")",2) end; __rk_repl(sig,...) end end end); --[[ script enumerators: getinstances() by ClassName without core scripts; natives then keep the running/loaded ones ]] pcall(function() local running,loaded,owners=__rk_running_scripts,__rk_loaded_modules,__rk_thread_scripts; local function class(v) return v.ClassName end; local function locked(v) return v.RobloxLocked end; --[[ only a Client RunContext lets a Script run here ]] local function serverOnly(v) return v.RunContext~=Enum.RunContext.Client end; local function scripts(set,incl) local r,core={},{}; for _,n in ipairs({"CoreGui","CorePackages"}) do local ok,s=pcall(function() return game:FindService(n) end); if ok and typeof(s)=="Instance" then core[#core+1]=s end end; local function iscore(v) for _,c in ipairs(core) do if v:IsDescendantOf(c) then return true end end; local ok,b=pcall(locked,v); return ok and b==true end; local seen={}; for _,list in ipairs({g.getinstances(),game:GetDescendants(),owners()}) do for _,v in ipairs(list) do local ok,c=pcall(class,v); if ok and set[c] and not seen[v] and (incl or not iscore(v)) and not (c=="Script" and select(2,pcall(serverOnly,v))==true) then seen[v]=true; r[#r+1]=v end end end; if incl then for _,cs in ipairs(core) do local ok2,d=pcall(function() return cs:GetDescendants() end); if ok2 then for _,v in ipairs(d) do local ok3,c=pcall(class,v); if ok3 and set[c] and not seen[v] then seen[v]=true; r[#r+1]=v end end end end end; return r end; local all={LocalScript=true,ModuleScript=true,Script=true}; if g.getmodules==nil then g.getmodules=function() return scripts({ModuleScript=true},false) end end; if g.getscripts==nil then g.getscripts=function(incl) return scripts(all,incl==true) end end; if g.getrunningscripts==nil then g.getrunningscripts=function(incl) local ss,names=scripts(all,incl==true),{}; for i,v in ipairs(ss) do names[i]=v:GetFullName() end; local r=running(ss,names); if incl==true then local seen={}; for _,v in ipairs(r) do seen[v]=true end; for _,v in ipairs(loaded(scripts({ModuleScript=true},true),true)) do if not seen[v] and (v:IsDescendantOf(game:FindService("CoreGui")) or v:IsDescendantOf(game:FindService("CorePackages"))) then r[#r+1]=v end end end; return r end end; if g.getloadedmodules==nil then g.getloadedmodules=function(incl) return loaded(scripts({ModuleScript=true},incl==true),incl==true) end end end); end end); --[[ script introspection over the __rk_script* natives ]] pcall(function() --[[ HTTP on another thread: only the calling script waits. Outside the once-only blocks: the natives are injected again for each script ]] if __rk_bg then return end; __rk_bg=true; local g,poll,isy,wait,nc=getgenv(),__rk_http_poll,coroutine.isyieldable,task.wait,newcclosure; local function bg(start,block) return nc(function(...) if not isy() then return block(...) end; local id=start(...); while id==nil do wait(); id=start(...) end; while true do local done,r=poll(id); if done then return r end; wait() end end) end; local get,post,req=bg(__rk_httpget_start,__rk_httpget),bg(__rk_httppost_start,__rk_httppost),bg(__rk_request_start,request); __rk_http_yielding(get,post); __rk_httpget,__rk_httppost,g.request,g.http_request=get,post,req,req end); pcall(function() local g=getgenv(); local function chk(s,n) if typeof(s)~="Instance" or not (s:IsA("BaseScript") or s:IsA("ModuleScript")) then error("invalid argument #1 to '"..n.."' (BaseScript or ModuleScript expected)",3) end; return s:IsA("ModuleScript") end; local env,clo,bc,hash=__rk_scriptenv,__rk_scriptclosure,__rk_scriptbytecode,__rk_scripthash; if env and g.getsenv==nil then g.getsenv=function(s) chk(s,"getsenv"); local e=env(s); if e then return e end; local ok,a=pcall(function() return s:GetActor() end); if ok and a then return nil end; error("getsenv: script is not running",2) end end; --[[ script sits one __index level down so getsenv cannot mistake this for a running script's environment ]] if clo and g.getscriptclosure==nil then g.getscriptclosure=function(s) local m=chk(s,"getscriptclosure"); return clo(s,m,"="..s:GetFullName(),setmetatable({},{__index=setmetatable({script=s},{__index=g})})) end end; local dstart,dpoll=__rk_decompile_start,__rk_decompile_poll; if dstart and g.decompile==nil then g.decompile=function(s,_,timeout) local m=chk(s,"decompile"); local t=(type(timeout)=="number" and timeout==timeout) and math.floor(math.clamp(timeout,1,60)) or 15; local id,why=dstart(s,m,s.Name,t); if not id then return why and "-- decompile failed: "..why or "-- this script has no bytecode" end; local r=dpoll(id,0); while r==nil do if coroutine.isyieldable() then task.wait(); r=dpoll(id,0) else r=dpoll(id,t+1) or "-- decompile failed: other scripts are still being decompiled" end end; return r end end; if bc and g.getscriptbytecode==nil then g.getscriptbytecode=function(s) return bc(s,chk(s,"getscriptbytecode")) end end; if hash and g.getscripthash==nil then g.getscripthash=function(s) return hash(s,chk(s,"getscripthash")) end end; g.getscriptfunction=g.getscriptclosure; g.dumpstring=g.getscriptbytecode end); pcall(function() local g=getgenv(); local start,poll=__rk_dialog_start,__rk_dialog_poll; if not start or g.openfiledialog then return end; --[[ filter: "name\0*.lua;*.luau\0..." or {name="*.lua"}; the dialogs return full host paths, or nil when cancelled ]] local function pairsOf(f,n) local r={}; local function add(name,pat) local e={}; for p in string.gmatch(pat,"[^;]+") do e[#e+1]=(string.gsub(p,"^%*%.","")) end; r[#r+1]=name; r[#r+1]=table.concat(e,";") end; if type(f)=="string" then local s=string.split(f,"\0"); for i=1,#s-1,2 do if s[i]~="" then add(s[i],s[i+1]) end end elseif type(f)=="table" then for name,pat in f do add(tostring(name),tostring(pat)) end elseif f~=nil then error("invalid argument #1 to '"..n.."' (filter string or table expected, got "..typeof(f)..")",3) end; return r end; local function run(kind,title,file,filters) if not coroutine.isyieldable() then error("file dialogs cannot be opened from a thread that cannot yield",3) end; local function str(v) return type(v)=="string" and v or "" end; local id; repeat id=start(kind,str(title),str(file),table.unpack(filters)); if not id then task.wait(0.1) end until id; while true do local done,r=poll(id); if done then return r end; task.wait() end end; g.openfiledialog=newcclosure(function(f,title) return run("open",title,nil,pairsOf(f,"openfiledialog")) end); g.openfilesdialog=newcclosure(function(f,title) return run("openmany",title,nil,pairsOf(f,"openfilesdialog")) end); g.openfolderdialog=newcclosure(function(title) return run("folder",title,nil,{}) end); g.savefiledialog=newcclosure(function(f,file,title) return run("save",title,file,pairsOf(f,"savefiledialog")) end) end); pcall(function() local g=getgenv(); local lgf=__rk_lg; if lgf and not __rk_ggw then __rk_ggw=true; local og=getgenv; local gc=0; g.getgenv=function(...) if not __rk_pq then gc=gc+1; lgf("getgenv() #"..gc) end; return og(...) end end; __rk_pq=nil end); end;"#;

const STRICT_FINISH: &str = r#" pcall(function() local g=getgenv(); local first,name=not __rk_named,__rk_name; __rk_named=true; name(g.request,"request"); for k,v in next,g do if type(k)=="string" and type(v)=="function" and k:sub(1,5)~="__rk_" and (first or k=="filtergc") then if not iscclosure(v) then v=newcclosure(v); g[k]=v end; name(v,k) end end; __rk_finish() end);"#;

const HTTPGET_HOOK_NC: &str = r#"pcall(function() __rk_namecall_hook(game) end);"#;
const HTTPGET_HOOK_IX: &str = r#"pcall(function() __rk_index_hook(game) end);"#;

const SPOOF_REGISTER: &str = r#"pcall(function() local p=game:GetService("Players").LocalPlayer; if p and __rk_spoof_register then __rk_spoof_register(p) end end);"#;

fn httpget_hook_mode() -> &'static str {
    static MODE: std::sync::OnceLock<&'static str> = std::sync::OnceLock::new();
    *MODE.get_or_init(|| match std::env::var("RAKIONE_HTTPGET_HOOK").ok().as_deref() {
        Some("index") => "index",
        Some("namecall") => "namecall",
        Some("off") | Some("0") => "off",
        _ => "both",
    })
}

pub fn on_script_received(src: String, reply: Option<UnixStream>) {
    if let Err((e, reply)) = queue_with(src.as_bytes(), "", reply) {
        crate::core::logging::tell(&format!("ERROR exec: {e}"));
        if let Some(reply) = reply {
            crate::core::ipc::ipc::send(&reply, &format!("error\n{e}"));
        }
    }
}

pub fn stop_scripts() {
    if let Ok(mut queue) = PENDING.lock() {
        queue.scripts.clear();
    }
    stop::stop();
    crate::functions::drawing::drawing::with(|s| s.clear());
    crate::core::logging::tell("exec: scripts stopped");
}

const ACTOR_PRELUDE: &str = include_str!("actors.luau");
const SAVEINSTANCE_PRELUDE: &str = include_str!("saveinstance.luau");
const MISC_PRELUDE: &str = include_str!("misc.luau");

pub(crate) fn queue_script(src: &[u8]) -> Result<(), String> {
    queue_with(src, "", None).map_err(|(e, _)| e)
}

pub(crate) fn queue_script_leaving(src: &[u8], job: &str) -> Result<(), String> {
    let waiting = [&b"do local s=os.clock() while time()<3 and os.clock()-s<20 do task.wait() end end; "[..], src].concat();
    queue_with(&waiting, &leaving_gate(job), None).map_err(|(e, _)| e)
}

fn leaving_gate(job: &str) -> String {
    format!(r#" if game:GetDebugId()=="{job}" or not game:IsLoaded() or not game:GetService("Players").LocalPlayer then __rk_notgame() end; "#)
}

pub(crate) fn compile_for_vm(src: &[u8]) -> Result<(Vec<u8>, Vec<u8>), String> {
    let prelude = crate::core::luau::compiler::compile(&format!("local __rk_vm_chosen=true; {}", prelude_source("")))?;
    Ok((prelude, crate::core::luau::compiler::compile_bytes(src)?))
}

fn prelude_source(gate: &str) -> String {
    static MODE_LOGGED: std::sync::Once = std::sync::Once::new();
    let mode = httpget_hook_mode();
    MODE_LOGGED.call_once(|| crate::core::logging::log!(&format!("exec: httpget hook mode = {mode}")));
    let spoof = crate::functions::http::spoof::enabled();
    let mode = if spoof && mode == "off" { "index" } else { mode };
    let hook = match mode {
        "both" => format!("{HTTPGET_HOOK_NC} {HTTPGET_HOOK_IX}"),
        "index" => HTTPGET_HOOK_IX.to_string(),
        "namecall" => HTTPGET_HOOK_NC.to_string(),
        _ => String::new(),
    };
    let hook = if spoof || !hook.is_empty() { format!("{hook}{SPOOF_REGISTER}") } else { hook };
    let cb = if crate::core::logging::dev_var("RAKIONE_RENVPROBE").as_deref() == Some("1") {
        "__rk_renvprobe=true; __rk_pq=true; "
    } else {
        ""
    };
    let finish = if crate::functions::compat::strict() { STRICT_FINISH } else { "" };
    format!("{cb}{SCRIPT_PRELUDE}{gate}{ACTOR_PRELUDE}{SAVEINSTANCE_PRELUDE}{MISC_PRELUDE}{hook}{finish}")
}

fn queue_with(src: &[u8], gate: &str, reply: Option<UnixStream>) -> Result<(), (String, Option<UnixStream>)> {
    let prelude = prelude_source(gate);
    let failed = |e: String| format!("compile failed: {e}");
    let compiled = crate::core::luau::compiler::compile(&prelude)
        .and_then(|prelude| Ok((prelude, crate::core::luau::compiler::compile_bytes(src)?)));
    let (prelude, blob) = match compiled {
        Ok(c) => c,
        Err(e) => return Err((failed(e), reply)),
    };
    crate::core::logging::log!(&format!(
        "exec: compiled script ({} bytes source -> {} bytes bytecode, version byte {})",
        src.len(),
        blob.len(),
        blob[0]
    ));
    let Ok(mut queue) = PENDING.lock() else {
        return Err(("pending queue poisoned, dropping script".into(), reply));
    };
    queue.push(prelude, blob, Instant::now());
    if let Some(script) = queue.scripts.back_mut() {
        script.reply = reply;
    }
    Ok(())
}

pub fn maybe_queue_print_test() {
    use std::sync::atomic::AtomicBool;
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    static DONE: AtomicBool = AtomicBool::new(false);
    static CALLS: AtomicU32 = AtomicU32::new(0);
    const AFTER_CALLS: u32 = 300;
    if !*ENABLED.get_or_init(|| crate::core::logging::dev_var("RAKIONE_PRINT_TEST").as_deref() == Some("1")) {
        return;
    }
    if CALLS.fetch_add(1, Ordering::Relaxed) < AFTER_CALLS || DONE.swap(true, Ordering::Relaxed) {
        return;
    }
    const SRC: &str = "print(\"print test\")\n\
        local ok, err = pcall(function() error(\"error test\") end)\n\
        print(\"error caught:\", ok, err)\n\
        warn(\"warn test\")";
    let compile = crate::core::luau::compiler::compile;
    match compile("").and_then(|prelude| Ok((prelude, compile(SRC)?))) {
        Ok((prelude, blob)) => {
            crate::core::logging::log!("print-test: queued diagnostic script (no DataModel gate)");
            if let Ok(mut queue) = PENDING.lock() {
                queue.push(prelude, blob, Instant::now());
            }
        }
        Err(e) => crate::core::logging::log!(&format!("print-test: compile failed: {e:?}")),
    }
}

pub fn take_pending(vm: impl FnOnce() -> usize) -> Option<Script> {
    let mut queue = PENDING.lock().ok()?;
    if queue.scripts.is_empty() {
        return None;
    }
    queue.take(vm(), Instant::now())
}

pub fn finished(mut script: Script, wrong_vm: bool, report: &str) {
    if let Some(reply) = (!wrong_vm).then(|| script.reply.take()).flatten() {
        let report = if report.is_empty() { "error\nthe script could not be run; see the log" } else { report };
        crate::core::ipc::ipc::send(&reply, report);
    }
    let waited = script.received.elapsed();
    let kept = PENDING.lock().map_or(false, |mut queue| queue.finish(script, wrong_vm, Instant::now()));
    if !wrong_vm {
        crate::core::logging::log!(&format!("exec: done, {} ms after the script was received", waited.as_millis()));
    } else if !kept {
        crate::core::logging::tell(&format!("exec: no game found in {} s; dropping script", waited.as_secs()));
    }
}

#[cfg(test)]
mod tests {
    use super::{Queue, MAX_WAIT, RETRY};
    use std::time::Instant;

    #[test]
    fn scripts_wait_for_the_game_in_order() {
        const APP: usize = 1;
        const GAME: usize = 2;
        let t = Instant::now();
        let mut q = Queue { scripts: Default::default(), running: false, wrong_vms: Vec::new() };
        q.push(vec![], vec![1], t);
        q.push(vec![], vec![2], t);
        let first = q.take(APP, t).unwrap();
        assert!(q.take(GAME, t).is_none(), "one at a time");
        assert!(q.finish(first, true, t));
        assert!(q.take(APP, t).is_none());
        let first = q.take(GAME, t).unwrap();
        assert_eq!(first.blob, [1]);
        assert!(!q.claim(GAME, t), "no status probe beside a script");
        assert!(q.finish(first, false, t));
        let second = q.take(APP, t + RETRY).unwrap();
        assert_eq!(second.blob, [2]);
        assert!(!q.finish(second, true, t + MAX_WAIT), "dropped");
        assert!(q.take(GAME, t + MAX_WAIT).is_none());
    }
}

#[cfg(test)]
mod gate_tests {
    #[test]
    fn leaving_prelude_compiles() {
        let prelude = format!("{}{}{}", super::SCRIPT_PRELUDE, super::leaving_gate("a-b"), super::ACTOR_PRELUDE);
        assert!(crate::core::luau::compiler::compile(&prelude).is_ok());
    }
}
