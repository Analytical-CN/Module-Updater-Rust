
(function(){
'use strict';
var BASE='/data/adb/modules/adaptive_module_hub/scripts/';
var STATE='/data/local/tmp/module-updater.state';

var $=function(s){ return document.querySelector(s); };
var listEl=$('#list'), infoEl=$('#listInfo'), numEl=$('#num'), titleEl=$('#heroTitle'),
    subEl=$('#heroSub'), dotEl=$('#dot'), checkBtn=$('#check'), updateBtn=$('#update'),
    modeSel=$('#mode'), saveBtn=$('#save'), logBox=$('#logbox'), logEl=$('#log'), toastEl=$('#toast');

var busy=false, pollGen=0, pollTimer=0, seq=0;
var lastMods=[];
var view={phase:'', done:0, total:0, upd:0, err:0, inst:0, fail:0, stg:0, ts:0};

var ESC={'&':'&amp;','<':'&lt;','>':'&gt;','"':'&quot;',"'":'&#39;'};
function esc(s){ return String(s==null?'':s).replace(/[&<>"']/g, function(c){ return ESC[c]; }); }
function n(v){ return Number(v)||0; }
function now(){ return Math.floor(Date.now()/1000); }

/* KernelSU 的 ksu.exec 在不同版本有 callback / Promise 两种形态，都兼容 */
function exec(cmd, cb, ms){
  var done=false;
  var t=setTimeout(function(){ finish(-2,'','命令超时'); }, ms||180000);
  function finish(no,out,err){
    if(done) return; done=true; clearTimeout(t);
    cb({errno:Number(no)||0, stdout:out||'', stderr:err||''});
  }
  try{
    if(!window.ksu || typeof window.ksu.exec!=='function'){
      finish(-1,'','当前管理器没有 ksu.exec 桥接'); return;
    }
    var name='__mu_cb_'+(++seq);
    window[name]=function(a,b,c){
      if(a && typeof a==='object') finish(a.errno!=null?a.errno:0, a.stdout||'', a.stderr||'');
      else if(typeof b==='string') finish(a, b, typeof c==='string'?c:'');
      else if(b && typeof b==='object') finish(a, b.stdout||'', b.stderr||'');
      else finish(a,'','');
      try{ delete window[name]; }catch(e){}
    };
    var ret=window.ksu.exec(cmd,'{}',name);
    if(ret && typeof ret.then==='function'){
      ret.then(function(r){ finish(r&&r.errno!=null?r.errno:0, (r&&r.stdout)||'', (r&&r.stderr)||''); })
         .catch(function(e){ finish(-1,'',String(e)); });
    }
  }catch(e){ finish(-1,'',String(e)); }
}

function parseKV(text){
  var o={}, lines=String(text||'').split('\n');
  for(var i=0;i<lines.length;i++){
    var s=lines[i].replace(/\r$/,'');
    if(!s) continue;
    var j=s.indexOf('=');
    if(j>0) o[s.slice(0,j)]=s.slice(j+1);
  }
  return o;
}

function toast(msg, err){
  toastEl.textContent=msg;
  toastEl.className='show'+(err?' err':'');
  clearTimeout(toastEl._t);
  toastEl._t=setTimeout(function(){ toastEl.className=''; }, 2600);
}

function setLogs(lines){
  if(!lines || !lines.length){ logBox.hidden=true; logEl.textContent=''; return; }
  logEl.textContent=lines.join('\n');
  logBox.hidden=false;
}

function ago(ts){
  ts=n(ts);
  if(!ts) return '';
  var d=Math.max(0, now()-ts);
  if(d<15) return '刚刚检测';
  if(d<60) return d+' 秒前检测';
  if(d<3600) return Math.floor(d/60)+' 分钟前检测';
  if(d<86400) return Math.floor(d/3600)+' 小时前检测';
  return Math.floor(d/86400)+' 天前检测';
}
function fresh(ts){ return n(ts)>0 && (now()-n(ts))<180; }

function tabMod(f){
  return {id:f[0]||'', name:f[1]||f[0]||'', lver:f[2]||'', lcode:f[3]||'',
          rver:f[4]||'', rcode:f[5]||'', mirror:f[6]||'', st:f[7]||''};
}

function paint(){
  var total=view.total||0, upd=view.upd||0, err=view.err||0, done=view.done||0, inst=view.inst||0, stg=view.stg||0;
  var num, title, sub, dot, allowUpd=false, phase=view.phase;
  if(phase==='checking' || phase==='scanning'){
    num=upd;
    title='个模块至少待更新';
    sub='正在检查……已完成 '+done+' / '+(total||'?')+' 个模块';
    dot='dot warn';
  } else if(phase==='updating'){
    num=upd;
    title='个模块待更新';
    sub='正在更新……已安装 '+inst+' / '+upd;
    dot='dot warn';
  } else {
    num=upd;
    title='个模块待更新';
    var latest=Math.max(0, total-upd-err-stg);
    var stgTxt=stg>0 ? (' · '+stg+' 个待重启生效') : '';
    if(!view.ts){
      sub='还没有检测记录，点「检查更新」开始';
      dot='dot';
    } else if(total===0){
      sub='没有模块声明更新清单（updateJson），无需更新';
      dot='dot ok';
    } else if(upd>0){
      sub='已检测 '+total+' 个 · '+latest+' 个已最新'+stgTxt+(err>0?' · '+err+' 个无法确认':'');
      dot='dot warn';
      allowUpd=true;
    } else if(err>0){
      sub=latest+' 个已最新'+stgTxt+' · '+err+' 个无法确认（镜像或清单异常）';
      dot='dot err';
    } else {
      sub=stg>0 ? (stg+' 个已暂存待重启 · 其余 '+latest+' 个已最新') : ('全部 '+total+' 个已是最新');
      dot='dot ok';
    }
    if(view.ts) sub+=' · '+ago(view.ts);
  }
  numEl.textContent=String(num);
  numEl.className='num'+(num>0?' hot':'');
  titleEl.textContent=title;
  subEl.textContent=sub;
  dotEl.className=dot;

  checkBtn.disabled=busy;
  checkBtn.textContent=phase==='updating' ? '更新中…' : ((phase==='checking'||phase==='scanning') ? '检测中…' : '检查更新');
  var canUpd=allowUpd && !busy && upd>0;
  updateBtn.disabled=!canUpd;
  updateBtn.textContent=canUpd ? ('更新全部 ('+upd+')') : '更新全部';
  updateBtn.className='btn '+(canUpd?'primary':'ghost');
  checkBtn.className='btn '+(canUpd?'ghost':'primary');
}

var ORDER={update:0, staged:1, no_mirror:2, fetch_fail:2, no_zip:2, latest:3};
var BADGE={
  update:['可更新','s-update'],
  latest:['已是最新','s-latest'],
  staged:['已暂存 · 重启生效','s-staged'],
  no_mirror:['无法确认','s-err'],
  fetch_fail:['无法确认','s-err'],
  no_zip:['清单异常','s-err']
};
function why(st){
  if(st==='no_mirror') return '所有镜像均不可达，未能读取更新清单';
  if(st==='fetch_fail') return '镜像可达，但更新清单读取失败';
  if(st==='no_zip') return '更新清单里没有下载地址（zipUrl）';
  if(st.indexOf('http_')===0) return '更新清单地址返回 HTTP '+st.slice(5)+'（地址可能已失效）';
  return '';
}

function renderMods(mods){
  if(!mods || !mods.length){
    infoEl.textContent='';
    if(view.ts && view.total===0){
      listEl.innerHTML='<div class="empty">没有模块声明更新清单（updateJson），因此不需要更新。</div>';
    } else {
      listEl.innerHTML='<div class="empty">'+(view.ts?'没有可显示的模块明细，点「检查更新」重新获取。':'点「检查更新」查看每个模块的状态。')+'</div>';
    }
    return;
  }
  var sorted=mods.slice().sort(function(a,b){
    var oa=ORDER[a.st]!=null?ORDER[a.st]:9, ob=ORDER[b.st]!=null?ORDER[b.st]:9;
    return oa-ob;
  });
  var cnt={update:0, latest:0, staged:0, err:0};
  var html='';
  for(var i=0;i<sorted.length;i++){
    var m=sorted[i];
    var bi=BADGE[m.st]||(m.st.indexOf('http_')===0?['清单失效','s-err']:['无法确认','s-err']);
    if(m.st in cnt) cnt[m.st]++; else cnt.err++;
    var ver, local='本地 '+esc(m.lver||'—')+' <span class="code">('+esc(m.lcode||'—')+')</span>';
    if(m.st==='update'){
      ver=local+' <span class="arr">→</span> 远端 '+esc(m.rver||'—')+' <span class="code">('+esc(m.rcode||'—')+')</span>';
    } else if(m.st==='staged'){
      ver='已暂存 '+esc(m.rver||m.lver||'—')+'，重启后生效';
    } else if(m.st==='latest'){
      ver='版本 '+local;
    } else {
      ver='<span class="why">'+esc(why(m.st))+'</span>';
    }
    var pill=(m.mirror && m.mirror!=='-' && m.st!=='latest' && m.st!=='no_mirror')
      ? '<span class="pill">'+esc(m.mirror)+'</span>' : '';
    html+='<article class="item'+(m.st==='latest'?' quiet':'')+'">'+
      '<div class="item-top"><div class="item-main"><div class="name">'+esc(m.name||m.id)+'</div>'+
      '<div class="id">'+esc(m.id)+'</div></div>'+
      '<span class="badge '+bi[1]+'">'+bi[0]+'</span></div>'+
      '<div class="meta">'+ver+pill+'</div></article>';
  }
  listEl.innerHTML=html;
  var parts=['可更新 '+cnt.update];
  if(cnt.staged) parts.push('待重启 '+cnt.staged);
  parts.push('已最新 '+cnt.latest);
  if(cnt.err) parts.push('无法确认 '+cnt.err);
  infoEl.textContent=parts.join(' · ');
}

/* events: [id, ok, actionText] */
function renderEvents(events, tail){
  var nameOf={}, i;
  for(i=0;i<lastMods.length;i++) nameOf[lastMods[i].id]=lastMods[i].name;
  var h='';
  for(i=0;i<events.length;i++){
    var e=events[i], nm=nameOf[e[0]]||e[0];
    h+='<div class="ev'+(e[1]?'':' ev-err')+'"><span class="ev-dot"></span>'+esc(e[2]+' · '+nm)+'</div>';
  }
  if(tail) h+='<div class="empty">'+esc(tail)+'</div>';
  listEl.innerHTML=h;
}

function stopPoll(){ pollGen++; clearTimeout(pollTimer); pollTimer=0; }

function applyState(st){
  if(st.phase) view.phase=st.phase;
  if(st.done!=null) view.done=n(st.done);
  if(st.total!=null) view.total=n(st.total);
  if(st.upd!=null) view.upd=n(st.upd);
  if(st.err!=null) view.err=n(st.err);
  if(st.inst!=null) view.inst=n(st.inst);
  if(st.fail!=null) view.fail=n(st.fail);
  if(st.stg!=null) view.stg=n(st.stg);
  if(st.ts!=null) view.ts=n(st.ts);
}

/* 本地任务运行中的进度轮询：只认活动阶段，检测耗时通常在 1~3 秒 */
function startPoll(){
  stopPoll();
  var gen=++pollGen;
  (function tick(){
    if(gen!==pollGen) return;
    exec("cat '"+STATE+"' 2>/dev/null", function(r){
      if(gen!==pollGen) return;
      var st=parseKV(r.stdout||'');
      if(st.phase==='checking'||st.phase==='scanning'||st.phase==='updating'){
        applyState(st);
        paint();
      }
      pollTimer=setTimeout(tick, 350);
    }, 5000);
  })();
}

/* 页面打开时发现别的入口（Action）正在跑检查/更新：跟随进度直到结束 */
function attachExternal(){
  stopPoll();
  var gen=++pollGen, started=Date.now();
  (function tick(){
    if(gen!==pollGen) return;
    exec("cat '"+STATE+"' 2>/dev/null", function(r){
      if(gen!==pollGen) return;
      var st=parseKV(r.stdout||'');
      if(st.phase==='checking'||st.phase==='scanning'||st.phase==='updating'){
        applyState(st);
        paint();
        if(Date.now()-started<300000){ pollTimer=setTimeout(tick, 400); return; }
      }
      busy=false;
      loadStatus();
    }, 5000);
  })();
}

/* 一次 root 命令读取全部初始状态；打开页面不自动检测 */
function loadStatus(){
  exec('sh '+BASE+'status.sh', function(r){
    if(r.errno!==0){
      busy=false; paint();
      setLogs([r.stderr||('读取状态失败（返回 '+r.errno+'）')]);
      toast('读取状态失败', true);
      return;
    }
    var lines=(r.stdout||'').split('\n'), kvs={}, mods=[], inMods=false;
    for(var i=0;i<lines.length;i++){
      var line=lines[i].replace(/\r$/,'');
      if(!line) continue;
      if(line==='MODS'){ inMods=true; continue; }
      if(inMods){
        var f=line.split('\t');
        if(f.length>=8) mods.push(tabMod(f));
      } else {
        var j=line.indexOf('=');
        if(j>0) kvs[line.slice(0,j)]=line.slice(j+1);
      }
    }
    if(kvs.MODE && /^(auto|direct|gh-proxy|ghfast|moeyy|gitmirror)$/.test(kvs.MODE)) modeSel.value=kvs.MODE;
    view.phase=kvs.phase||'done';
    view.done=n(kvs.done); view.total=n(kvs.total); view.upd=n(kvs.upd);
    view.err=n(kvs.err); view.inst=n(kvs.inst); view.fail=n(kvs.fail); view.stg=n(kvs.stg); view.ts=n(kvs.ts);
    lastMods=mods;
    busy=false;
    paint();
    renderMods(mods);
    if((view.phase==='checking'||view.phase==='scanning'||view.phase==='updating') && fresh(view.ts)){
      busy=true; paint();
      attachExternal();
    }
  }, 12000);
}

function runCheck(){
  if(busy) return;
  busy=true;
  view.phase='checking'; view.done=0; view.total=0; view.upd=0; view.err=0;
  view.inst=0; view.fail=0; view.ts=0;
  paint();
  listEl.innerHTML='<div class="empty"><span class="spin"></span>正在并发探测镜像并读取更新清单…</div>';
  setLogs(null);
  startPoll();
  exec('sh '+BASE+'check.sh', function(r){
    stopPoll();
    busy=false;
    var logs=[], mods=[], meta=null;
    var lines=(r.stdout||'').split('\n');
    for(var i=0;i<lines.length;i++){
      var line=lines[i].replace(/\r$/,''); if(!line) continue;
      var f=line.split('\t');
      if(f[0]==='MOD' && f.length>=9) mods.push(tabMod(f.slice(1)));
      else if(f[0]==='BEGIN') meta={done:n(f[1]), upd:n(f[2]), err:n(f[3]), stg:n(f[4]), total:n(f[5])};
      else if(f[0]==='LOG'||f[0]==='ERROR') logs.push(f.slice(1).join('\t'));
    }
    if(r.stderr) logs.push('[stderr] '+r.stderr.replace(/\s+$/,''));
    if(r.errno!==0) logs.push('[exit '+r.errno+']');
    setLogs(logs);
    if(meta){
      view.phase='done'; view.done=meta.done; view.total=meta.total;
      view.upd=meta.upd; view.err=meta.err; view.stg=meta.stg; view.inst=0; view.fail=0; view.ts=now();
      lastMods=mods;
      paint(); renderMods(mods);
      if(r.errno===0){
        toast(meta.upd>0 ? ('发现 '+meta.upd+' 个可更新模块')
          : (meta.err>0 ? '检测完成，部分模块无法确认' : '全部模块已是最新'), meta.upd===0 && meta.err>0);
      }
    } else {
      exec("cat '"+STATE+"' 2>/dev/null", function(sr){
        applyState(parseKV(sr.stdout||''));
        paint(); renderMods(lastMods);
        toast('检查失败，展开执行记录查看原因', true);
      }, 5000);
    }
  }, 200000);
}

function runUpdate(){
  if(busy || view.upd<1) return;
  busy=true;
  view.phase='checking'; view.done=0; view.inst=0; view.fail=0;
  paint();
  listEl.innerHTML='<div class="empty"><span class="spin"></span>正在重新扫描、并发下载并逐个安装…</div>';
  setLogs(null);
  startPoll();
  var scanMods=[], events=[], logs=[], doneInfo=null, scan=null, remain=null, stgTotal=null;
  exec('sh '+BASE+'update.sh', function(r){
    stopPoll();
    busy=false;
    var lines=(r.stdout||'').split('\n');
    for(var i=0;i<lines.length;i++){
      var line=lines[i].replace(/\r$/,''); if(!line) continue;
      var f=line.split('\t');
      if(f[0]==='MOD' && f.length>=9) scanMods.push(tabMod(f.slice(1)));
      else if(f[0]==='SCAN') scan={total:n(f[1]), upd:n(f[2]), err:n(f[3]), stg:n(f[4])};
      else if(f[0]==='DL') events.push([f[1], f[2]==='OK', f[2]==='OK'?'下载完成':'下载失败']);
      else if(f[0]==='INSTALL' && f[2]!=='START') events.push([f[1], f[2]==='OK', f[2]==='OK'?'安装成功':'安装失败']);
      else if(f[0]==='DONE') doneInfo=f;
      else if(f[0]==='BADGE') remain=n(f[1]);
      else if(f[0]==='STG') stgTotal=n(f[1]);
      else if(f[0]==='LOG'||f[0]==='ERROR') logs.push(f.slice(1).join('\t'));
    }
    if(r.stderr) logs.push('[stderr] '+r.stderr.replace(/\s+$/,''));
    if(r.errno!==0) logs.push('[exit '+r.errno+']');
    setLogs(logs);
    if(scanMods.length) lastMods=scanMods;

    if(r.errno!==0 || !doneInfo){
      exec("cat '"+STATE+"' 2>/dev/null", function(sr){
        applyState(parseKV(sr.stdout||''));
        paint();
        if(events.length) renderEvents(events, '本次更新未完整结束，点「检查更新」查看当前状态。');
        else renderMods(lastMods);
        toast(logs.length ? logs[0] : '更新未执行', true);
      }, 5000);
      return;
    }
    if(scan && scan.upd===0){
      view.phase='done'; view.done=scan.total; view.total=scan.total;
      view.upd=0; view.err=scan.err; view.stg=scan.stg; view.inst=0; view.fail=0; view.ts=now();
      paint(); renderMods(scanMods);
      toast('没有需要更新的模块');
      return;
    }
    var installed=n(doneInfo[3]), failed=n(doneInfo[4]);
    view.phase='done';
    if(scan){ view.done=scan.total; view.total=scan.total; view.err=scan.err; view.stg=scan.stg; }
    if(stgTotal!=null) view.stg=stgTotal;
    view.inst=installed; view.fail=failed;
    if(remain!=null) view.upd=remain;
    view.ts=now();
    paint();
    renderEvents(events, '更新结束，点「检查更新」可刷新各模块状态。');
    var msg='已更新 '+installed+' 个模块'+(failed>0 ? ('，'+failed+' 个失败') : '');
    if((remain||0)>0) msg+='，仍有 '+remain+' 个待更新';
    toast(msg, failed>0);
  }, 300000);
}

checkBtn.addEventListener('click', runCheck);
updateBtn.addEventListener('click', runUpdate);
saveBtn.addEventListener('click', function(){
  var v=modeSel.value;
  if(!/^(auto|direct|gh-proxy|ghfast|moeyy|gitmirror)$/.test(v)) return;
  saveBtn.disabled=true;
  exec("sh '"+BASE+"mirrors.sh' set '"+v+"'", function(r){
    saveBtn.disabled=false;
    toast(r.errno===0 ? ('镜像已保存：'+v) : ('保存失败：'+(r.stderr||r.errno)), r.errno!==0);
  }, 10000);
});

loadStatus();
})();
