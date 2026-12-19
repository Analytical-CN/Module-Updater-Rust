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
 'scanBtn','cancelScan','scanMode','scanModeDefault','scanModeQuick','scanModeFull','scanProgress','zipSearch','zipSelectAll','zipList','instBar','instInfo','installSel','moveSel','deleteSel','zipDone',
 'repoSearch','repoSearchBtn','repoMeta','repoRefresh','repoList','repoDone','mirrorTest','mirrorTestInfo','mirrorResults','customMirror','customMirrorBtn',
 'mirrorConf','mirrorSaveConf','mirrorResetConf','mirrorMsg','bootSwitch','hookSwitch','noInputSwitch',
 'heroCard','listHead','scriptPanel','scriptTitle','scriptSub','scriptBadge','scriptDone','scriptEvents','scriptLog','scriptBack',
 'readmeModal','rmTitle','rmBody','rmClose','rebootFab','rebootLabel',
 'aboutCard','supEntry','repoEntry','aboutModDualwifi','aboutModChargeBoost','aboutModTailscaled','aboutModSelf','dnModal','dnClose','dnNoMore','dnSave','dnQrImg','dnMsg',
 'modePick','modeBtn','modeBtnText','modeMenu','selfBadge','headVer','headCode'];
const els = {};
ids.forEach(function (id) { els[id] = makeEl(id); });
els.modal.hidden = true; els.logbox.hidden = true; els.doneBar.hidden = true; els.zipDone.hidden = true; els.repoDone.hidden = true;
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
let phase = 'init', token = '', pollCount = 0, repoResolved = false, forceStalePoll = false;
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
      token = cmd.trim().split(/\s+/).pop(); phase = 'repoinst'; pollCount = 0; return reply(0, 'SPAWNED\n');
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
      if (phase === 'scan') {
        if (pollCount === 1) return reply(0, 'ZIPSTATE\nphase=scanning\ntier=t1\nscanned=3\nfound=1\nskipped=2\nJOB running\n');
        return reply(0, 'ZIPS\n1\t/data/media/0/Download/My Mod.zip\tmod_a\tModule A\t1.2\t12\t2048\t100\t\t\t1\t1\nZIPSTATE\nphase=done\ntier=t1\nscanned=5\nfound=1\nskipped=4\nJOB done 0\nOUT\n');
      }
      if (phase === 'inst') return reply(0, 'INSTSTATE\nphase=done\ndone=1\ntotal=1\nok=1\nfail=0\nJOB done 0\nOUT\nLOG\tfake-installer-log\nZIPINSTALL\t1\tmod_a\tOK\nZIPDONE\t1\t0\n');
      if (phase === 'repoinst') {
        if (pollCount === 1) return reply(0, 'JOB running\nOUT\nLOG\t>> [1/4] 按音量键选择\n');
        return reply(0, 'JOB done 0\nOUT\nZIPSTATE\nLOG\t>> [1/4] 按音量键选择\nLOG\tdone\nZIPINSTALL\t0\tdemo_mod\tOK\nZIPDONE\t1\t0\n');
      }
      if (phase === 'mirtest') return reply(0, 'JOB done 0\nOUT\ngh-proxy\tOK\t123\t200\nfastgit\tFAIL\t0\tbadbody\n');
      if (phase === 'zipmove') return reply(0, 'JOB done 0\nOUT\nZIPFILE\t1\tOK\t/data/media/0/Download/modules/My Mod.zip\nZIPDONE\t1\t0\n');
      if (phase === 'zipdel') return reply(0, 'JOB done 0\nOUT\nZIPFILE\t1\tOK\t-\nZIPDONE\t1\t0\n');
      return reply(0, 'JOB none\n');
    }
    if (cmd.indexOf("' support ack") >= 0) return reply(0, 'SUPPORT_PENDING=0\n');
    if (cmd.indexOf("' support optout") >= 0) return reply(0, 'SUPPORT_OPTOUT=1\n');
    if (cmd.indexOf('ModuleUpdater-donate.png') >= 0) return reply(0, '-rw-r--r-- 1 root root 177416 2026-12-19 06:00 /sdcard/Pictures/ModuleUpdater-donate.png\n');
    if (cmd.indexOf("' reboot-info") >= 0) return reply(0, 'REBOOT=soft\nDETECTED=1\nPENDING=1\n');
    if (cmd.indexOf("' reboot") >= 0) return reply(0, 'REBOOT=soft\n');
    if (cmd.indexOf("' mirrors open ") >= 0) {
      if (cmd.indexOf('https://github.com/Analytical-CN/DualWifi') >= 0) return reply(0, 'https://gh-proxy.com/https://github.com/Analytical-CN/DualWifi\n');
      return reply(0, 'https://xsadwsd.kdns.fr/https://github.com/Analytical-CN\n');
    }
    if (cmd.indexOf("' repo list") >= 0) return reply(0,
      'dualwifi\t双频并联\tv1.47\tAnalytical_CN\t0\t2026-12-19\t0\t双 WiFi\t\t\t\t\tlocal\n' +
      'charge_boost\tCharge Boost\tv1.0.0\tAnalytical_CN\t0\t2026-12-19\t0\t亮屏快充\t\t\t\t\tlocal\n' +
      'tailscaled-next\tTailscaled Next\tbeta1001\tAnalytical_CN\t0\t2026-12-19\t0\tTailscale\t\t\t\t\tlocal\n' +
      'demo_mod\t演示模块\tv2.0\tA,B\t42\t2026-12-18T00:00:00Z\t0\t一行简介\t1.0\t5\t1.1\t6\n' +
      'adaptive_module_hub\tModule Updater\tbeta1003\tAnalytical_CN\t0\t2026-12-19\t0\t本模块简介\t\t\t\t\tlocal\n');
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
  els.instLocalTab.click();
  await wait(350);
  assert(calls.some(c => c.indexOf('spawn scan-zips t1,t2 ') >= 0), '切到本地安装应发起 t1,t2 扫描：' + calls.join('|'));
  assert(els.zipList.innerHTML.indexOf('Module A') >= 0, '应渲染扫描结果');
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
  els.modalAction = null;
  els.mUpdate.click();
  await wait(150);
  assert(calls.some(c => c.indexOf('spawn install-zips 1 ') >= 0), '确认后应批量安装：' + calls.join('|'));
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
  assert(els.repoMeta.textContent.indexOf('索引 5 个模块（官方 1 · 本地 4）') >= 0, '仓库计数文案应区分官方/本地索引：' + els.repoMeta.textContent);
  {
    const ht = els.repoList.innerHTML;
    const posDw = ht.indexOf('双频并联'), posDemo = ht.indexOf('演示模块'), posSelf = ht.indexOf('Module Updater');
    assert(posDw >= 0 && posDemo > posDw && posSelf > posDemo, '仓库列表应保持后端顺序：本地索引在前、官方居中、本模块自身置末：' + [posDw, posDemo, posSelf].join('/'));
  }
  const n2 = calls.length;
  els.repoSearch.value = 'xyz无'; els.repoSearch.dispatch('input', {});
  await wait(140);
  assert(calls.length === n2 && els.repoList.innerHTML.indexOf('没有匹配的模块') >= 0, '仓库筛选零调用且空态');
  els.repoSearch.value = '演示'; els.repoSearch.dispatch('input', {});
  await wait(140);
  // 点击安装 → 立即确认弹窗（展示已装/待重启）→ repo-install（不再先阻塞 resolve）
  els.repoList.dispatch('click', { target: { getAttribute: () => 'demo_mod', parentNode: els.repoList } });
  await wait(40);
  assert(els.modal.hidden === false && els.mBody.innerHTML.indexOf('待重启 1.1') >= 0 && els.mBody.innerHTML.indexOf('官方索引') >= 0, '仓库确认框应展示状态与来源');
  assert(els.mUpdate.textContent === '确认重装', '已装/待重启时按钮应为确认重装');
  assert(!calls.some(c => c.indexOf("' repo resolve") >= 0), '确认前不应先调 repo resolve');
  els.mUpdate.click();
  await wait(40);
  assert(calls.some(c => c.indexOf('spawn repo-install demo_mod ') >= 0), '确认后应启动 repo-install');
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
  // 设置页：镜像测速调用一次且不阻塞
  await wait(50);
  els.tabSettings.click();
  const n3 = calls.length;
  await wait(300);
  assert(calls.length === n3, '设置页打开零调用');
  // 镜像测试走 spawn+poll 后台任务，不阻塞 WebView；结果时间显示绝对日期时分
  els.mirrorTest.click();
  await wait(260);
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
