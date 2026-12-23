// node record.mjs <job folder>: drives live.js for 13 s in Chromium and writes live.wav next to it. Needs playwright-core and its Chromium.
import { chromium } from "playwright-core";
import { createServer } from "node:http";
import { readFileSync, writeFileSync } from "node:fs";
const folder = process.argv[2];
const types = { js: "text/javascript", mjs: "text/javascript", wasm: "application/wasm", json: "application/json" };
const server = createServer((q, r) => {
  const path = new URL(q.url, "http://x").pathname;
  try { r.setHeader("content-type", types[path.split(".").pop()] ?? "text/html"); r.end(path === "/" ? "<!doctype html>" : readFileSync(folder + path)); }
  catch { console.log("404", path); r.statusCode = 404; r.end(); }
}).listen(0, "127.0.0.1");
const browser = await chromium.launch({ executablePath: process.env.HOME + "/.cache/ms-playwright/chromium_headless_shell-1259/chrome-headless-shell-linux64/chrome-headless-shell" });
const page = await browser.newPage();
page.on("console", (m) => console.log("console:", m.text())); page.on("pageerror", (e) => console.log("ERROR", e.message));
await page.goto(`http://127.0.0.1:${server.address().port}/`);
const { base64, ms } = await page.evaluate(async () => {
  const seconds = 13, c = new OfflineAudioContext(2, 48000 * seconds, 48000);
  const { start } = await import("/live.js");
  const engine = await start(c, c.destination);
  const line = [[0, 0], [2, 0], [6, 1], [9.5, 1], [12, 0], [13, 0]];
  const speed = (t) => { const i = line.findIndex((p) => p[0] > t), [a, b] = [line[i - 1], line[i]]; return a[1] + (b[1] - a[1]) * (t - a[0]) / (b[0] - a[0]); };
  const step = (t) => { engine.set(speed(t), t >= 7 && t < 9); };
  step(0);
  for (let block = 6; block * 128 < 48000 * seconds; block += 6) { const t = block * 128 / 48000; c.suspend(t).then(() => { step(t); c.resume(); }); }
  const begin = performance.now(), b = await c.startRendering(), ms = performance.now() - begin;
  engine.stop();
  const both = new Float32Array(b.length * 2); for (const s of [0, 1]) { const x = b.getChannelData(s); for (let i = 0; i < b.length; i++) both[2 * i + s] = x[i]; }
  const bytes = new Uint8Array(both.buffer); let text = ""; for (let i = 0; i < bytes.length; i += 32768) text += String.fromCharCode(...bytes.subarray(i, i + 32768));
  return { base64: btoa(text), ms };
});
await browser.close(); server.close();
const data = Buffer.from(base64, "base64"), head = Buffer.alloc(44);
head.write("RIFF", 0); head.writeUInt32LE(36 + data.length, 4); head.write("WAVEfmt ", 8); head.writeUInt32LE(16, 16); head.writeUInt16LE(3, 20); head.writeUInt16LE(2, 22);
head.writeUInt32LE(48000, 24); head.writeUInt32LE(384000, 28); head.writeUInt16LE(8, 32); head.writeUInt16LE(32, 34); head.write("data", 36); head.writeUInt32LE(data.length, 40);
writeFileSync(folder + "/live.wav", Buffer.concat([head, data]));
console.log(`13 s took ${ms.toFixed(0)} ms`);
