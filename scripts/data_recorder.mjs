#!/usr/bin/env node
/**
 * TICKET-0 数据采集器（Node 实现）
 *
 * 背景：本机网络对 tokio-tungstenite/native-tls 的入向流量存在秒级节流（实测 E 滞后
 * 线性累积至 20s+），rustls 握手被中间盒掐断；Node 的 TLS 指纹全速通行（p50 <300ms）。
 * 故采集用 Node，回放/统计/评估用 Rust（examples/data_recorder.rs stats、signal_eval_demo），
 * JSONL 格式完全一致：{"recvTs":<ms>,"stream":"...","data":{...}}
 *
 * 用法：
 *   node scripts/data_recorder.mjs record BTCUSDT ./data 240        # 240 分钟后自动停止
 *   node scripts/data_recorder.mjs record BTCUSDT ./data            # Ctrl-C 停止
 *
 * 流：bookTicker + depth20@100ms + depth@100ms(diff) + aggTrade
 * 特性：按小时轮转文件、指数退避重连、30s 进度报告、recvTs 本地接收时间戳
 */
import fs from 'node:fs';
import path from 'node:path';

const DEFAULT_WS_BASE_SPOT = 'wss://data-stream.binance.vision';
const DEFAULT_REST_BASE_SPOT = 'https://data-api.binance.vision';
const DEFAULT_WS_BASE_FUT = 'wss://fstream.binance.com';
const DEFAULT_REST_BASE_FUT = 'https://fapi.binance.com';
const args = process.argv.slice(2);
const mode = args[0];

function nowMs() { return Date.now(); }

class RotatingWriter {
  constructor(dir, symbol) {
    this.dir = dir;
    this.symbol = symbol;
    this.hour = null;
    this.fd = null;
    this.lines = 0;
    this.bytes = 0;
    fs.mkdirSync(dir, { recursive: true });
  }
  writeLine(tsMs, stream, data) {
    const hour = Math.floor(tsMs / 3600000);
    if (this.fd === null || hour !== this.hour) {
      if (this.fd !== null) fs.closeSync(this.fd);
      const file = path.join(this.dir, `${this.symbol}_${hour}.jsonl`);
      this.fd = fs.openSync(file, 'a');
      this.hour = hour;
      console.log(`[rotate] writing ${file}`);
    }
    const line = `{"recvTs":${tsMs},"stream":${JSON.stringify(stream)},"data":${data}}\n`;
    fs.writeSync(this.fd, line);
    this.lines++;
    this.bytes += line.length;
  }
  close() { if (this.fd !== null) fs.closeSync(this.fd); }
}

async function fetchRestSnapshot(writer, symbol, market) {
  // REST 全深度快照引导（修 WS-only 深层盲区，见 SPEC P2-5 验收）：
  // 写为 <sym>@depthRest 行（spot limit=5000 / futures limit=1000），下游按快照处理
  const restBase = process.env.BINANCE_REST_BASE ||
    (market === 'futures' ? DEFAULT_REST_BASE_FUT : DEFAULT_REST_BASE_SPOT);
  const depthPath = market === 'futures' ? '/fapi/v1/depth?symbol=' : '/api/v3/depth?symbol=';
  const limit = market === 'futures' ? 1000 : 5000;
  const url = `${restBase}${depthPath}${symbol}&limit=${limit}`;
  try {
    const resp = await fetch(url);
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const depth = await resp.json();
    if (!depth.lastUpdateId || !depth.bids) throw new Error('malformed depth payload');
    writer.writeLine(Date.now(), `${symbol.toLowerCase()}@depthRest`, JSON.stringify(depth));
    console.log(`[bootstrap] REST depth snapshot written (lastUpdateId=${depth.lastUpdateId}, ${depth.bids.length}+${depth.asks.length} levels)`);
  } catch (e) {
    console.error(`[${Date.now()}] REST bootstrap failed (continuing WS-only): ${e.message}`);
  }
}

async function fetchOoi(writer, symbol) {
  // 持仓量轮询（futures）：写 {"openInterest":..,"symbol":..,"time":..}
  const restBase = process.env.BINANCE_REST_BASE || DEFAULT_REST_BASE_FUT;
  const url = `${restBase}/fapi/v1/openInterest?symbol=${symbol}`;
  try {
    const resp = await fetch(url);
    if (!resp.ok) throw new Error(`HTTP ${resp.status}`);
    const oi = await resp.json();
    if (!oi.openInterest) throw new Error('malformed OI payload');
    writer.writeLine(Date.now(), `${symbol.toLowerCase()}@openInterest`, JSON.stringify(oi));
  } catch (e) {
    console.error(`[${Date.now()}] OI poll failed: ${e.message}`);
  }
}

async function record(symbol, outdir, minutes, market = 'spot') {
  const wsBase = process.env.BINANCE_WS_BASE ||
    (market === 'futures' ? DEFAULT_WS_BASE_FUT : DEFAULT_WS_BASE_SPOT);
  const sym = symbol.toLowerCase();
  // 2026-12 官方路由拆分（Important WebSocket Change Notice — Base URL Split & Migration，
  // last modified 2026-12-18）：/public = bookTicker、!bookTicker、@depth、@depth<levels>；
  // /market = aggTrade、markPrice、kline、!forceOrder@arr；/private。
  // 未路由连接只推 public 流（旧 URL 2026-04-23 下线）→ futures 必须按流量类型开两条路由连接。
  // BINANCE_WS_ROUTES=legacy 保留旧单连接行为（回退开关）。
  const dual = market === 'futures' && process.env.BINANCE_WS_ROUTES !== 'legacy';
  const routes = dual ? [
    { name: 'public', streams: `${sym}@bookTicker/${sym}@depth20@100ms/${sym}@depth@100ms`,
      base: process.env.BINANCE_WS_BASE_PUBLIC || wsBase, snapshot: true },
    { name: 'market', streams: `${sym}@aggTrade/${sym}@markPrice@1s/!forceOrder@arr`,
      base: process.env.BINANCE_WS_BASE_MARKET || wsBase, snapshot: false },
  ] : [{
    name: 'legacy',
    streams: market === 'futures'
      ? `${sym}@bookTicker/${sym}@depth20@100ms/${sym}@depth@100ms/${sym}@aggTrade/${sym}@markPrice@1s/!forceOrder@arr`
      : `${sym}@bookTicker/${sym}@depth20@100ms/${sym}@depth@100ms/${sym}@aggTrade`,
    base: wsBase, snapshot: true,
  }];

  const writer = new RotatingWriter(outdir, symbol);
  const t0 = nowMs();
  const deadline = minutes ? t0 + minutes * 60_000 : Infinity;
  const counts = {};
  let lastFlush = nowMs(), lastReport = nowMs(), lastOiPoll = 0;

  const urls = routes.map(r => `${r.base}${r.name === 'legacy' ? '' : '/' + r.name}/stream?streams=${r.streams}`);
  console.log(`recording (${market}${dual ? ' dual-route public+market' : ' single'}) -> ${outdir}/${symbol}_HOUR.jsonl`);
  urls.forEach(u => console.log(`endpoint: ${u}`));

  async function runRoute(route, url) {
    let backoff = 10000;
    while (nowMs() < deadline) {
      let ws;
      try {
        ws = new WebSocket(url);
      } catch (e) {
        console.error(`[${nowMs()}] [${route.name}] ws construct error: ${e.message}`);
        await sleep(backoff); backoff = Math.min(backoff * 2, 30000); continue;
      }
      const closed = new Promise((res) => { ws.onclose = () => res(); ws.onerror = () => {}; });
      const stopped = new Promise((res) => {
        ws.onmessage = (e) => {
          const ts = nowMs();
          let m;
          try { m = JSON.parse(e.data); } catch { return; }
          if (m && m.stream && m.data) {
            writer.writeLine(ts, m.stream, JSON.stringify(m.data));
            counts[m.stream] = (counts[m.stream] || 0) + 1;
          }
          if (nowMs() >= deadline) { try { ws.close(1000); } catch {} res(); }
          if (nowMs() - lastFlush > 5000) { fs.fsyncSync(writer.fd); lastFlush = nowMs(); }
          if (nowMs() - lastReport > 30000) { report(counts, writer, t0); lastReport = nowMs(); }
          // futures：60s 轮询 OI（两条连接共享节流，写为 <sym>@openInterest 行）
          if (market === 'futures' && nowMs() - lastOiPoll > 60_000) {
            lastOiPoll = nowMs();
            fetchOoi(writer, symbol).catch(() => {});
          }
        };
      });
      console.log(`[${nowMs()}] [${route.name}] connected`);
      if (route.snapshot) await fetchRestSnapshot(writer, symbol, market);
      await Promise.race([closed, stopped, sleepUntil(deadline)]);
      try { ws.close(); } catch {}
      if (nowMs() >= deadline) break;
      console.log(`[${nowMs()}] [${route.name}] reconnecting in ${backoff}ms (recorded ${writer.lines} lines, ${(writer.bytes / 1e6).toFixed(1)} MB)`);
      await sleep(backoff); backoff = Math.min(backoff * 2, 60000);
    }
  }

  await Promise.all(routes.map((r, i) => runRoute(r, urls[i])));
  writer.close();
  report(counts, writer, t0);
  console.log(`done: ${writer.lines} lines, ${(writer.bytes / 1e6).toFixed(1)} MB -> ${outdir}/`);
}

function report(counts, writer, t0) {
  const secs = Math.max((nowMs() - t0) / 1000, 1e-9);
  const total = Object.values(counts).reduce((a, b) => a + b, 0);
  console.error(`[t=${secs.toFixed(0)}s] ${writer.lines} lines (${(total / secs).toFixed(1)}/s, ${(writer.bytes / 1e6).toFixed(1)} MB): ${Object.entries(counts).map(([k, v]) => `${k}=${v}`).join(' ')}`);
}

function sleep(ms) { return new Promise((r) => setTimeout(r, ms)); }
// 注意：setTimeout(…, Infinity) 在 Node 中被钳为 1ms 立即触发——无限期必须直接挂起
function sleepUntil(ts) { return new Promise((r) => { if (ts === Infinity) return; setTimeout(r, Math.max(0, ts - nowMs())); }); }

if (mode === 'record') {
  const symbol = args[1] || 'BTCUSDT';
  const outdir = args[2] || './data';
  const minutes = args[3] ? parseInt(args[3], 10) : null;
  const market = args[4] || 'spot'; // spot | futures（fstream/fapi，永续 USDC 录制用）
  if (minutes !== null && (isNaN(minutes) || minutes < 0)) {
    console.error(`invalid minutes arg '${args[3]}': must be a non-negative integer`);
    process.exit(1);
  }
  if (market !== 'spot' && market !== 'futures') {
    console.error(`invalid market '${market}': must be spot or futures`);
    process.exit(1);
  }
  process.on('SIGINT', () => { console.log('interrupted, exiting'); process.exit(0); });
  record(symbol, outdir, minutes, market).catch((e) => { console.error('record error:', e); process.exit(1); });
} else {
  console.error('usage: node scripts/data_recorder.mjs record <SYMBOL> <outdir> [minutes] [spot|futures]');
  console.error('       futures 例：node scripts/data_recorder.mjs record BTCUSDC ./data_fut 0 futures');
  console.error('       (stats 用 Rust 端: cargo run --example data_recorder -- stats <files...>)');
  process.exit(1);
}
