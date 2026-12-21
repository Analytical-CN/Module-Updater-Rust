#!/usr/bin/env node
// 协议契约测试：Rust 写出格式（由 rust/src/protocol.rs 单测校对 fixture）与页面解析函数必须一致。
// 只测公开协议语义，不依赖 DOM/定时器。
const fs = require('fs');
const path = require('path');
const vm = require('vm');
const WS = path.resolve(__dirname, '..');
const html = fs.readFileSync(path.join(WS, 'webroot/index.html'), 'utf8');
const fixture = fs.readFileSync(path.join(WS, 'test/fixtures/protocol_stream.txt'), 'utf8');

function slice(fromSig, toSig) {
  const a = html.indexOf(fromSig);
  const b = html.indexOf(toSig, a + 1);
  if (a < 0 || b < 0) throw new Error('missing source slice: ' + fromSig);
  return html.slice(a, b);
}

const code = 'function n(v){ return Number(v)||0; }\n' +
  slice('function splitTsvLine', 'function updateScriptFromOut');
const ctx = { console };
vm.createContext(ctx);
vm.runInContext(code + '\nthis.api = { parseOutStream, parseOutLogs, parsePipelineProgress, parseUpdateEvents };', ctx);
const api = ctx.api;

function assert(c, m) { if (!c) throw new Error(m); }
const r = api.parseOutStream(fixture);

assert(r.logs.indexOf('开始检测') >= 0 && r.logs.indexOf('重新安装：demo_mod') >= 0 && r.logs.indexOf('下载失败：old_mod') >= 0,
  'LOG 行应解析：' + JSON.stringify(r.logs));
assert(r.logs.every(l => l.indexOf('DL\t') < 0 && l.indexOf('ZIPINSTALL') < 0), '控制行不应混入日志：' + JSON.stringify(r.logs));
assert(r.scan && r.scan.total === 3 && r.scan.upd === 2 && r.scan.err === 1, 'SCAN 计数解析失败：' + JSON.stringify(r.scan));
assert(r.dl.done === 2 && r.dl.ok === 1 && r.dl.fail === 1, 'DL 进度计数失败：' + JSON.stringify(r.dl));
assert(r.inst.done === 1 && r.inst.ok === 1 && r.inst.fail === 0, 'INSTALL 计数应忽略 START：' + JSON.stringify(r.inst));
assert(r.events.length === 2, '同一模块只保留最新状态：' + JSON.stringify(r.events));
assert(r.events[0][0] === 'demo_mod' && r.events[0][1] === true && r.events[0][2] === '安装成功',
  '安装成功应替换下载完成：' + JSON.stringify(r.events));
assert(r.events[1][0] === 'old_mod' && r.events[1][1] === false && r.events[1][2] === '下载失败',
  '下载失败事件解析失败：' + JSON.stringify(r.events));
assert(JSON.stringify(api.parseOutLogs(fixture)) === JSON.stringify(r.logs), 'parseOutLogs 应与 parseOutStream 一致');
assert(JSON.stringify(api.parseUpdateEvents(fixture)) === JSON.stringify(r.events), 'parseUpdateEvents 应与 parseOutStream 一致');
const p = api.parsePipelineProgress(fixture);
assert(JSON.stringify(p.scan) === JSON.stringify(r.scan) && JSON.stringify(p.dl) === JSON.stringify(r.dl) &&
  JSON.stringify(p.inst) === JSON.stringify(r.inst), 'parsePipelineProgress 应与 parseOutStream 一致');
console.log('PASS protocol contract test');
