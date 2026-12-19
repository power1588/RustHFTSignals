#!/usr/bin/env node
/**
 * A4: 依赖零的 mock WebSocket 服务器（recorder 自测用）。
 *
 * 用法：node scripts/mock_ws_server.mjs <port> <mode> [n_msgs]
 *   mode=binance：接受连接后按 100ms 间隔推送 combined-stream 帧
 *     {"stream":"btcusdc@aggTrade","data":{...}}（bookTicker/aggTrade/depth 交替）
 *   mode=okx：等待订阅帧（{"op":"subscribe",...}），之后按 100ms 推送
 *     {"arg":{"channel":"trades","instId":"BTC-USDT-SWAP"},"data":[{...}]}，
 *     收到文本 "ping" 回 "pong"
 * 推送 n_msgs（默认 50）后主动关闭连接并退出。
 */
import crypto from 'node:crypto';
import http from 'node:http';
import { setTimeout as sleep } from 'node:timers/promises';

const port = parseInt(process.argv[2], 10);
const mode = process.argv[3] || 'binance';
const nMsgs = parseInt(process.argv[4], 10) || 50;

const GUID = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

function frame(text) {
  const payload = Buffer.from(text, 'utf8');
  const len = payload.length;
  let header;
  if (len < 126) {
    header = Buffer.alloc(2); header[1] = len;
  } else {
    header = Buffer.alloc(4); header[1] = 126; header.writeUInt16BE(len, 2);
  }
  header[0] = 0x81; // FIN + text
  return Buffer.concat([header, payload]);
}

function parseFrames(buf) {
  // 仅解文本帧（客户端帧带 mask）
  const frames = [];
  let off = 0;
  while (off + 2 <= buf.length) {
    const op = buf[off] & 0x0f;
    let len = buf[off + 1] & 0x7f;
    let hdr = 2;
    if (len === 126) { len = buf.readUInt16BE(off + 2); hdr = 4; }
    const masked = (buf[off + 1] & 0x80) !== 0;
    let mask = null;
    if (masked) { mask = buf.subarray(off + hdr, off + hdr + 4); hdr += 4; }
    if (off + hdr + len > buf.length) break;
    let payload = buf.subarray(off + hdr, off + hdr + len);
    if (mask) {
      const out = Buffer.alloc(len);
      for (let i = 0; i < len; i++) out[i] = payload[i] ^ mask[i % 4];
      payload = out;
    }
    if (op === 1) frames.push(payload.toString('utf8'));
    off += hdr + len;
  }
  return frames;
}

let price = 97000;
function markPriceFrame(p) {
  return { stream: 'btcusdc@markPrice@1s', data: { e: 'markPriceUpdate', E: Date.now(), s: 'BTCUSDC', p, i: (price - 0.2).toFixed(1), r: '0.00010', T: Date.now() + 28800000 } };
}
function binanceMsg(i) {
  price += (i % 2 ? 1 : -1) * 0.5;
  const p = price.toFixed(1);
  // 路由模式（binance-public / binance-market / legacy binance）
  const route = mode.startsWith('binance-') ? mode.slice('binance-'.length) : 'legacy';
  if (route === 'public') {
    if (i % 10 === 5) return { stream: 'btcusdc@depth@100ms', data: { U: 400 + i, u: 500 + i, b: [[(price - 0.1).toFixed(2), '1.5']], a: [[(price + 0.1).toFixed(2), '1.2']] } };
    if (i % 3 === 0) return { stream: 'btcusdc@bookTicker', data: { u: 100 + i, s: 'BTCUSDC', b: (price - 0.05).toFixed(2), B: '2.00', a: (price + 0.05).toFixed(2), A: '3.00' } };
    return { stream: 'btcusdc@depth20@100ms', data: { lastUpdateId: 500 + i, bids: [[(price - 0.1).toFixed(2), '1.5'], [(price - 0.2).toFixed(2), '2.0']], asks: [[(price + 0.1).toFixed(2), '1.2'], [(price + 0.2).toFixed(2), '1.8']] } };
  }
  if (route === 'market') {
    if (i % 20 === 19) return markPriceFrame(p);
    if (i % 15 === 2) return { stream: '!forceOrder@arr', data: { e: 'forceOrder', E: Date.now(), o: { s: 'BTCUSDC', S: 'SELL', o: 'LIMIT', f: 'IOC', q: '0.050', p: '0', ap: p, X: 'FILLED', l: '0.050', z: '0.050', T: Date.now() } } };
    return { stream: 'btcusdc@aggTrade', data: { e: 'aggTrade', E: Date.now(), s: 'BTCUSDC', p, q: '0.010', T: Date.now(), m: i % 2 === 0 } };
  }
  // legacy：全流单连接
  if (i % 20 === 19) return markPriceFrame(p);
  if (i % 3 === 0) return { stream: 'btcusdc@bookTicker', data: { u: 100 + i, s: 'BTCUSDC', b: (price - 0.05).toFixed(2), B: '2.00', a: (price + 0.05).toFixed(2), A: '3.00' } };
  if (i % 3 === 1) return { stream: 'btcusdc@aggTrade', data: { e: 'aggTrade', E: Date.now(), s: 'BTCUSDC', p, q: '0.010', T: Date.now(), m: i % 2 === 0 } };
  if (i % 15 === 2) return { stream: '!forceOrder@arr', data: { e: 'forceOrder', E: Date.now(), o: { s: 'BTCUSDC', S: 'SELL', o: 'LIMIT', f: 'IOC', q: '0.050', p: '0', ap: p, X: 'FILLED', l: '0.050', z: '0.050', T: Date.now() } } };
  return { stream: 'btcusdc@depth20@100ms', data: { lastUpdateId: 500 + i, bids: [[(price - 0.1).toFixed(2), '1.5'], [(price - 0.2).toFixed(2), '2.0']], asks: [[(price + 0.1).toFixed(2), '1.2'], [(price + 0.2).toFixed(2), '1.8']] } };
}
function okxMsg(i) {
  price += (i % 2 ? 1 : -1) * 0.5;
  if (i % 2 === 0) {
    return { arg: { channel: 'trades', instId: 'BTC-USDT-SWAP' }, data: [{ instId: 'BTC-USDT-SWAP', tradeId: String(1000 + i), px: price.toFixed(1), sz: '0.010', side: i % 4 < 2 ? 'buy' : 'sell', ts: String(Date.now()) }] };
  }
  return { arg: { channel: 'books5', instId: 'BTC-USDT-SWAP' }, data: [{ asks: [[(price + 0.1).toFixed(1), '1.2', '0', '1'], [(price + 0.2).toFixed(1), '1.8', '0', '1']], bids: [[(price - 0.1).toFixed(1), '1.5', '0', '1'], [(price - 0.2).toFixed(1), '2.0', '0', '1']], ts: String(Date.now()), checksum: 0 }] };
}

const server = http.createServer((req, res) => { res.writeHead(404); res.end(); });
server.on('upgrade', (req, socket) => {
  const key = req.headers['sec-websocket-key'];
  const accept = crypto.createHash('sha1').update(key + GUID).digest('base64');
  socket.write('HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n' +
    `Sec-WebSocket-Accept: ${accept}\r\n\r\n`);
  socket.setNoDelay(true);
  console.log(`[mock] ${mode} client connected`);
  let buf = Buffer.alloc(0);
  let subscribed = false;
  let sent = 0;
  socket.on('data', (chunk) => {
    buf = Buffer.concat([buf, chunk]);
    const texts = parseFrames(buf);
    for (const t of texts) {
      if (t === 'ping') { socket.write(frame('pong')); continue; }
      if (mode === 'okx') {
        try { const m = JSON.parse(t); if (m.op === 'subscribe') { subscribed = true; console.log('[mock] subscribed:', JSON.stringify(m.args)); } } catch {}
      }
    }
    buf = buf.subarray(Math.min(buf.length, 0)); // 简化：每次清空（测试帧小且完整到达）
  });
  (async () => {
    for (let i = 0; i < nMsgs; i++) {
      if (mode === 'okx' && !subscribed) { await sleep(100); i--; continue; }
      if (socket.destroyed) return;
      socket.write(frame(JSON.stringify(mode === 'okx' ? okxMsg(i) : binanceMsg(i))));
      sent++;
      await sleep(100);
    }
    socket.write(frame(mode === 'okx' ? 'ping' : '{"stream":"__done__","data":{}}'));
    await sleep(300);
    socket.destroy();
    console.log(`[mock] done: ${sent} msgs sent`);
    server.close();
    process.exit(0);
  })();
});
server.listen(port, '127.0.0.1', () => console.log(`[mock] listening on ws://127.0.0.1:${port} mode=${mode}`));
