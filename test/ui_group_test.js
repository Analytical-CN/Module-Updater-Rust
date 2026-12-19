/* 同名模块分组折叠 UI 回归（Node，无浏览器）：
 * 收起显示最新版本、展开/收起、收起时勾选分组需确认全选、展开时直接全选。 */
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const HTML = fs.readFileSync(path.join(__dirname, '..', 'webroot', 'index.html'), 'utf8');
const CODE = HTML.match(/<script>([\s\S]*?)<\/script>/)[1];

function makeEl(id) {
  const ls = {};
  return {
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
}
const ids = ['list','listInfo','num','heroTitle','heroSub','dot','check','update','mode','save','logbox','log','toast','optSeg','optDesc','modal','mBody','mLater','mUpdate','doneBar','mTitle',
 'tabUpdate','tabInstall','tabSettings','panelUpdate','panelInstall','panelSettings','instLocalTab','instRepoTab','instLocal','instRepo',
 'scanBtn','cancelScan','scanMode','scanModeDefault','scanModeQuick','scanModeFull','scanProgress','zipSearch','zipSelectAll','zipList','instBar','instInfo','installSel','moveSel','deleteSel','zipDone',
 'repoSearch','repoSearchBtn','repoMeta','repoRefresh','repoList','repoDone','mirrorTest','mirrorTestInfo','mirrorResults','customMirror',
 'mirrorConf','mirrorSaveConf','mirrorResetConf','mirrorMsg','bootSwitch'];
const els = {};
ids.forEach(function (id) { els[id] = makeEl(id); });
els.modal.hidden = true; els.logbox.hidden = true; els.doneBar.hidden = true; els.zipDone.hidden = true; els.repoDone.hidden = true;
els.instBar.hidden = true; els.instRepo.hidden = false; els.instLocal.hidden = true; els.instRepoTab.attrs['aria-selected'] = 'true'; els.instLocalTab.attrs['aria-selected'] = 'false';
els.optSeg.querySelectorAll = function () { return []; };

const STATUS = 'MODE=auto\nOPT=0\nBOOTCHECK=0\nphase=done\ndone=1\ntotal=1\nupd=0\nerr=0\ninst=0\nfail=0\nstg=0\nts=' + Math.floor(Date.now() / 1000) + '\nMIRRORS\ndirect\t{URL}\t3\nMODS\n';
const calls = [];
let phase = 'init', pollCount = 0;
const window = {};
window.ksu = { exec: function (cmd, _o, cbName) {
  calls.push(cmd);
  function reply(no, out, err) {
    setTimeout(function () { if (typeof window[cbName] === 'function') window[cbName](no, out || '', err || ''); }, 0);
  }
  if (cmd.indexOf("' status") >= 0) return reply(0, STATUS);
  if (cmd.indexOf("' repo list") >= 0) return reply(0, '');
  if (cmd.indexOf('spawn scan-zips') >= 0) { phase = 'scan'; pollCount = 0; return reply(0, 'SPAWNED\n'); }
  if (cmd.indexOf("' poll") >= 0) {
    pollCount++;
    if (phase === 'scan' && pollCount === 1) return reply(0, 'ZIPSTATE\nphase=scanning\ntier=t1\nscanned=1\nfound=0\nskipped=1\nJOB running\n');
    if (phase === 'scan') return reply(0, 'ZIPS\n' +
      '1\t/data/media/0/Download/ModA-v1.zip\tmod_a\tMod A\t1.0\t1\t1000\t100\t\t\n' +
      '2\t/data/media/0/Download/ModA-v2.zip\tmod_a\tMod A\t2.0\t2\t2000\t200\t\t\n' +
      '3\t/data/media/0/Download/ModB.zip\tmod_b\tMod B\t1.0\t1\t500\t50\t\t\n' +
      'ZIPSTATE\nphase=done\ntier=t1\nscanned=3\nfound=3\nskipped=0\nJOB done 0\nOUT\n');
    return reply(0, 'JOB none\n');
  }
  return reply(0, '');
} };
const document = { querySelector: function (s) { return s.charAt(0) === '#' ? (els[s.slice(1)] || null) : null; } };
const ctx = { window, document, setTimeout, clearTimeout, Date, Math, Number, String, JSON, console,
  location: { hash: '' }, history: { replaceState: function () {} }, btoa: global.btoa, unescape: global.unescape, encodeURIComponent: global.encodeURIComponent };
vm.runInNewContext(CODE, ctx);
function assert(c, m) { if (!c) throw new Error(m); }
const wait = ms => new Promise(r => setTimeout(r, ms));

(async function () {
  await wait(60);
  els.tabInstall.click();
  await wait(40);
  els.instLocalTab.click();
  await wait(360);
  let html = els.zipList.innerHTML;
  assert(html.indexOf('Mod A') >= 0 && html.indexOf('共 2 个包') >= 0, '同名组应显示分组头：' + html.slice(0, 200));
  assert(html.indexOf('最新 2.0 (2)') >= 0, '收起时应显示最新版本信息');
  assert(html.indexOf('grp-arrow') < 0 && html.indexOf('▾') < 0 && html.indexOf('▴') < 0, '不应再显示蓝色展开标志');
  assert(html.indexOf('zip-group stacked') >= 0, '同名多包收起时应有叠卡错位样式：' + html.slice(0, 200));
  assert(/\.zip-group\.stacked\{[^}]*margin-top:16px;margin-bottom:28px/.test(HTML), '叠卡组上下外间距应等距且大于单卡间距（10px）');
  assert(/\.zip-item\{[^}]*\}/.test(HTML) && !/\.zip-item\{[^}]*border-left/.test(HTML), '单卡不应再有左侧透明/虚线边框');
  assert(html.indexOf('data-gid="mod_a"') >= 0, '分组容器保留 data-gid');
  assert(html.indexOf('ModA-v2.zip') >= 0 && html.indexOf('ModA-v1.zip') < 0, '收起时只展示最新包，不展开旧版本');
  assert(html.indexOf('ModB.zip') >= 0, '单包模块正常显示');

  // 收起时勾选分组复选框 → 弹确认框，不立即全选
  const groupCb = { className: 'zsel zgsel', checked: true, getAttribute: k => k === 'data-gid' ? 'mod_a' : null };
  els.zipList.dispatch('change', { target: groupCb });
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('全选该组 2 个') >= 0, '收起分组勾选必须弹确认框');
  assert(els.installSel.disabled === true, '确认前不得选中任何项目');
  els.mUpdate.click();
  await wait(20);
  assert(els.modal.hidden === true && els.installSel.disabled === false && els.installSel.textContent.indexOf('(2)') >= 0, '确认后应全选组内 2 项');
  assert(/zgsel[^>]*checked/.test(els.zipList.innerHTML), '确认后分组复选框应为选中');

  // 点击分组头展开 → 显示所有版本，分组头变“收起”
  const toggle = { getAttribute: k => k === 'data-grp-toggle' ? 'mod_a' : null, parentNode: els.zipList };
  els.zipList.dispatch('click', { target: toggle });
  html = els.zipList.innerHTML;
  assert(html.indexOf('ModA-v1.zip') >= 0 && html.indexOf('ModA-v2.zip') >= 0, '展开后应显示组内全部包');
  assert(els.zipList.innerHTML.indexOf('zip-child') >= 0, '展开项应使用子项样式');
  assert(els.zipList.innerHTML.indexOf('zip-group stacked') < 0, '展开后不应再显示叠卡收起态');

  // 展开状态下取消分组勾选 → 直接取消全部，无需确认框
  els.zipList.dispatch('change', { target: { className: 'zsel zgsel', checked: false, getAttribute: k => k === 'data-gid' ? 'mod_a' : null } });
  assert(els.modal.hidden === true && els.installSel.disabled === true, '展开时取消勾选不应弹框且应清空所选');

  // 展开状态下勾选分组合法直接全选（不弹框）
  els.zipList.dispatch('change', { target: { className: 'zsel zgsel', checked: true, getAttribute: k => k === 'data-gid' ? 'mod_a' : null } });
  assert(els.modal.hidden === true && els.installSel.textContent.indexOf('(2)') >= 0, '展开时勾选分组应直接全选');

  // 收起后部分选中 → 分组复选框显示 partial 且不自动全选
  els.zipList.dispatch('change', { target: { className: 'zsel zgsel', checked: false, getAttribute: k => k === 'data-gid' ? 'mod_a' : null } });
  els.zipList.dispatch('change', { target: { className: 'zsel', checked: true, getAttribute: k => k === 'data-idx' ? '1' : null } });
  els.zipList.dispatch('click', { target: toggle });
  assert(/zgsel partial/.test(els.zipList.innerHTML), '部分选中收起后应显示半选样式');
  console.log('PASS ui group test');
})().catch(e => { console.error(e); process.exit(1); });
