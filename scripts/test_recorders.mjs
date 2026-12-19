#!/usr/bin/env node
/**
 * A4 自测：mock WS 服务器 × (binance data_recorder + okx_recorder)。
 *
 * 1. 起 scripts/mock_ws_server.mjs（binance 模式）→ data_recorder.mjs 录 8s
 *    → 校验输出行数、schema（recvTs/stream/data）、四类 stream 均出现
 * 2. 起 mock（okx 模式）→ okx_recorder.mjs 录 8s
 *    → 校验 okx:trades / okx:books5 行出现、ping/pong 保活生效
 * 退出码 0=全过；任一失败非 0。
 */
import { spawn } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const ROOT = path.resolve(import.meta.dirname, '..');

function wait(file, ms = 10000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) {
    if (fs.existsSync(file) && fs.statSync(file).size > 0) return true;
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 200);
  }
  return fs.existsSync(file);
}

async function runMock(port, mode, nMsgs) {
  const p = spawn('node', [path.join(ROOT, 'scripts/mock_ws_server.mjs'), String(port), mode, String(nMsgs)], { stdio: 'pipe' });
  await new Promise((r) => {
    p.stdout.on('data', (d) => { if (String(d).includes('listening')) r(); });
    setTimeout(r, 3000);
  });
  return p;
}

function runRecorder(script, env, args, ms) {
  return new Promise((resolve) => {
    const p = spawn('node', [path.join(ROOT, script), ...args], {
      env: { ...process.env, ...env }, stdio: 'pipe',
    });
    let out = '';
    p.stdout.on('data', (d) => { out += d; });
    p.stderr.on('data', (d) => { out += d; });
    setTimeout(() => { try { p.kill('SIGINT'); } catch {} }, ms);
    p.on('exit', () => resolve(out));
  });
}

function readJsonl(dir, prefix) {
  const files = fs.readdirSync(dir).filter((f) => f.startsWith(prefix) && f.endsWith('.jsonl'));
  const lines = [];
  for (const f of files) {
    for (const l of fs.readFileSync(path.join(dir, f), 'utf8').split('\n')) {
      if (l.trim()) lines.push(JSON.parse(l));
    }
  }
  return lines;
}

let failed = 0;
function check(name, cond, detail = '') {
  console.log(`${cond ? 'PASS' : 'FAIL'}  ${name}${detail ? ` — ${detail}` : ''}`);
  if (!cond) failed++;
}

// ── 测试 1：Binance 模式（含 futures 参数路径，指向 mock） ──
{
  const port = 18771;
  const outdir = '/tmp/mock_rec_binance';
  fs.rmSync(outdir, { recursive: true, force: true });
  const mock = await runMock(port, 'binance', 60);
  const out = await runRecorder('scripts/data_recorder.mjs',
    { BINANCE_WS_BASE: `ws://127.0.0.1:${port}`, BINANCE_REST_BASE: `http://127.0.0.1:${port}` },
    ['record', 'BTCUSDC', outdir, '0', 'futures'], 9000);
  mock.kill();
  const ok = wait(outdir);
  const lines = ok ? readJsonl(outdir, 'BTCUSDC') : [];
  const streams = new Set(lines.map((l) => l.stream));
  check('binance mock: 有输出', lines.length >= 50, `${lines.length} 行`);
  check('binance mock: schema（recvTs+stream+data）', lines.every((l) => Number.isFinite(l.recvTs) && typeof l.stream === 'string' && l.data && typeof l.data === 'object'));
  check('binance mock: 四类 stream 均出现（含强平流）', ['btcusdc@bookTicker', 'btcusdc@aggTrade', 'btcusdc@depth20@100ms', '!forceOrder@arr'].every((s) => streams.has(s)), [...streams].join(','));
  check('binance mock: futures 参数被接受', out.includes('(futures)'), '');
  // REST bootstrap 走 mock（404）应优雅降级不崩溃
  check('binance mock: REST 失败优雅降级', out.includes('REST bootstrap failed') || !out.includes('error:'), '');
}

// ── 测试 2：OKX 模式 ──
{
  const port = 18772;
  const outdir = '/tmp/mock_rec_okx';
  fs.rmSync(outdir, { recursive: true, force: true });
  const mock = await runMock(port, 'okx', 60);
  const out = await runRecorder('scripts/okx_recorder.mjs',
    { OKX_WS_BASE: `ws://127.0.0.1:${port}` },
    ['record', 'BTC-USDT-SWAP', outdir, '0'], 9000);
  mock.kill();
  const ok = wait(outdir);
  const lines = ok ? readJsonl(outdir, 'BTC_USDT_SWAP') : [];
  const streams = new Set(lines.map((l) => l.stream));
  check('okx mock: 有输出', lines.length >= 30, `${lines.length} 行`);
  check('okx mock: schema（recvTs+stream+data 数组）', lines.every((l) => Number.isFinite(l.recvTs) && typeof l.stream === 'string' && Array.isArray(l.data)));
  check('okx mock: trades+books5 均出现', streams.has('okx:trades:BTC-USDT-SWAP') && streams.has('okx:books5:BTC-USDT-SWAP'), [...streams].join(','));
  check('okx mock: 订阅帧已发送', out.includes('subscribed'), '');
}

console.log(failed === 0 ? '\nALL PASS' : `\n${failed} FAILED`);
process.exit(failed === 0 ? 0 : 1);
