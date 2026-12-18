/* 四段式自动处理选项的 WebUI 行为回归测试（Node，无浏览器）。
 * 用法：node test/ui_options_test.js
 * 用最小 DOM 桩 + 模拟 ksu.exec 跑真实 webroot/index.html 内联脚本。
 */
'use strict';
const fs = require('fs');
const path = require('path');
const vm = require('vm');

const HTML = fs.readFileSync(path.join(__dirname, '..', 'webroot', 'index.html'), 'utf8');
const m = HTML.match(/<script>([\s\S]*?)<\/script>/);
if (!m) throw new Error('index.html 中未找到内联脚本');
const CODE = m[1];

function makeEl(id) {
  const listeners = {};
  return {
    id: id, textContent: '', innerHTML: '', className: '', disabled: false, hidden: false,
    value: 'auto', attrs: {}, listeners: listeners,
    addEventListener: function (t, f) { (listeners[t] = listeners[t] || []).push(f); },
    setAttribute: function (k, v) { this.attrs[k] = String(v); },
    getAttribute: function (k) { return this.attrs[k] == null ? null : this.attrs[k]; },
    click: function () { (listeners.click || []).forEach(function (f) { f(); }); }
  };
}
function makeDoc() {
  const els = {};
  const ids = ['list', 'listInfo', 'num', 'heroTitle', 'heroSub', 'dot', 'check', 'update',
    'mode', 'save', 'logbox', 'log', 'toast', 'optSeg', 'optDesc', 'modal', 'mBody', 'mLater', 'mUpdate',
    'doneBar','heroCard','listHead','scriptPanel','scriptTitle','scriptSub','scriptBadge','scriptDone','scriptEvents','scriptLog','scriptBack'];
  ids.forEach(function (id) { els[id] = makeEl(id); });
  els.modal.hidden = true;
  els.logbox.hidden = true;
  els.doneBar.hidden = true;
  els.optDesc.textContent = '';
  // optSeg 内部的四个分段按钮
  const seg = [];
  ['0', '1', '2', '3'].forEach(function (v) {
    const b = makeEl('seg' + v);
    b.attrs['data-v'] = v;
    seg.push(b);
  });
  els.optSeg.querySelectorAll = function (sel) { return sel === '[data-v]' ? seg : []; };
  return {
    els: els, seg: seg,
    querySelector: function (sel) { return sel.charAt(0) === '#' ? els[sel.slice(1)] : null; }
  };
}

const MOD_UPDATE = 'MOD\tmu_test\tTest Module\t1.0\t1\t2.0\t2\tdirect\tupdate\n';
const STATUS = 'MODE=auto\nOPT=%OPT%\nphase=done\ndone=1\ntotal=1\nupd=1\nerr=0\ninst=0\nfail=0\nstg=0\nts=' + Math.floor(Date.now() / 1000) + '\nMODS\n' + MOD_UPDATE;

function runScenario(cfg, cb) {
  const dom = makeDoc();
  const calls = [];
  const window = {};
  let opted = cfg.opt || 0;
  let jobKind = null, jobStart = 0, pollN = 0;
  function nowSec() { return Math.floor(Date.now() / 1000); }
  function jobSnapshot() {
    const out = jobKind === 'check' ? (cfg.checkOut || '') : (cfg.updateOut || '');
    return 'phase=done\ndone=1\ntotal=1\nupd=1\nerr=0\ninst=0\nfail=0\nstg=0\nts=' + nowSec() +
      '\nSTREAM\nJOB done 0\nOUT\n' + out;
  }
  window.ksu = { exec: function (cmd, _opt, cbName) {
    calls.push(cmd);
    function reply(no, out, err) {
      setTimeout(function () {
        if (typeof window[cbName] === 'function') window[cbName](no, out || '', err || '');
      }, 0);
    }
    if (cmd.indexOf("' status") >= 0) {
      reply(0, STATUS.replace('%OPT%', String(cfg.opt == null ? 0 : cfg.opt)));
    } else if (cmd.indexOf("' spawn ") >= 0) {
      if (cmd.indexOf(' check ') >= 0) jobKind = 'check';
      else if (cmd.indexOf(' update ') >= 0) jobKind = 'update';
      jobStart = Date.now(); pollN = 0;
      setTimeout(function () { reply(0, 'SPAWNED\n'); }, 0);
    } else if (cmd.indexOf("' poll") >= 0) {
      if (cfg.pollFail) { pollN++; setTimeout(function () { reply(1, '', 'poll fail'); }, 0); return; }
      const running = cfg.watchOut && (pollN === 0 || (cfg.checkDelay && (Date.now() - jobStart) < cfg.checkDelay));
      pollN++;
      const snap = running ? (cfg.watchOut + 'JOB running\n') : jobSnapshot();
      setTimeout(function () { reply(0, snap); }, 0);
    } else if (cmd.indexOf("' options set ") >= 0) {
      if (cfg.optFail) reply(1, '', '写入失败');
      else {
        opted = Number(cmd.trim().split(/\s+/).pop());
        reply(0, 'OPT=' + opted + '\n');
      }
    } else if (cmd.indexOf('cat ') === 0) {
      reply(0, '');
    } else {
      reply(0, '');
    }
  } };
  vm.runInNewContext(CODE, {
    window: window, document: dom.querySelector ? { querySelector: dom.querySelector } : dom,
    setTimeout: setTimeout, clearTimeout: clearTimeout, Date: Date, Math: Math,
    Number: Number, String: String, console: console
  });
  if (cfg.onReady) cfg.onReady(dom.els, dom.seg);
  setTimeout(function () { cb(calls, dom.els, dom.seg, window); }, 80);
}

let index = 0;
const cases = [];
function test(name, fn) { cases.push({ name: name, fn: fn }); }
function assert(cond, msg) { if (!cond) throw new Error(msg); }

test('默认关闭：打开页面只读状态，不触发 check/update', function (cb) {
  runScenario({ opt: 0 }, function (calls, els, seg) {
    assert(!calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' check ') >= 0; }), '不应启动检查任务');
    assert(!calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' update ') >= 0; }), '不应启动更新任务');
    assert(seg[0].attrs['aria-checked'] === 'true', '默认应选中「关闭」');
    assert(els.optDesc.textContent.indexOf('关闭') === 0, '说明应显示关闭');
    cb();
  });
});

test('仅检查：打开页面自动 check，不弹窗、不自动更新', function (cb) {
  runScenario({
    opt: 1,
    checkOut: 'BEGIN\t1\t1\t0\t0\t1\n' + MOD_UPDATE + 'END\n'
  }, function (calls, els, seg) {
    assert(calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' check ') >= 0; }), '应启动检查任务');
    assert(!calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' update ') >= 0; }), '仅检查不应自动更新');
    assert(els.modal.hidden === true, '仅检查不应弹确认框');
    assert(seg[1].attrs['aria-checked'] === 'true', '应选中「仅检查」');
    assert(els.optDesc.textContent.indexOf('仅检查') === 0, '说明应显示仅检查');
    cb();
  });
});

test('弹窗询问：打开页面自动 check，命中更新弹窗且不自动更新', function (cb) {
  runScenario({
    opt: 2,
    checkOut: 'BEGIN\t1\t1\t0\t0\t1\n' + MOD_UPDATE + 'END\n'
  }, function (calls, els, seg) {
    assert(calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' check ') >= 0; }), '应启动检查任务');
    assert(!calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' update ') >= 0; }), '不应自动启动更新任务');
    assert(els.modal.hidden === false, '命中更新应弹出确认框');
    assert(els.mBody.textContent.indexOf('发现 1 个可更新模块') >= 0, '弹窗文案不对');
    assert(seg[2].attrs['aria-checked'] === 'true', '应选中「弹窗询问」');
    cb();
  });
});

test('弹窗询问：无更新保持静默（不弹窗、不 toast）', function (cb) {
  runScenario({
    opt: 2,
    checkOut: 'BEGIN\t1\t0\t1\t0\t1\nEND\n'
  }, function (calls, els) {
    assert(calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' check ') >= 0; }), '应启动检查任务');
    assert(els.modal.hidden === true, '无更新不应弹窗');
    assert(els.toast.textContent === '', '无更新不应 toast');
    cb();
  });
});

test('自动安装：打开页面直接 update，不先 check', function (cb) {
  runScenario({
    opt: 3,
    updateOut: 'SCAN\t1\t1\t0\t0\n' + MOD_UPDATE + 'DONE\t1\t1\t1\t0\nBADGE\t0\nSTG\t0\n'
  }, function (calls, els, seg) {
    assert(calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' update silent ') >= 0; }), '自动安装应以静默模式启动更新任务：' + calls.join('|'));
    assert(!calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' check ') >= 0; }), '不应先启动检查任务');
    assert(els.modal.hidden === true, '自动安装不应弹确认框');
    assert(seg[3].attrs['aria-checked'] === 'true', '应选中「自动安装」');
    cb();
  });
});

test('自动安装：无更新静默结束（不 toast）', function (cb) {
  runScenario({
    opt: 3,
    updateOut: 'SCAN\t1\t0\t0\t0\nDONE\t1\t1\t0\t0\nBADGE\t0\nSTG\t0\n'
  }, function (calls, els) {
    assert(calls.some(function (c) { return c.indexOf("' spawn ") >= 0 && c.indexOf(' update ') >= 0; }), '应启动更新任务');
    assert(els.toast.textContent === '', '无更新不应 toast');
    cb();
  });
});

test('点击分段按钮：保存到 options.sh，失败时回退选中项', function (cb) {
  runScenario({ opt: 0 }, function (calls, els, seg) {
    seg[1].click();
    setTimeout(function () {
      assert(calls.some(function (c) { return c === "'/data/adb/modules/adaptive_module_hub/scripts/mu' options set 1"; }),
        '应调用 options set 1；实际调用：' + calls.join(' | '));
      assert(seg[1].attrs['aria-checked'] === 'true', '成功后应选中弹窗询问');
      assert(seg[0].attrs['aria-checked'] === 'false', '关闭应取消选中');
      assert(els.optDesc.textContent.indexOf('仅检查') === 0, '说明应更新为仅检查');
      cb();
    }, 40);
  });
});

test('点击分段按钮：保存失败回退原选中项', function (cb) {
  runScenario({ opt: 0, optFail: true }, function (calls, els, seg) {
    seg[2].click();
    setTimeout(function () {
      assert(seg[0].attrs['aria-checked'] === 'true', '失败应回到关闭');
      assert(seg[2].attrs['aria-checked'] === 'false', '失败不应选中弹窗询问');
      assert(els.optDesc.textContent.indexOf('关闭') === 0, '说明应保持关闭');
      assert(els.toast.textContent === '保存选项失败', '应提示保存失败');
      cb();
    }, 40);
  });
});

test('流式检查：模块完成一个显示一个，结束后出现完成横幅', function (cb) {
  const now = Math.floor(Date.now() / 1000);
  const watch = 'phase=checking\ndone=1\ntotal=2\nupd=1\nerr=0\nstg=0\nts=' + now +
    '\nSTREAM\nm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate\n';
  let done = false;
  runScenario({
    opt: 0,
    watchOut: watch,
    checkDelay: 90,
    checkOut: 'BEGIN\t2\t1\t0\t0\t2\n' +
      'MOD\tm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate\n' +
      'MOD\tm2\tMod2\t1.0\t1\t1.0\t1\tdirect\tlatest\nEND\n',
    onReady: function (els) { els.check.click(); }
  }, function (calls, els) {
    // 流式阶段：已完成的 m1 先出现，仍在工作中，横幅隐藏
    assert(els.list.innerHTML.indexOf('Mod1') >= 0, '流式阶段应先显示已完成的模块');
    assert(els.list.innerHTML.indexOf('正在检查') >= 0, '工作中应有进行中提示');
    assert(els.doneBar.hidden === true, '未结束不应显示完成横幅');
    setTimeout(function () {
      assert(els.list.innerHTML.indexOf('Mod2') >= 0, '结束后应显示完整模块列表');
      assert(els.list.innerHTML.indexOf('正在检查') < 0, '结束后应移除进行中提示');
      assert(els.doneBar.hidden === false, '结束后应显示完成横幅');
      assert(els.doneBar.innerHTML.indexOf('检查完成') >= 0, '横幅应含检查完成文案');
      assert(els.doneBar.innerHTML.indexOf('用时') >= 0, '横幅应显示耗时');
      if (!done) { done = true; cb(); }
    }, 120);
  });
});

test('慢任务无进展：轮询退避，不按 100ms 固定频率反复 fork', function (cb) {
  const now = Math.floor(Date.now() / 1000);
  const watch = 'phase=checking\ndone=1\ntotal=2\nupd=1\nerr=0\nstg=0\nts=' + now +
    '\nSTREAM\nm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate\n';
  runScenario({
    opt: 0,
    watchOut: watch,
    checkDelay: 700,
    checkOut: 'BEGIN\t2\t1\t0\t0\t2\n' +
      'MOD\tm1\tMod1\t1.0\t1\t2.0\t2\tdirect\tupdate\n' +
      'MOD\tm2\tMod2\t1.0\t1\t1.0\t1\tdirect\tlatest\nEND\n',
    onReady: function (els) { els.check.click(); }
  }, function (calls, els) {
    // 固定 100ms 时 700ms 任务内约 7 次；退避后应更少
    const early = calls.filter(function (c) { return c.indexOf("' poll") >= 0; }).length;
    setTimeout(function () {
      const polls = calls.filter(function (c) { return c.indexOf("' poll") >= 0; }).length;
      assert(polls <= 7, '轮询未退避：poll 调用 ' + polls + ' 次（固定间隔约 7 次）');
      assert(polls >= 2, '轮询过于稀疏：' + polls + ' 次');
      assert(els.list.innerHTML.indexOf('Mod2') >= 0, '结束后应显示完整列表');
      assert(els.doneBar.hidden === false && els.doneBar.innerHTML.indexOf('检查完成') >= 0, '结束后应有完成横幅');
      cb();
    }, 1000);
    void early;
  });
});

test('poll 失败时退避重试，不打满固定频率', function (cb) {
  runScenario({
    opt: 0, pollFail: true,
    onReady: function (els) { els.check.click(); }
  }, function (calls) {
    setTimeout(function () {
      const polls = calls.filter(function (c) { return c.indexOf("' poll") >= 0; }).length;
      // 固定 100ms 时 400ms 内约 4 次；失败退避后 ≤3 次
      assert(polls >= 1, '应至少轮询一次');
      assert(polls <= 3, '失败未退避：poll 调用 ' + polls + ' 次');
      cb();
    }, 400);
  });
});

test('自动安装无更新：保持无 toast，但结束横幅可见', function (cb) {
  runScenario({
    opt: 3,
    updateOut: 'SCAN\t1\t0\t0\t0\nDONE\t1\t1\t0\t0\nBADGE\t0\nSTG\t0\n'
  }, function (calls, els) {
    assert(els.toast.textContent === '', '自动模式无更新不应 toast');
    assert(els.scriptDone.hidden === false, '结束后统一安装脚本页应显示完成横幅');
    assert(els.scriptDone.innerHTML.indexOf('检查完成') >= 0, '横幅应提示检查完成');
    cb();
  });
});

(function next(i) {
  if (i >= cases.length) { console.log('PASS ' + cases.length + ' scenarios'); process.exit(0); }
  const c = cases[i];
  c.fn(function () {
    setTimeout(function () {
      try { console.log('ok - ' + c.name); next(i + 1); }
      catch (e) { console.error('FAIL - ' + c.name + '\n' + (e && e.stack || e)); process.exit(1); }
    }, 0);
  });
})(0);
