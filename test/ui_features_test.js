/* 新功能 UI 行为回归（Node，无浏览器）：页签零调用、本地扫描/选择/确认安装、仓库搜索/解析安装、设置。 */
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const HTML = fs.readFileSync(path.join(__dirname, '..', 'webroot', 'index.html'), 'utf8');
const CODE = HTML.match(/<script>([\s\S]*?)<\/script>/)[1];

function makeEl(id) {
  const ls = {};
  const el = {
    id, textContent: '', innerHTML: '', value: '', checked: false, disabled: false, hidden: false,
    className: '', attrs: {}, _h: '', style: {},
    classList: { add() {}, remove() {}, contains() { return false; } },
    addEventListener(t, f) { (ls[t] = ls[t] || []).push(f); },
    dispatch(t, e) { (ls[t] || []).forEach(function (f) { f(e || {}); }); },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k] == null ? null : this.attrs[k]; },
    querySelectorAll() { return []; },
    click() { this.dispatch('click', { target: this }); }
  };
  return el;
}
const ids = ['list','listInfo','num','heroTitle','heroSub','dot','check','update','mode','save','logbox','log','toast','optSeg','optDesc','modal','mBody','mLater','mUpdate','doneBar','mTitle',
 'tabUpdate','tabInstall','tabSettings','panelUpdate','panelInstall','panelSettings','instLocalTab','instRepoTab','instLocal','instRepo',
 'scanBtn','cancelScan','scanAll','scanDeep','scanProgress','zipSearch','zipSelectAll','zipList','instBar','instInfo','installSel','zipDone',
 'repoSearch','repoSearchBtn','repoMeta','repoRefresh','repoList','repoDone','mirrorTest','mirrorTestInfo','mirrorResults','customMirror',
 'mirrorConf','mirrorSaveConf','mirrorResetConf','mirrorMsg','bootSwitch'];
const els = {};
ids.forEach(function (id) { els[id] = makeEl(id); });
els.modal.hidden = true; els.logbox.hidden = true; els.doneBar.hidden = true; els.zipDone.hidden = true; els.repoDone.hidden = true;
els.instBar.hidden = true; els.instLocal.hidden = false; els.instRepo.hidden = true; els.instLocalTab.attrs['aria-selected'] = 'true';
els.optSeg.querySelectorAll = function (s) { return []; };

const nowSec = Math.floor(Date.now() / 1000);
const STATUS = ['MODE=auto', 'OPT=0', 'BOOTCHECK=1', 'phase=done', 'done=1', 'total=1', 'upd=1', 'err=0', 'inst=0', 'fail=0', 'stg=0', 'ts=' + nowSec,
  'MIRRORS', 'direct\t{URL}\t3', 'gh-proxy\thttps://gh-proxy.com/{URL}\t3',
  'MODS', 'm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate',
  'CHANGELOG', 'm1\t修复若干问题 & <b>加粗</b>'].join('\n') + '\n';
const calls = [];
let phase = 'init', token = '', pollCount = 0, repoResolved = false;
function run() {
  const window = {};
  window.ksu = { exec: function (cmd, _o, cbName) {
    calls.push(cmd);
    function reply(no, out, err) {
      setTimeout(function () { if (typeof window[cbName] === 'function') window[cbName](no, out || '', err || ''); }, 0);
    }
    if (cmd.indexOf("' status") >= 0) return reply(0, STATUS);
    if (cmd.indexOf('spawn scan-zips') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'scan'; pollCount = 0; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn install-zips') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'inst'; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn repo-install') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'repoinst'; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf("' poll") >= 0) {
      pollCount++;
      if (phase === 'scan') {
        if (pollCount === 1) return reply(0, 'ZIPSTATE\nphase=scanning\ntier=t1\nscanned=3\nfound=1\nskipped=2\nJOB running\n');
        return reply(0, 'ZIPS\n1\t/data/media/0/Download/My Mod.zip\tmod_a\tModule A\t1.2\t12\t2048\t100\t\t\nZIPSTATE\nphase=done\ntier=t1\nscanned=5\nfound=1\nskipped=4\nJOB done 0\nOUT\n');
      }
      if (phase === 'inst') return reply(0, 'INSTSTATE\nphase=done\ndone=1\ntotal=1\nok=1\nfail=0\nJOB done 0\nOUT\nZIPINSTALL\t1\tmod_a\tOK\nZIPDONE\t1\t0\n');
      if (phase === 'repoinst') return reply(0, 'JOB done 0\nOUT\nLOG\tdone\nZIPINSTALL\t0\tdemo_mod\tOK\nZIPDONE\t1\t0\n');
      return reply(0, 'JOB none\n');
    }
    if (cmd.indexOf("' repo list") >= 0) return reply(0, 'demo_mod\t演示模块\tv2.0\tA,B\t42\t2026-12-18T00:00:00Z\t0\t一行简介\t1.0\t5\n');
    if (cmd.indexOf("' repo resolve") >= 0) return reply(0, 'https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip\n');
    if (cmd.indexOf("' zips-cancel") >= 0) return reply(0, '');
    return reply(0, '');
  } };
  const document = { querySelector: function (s) { return s.charAt(0) === '#' ? (els[s.slice(1)] || null) : null; } };
  const ctx = { window, document, setTimeout, clearTimeout, Date, Math, Number, String, JSON, console,
    location: { hash: '' }, history: { replaceState: function () {} }, btoa: global.btoa, unescape: global.unescape, encodeURIComponent: global.encodeURIComponent };
  vm.runInNewContext(CODE, ctx);
  return window;
}
function assert(c, m) { if (!c) throw new Error(m); }
const wait = ms => new Promise(r => setTimeout(r, ms));

(async function () {
  const window = run();
  await wait(80);
  assert(calls.length === 1 && calls[0].indexOf("' status") >= 0, '首开只应调用一次 status：' + calls.join('|'));
  assert(els.mode.innerHTML.indexOf('gh-proxy') >= 0, '镜像下拉应动态包含镜像');
  assert(els.bootSwitch.getAttribute('aria-checked') === 'true', 'BOOTCHECK=1 应同步开关');
  assert(els.chgMap === undefined, 'noop');
  // 切页零 exec
  els.tabSettings.click();
  els.tabUpdate.click();
  await wait(30);
  assert(calls.length === 1, '切页不应有根调用：' + calls.length);
  // 进入安装页自动扫描
  els.tabInstall.click();
  await wait(350);
  assert(calls.some(c => c.indexOf('spawn scan-zips t1 ') >= 0), '应发起 t1 扫描：' + calls.join('|'));
  assert(els.zipList.innerHTML.indexOf('Module A') >= 0, '应渲染扫描结果');
  assert(els.zipList.innerHTML.indexOf('Mod1') < 0 && els.zipDone.hidden === true, '安装完成横幅初始隐藏');
  // 本地筛选零 exec
  const n0 = calls.length;
  els.zipSearch.value = '不存在XYZ';
  els.zipSearch.dispatch('input', {});
  await wait(140);
  assert(calls.length === n0, '筛选不应有根调用');
  assert(els.zipList.innerHTML.indexOf('没有匹配的模块包') >= 0, '无匹配应有空态');
  els.zipSearch.value = '';
  els.zipSearch.dispatch('input', {});
  await wait(140);
  // 勾选
  els.zipList.dispatch('change', { target: { className: 'zsel', checked: true, getAttribute: () => '1' } });
  assert(els.installSel.disabled === false && els.installSel.textContent.indexOf('(1)') >= 0, '勾选应启用安装按钮');
  // 确认弹窗 → 安装
  els.installSel.click();
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('mod_a') >= 0, '确认框应列模块');
  els.modalAction = null;
  els.mUpdate.click();
  await wait(150);
  assert(calls.some(c => c.indexOf('spawn install-zips 1 ') >= 0), '确认后应批量安装：' + calls.join('|'));
  assert(els.zipDone.hidden === false && els.zipDone.textContent.indexOf('已安装 1') >= 0, '安装结果横幅');
  // 仓库搜索
  const n1 = calls.length;
  els.instRepoTab.click();
  await wait(150);
  assert(calls.slice(n1).some(c => c.indexOf("' repo list") >= 0), '首次进仓库应拉列表');
  assert(els.repoList.innerHTML.indexOf('演示模块') >= 0, '仓库列表渲染');
  const n2 = calls.length;
  els.repoSearch.value = 'xyz无'; els.repoSearch.dispatch('input', {});
  await wait(140);
  assert(calls.length === n2 && els.repoList.innerHTML.indexOf('没有匹配的模块') >= 0, '仓库筛选零调用且空态');
  els.repoSearch.value = '演示'; els.repoSearch.dispatch('input', {});
  await wait(140);
  // 点击安装 → resolve → 确认 → repo-install
  els.repoList.dispatch('click', { target: { getAttribute: () => 'demo_mod', parentNode: els.repoList } });
  await wait(80);
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('github.com') >= 0, '仓库确认框应含 zip URL');
  els.mUpdate.click();
  await wait(120);
  assert(calls.some(c => c.indexOf('spawn repo-install demo_mod ') >= 0), '确认后应启动 repo-install');
  // 设置页：镜像测速调用一次且不阻塞
  await wait(50);
  els.tabSettings.click();
  const n3 = calls.length;
  await wait(300);
  assert(calls.length === n3, '设置页打开零调用');
  // 开机开关
  els.bootSwitch.click();
  await wait(40);
  assert(calls.some(c => c.indexOf("' bootcheck set 0") >= 0), '开关应写 bootcheck');
  console.log('PASS ui features test');
})().catch(e => { console.error(e); process.exit(1); });
