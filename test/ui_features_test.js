/* 新功能 UI 行为回归（Node，无浏览器）：页签零调用、本地扫描/选择/确认安装、模块仓库/解析安装、设置。 */
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const HTML = fs.readFileSync(path.join(__dirname, '..', 'webroot', 'index.html'), 'utf8');
const MOD_PROP = fs.readFileSync(path.join(__dirname, '..', 'module.prop'), 'utf8');
const MOD_VERSION = (MOD_PROP.match(/^version=(.+)$/m) || [,''])[1].trim();
const CODE = HTML.match(/<script>([\s\S]*?)<\/script>/)[1];

function makeEl(id) {
  const ls = {}, cls = {};
  const el = {
    id, textContent: '', innerHTML: '', value: '', checked: false, disabled: false, hidden: false,
    className: '', attrs: {}, _h: '', style: {},
    classList: { add(c) { cls[c] = true; }, remove(c) { delete cls[c]; }, contains(c) { return !!cls[c]; } },
    addEventListener(t, f) { (ls[t] = ls[t] || []).push(f); },
    dispatch(t, e) { (ls[t] || []).forEach(function (f) { f(e || {}); }); },
    setAttribute(k, v) { this.attrs[k] = String(v); },
    getAttribute(k) { return this.attrs[k] == null ? null : this.attrs[k]; },
    querySelectorAll() { return []; },
    insertAdjacentHTML(pos, html) { this.innerHTML += html; },
    click() { this.dispatch('click', { target: this }); }
  };
  return el;
}
const ids = ['list','listInfo','num','heroTitle','heroSub','dot','check','update','mode','save','logbox','log','toast','optSeg','optDesc','modal','mBody','mLater','mUpdate','doneBar','mTitle',
 'tabUpdate','tabInstall','tabSettings','panelUpdate','panelInstall','panelSettings','instLocalTab','instRepoTab','instLocal','instRepo',
 'scanBtn','cancelScan','scanMode','scanModeDefault','scanModeQuick','scanModeFull','scanProgress','zipSearch','zipSelectAll','zipList','zipScanFoot','zipScanFootText','instBar','instInfo','installSel','moveSel','deleteSel','zipDone',
 'repoSearch','repoSearchBtn','repoMeta','repoRefresh','repoList','repoDone','repoChips','repoViewList','repoViewGrid','mirrorTest','mirrorTestInfo','mirrorResults','customMirror','customMirrorBtn',
 'mirrorConf','mirrorSaveConf','mirrorResetConf','mirrorMsg','bootSwitch','hookSwitch','noInputSwitch',
 'heroCard','listHead','scriptPanel','scriptTitle','scriptSub','scriptBadge','scriptDone','scriptEvents','scriptLog','scriptBack',
 'readmeModal','rmTitle','rmBody','rmClose','rebootFab','rebootLabel',
 'aboutCard','supEntry','repoEntry','aboutModDualwifi','aboutModChargeBoost','aboutModTailscaled','aboutModSelf','dnModal','dnClose','dnNoMore','dnSave','dnQrImg','dnMsg',
 'ghTokenInput','ghTokenSave','ghTokenClear','ghTokenMsg',
 'modePick','modeBtn','modeBtnText','modeMenu','selfBadge','headVer','headCode'];
const els = {};
ids.forEach(function (id) { els[id] = makeEl(id); });
els.modal.hidden = true; els.logbox.hidden = true; els.doneBar.hidden = true; els.zipDone.hidden = true; els.repoDone.hidden = true; els.zipScanFoot.hidden = true;
els.instBar.hidden = true; els.instRepo.hidden = false; els.instLocal.hidden = true; els.instRepoTab.attrs['aria-selected'] = 'true'; els.instLocalTab.attrs['aria-selected'] = 'false';
els.readmeModal.hidden = true; els.scriptPanel.hidden = true; els.scriptDone.hidden = true; els.scriptEvents.hidden = true; els.scriptLog.hidden = true; els.scriptBack.hidden = true; els.rebootFab.hidden = true; els.dnModal.hidden = true; els.dnNoMore.hidden = true; els.modeMenu.hidden = true; els.dnQrImg.setAttribute('data-src', 'img/donate.png');
els.mode.options = [{ value: 'auto', textContent: '自动 · 全部镜像并发测速' }, { value: 'gh-proxy', textContent: '仅 gh-proxy' }, { value: 'fastgit', textContent: '仅 fastgit.cc' }];
els.mode.value = 'auto';
els.optSeg.querySelectorAll = function (s) { return []; };

const nowSec = Math.floor(Date.now() / 1000);
const STATUS = ['MODE=auto', 'OPT=0', 'BOOTCHECK=1', 'LSPHOOK=0', 'NOINTERACTIVE=0', 'SUPPORT_COUNT=0', 'SUPPORT_PENDING=1', 'SUPPORT_OPTOUT=0', 'phase=done', 'done=1', 'total=1', 'upd=1', 'err=0', 'inst=0', 'fail=0', 'stg=0', 'ts=' + nowSec,
  'MIRRORS', 'direct\t{URL}\t3', 'gh-proxy\thttps://gh-proxy.com/{URL}\t3', 'fastgit\thttps://fastgit.cc/{URL}\t3',
  'SELF', 'adaptive_module_hub\tModule Updater\tbeta1002\t1002\tbeta1002\t1002\tdirect\tlatest',
  'MODS', 'm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate',
  'CHANGELOG', 'm1\t修复若干问题 & <b>加粗</b>'].join('\n') + '\n';
const calls = [];
let phase = 'init', token = '', pollCount = 0, repoResolved = false, forceStalePoll = false, rebootPending = 1;
let repoFailNext = '', repoFailMode = '';
function run() {
  const window = {};
  window.ksu = { exec: function (cmd, _o, cbName) {
    calls.push(cmd);
    function reply(no, out, err) {
      setTimeout(function () { if (typeof window[cbName] === 'function') window[cbName](no, out || '', err || ''); }, 0);
    }
    if (cmd.indexOf("' status") >= 0) return reply(0, STATUS);
    if (cmd.indexOf('spawn update ') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'upd'; pollCount = 0; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn scan-zips') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'scan'; pollCount = 0; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn install-zips') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'inst'; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn repo-install') >= 0) {
      token = cmd.trim().split(/\s+/).pop();
      repoFailMode = repoFailNext; repoFailNext = '';
      phase = repoFailMode ? 'repoinstfail' : 'repoinst'; pollCount = 0; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn mirrors-test') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'mirtest'; pollCount = 0; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn zips-move') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'zipmove'; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf('spawn zips-delete') >= 0) {
      token = cmd.trim().split(/\s+/).pop(); phase = 'zipdel'; return reply(0, 'SPAWNED\n');
    }
    if (cmd.indexOf("' poll") >= 0) {
      if (forceStalePoll) return reply(0, 'JOB none\n');
      pollCount++;
      if (phase === 'upd') {
        if (pollCount === 1) return reply(0, 'phase=checking\ndone=1\ntotal=2\nupd=2\nerr=0\ninst=0\nfail=0\nstg=0\nts=' + nowSec + '\nJOB running\nOUT\nDL\tmod_a\tOK\nDL\tmod_b\tOK\n');
        if (pollCount === 2) return reply(0, 'phase=checking\ndone=2\ntotal=2\nupd=2\nerr=0\ninst=1\nfail=0\nstg=0\nts=' + nowSec + '\nJOB running\nOUT\nDL\tmod_a\tOK\nDL\tmod_b\tOK\nINSTALL\tmod_a\tOK\n');
        return reply(0, 'phase=done\ndone=2\ntotal=2\nupd=0\nerr=0\ninst=1\nfail=0\nstg=0\nts=' + nowSec + '\nJOB done 0\nOUT\nSCAN\t2\t2\t0\t0\nDL\tmod_a\tOK\nDL\tmod_b\tOK\nINSTALL\tmod_a\tSTART\nINSTALL\tmod_a\tOK\nDONE\t1\t0\t1\t0\nBADGE\t0\nSTG\t0\nLOG\tdone\n');
      }
      if (phase === 'scan') {
        if (pollCount === 1) return reply(0, 'ZIPSTATE\nphase=scanning\ntier=t1\nscanned=3\nfound=1\nskipped=2\nJOB running\n');
        return reply(0, 'ZIPS\n1\t/data/media/0/Download/My Mod.zip\tmod_a\tModule A\t1.2\t12\t2048\t100\t2.0\t20\t1\t1\nZIPSTATE\nphase=done\ntier=t1\nscanned=5\nfound=1\nskipped=4\nJOB done 0\nOUT\n');
      }
      if (phase === 'inst') return reply(0, 'INSTSTATE\nphase=done\ndone=1\ntotal=1\nok=1\nfail=0\nJOB done 0\nOUT\nLOG\tfake-installer-log\nZIPINSTALL\t1\tmod_a\tOK\nZIPDONE\t1\t0\n');
      if (phase === 'repoinst') {
        if (pollCount === 1) return reply(0, 'JOB running\nOUT\nLOG\t>> [1/4] 按音量键选择\n');
        return reply(0, 'JOB done 0\nOUT\nZIPSTATE\nLOG\t>> [1/4] 按音量键选择\nLOG\tdone\nZIPINSTALL\t0\tdemo_mod\tOK\nZIPDONE\t1\t0\n');
      }
      if (phase === 'repoinstfail') {
        if (pollCount === 1) return reply(0, 'JOB running\nOUT\nLOG\t开始解析下载地址\n');
        if (repoFailMode === 'dl') return reply(0, 'JOB done 0\nOUT\nLOG\t下载失败（直连与所有镜像均未成功）\nZIPINSTALL\t0\tdemo_mod\tDLFAIL\t直连与所有镜像均未成功\nZIPDONE\t0\t1\n');
        return reply(0, 'JOB done 0\nOUT\nLOG\t安装失败：KernelSU 安装器返回失败或超时\nZIPINSTALL\t0\tdemo_mod\tFAIL\tKernelSU 安装器返回失败或超时\nZIPDONE\t0\t1\n');
      }
      if (phase === 'mirtest') return reply(0, 'JOB done 0\nOUT\ngh-proxy\tOK\t123\t200\nfastgit\tFAIL\t0\tbadbody\n');
      if (phase === 'zipmove') return reply(0, 'JOB done 0\nOUT\nZIPFILE\t1\tOK\t/data/media/0/Download/modules/My Mod.zip\nZIPDONE\t1\t0\n');
      if (phase === 'zipdel') return reply(0, 'JOB done 0\nOUT\nZIPFILE\t1\tOK\t-\nZIPDONE\t1\t0\n');
      return reply(0, 'JOB none\n');
    }
    if (cmd.indexOf("' support ack") >= 0) return reply(0, 'SUPPORT_PENDING=0\n');
    if (cmd.indexOf("' support optout") >= 0) return reply(0, 'SUPPORT_OPTOUT=1\n');
    if (cmd.indexOf('ModuleUpdater-donate.png') >= 0) return reply(0, '-rw-r--r-- 1 root root 177416 2026-12-19 06:00 /sdcard/Pictures/ModuleUpdater-donate.png\n');
    if (cmd.indexOf("' reboot-info") >= 0) return reply(0, 'REBOOT=soft\nDETECTED=1\nPENDING=' + rebootPending + '\n');
    if (cmd.indexOf("' reboot") >= 0) return reply(0, 'REBOOT=soft\n');
    if (cmd.indexOf("' mirrors open ") >= 0) {
      if (cmd.indexOf('https://github.com/Analytical-CN/DualWifi') >= 0) return reply(0, 'https://gh-proxy.com/https://github.com/Analytical-CN/DualWifi\n');
      return reply(0, 'https://xsadwsd.kdns.fr/https://github.com/Analytical-CN\n');
    }
    if (cmd.indexOf("' repo warm") >= 0) return reply(0, 'WARM scheduled\n');
    if (cmd.indexOf("' repo refresh status") >= 0) return reply(0, 'REFRESH running=0 done=1234\n');
    if (cmd.indexOf("' repo refresh --sched") >= 0) return reply(0, 'REFRESH scheduled base=1000\n');
    if (cmd.indexOf("' repo sync status") >= 0) return reply(0, 'SYNC fetched=1798120402 count=57 mmr=24 mmr_err=0 running=0\n');
    if (cmd.indexOf("' repo sync") >= 0) return reply(0, 'SYNC scheduled\n');
    if (cmd.indexOf("' repo token set ") >= 0) return reply(0, 'TOKEN set\n');
    if (cmd.indexOf("' repo token clear") >= 0) return reply(0, 'TOKEN cleared\n');
    if (cmd.indexOf("' repo token") >= 0) return reply(0, 'TOKEN none\n');
    if (cmd.indexOf("' repo list") >= 0) return reply(0,
      'dualwifi\t双频并联\tv1.47\tAnalytical_CN\t0\t2026-12-19\t0\t双 WiFi\t\t\t\t\tlocal\n' +
      'charge_boost\tCharge Boost\tv1.0.0\tAnalytical_CN\t0\t2026-12-19\t0\t亮屏快充\t\t\t\t\tlocal\n' +
      'tailscaled-next\tTailscaled Next\tbeta1001\tAnalytical_CN\t0\t2026-12-19\t0\tTailscale\tbeta1000\t900\t\t\tlocal\n' +
      'same_ver_mod\tSameVer Mod\tv2.2.3\tG\t0\t2026-12-18\t0\t版本标签带编号说明不应算更新\tv2.2.3 (7982)\t7982\t\t\tlocal\t\t\t\n' +
      'same_code_mod\tSameCode Mod\tv2.0\tG\t0\t2026-12-18\t0\t版本号数字相同不应算更新\t1.0\t55\t\t\tlocal\t55\t\t\n' +
      'demo_mod\t演示模块\tv2.0\tA,B\t42\t2026-12-18T00:00:00Z\t0\t一行简介\t1.0\t5\t1.1\t6\n' +
      'old_mod\t旧版模块\tv1.0\tOld\t0\t2026-12-18T00:00:00Z\t0\t旧版本\t2.0\t20\t\t\t\t10\n' +
      'zygisksu\tNeoZygisk\tv2.4\tJingMatrix\t0\t2026-12-21\t0\t基于 ptrace 的 Zygote 注入\t\t\t\t\tlocal\t289\tZygisk Next\t\n' +
      'zygisksu\tZygisk Next\tv1.0.0\t5ec1cff\t0\t2026-12-21\t1\t官方 Zygisk 实现\tv1.0.0\t100\t\t\t\t\t\t\n' +
      'adaptive_module_hub\tModule Updater\tbeta1003\tAnalytical_CN\t0\t2026-12-19\t0\t本模块简介\t\t\t\t\tlocal\t\t\t\n');
    if (cmd.indexOf("' repo resolve") >= 0) return reply(0, 'https://github.com/a/b/releases/download/v2.0/demo-v2.0.zip\n');
    if (cmd.indexOf("' zips-cancel") >= 0) return reply(0, '');
    if (cmd.indexOf("' zips-readme 1") >= 0) return reply(0, '# Module A\nREADME 正文内容');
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
  // 累计达到 10 个后下一次进入 WebUI：自动打开支持开发页并显示「不再提示」
  assert(calls[0].indexOf("' status") >= 0 && calls.some(c => c.indexOf("' support ack") >= 0), '首开应读 status 并在达标时 ack 支持提示：' + calls.join('|'));
  assert(els.dnModal.hidden === false && els.dnNoMore.hidden === false, '累计达标进入页面应自动打开支持开发并显示不再提示');
  els.dnNoMore.click();
  await wait(40);
  assert(calls.some(c => c.indexOf("' support optout") >= 0), '点击不再提示应调用 support optout：' + calls.join('|'));
  assert(els.dnModal.hidden === true, '不再提示后应关闭支持开发弹层');
  assert(els.toast.textContent.indexOf('你可以在设置页「支持开发」重新找到本页面') >= 0, '不再提示后应提示可在设置页重新找到本页面：' + els.toast.textContent);
  assert(els.mode.innerHTML.indexOf('gh-proxy') >= 0, '镜像下拉应动态包含镜像');
  assert(els.bootSwitch.getAttribute('aria-checked') === 'true', 'BOOTCHECK=1 应同步开关');
  assert(els.hookSwitch.getAttribute('aria-checked') === 'false', 'LSPHOOK=0 应同步关闭');
  // 顶栏/文案/关于卡静态检查
  assert(HTML.indexOf('<header class="app-head">') >= 0 && HTML.indexOf('id="headVer">' + MOD_VERSION + '</b>') >= 0 && HTML.indexOf('id="headCode">(1002)') >= 0 && HTML.indexOf('>Analytical_CN</b>') >= 0 && HTML.indexOf('Rust 实现 · 空闲零常驻、零轮询') >= 0, '顶栏应清晰展示版本、作者与小字（版本跟随 module.prop）');
  assert(els.selfBadge.textContent === '已是最新' && els.list.innerHTML.indexOf('Module Updater') < 0 && els.list.innerHTML.indexOf('adaptive_module_hub') < 0, '本模块状态应显示在顶栏而不进入检测列表：' + els.selfBadge.textContent);
  assert(MOD_PROP.indexOf('updateJson=https://raw.githubusercontent.com/Analytical-CN/Module-Updater-Rust/main/update.json') >= 0, '模块清单应声明 updateJson 支持自更新');
  assert(HTML.indexOf('header.app-head{position:sticky;top:0;z-index:3;background:transparent') >= 0 && HTML.indexOf('header.app-head .opt-name{font-size:var(--fs-21)') >= 0, '顶栏应去掉背景色条、本体悬浮并增大字体');
  assert(HTML.indexOf('padding:calc(10px + env(safe-area-inset-top)) 8px 0') >= 0 && HTML.indexOf('header.app-head::before{content:\'\'') >= 0 && HTML.indexOf('width:100vw;height:calc(10px + env(safe-area-inset-top));background:var(--bg)') >= 0, '顶栏空隙应用背景色遮挡且两侧加宽保留边距');
  assert(HTML.indexOf('脚本层') < 0 && HTML.indexOf('打开本页') < 0 && HTML.indexOf('不常驻，空闲零占用') < 0, '旧版文案应清理');
  assert(HTML.indexOf('打开webui') >= 0, '四段式小字应改为打开webui');
  assert(HTML.indexOf('需要在管理器设置页开启「检查模块更新」') >= 0 && HTML.indexOf('管理器请求 updateJson 时额外触发上方模式') < 0, 'LSPosed Hook 小字应更新');
  assert(HTML.indexOf('id="aboutCard"') >= 0 && HTML.indexOf('img/lsp_icon.png') >= 0 && HTML.indexOf('img/donate.png') >= 0, '页尾关于卡与图标/二维码资源应就绪');
  assert(HTML.indexOf('class="about-item entry"') >= 0 && HTML.indexOf('class="entry-go"') >= 0, '支持开发入口应有明显入口样式');
  assert(HTML.indexOf('id="repoEntry"') >= 0 && HTML.indexOf('github.com/Analytical-CN · 全部开源模块') >= 0 && HTML.indexOf('github.com/Analytical-CN/Module-Updater-Rust</span>') < 0, '关于卡应提供 GitHub 主页入口');
  assert(HTML.indexOf('class="ag-t">模块推荐</div>') >= 0 && HTML.indexOf('id="aboutModDualwifi"') >= 0 && HTML.indexOf('id="aboutModChargeBoost"') >= 0 && HTML.indexOf('id="aboutModTailscaled"') >= 0 && HTML.indexOf('id="aboutModSelf"') >= 0, '关于卡应列出「模块推荐」入口');
  assert(HTML.indexOf('class="about-item entry accent"') >= 0 && HTML.indexOf('.about-item.entry .entry-go{') >= 0 && HTML.indexOf('.about-item[role="link"]:active') >= 0 && HTML.indexOf('.about-item.entry{background:var(--primary-soft)') < 0, '关于卡可点条目应分层高亮：普通入口浅底描边+描边胶囊，仅支持开发保留主色强调');
  // 同 id 分组卡片：zip-group-toggle 内嵌套 div 必须闭合，否则名称与信息列会被 flex 挤成竖排
  {
    const gi = HTML.indexOf('class="zip-group-toggle"');
    const gEnd = HTML.indexOf("'</button>'+", gi);
    const seg = gi >= 0 && gEnd > gi ? HTML.slice(gi, gEnd) : '';
    const opens = (seg.match(/<div\b/g) || []).length, closes = (seg.match(/<\/div>/g) || []).length;
    assert(opens > 0 && opens === closes, '分组卡片内 div 必须闭合：' + opens + '/' + closes);
  }
  assert(HTML.indexOf('class="card mirror-card"') >= 0 && HTML.indexOf('class="mirror-head"') >= 0, '镜像模式色块应使用紧凑布局');
  assert(HTML.indexOf('.mode-pick{position:relative;flex:1 1 96px;width:auto') >= 0 && HTML.indexOf('.mirror-card select#mode{position:absolute') >= 0, '镜像下拉应改为自定义控件并随行自适应，避免原生弹层错位');
  const headPos = HTML.indexOf('class="mirror-head"');
  const headEnd = HTML.indexOf('</div>', HTML.indexOf('id="customMirrorBtn"'));
  assert(headPos > 0 && HTML.indexOf('id="modePick"', headPos) > headPos && HTML.indexOf('id="mirrorTest"', headPos) > headPos && HTML.indexOf('id="customMirrorBtn"', headPos) > headPos, '测试镜像与自定义镜像源按钮应与下拉同一行');
  assert(HTML.indexOf('id="save"') < 0, '镜像模式保存按钮应删除，选择即应用');
  // 同类动效/忙碌态统一：三页签都有脉冲圆点、结果行与横幅共用 fade-up、忙碌徽标/元信息共用 spinner
  assert((HTML.match(/class="tab-dot"/g) || []).length === 3, '更新/安装/设置三个页签都应有忙碌圆点');
  assert(HTML.indexOf('.fade-up{animation:fade-up var(--dur-med) var(--ease-out)}') >= 0, '统一出现动效应复用 fade-up');
  assert(HTML.indexOf('.badge-busy{display:inline-flex;align-items:center;gap:5px}') >= 0 && HTML.indexOf('.badge .spin{') >= 0 && HTML.indexOf('.hint .spin{') >= 0, '忙碌徽标与说明行应共用 spinner 样式');
  assert(HTML.indexOf('id="zipScanFoot" class="loading-line"') >= 0, '本地扫描应有与更新页一致的底部加载行');
  assert(HTML.indexOf('.dot.busy{animation:pulse 1.2s ease-in-out infinite}') >= 0 && HTML.indexOf('.self-badge.busy{animation:pulse 1.2s ease-in-out infinite}') >= 0, '首页忙碌状态点与顶栏徽标应使用同一脉冲动效');
  assert(HTML.indexOf('.custom-btn[aria-expanded="true"]{background:var(--primary-soft);color:var(--primary)') >= 0, '自定义镜像源展开态应用变色提示');
  assert(headEnd > headPos && els.customMirror.hidden === true && els.customMirrorBtn.getAttribute('aria-expanded') === 'false', '自定义面板默认收起');
  els.customMirrorBtn.click();
  assert(els.customMirror.hidden === false && els.customMirrorBtn.getAttribute('aria-expanded') === 'true', '点击自定义镜像源应展开并标记状态');
  els.customMirrorBtn.click();
  assert(els.customMirror.hidden === true && els.customMirrorBtn.getAttribute('aria-expanded') === 'false', '再次点击应收起');
  assert(els.chgMap === undefined, 'noop');
  // 安装页：模块仓库在前、本地安装在后；文案改名
  const tabRepoPos = HTML.indexOf('id="instRepoTab"'), tabLocalPos = HTML.indexOf('id="instLocalTab"');
  assert(tabRepoPos > 0 && tabLocalPos > tabRepoPos && HTML.indexOf('>模块仓库</button>') > tabRepoPos, '模块仓库应在本地安装之前并显示新文案');
  assert(HTML.indexOf('>仓库搜索</button>') < 0, '旧文案「仓库搜索」应清理');
  assert(HTML.indexOf('id="repoRefresh"') >= 0 && HTML.indexOf('id="repoSyncBtn"') < 0 && HTML.indexOf('立即同步') < 0, '仓库页刷新与同步按钮应合并为单一「刷新索引」');
  // 自定义镜像下拉：点击原位展开、选择后更新隐藏 select 与按钮文案
  els.modeBtn.click();
  assert(els.modeMenu.hidden === false && els.modeMenu.innerHTML.indexOf('data-mode-v="gh-proxy"') >= 0, '点击自定义下拉应原位展开选项：' + els.modeMenu.innerHTML);
  els.modeMenu.dispatch('click', { target: { getAttribute: k => k === 'data-mode-v' ? 'gh-proxy' : null, parentNode: els.modeMenu } });
  assert(els.modeMenu.hidden === true && els.mode.value === 'gh-proxy' && els.modeBtnText.textContent === '仅 gh-proxy', '选择下拉项应更新 select 值与按钮文案：' + els.modeBtnText.textContent);
  assert(calls.some(c => c.indexOf("' mirrors set 'gh-proxy'") >= 0), '点击下拉项应自动应用镜像模式：' + calls.join('|'));
  await wait(10);
  // 切页零 exec
  const nStart = calls.length;
  els.tabSettings.click();
  els.tabUpdate.click();
  await wait(30);
  assert(calls.length === nStart, '切页不应有根调用：' + calls.length);
  // 进入安装页默认模块仓库（加载列表、不自动扫描本机）；切「本地安装」才首次自动扫描
  const nInst = calls.length;
  els.tabInstall.click();
  await wait(80);
  assert(calls.slice(nInst).some(c => c.indexOf("' repo list") >= 0), '进入安装页默认应加载模块仓库列表：' + calls.slice(nInst).join('|'));
  assert(!calls.slice(nInst).some(c => c.indexOf('spawn scan-zips') >= 0), '默认进模块仓库不应自动启动本地扫描');
  assert(els.instRepo.hidden === false && els.instLocal.hidden === true && els.instRepoTab.getAttribute('aria-selected') === 'true' && els.instLocalTab.getAttribute('aria-selected') === 'false', '安装页默认选中模块仓库');
  assert(els.repoList.innerHTML.indexOf('双频并联') >= 0, '默认模块仓库应立即渲染列表：' + els.repoList.innerHTML.slice(0, 120));
  assert(els.repoList.innerHTML.indexOf('class="item fade-up"') >= 0, '仓库结果新条目应播放统一出现动效');
  // 后台预热本地索引：首次加载列表后异步调用 repo warm；调度成功则延时静默重载列表
  assert(calls.slice(nInst).some(c => c.indexOf("' repo warm 1800") >= 0), '首次进入仓库页应异步预热本地索引：' + calls.slice(nInst).join('|'));
  assert(calls.slice(nInst).some(c => c.indexOf("' repo sync 0") >= 0), '首次进入仓库页应自动立刻同步（强制 repo sync 0）：' + calls.slice(nInst).join('|'));
  const repoListBefore = calls.filter(c => c.indexOf("' repo list") >= 0).length;
  await wait(6100);
  assert(calls.filter(c => c.indexOf("' repo list") >= 0).length === repoListBefore + 2, '自动同步结束与后台预热调度后应各自静默重载仓库列表：' + (calls.filter(c => c.indexOf("' repo list") >= 0).length - repoListBefore));
  assert(calls.some(c => c.indexOf("' repo sync status") >= 0), '自动同步应通过 repo sync status 轻量轮询（不重复调度）');
  await wait(40);
  assert(/自动索引 57\+24 条 · \d\d-\d\d \d\d:\d\d 同步/.test(els.repoMeta.textContent), '仓库页应显示自动索引条数与上次同步时间：' + els.repoMeta.textContent);
  assert(calls.some(c => c.indexOf("' repo sync status") >= 0), '仓库页应查询自动同步状态');
  assert(els.modal.hidden === true, '后台预热不应弹出确认框');
  els.instLocalTab.click();
  assert(els.tabInstall.classList.contains('busy'), '本地扫描中安装页签应显示忙碌圆点');
  assert(els.scanBtn.textContent === '扫描中…' && els.scanBtn.disabled === true, '本地扫描按钮应禁用并显示扫描中…');
  await wait(350);
  assert(calls.some(c => c.indexOf('spawn scan-zips t1,t2 ') >= 0), '切到本地安装应发起 t1,t2 扫描：' + calls.join('|'));
  assert(!els.tabInstall.classList.contains('busy') && els.scanBtn.textContent === '开始扫描', '扫描结束后页签忙碌态与按钮文案应恢复');
  assert(els.zipList.innerHTML.indexOf('Module A') >= 0, '应渲染扫描结果');
  assert(/zip-item[^"]*fade-up/.test(els.zipList.innerHTML), '本地扫描新结果行应播放统一出现动效');
  assert(els.zipList.innerHTML.indexOf('Mod1') < 0 && els.zipDone.hidden === true, '安装完成横幅初始隐藏');
  // README 入口：存在 readme.md 的行显示按钮，点击读取并在弹窗展示；不触发勾选
  assert(els.zipList.innerHTML.indexOf('data-readme="1"') >= 0 && els.zipList.innerHTML.indexOf('查看 README') >= 0, '有 README 的模块应显示入口');
  els.zipList.dispatch('click', { target: { getAttribute: k => k === 'data-readme' ? '1' : null, parentNode: els.zipList }, preventDefault() {}, stopPropagation() {} });
  await wait(50);
  assert(calls.some(c => c.indexOf("' zips-readme 1") >= 0), '点击 README 应调用 zips-readme');
  assert(els.readmeModal.hidden === false && els.rmBody.textContent.indexOf('README 正文内容') >= 0, 'README 弹窗应展示正文：' + els.rmBody.textContent);
  assert(els.rmTitle.textContent.indexOf('Module A') >= 0, 'README 标题应带模块名');
  els.rmClose.click();
  assert(els.readmeModal.hidden === true, '关闭按钮应关闭 README 弹窗');
  // 三种扫描模式：全盘 t4,t3 / 快速 t1 / 默认 t1,t2；二次扫描应重置去重集合重新渲染
  els.scanModeFull.click();
  assert(els.scanModeFull.getAttribute('aria-checked') === 'true' && els.scanModeDefault.getAttribute('aria-checked') === 'false', '全盘模式应切换单选态');
  els.scanBtn.click();
  await wait(360);
  assert(calls.some(c => c.indexOf('spawn scan-zips t4,t3 ') >= 0), '全盘模式应发起 t4,t3：' + calls.join('|'));
  assert(els.zipList.innerHTML.indexOf('Module A') >= 0, '二次扫描应重新渲染结果，不能因 _seen 残留显示 0 个');
  assert(els.scanProgress.textContent.indexOf('找到 0 个') < 0, '扫描进度不应误报 0 个');
  els.scanModeQuick.click();
  assert(els.scanModeQuick.getAttribute('aria-checked') === 'true' && els.scanModeFull.getAttribute('aria-checked') === 'false', '快速模式应单选');
  const nQ = calls.length;
  els.scanBtn.click();
  await wait(360);
  assert(calls.slice(nQ).some(c => c.indexOf('spawn scan-zips t1 ') >= 0), '快速模式应只发起 t1：' + calls.slice(nQ).join('|'));
  els.scanModeDefault.click();
  const nD = calls.length;
  els.scanBtn.click();
  await wait(360);
  assert(calls.slice(nD).some(c => c.indexOf('spawn scan-zips t1,t2 ') >= 0), '默认模式应发起 t1,t2：' + calls.slice(nD).join('|'));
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
  assert(els.zipList.innerHTML.indexOf('需音量键') >= 0, '交互脚本卡片应标注需音量键');
  // 确认弹窗 → 安装
  els.installSel.click();
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('mod_a') >= 0, '确认框应列模块');
  assert(els.mBody.innerHTML.indexOf('检测到音量键交互安装脚本') >= 0, '确认框应提示音量键交互脚本：' + els.mBody.innerHTML);
  assert(els.mBody.innerHTML.indexOf('降级安装') >= 0 && els.mBody.innerHTML.indexOf('降级</span>') >= 0, '本地包版本低于已装时确认框应标注降级：' + els.mBody.innerHTML);
  assert(els.mUpdate.textContent === '仍要降级安装', '本地降级安装按钮应明确确认：' + els.mUpdate.textContent);
  els.modalAction = null;
  els.mUpdate.click();
  assert(els.scriptBadge.className.indexOf('badge-busy') >= 0 && els.scriptBadge.innerHTML.indexOf('spin') >= 0, '安装脚本运行中徽标应显示 spinner');
  await wait(150);
  assert(calls.some(c => c.indexOf('spawn install-zips 1 ') >= 0), '确认后应批量安装：' + calls.join('|'));
  assert(els.scriptBadge.className.indexOf('badge-busy') < 0 && els.scriptBadge.textContent === '已完成', '安装结束后徽标应恢复静态状态');
  assert(els.panelUpdate.hidden === false && els.panelInstall.hidden === true && els.scriptPanel.hidden === false, '本地安装应切到统一安装脚本页');
  assert(els.scriptSub.textContent.indexOf('已安装 1 个模块') >= 0, '脚本页副标题应显示结果：' + els.scriptSub.textContent);
  assert(els.scriptDone.hidden === false && els.scriptDone.innerHTML.indexOf('已安装 1 个模块') >= 0, '脚本页完成横幅：' + els.scriptDone.innerHTML);
  assert(els.scriptEvents.innerHTML.indexOf('安装成功 · Module A') >= 0, '脚本页应显示本地安装事件日志：' + els.scriptEvents.innerHTML);
  assert(els.scriptLog.textContent.indexOf('fake-installer-log') >= 0, '脚本页应展示安装器日志：' + els.scriptLog.textContent);
  assert(els.list.hidden === true && els.heroCard.hidden === true, '脚本页激活时隐藏普通更新页内容');
  // 安装结束后有待重启模块 → 右下角自动弹出重启按钮（按越狱模式标软重启）
  await wait(40);
  assert(els.rebootFab.hidden === false && els.rebootLabel.textContent === '软重启', '待重启应自动弹出软重启按钮：hidden=' + els.rebootFab.hidden + ' label=' + els.rebootLabel.textContent);
  assert(els.rebootFab.getAttribute('data-mode') === 'soft', '越狱模式应标为软重启');
  // 本地移动：确认弹窗 → spawn zips-move → 行路径更新到 Download/modules
  assert(els.moveSel.disabled === false && els.deleteSel.disabled === false, '有勾选时应启用移动/删除');
  els.moveSel.click();
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('Download/modules') >= 0, '移动确认框应说明目标目录');
  els.mUpdate.click();
  await wait(120);
  assert(calls.some(c => c.indexOf('spawn zips-move 1 ') >= 0), '确认后应 spawn zips-move：' + calls.join('|'));
  assert(els.zipList.innerHTML.indexOf('/Download/modules/My Mod.zip') >= 0, '移动后行路径应更新');
  assert(els.zipDone.textContent.indexOf('已移到 Download/modules 1') >= 0, '移动结果横幅');
  // 本地删除：确认弹窗（永久删除）→ spawn zips-delete → 行移除
  els.deleteSel.click();
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('永久删除') >= 0, '删除确认框应警告不可恢复');
  els.mUpdate.click();
  await wait(120);
  assert(calls.some(c => c.indexOf('spawn zips-delete 1 ') >= 0), '确认后应 spawn zips-delete');
  assert(els.zipList.innerHTML.indexOf('Module A') < 0, '删除后行应移除');
  assert(els.zipDone.textContent.indexOf('已删除 1') >= 0, '删除结果横幅');
  assert(els.instBar.hidden === true, '列表清空后操作条隐藏');
  // 仓库搜索
  const n1 = calls.length;
  els.instRepoTab.click();
  await wait(150);
  assert(calls.slice(n1).some(c => c.indexOf("' repo list") >= 0), '再次进仓库应拉列表');
  assert(els.repoList.innerHTML.indexOf('演示模块') >= 0, '仓库列表渲染');
  assert(els.repoList.innerHTML.indexOf('已装 1.0') >= 0 && els.repoList.innerHTML.indexOf('待重启 1.1') >= 0, '仓库列表应显示已装与待重启');
  assert(els.repoList.innerHTML.indexOf('本模块') >= 0 && els.repoList.innerHTML.indexOf('本地索引 · repo-indexes') >= 0, '仓库列表应显示本地索引（本模块）条目：' + els.repoList.innerHTML);
  assert(els.repoList.innerHTML.indexOf('双频并联') >= 0 && els.repoList.innerHTML.indexOf('Charge Boost') >= 0 && els.repoList.innerHTML.indexOf('Tailscaled Next') >= 0 && els.repoList.innerHTML.indexOf('>本地索引</span>') >= 0, '仓库列表应显示本地索引其它模块：' + els.repoList.innerHTML);
  assert(/data-repo="tailscaled-next"[^>]*>更新<\/button>/.test(els.repoList.innerHTML), '已安装的本地索引模块目标版本更高时应显示更新：' + els.repoList.innerHTML);
  assert(els.repoList.innerHTML.indexOf('可更新 → beta1001') >= 0, '可更新条目应显示「可更新」标签');
  assert(/data-repo="dualwifi"[^>]*>安装<\/button>/.test(els.repoList.innerHTML), '未安装的本地索引模块仍显示安装');
  assert(/data-repo="old_mod"[^>]*>安装<\/button>/.test(els.repoList.innerHTML), '官方索引已装但目标版本不同的模块仍显示安装');
  // 同 id 不同名并存：zygisksu 官方 Zygisk Next 与本地 NeoZygisk 两行都显示，状态按名称归因
  assert(els.repoList.innerHTML.indexOf('NeoZygisk') >= 0 && els.repoList.innerHTML.indexOf('Zygisk Next') >= 0, '同 id 不同名两模块应同时展示：' + els.repoList.innerHTML);
  assert(els.repoList.innerHTML.indexOf('未安装 · 同 id 已装 Zygisk Next') >= 0, '本地 NeoZygisk 应标注同 id 已装 Zygisk Next：' + els.repoList.innerHTML);
  assert(/data-repo="zygisksu" data-repo-name="NeoZygisk" data-repo-src="local"[^>]*>安装<\/button>/.test(els.repoList.innerHTML), '本地 NeoZygisk 应显示安装（含来源/名称属性）');
  assert(/data-repo="zygisksu" data-repo-name="Zygisk Next" data-repo-src="official"[^>]*>重装<\/button>/.test(els.repoList.innerHTML), '官方 Zygisk Next 应独立显示重装');
  function repoClick(id, name, src){
    els.repoList.dispatch('click', { target: { getAttribute: k => ({'data-repo':id,'data-repo-name':name,'data-repo-src':src}[k] || null), parentNode: els.repoList } });
  }
  repoClick('zygisksu','NeoZygisk','local');
  await wait(20);
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('同 id 另一模块已装') >= 0 && els.mBody.innerHTML.indexOf('Zygisk Next') >= 0, '安装同 id 另一变体应提示替换冲突：' + els.mBody.innerHTML);
  assert(els.mUpdate.textContent === '确认替换安装', '同 id 已装另一变体时按钮应为确认替换安装：' + els.mUpdate.textContent);
  els.mLater.click();
  repoClick('zygisksu','Zygisk Next','official');
  await wait(20);
  assert(els.mBody.innerHTML.indexOf('官方 Zygisk 实现') < 0 && els.mBody.innerHTML.indexOf('已装 v1.0.0') >= 0, '官方 Zygisk Next 确认框应显示自身已装状态：' + els.mBody.innerHTML);
  assert(els.mUpdate.textContent === '确认重装', '官方 Zygisk Next 同版本应显示确认重装：' + els.mUpdate.textContent);
  els.mLater.click();
  // 选本地 NeoZygisk 确认安装：参数携带本地选择与名称编码，不会误装官方同 id 模块
  repoClick('zygisksu','NeoZygisk','local');
  await wait(20);
  els.mUpdate.click();
  await wait(220);
  assert(calls.some(c => c.indexOf('spawn repo-install zygisksu~l~TmVvWnlnaXNr ') >= 0), '本地变体安装应携带 id~l~base64(name)：' + calls.slice(-8).join('|'));
  assert(els.scriptDone.innerHTML.indexOf('已安装 NeoZygisk') >= 0, '脚本页应显示 NeoZygisk 安装成功：' + els.scriptDone.innerHTML);
  els.scriptBack.click();
  await wait(30);

  assert(els.repoMeta.textContent.indexOf('索引 10 个模块（官方 3 · 本地 7）') >= 0, '仓库计数文案应区分官方/本地索引：' + els.repoMeta.textContent);
  {
    const ht = els.repoList.innerHTML;
    const posDw = ht.indexOf('双频并联'), posDemo = ht.indexOf('演示模块'), posSelf = ht.indexOf('Module Updater');
    assert(posDw >= 0 && posDemo > posDw && posSelf > posDemo, '仓库列表应保持后端顺序：本地索引在前、官方居中、本模块自身置末：' + [posDw, posDemo, posSelf].join('/'));
  }
  // 仅看已装 / 可更新筛选：点击 chip 切换，不触发根调用
  {
    const nf = calls.length;
    els.repoChips.dispatch('click', { target: { hasAttribute: k => k === 'data-flt', getAttribute: k => k === 'data-flt' ? 'upd' : null, parentNode: els.repoChips } });
    assert(calls.length === nf, '可更新筛选不应触发根调用');
    assert(els.repoList.innerHTML.indexOf('Tailscaled Next') >= 0 && els.repoList.innerHTML.indexOf('双频并联') < 0, '可更新筛选应只保留可更新条目：' + els.repoList.innerHTML.slice(0, 120));
    assert(els.repoList.innerHTML.indexOf('SameVer Mod') < 0 && els.repoList.innerHTML.indexOf('SameCode Mod') < 0, '同版本模块不应进入可更新筛选：' + els.repoList.innerHTML.slice(0, 200));
    els.repoChips.dispatch('click', { target: { hasAttribute: k => k === 'data-flt', getAttribute: k => k === 'data-flt' ? 'upd' : null, parentNode: els.repoChips } });
    assert(els.repoList.innerHTML.indexOf('双频并联') >= 0, '再次点击可更新筛选应取消');
    // 同版本不误报更新：gh 标签省略 (版本号) 后缀 / versionCode 相同（即使版本标签不同）
    assert(els.repoList.innerHTML.indexOf('SameVer Mod') >= 0 && els.repoList.innerHTML.indexOf('SameCode Mod') >= 0, '同版本模块应正常显示');
    assert(els.repoList.innerHTML.indexOf('可更新 → v2.2.3') < 0 && els.repoList.innerHTML.indexOf('可更新 → v2.0') < 0, '同版本模块不应显示可更新标签：' + els.repoList.innerHTML);
    assert(/data-repo="same_ver_mod"[^>]*>重装<\/button>/.test(els.repoList.innerHTML) && /data-repo="same_code_mod"[^>]*>重装<\/button>/.test(els.repoList.innerHTML), '同版本已装模块按钮应为重装：' + els.repoList.innerHTML);
    els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo' ? 'same_ver_mod' : null, parentNode: els.repoList } });
    await wait(20);
    assert(els.modal.hidden === false && els.mUpdate.textContent === '确认重装', '同版本确认框应为确认重装而非确认更新：' + els.mUpdate.textContent);
    els.mLater.click();
    // 刷新索引（合并按钮）：检查更新+刷新索引+完成后重载；后台异步执行，期间不锁列表
    els.tabInstall.click(); els.instRepoTab.click(); // 回到安装页的模块仓库（此前脚本页停在更新页签）
    await wait(80);
    const listBeforeRefresh = calls.filter(c => c.indexOf("' repo list") >= 0).length;
    const nr = calls.length;
    els.repoRefresh.click();
    assert(els.repoRefresh.disabled === true && els.repoRefresh.textContent === '刷新中…', '刷新中按钮应禁用并显示刷新中…：' + els.repoRefresh.textContent);
    assert(els.repoList.innerHTML.indexOf('Tailscaled Next') >= 0 && els.repoList.innerHTML.indexOf('双频并联') >= 0, '刷新期间列表应保持可见可操作');
    await wait(40);
    assert(calls.slice(nr).some(c => c.indexOf("' repo refresh --sched") >= 0), '刷新索引应调度后台刷新：' + calls.slice(nr).join('|'));
    assert(!calls.slice(nr).some(c => c.indexOf("' repo refresh'") >= 0 || c.indexOf("' repo sync 0") >= 0), '刷新索引不应阻塞调用同步刷新或重复调度同步：' + calls.slice(nr).join('|'));
    assert(els.repoRefresh.disabled === true && els.repoRefresh.textContent === '刷新中…', '后台执行期间按钮保持刷新中…');
    await wait(1900);
    assert(calls.some(c => c.indexOf("' repo refresh status") >= 0), '应轮询 repo refresh status 判断完成：' + calls.slice(nr).join('|'));
    assert(calls.filter(c => c.indexOf("' repo list") >= 0).length === listBeforeRefresh + 1, '刷新完成后应重载一次仓库列表：' + (calls.filter(c => c.indexOf("' repo list") >= 0).length - listBeforeRefresh));
    assert(els.repoRefresh.disabled === false && els.repoRefresh.textContent === '刷新索引', '刷新完成后应恢复按钮：' + els.repoRefresh.textContent);
  }
  // 视图切换：列表 / 方格（按类型加载，点方格进入该类）
  {
    const ng = calls.length;
    els.repoViewGrid.click();
    assert(calls.length === ng, '切到方格视图不应触发根调用：' + calls.slice(ng).join('|'));
    assert(els.repoViewGrid.getAttribute('aria-selected') === 'true' && els.repoViewList.getAttribute('aria-selected') === 'false', '方格视图按钮应选中');
    assert(els.repoList.innerHTML.indexOf('class="repo-tiles"') >= 0 && els.repoList.innerHTML.indexOf('data-repo-cat="Zygisk / Xposed 生态"') >= 0, '方格视图应显示分类方格：' + els.repoList.innerHTML.slice(0, 260));
    assert(els.repoList.innerHTML.indexOf('<div class="tn">2<small>个模块</small></div>') >= 0, '分类方格应显示该类型模块数：' + els.repoList.innerHTML.slice(0, 300));
    assert(els.repoChips.innerHTML.indexOf('data-cat=') < 0 && els.repoChips.innerHTML.indexOf('data-flt="upd"') >= 0 && els.repoChips.innerHTML.indexOf('data-flt="inst"') >= 0, '方格视图 chips 只保留已装/可更新筛选：' + els.repoChips.innerHTML);
    // 筛选在方格视图生效：仅可更新只剩含 Tailscaled Next 的网络类
    els.repoChips.dispatch('click', { target: { hasAttribute: k => k === 'data-flt', getAttribute: k => k === 'data-flt' ? 'upd' : null, parentNode: els.repoChips } });
    assert(els.repoList.innerHTML.indexOf('data-repo-cat="网络 / DNS / 广告"') >= 0 && els.repoList.innerHTML.indexOf('data-repo-cat="Zygisk / Xposed 生态"') < 0, '方格视图可更新筛选应只保留含可更新模块的类型：' + els.repoList.innerHTML.slice(0, 260));
    els.repoChips.dispatch('click', { target: { hasAttribute: k => k === 'data-flt', getAttribute: k => k === 'data-flt' ? 'upd' : null, parentNode: els.repoChips } });
    // 点分类方格进入该类型
    els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo-cat' ? '网络 / DNS / 广告' : null, parentNode: els.repoList } });
    assert(calls.length === ng, '进入分类不应触发根调用');
    assert(els.repoList.innerHTML.indexOf('class="repo-grid"') >= 0 && els.repoList.innerHTML.indexOf('data-repo-back="1"') >= 0 && els.repoList.innerHTML.indexOf('双频并联') >= 0 && els.repoList.innerHTML.indexOf('Tailscaled Next') >= 0, '进入分类应显示该类型模块卡片与返回按钮：' + els.repoList.innerHTML.slice(0, 300));
    assert(els.repoList.innerHTML.indexOf('class="repo-card') >= 0 && els.repoList.innerHTML.indexOf('演示模块') < 0, '分类内只应出现该类型模块卡片');
    assert(/data-repo="tailscaled-next"[^>]*>更新<\/button>/.test(els.repoList.innerHTML), '方格卡片的已装可更新条目应显示更新按钮：' + els.repoList.innerHTML);
    // 卡片按钮仍走统一确认弹窗（同 id 变体参数不受影响）
    els.repoList.dispatch('click', { target: { getAttribute: k => ({ 'data-repo': 'tailscaled-next', 'data-repo-name': 'Tailscaled Next', 'data-repo-src': 'local' }[k] || null), parentNode: els.repoList } });
    assert(els.modal.hidden === false && /确认更新|确认安装/.test(els.mUpdate.textContent), '方格卡片操作应打开统一确认弹窗：' + els.mUpdate.textContent);
    els.mLater.click();
    // 返回全部分类
    els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo-back' ? '1' : null, parentNode: els.repoList } });
    assert(els.repoList.innerHTML.indexOf('class="repo-tiles"') >= 0, '返回后应回到分类方格');
    // 方格视图内搜索：按关键词跨类型展示卡片
    els.repoSearch.value = '演示'; els.repoSearch.dispatch('input', {});
    await wait(140);
    assert(els.repoList.innerHTML.indexOf('演示模块') >= 0 && els.repoList.innerHTML.indexOf('搜索结果') >= 0 && els.repoList.innerHTML.indexOf('class="repo-tiles"') < 0, '方格视图搜索应直接展示匹配卡片：' + els.repoList.innerHTML.slice(0, 260));
    els.repoSearch.value = ''; els.repoSearch.dispatch('input', {});
    await wait(140);
    assert(els.repoList.innerHTML.indexOf('class="repo-tiles"') >= 0, '清空搜索应回到分类方格');
    // 切回列表视图恢复原样
    const nl = calls.length;
    els.repoViewList.click();
    assert(calls.length === nl, '切回列表不应触发根调用');
    assert(els.repoViewList.getAttribute('aria-selected') === 'true' && els.repoList.innerHTML.indexOf('class="item') >= 0 && els.repoList.innerHTML.indexOf('演示模块') >= 0, '切回列表应恢复列表行渲染：' + els.repoList.innerHTML.slice(0, 120));
    assert(els.repoChips.innerHTML.indexOf('data-cat="') >= 0, '列表视图 chips 应恢复分类筛选');
  }
  const n2 = calls.length;
  els.repoSearch.value = 'xyz无'; els.repoSearch.dispatch('input', {});
  await wait(140);
  assert(calls.length === n2 && els.repoList.innerHTML.indexOf('没有匹配的模块') >= 0, '仓库筛选零调用且空态');
  els.repoSearch.value = '演示'; els.repoSearch.dispatch('input', {});
  await wait(140);
  // 仓库降级：目标版本号低于已装版本时提示降级，手动确认后仍允许安装
  els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo' ? 'old_mod' : null, parentNode: els.repoList } });
  await wait(30);
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('降级安装') >= 0, '仓库降级安装应提示：' + els.mBody.innerHTML);
  assert(els.mUpdate.textContent === '仍要降级安装', '仓库降级安装按钮应明确提示：' + els.mUpdate.textContent);
  els.mLater.click();
  assert(els.modal.hidden === true, '取消降级应关闭确认弹窗');
  // 点击安装 → 立即确认弹窗（展示已装/待重启）→ repo-install（不再先阻塞 resolve）
  els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo' ? 'demo_mod' : null, parentNode: els.repoList } });
  await wait(40);
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('待重启 1.1') >= 0 && els.mBody.innerHTML.indexOf('官方索引') >= 0, '仓库确认框应展示状态与来源');
  assert(els.mUpdate.textContent === '确认重装', '已装/待重启时按钮应为确认重装');
  assert(!calls.some(c => c.indexOf("' repo resolve") >= 0), '确认前不应先调 repo resolve');
  els.mUpdate.click();
  await wait(40);
  assert(calls.some(c => c.indexOf('spawn repo-install demo_mod~o~5ryU56S65qih5Z2X ') >= 0), '确认后应启动 repo-install（携带官方来源与名称）：' + calls.join('|'));
  assert(els.panelUpdate.hidden === false && els.scriptPanel.hidden === false, '仓库安装应切到统一安装脚本页');
  assert(els.scriptLog.hidden === false && els.scriptLog.textContent.indexOf('[1/4]') >= 0, '仓库安装运行中应实时显示脚本日志：' + els.scriptLog.textContent);
  await wait(130);
  assert(els.scriptDone.hidden === false && els.scriptDone.innerHTML.indexOf('已安装 演示模块') >= 0, '仓库安装脚本页结果应显示成功：' + els.scriptDone.innerHTML);
  assert(els.scriptEvents.innerHTML.indexOf('安装成功 · 演示模块') >= 0, '脚本页应显示仓库安装事件日志：' + els.scriptEvents.innerHTML);
  await wait(30);
  assert(els.rebootFab.hidden === false && els.rebootLabel.textContent === '软重启', '仓库安装结束后也应自动弹出软重启按钮');
  // 返回更新页恢复正常视图
  els.scriptBack.click();
  await wait(40);
  assert(els.scriptPanel.hidden === true && els.heroCard.hidden === false && els.list.hidden === false, '返回更新页应恢复普通视图');
  // 仓库安装失败：下载失败 / 安装失败分别报错；右下角变为警示色「重试」按钮，点击重试失败操作
  repoFailNext = 'dl';
  els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo' ? 'demo_mod' : null, parentNode: els.repoList } });
  await wait(30);
  els.mUpdate.click();
  await wait(220);
  assert(els.scriptDone.innerHTML.indexOf('下载失败 · 演示模块') >= 0 && els.scriptDone.innerHTML.indexOf('安装失败') < 0, '下载失败应报下载失败而非安装失败：' + els.scriptDone.innerHTML);
  assert(els.scriptEvents.innerHTML.indexOf('下载失败 · 演示模块') >= 0 && els.scriptEvents.innerHTML.indexOf('安装失败') < 0, '事件列表应显示下载失败：' + els.scriptEvents.innerHTML);
  assert(els.rebootFab.hidden === false && els.rebootLabel.textContent === '重试' && els.rebootFab.getAttribute('data-act') === 'retry', '下载失败后右下角应显示重试按钮：' + els.rebootLabel.textContent);
  const nRetry = calls.length;
  els.rebootFab.click();
  await wait(240);
  assert(calls.slice(nRetry).some(c => c.indexOf('spawn repo-install demo_mod~o~5ryU56S65qih5Z2X ') >= 0), '点击重试应再次启动 repo-install：' + calls.slice(nRetry).join('|'));
  assert(els.scriptDone.innerHTML.indexOf('已安装 演示模块') >= 0, '重试成功后应显示已安装：' + els.scriptDone.innerHTML);
  assert(els.rebootFab.getAttribute('data-act') === 'reboot' && els.rebootLabel.textContent === '软重启', '重试成功后应恢复软重启按钮：' + els.rebootLabel.textContent);
  els.scriptBack.click();
  await wait(40);
  // 安装失败：报安装失败，不得混入下载失败文案；同样提供重试
  repoFailNext = 'inst';
  els.repoList.dispatch('click', { target: { getAttribute: k => k === 'data-repo' ? 'demo_mod' : null, parentNode: els.repoList } });
  await wait(30);
  els.mUpdate.click();
  await wait(220);
  assert(els.scriptDone.innerHTML.indexOf('安装失败 · 演示模块') >= 0 && els.scriptDone.innerHTML.indexOf('下载失败') < 0, '安装失败应报安装失败而非下载失败：' + els.scriptDone.innerHTML);
  assert(els.scriptEvents.innerHTML.indexOf('安装失败 · 演示模块') >= 0, '事件列表应显示安装失败：' + els.scriptEvents.innerHTML);
  assert(els.rebootFab.hidden === false && els.rebootLabel.textContent === '重试' && els.rebootFab.getAttribute('data-act') === 'retry', '安装失败后右下角应显示重试按钮：' + els.rebootLabel.textContent);
  els.rebootFab.click();
  await wait(240);
  assert(els.scriptDone.innerHTML.indexOf('已安装 演示模块') >= 0 && els.rebootLabel.textContent === '软重启', '安装失败重试成功后应恢复软重启按钮：' + els.scriptDone.innerHTML + ' / ' + els.rebootLabel.textContent);
  els.scriptBack.click();
  await wait(40);
  // 设置页：镜像测速调用一次且不阻塞
  await wait(50);
  els.tabSettings.click();
  const n3 = calls.length;
  await wait(300);
  assert(calls.length === n3, '设置页打开零调用');
  // GitHub Token：非法前端拦截；合法保存/清除调用 repo token 且不回显
  els.ghTokenInput.value = 'bad';
  els.ghTokenSave.click();
  assert(!calls.some(c => c.indexOf("' repo token set") >= 0), '非法 Token 不应执行命令');
  els.ghTokenInput.value = 'ghp_' + 'a'.repeat(30);
  els.ghTokenSave.click();
  await wait(50);
  assert(calls.some(c => c.indexOf("' repo token set 'ghp_") >= 0), '合法 Token 应调用 repo token set');
  assert(els.ghTokenInput.value === '' && els.ghTokenMsg.textContent.indexOf('已保存') >= 0, '保存后应清空输入并显示已保存');
  els.ghTokenClear.click();
  await wait(50);
  assert(calls.some(c => c.indexOf("' repo token clear") >= 0), '清除应调用 repo token clear');
  // 镜像测试走 spawn+poll 后台任务，不阻塞 WebView；结果时间显示绝对日期时分
  els.mirrorTest.click();
  assert(els.tabSettings.classList.contains('busy'), '镜像测试中设置页签应显示忙碌圆点');
  assert(els.mirrorResults.innerHTML.indexOf('正在测速镜像') >= 0 && els.mirrorResults.innerHTML.indexOf('spin') >= 0, '镜像测试应显示统一加载行');
  await wait(260);
  assert(!els.tabSettings.classList.contains('busy'), '镜像测试结束后设置页签忙碌圆点应消失');
  assert(els.mirrorResults.innerHTML.indexOf('mirror-row fade-up') >= 0, '镜像结果行应播放统一出现动效');
  assert(calls.some(c => c.indexOf('spawn mirrors-test ') >= 0), '镜像测试应 spawn 后台任务');
  assert(!calls.some(c => c.indexOf("' mirrors test") >= 0), '镜像测试不应同步执行长命令');
  assert(els.mirrorResults.innerHTML.indexOf('gh-proxy') >= 0, '镜像结果应渲染 gh-proxy');
  assert(/^上次测试 \d\d\.\d\d \d\d:\d\d$/.test(els.mirrorTestInfo.textContent), '上次测试应显示绝对时间：' + els.mirrorTestInfo.textContent);
  assert(els.mirrorTest.disabled === false && els.mirrorTest.textContent === '测试镜像', '测试结束按钮应恢复');
  // 开机开关
  els.bootSwitch.click();
  await wait(40);
  assert(calls.some(c => c.indexOf("' bootcheck set 0") >= 0), '开关应写 bootcheck');
  // 独立 LSPosed Hook 开关
  els.hookSwitch.click();
  await wait(40);
  assert(calls.some(c => c.indexOf("' lsp-hook set 1") >= 0), 'LSPosed Hook 开关应调用 lsp-hook set 1');
  assert(els.hookSwitch.getAttribute('aria-checked') === 'true', 'LSPosed Hook 开启后 aria-checked=true');
  // 无交互安装开关
  els.noInputSwitch.click();
  await wait(40);
  assert(calls.some(c => c.indexOf("' no-interactive set 1") >= 0), '无交互安装开关应调用 no-interactive set 1');
  assert(els.noInputSwitch.getAttribute('aria-checked') === 'true', '无交互安装开启后 aria-checked=true');
  // 关于 / GitHub 入口 → 先启动镜像选择算法（mirrors open），再按结果打开对应镜像站
  const nOpen = calls.length;
  els.repoEntry.click();
  await wait(80);
  assert(calls.slice(nOpen).some(c => c.indexOf("' mirrors open 'https://github.com/Analytical-CN'") >= 0), 'GitHub 主页入口应先启动镜像选择算法：' + calls.slice(nOpen).join('|'));
  assert(calls.slice(nOpen).some(c => c.indexOf('am start') >= 0 && c.indexOf('android.intent.action.VIEW') >= 0 && c.indexOf(" -d 'https://xsadwsd.kdns.fr/https://github.com/Analytical-CN'") >= 0), '应按算法结果进入对应 GitHub 镜像站：' + calls.slice(nOpen).join('|'));
  // 我的模块列表：点击模块 → 镜像选择 → 打开该模块仓库的镜像地址
  const nMod = calls.length;
  els.aboutModDualwifi.click();
  await wait(80);
  assert(calls.slice(nMod).some(c => c.indexOf("' mirrors open 'https://github.com/Analytical-CN/DualWifi'") >= 0), '点击我的模块应启动镜像选择：' + calls.slice(nMod).join('|'));
  assert(calls.slice(nMod).some(c => c.indexOf('am start') >= 0 && c.indexOf(" -d 'https://gh-proxy.com/https://github.com/Analytical-CN/DualWifi'") >= 0), '应按镜像结果打开模块仓库：' + calls.slice(nMod).join('|'));
  // 关于 / 支持开发：独立弹层展示原捐赠二维码并支持保存到相册
  els.supEntry.click();
  assert(els.dnModal.hidden === false && els.dnQrImg.src === 'img/donate.png', '点击支持开发应展示捐赠二维码弹层：' + els.dnQrImg.src);
  assert(els.dnNoMore.hidden === true, '从设置页手动打开支持开发时不应显示不再提示');
  assert(els.dnMsg.textContent.indexOf('纯属心意') >= 0, '捐赠弹层应显示说明');
  els.dnSave.click();
  await wait(40);
  assert(calls.some(c => c.indexOf('webroot/img/donate.png') >= 0 && c.indexOf('ModuleUpdater-donate.png') >= 0), '保存到相册应复制 webroot/img/donate.png：' + calls.join('|'));
  assert(els.dnMsg.textContent.indexOf('已存到 相册/Pictures/ModuleUpdater-donate.png') >= 0, '保存成功应提示目标路径：' + els.dnMsg.textContent);
  els.dnClose.click();
  assert(els.dnModal.hidden === true, '关闭按钮应关闭捐赠弹层');
  // 更新全部滚动事件：下载完成→安装成功用后者替换，同一模块不重复堆叠；PENDING=0 时不显示重启按钮
  rebootPending = 0;
  els.update.click();
  await wait(45);
  assert(els.scriptEvents.innerHTML.indexOf('下载完成 · mod_a') >= 0 && els.scriptEvents.innerHTML.indexOf('下载完成 · mod_b') >= 0, '更新中应先显示下载完成：' + els.scriptEvents.innerHTML);
  await wait(120);
  assert(els.scriptEvents.innerHTML.indexOf('安装成功 · mod_a') >= 0 && els.scriptEvents.innerHTML.indexOf('下载完成 · mod_a') < 0, '安装成功应替换对应下载完成：' + els.scriptEvents.innerHTML);
  assert(els.scriptEvents.innerHTML.indexOf('下载完成 · mod_b') >= 0, '未安装完成的模块仍保留下载完成：' + els.scriptEvents.innerHTML);
  await wait(140);
  assert(els.scriptEvents.innerHTML.split('安装成功 · mod_a').length - 1 === 1 && els.scriptEvents.innerHTML.indexOf('下载完成 · mod_a') < 0, '最终事件列表同一模块只保留安装成功：' + els.scriptEvents.innerHTML);
  assert(els.rebootFab.hidden === true, '全部热安装/无待重启（PENDING=0）时不应显示重启按钮');
  rebootPending = 1;
  // 点击右下角重启按钮：调用 mu reboot，显示正在软重启并禁用按钮
  els.rebootFab.click();
  await wait(80);
  assert(calls.some(c => c.trim().endsWith("' reboot")), '点击重启按钮应调用 mu reboot：' + calls.join('|'));
  assert(els.rebootLabel.textContent === '正在软重启…' && els.rebootFab.disabled === true, '点击后应显示正在软重启：' + els.rebootLabel.textContent);
  // 后台任务丢失（poll 返回 JOB none）：连续两次后应解除忙碌并提示，不再永久卡在“检测中”
  forceStalePoll = true;
  els.check.click();
  await wait(400);
  assert(calls.some(c => c.indexOf('spawn check ') >= 0), '应已启动检查任务');
  assert(els.check.disabled === false, '任务丢失后按钮应解除禁用');
  assert(els.toast.textContent.indexOf('任务状态已丢失或已被其它操作取代') >= 0, '任务丢失应给出明确提示：' + els.toast.textContent);
  console.log('PASS ui features test');
})().catch(e => { console.error(e); process.exit(1); });
