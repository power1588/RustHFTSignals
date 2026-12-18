#!/usr/bin/env node
/**
 * A4 (SPEC_MAKER_V2): OKX 公共行情采集器（lead-lag 参照市场，只录不下单）。
 *
 * 协议：wss://ws.okx.com:8443/ws/v5/public（订阅制，服务器 ~30s 发文本 "ping"，回 "pong"）
 * 通道：trades + books5（instId 可配置，默认 BTC-USDT-SWAP）
 * 输出：与 Binance recorder 同 schema 的 JSONL：
 *   {"recvTs":<ms>,"stream":"okx:<channel>:<instId>","data":[...原始数组...]}
 * 特性：小时轮转、指数退避重连、30s 进度报告（与 data_recorder.mjs 一致）
 * 环境覆盖：OKX_WS_BASE（mock 测试用）
 *
 * 用法：node scripts/okx_recorder.mjs record BTC-USDT-SWAP ./okx_data [minutes]
 */
import fs from 'node:fs';
import path from 'node:path';

const DEFAULT_WS_BASE = 'wss://ws.okx.com:8443/ws/v5/public';
const args = process.argv.slice(2);
const mode = args[0];

function nowMs() { return Date.now(); }

class RotatingWriter {
  constructor(dir, tag) {
    this.dir = dir; this.tag = tag; this.hour = null; this.fd = null;
    this.lines = 0; this.bytes = 0;
    fs.mkdirSync(dir, { recursive: true });
  }
  writeLine(tsMs, stream, data) {
    const hour = Math.floor(tsMs / 3600000);
    if (this.fd === null || hour !== this.hour) {
      if (this.fd !== null) fs.closeSync(this.fd);
      const file = path.join(this.dir, `${this.tag}_${hour}.jsonl`);
      this.fd = fs.openSync(file, 'a'); this.hour = hour;
      console.log(`[rotate] writing ${file}`);
    }
    const line = `{"recvTs":${tsMs},"stream":${JSON.stringify(stream)},"data":${JSON.stringify(data)}}\n`;
    fs.writeSync(this.fd, line);
    this.lines++; this.bytes += line.length;
  }
  close() { if (this.fd !== null) fs.closeSync(this.fd); }
}

async function record(instId, outdir, minutes) {
  const wsBase = process.env.OKX_WS_BASE || DEFAULT_WS_BASE;
  const writer = new RotatingWriter(outdir, instId.replace(/-/g, '_'));
  const t0 = nowMs();
  const deadline = minutes ? t0 + minutes * 60_000 : Infinity;
  const counts = {};
  let lastFlush = nowMs(), lastReport = nowMs(), backoff = 10000;

  console.log(`recording okx trades+books5 ${instId} -> ${outdir}/`);
  console.log(`endpoint: ${wsBase}`);

  while (nowMs() < deadline) {
    let ws;
    try { ws = new WebSocket(wsBase); } catch (e) {
      console.error(`[${nowMs()}] ws construct error: ${e.message}`);
      await sleep(backoff); backoff = Math.min(backoff * 2, 30000); continue;
    }
    const closed = new Promise((res) => { ws.onclose = () => res(); ws.onerror = () => {}; });
    const stopped = new Promise((res) => {
      ws.onopen = () => {
        ws.send(JSON.stringify({ op: 'subscribe', args: [
          { channel: 'trades', instId },
          { channel: 'books5', instId },
        ] }));
        console.log(`[${nowMs()}] connected, subscribed`);
      };
      ws.onmessage = (e) => {
        const ts = nowMs();
        const raw = typeof e.data === 'string' ? e.data : '';
        if (raw === 'ping') { ws.send('pong'); return; } // 保活
        let m;
        try { m = JSON.parse(raw); } catch { return; }
        if (m && m.arg && m.arg.channel && Array.isArray(m.data)) {
          const stream = `okx:${m.arg.channel}:${m.arg.instId}`;
          writer.writeLine(ts, stream, m.data);
          counts[stream] = (counts[stream] || 0) + m.data.length;
        }
        if (nowMs() >= deadline) { try { ws.close(1000); } catch {} res(); }
        if (nowMs() - lastFlush > 5000 && writer.fd) { fs.fsyncSync(writer.fd); lastFlush = nowMs(); }
        if (nowMs() - lastReport > 30000) { report(counts, writer, t0); lastReport = nowMs(); }
      };
    });
    await Promise.race([closed, stopped, sleepUntil(deadline)]);
    try { ws.close(); } catch {}
    if (nowMs() >= deadline) break;
    console.log(`[${nowMs()}] reconnecting in ${backoff}ms (${writer.lines} lines, ${(writer.bytes / 1e6).toFixed(1)} MB)`);
    await sleep(backoff); backoff = Math.min(backoff * 2, 60000);
  }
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
// setTimeout(…, Infinity) 在 Node 中被钳为 1ms 立即触发——无限期必须直接挂起
function sleepUntil(ts) { return new Promise((r) => { if (ts === Infinity) return; setTimeout(r, Math.max(0, ts - nowMs())); }); }

if (mode === 'record') {
  const instId = args[1] || 'BTC-USDT-SWAP';
  const outdir = args[2] || './okx_data';
  const minutes = args[3] ? parseInt(args[3], 10) : null;
  process.on('SIGINT', () => { console.log('interrupted, exiting'); process.exit(0); });
  record(instId, outdir, minutes).catch((e) => { console.error('record error:', e); process.exit(1); });
} else {
  console.error('usage: node scripts/okx_recorder.mjs record <INST_ID> <outdir> [minutes]');
  console.error('       instId 例：BTC-USDT-SWAP（只录公共行情，不下单）');
  process.exit(1);
}
