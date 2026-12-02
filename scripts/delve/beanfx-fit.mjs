#!/usr/bin/env node
// beanfx -> delve wishfx adapter. Turns a beanfx Aseprite-JSON export
// (out/sheets/<name>.png + .json) into the pair our game loads:
//   crates/delve assets pattern: <key>.png (uniform dirs x frames grid,
//   delve-ink quantized) + a wishfx.json manifest entry
//   { fx, w, h, ox, oy, frames, dirs, reach, loop },
// which crates/delve/src/render/overworld/arena/wishstrips.rs::load() slices.
//
// The beanfx grid is already uniform (meta.beanfx.frameSize, columns, rows =
// heading rows, row-major), so this is a slice + palette snap, not a resample.
// Needs NO pixelfx checkout: quantization uses delve's own ink palette
// (parsed from ink.rs by fxfit.mjs `inks()`), the PNG writer is self-contained
// (same shape as tools/propbake/bake.js writePNG).
//
// Usage:
//   node scripts/delve/beanfx-fit.mjs <beanfx.json> <key> <reach> <loop> <outdir>
//     [--ink <path/to/ink.rs>]
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import zlib from "node:zlib";
import { inks } from "./fxfit.mjs";

const ROOT = join(dirname(new URL(import.meta.url).pathname), "..", "..");

// ---- args ----
const argv = process.argv.slice(2).filter((a, i, all) => !(a === "--ink" || all[i - 1] === "--ink"));
const inkRs = argv.length > 5 ? argv[5] : join(ROOT, "crates/delve/src/render/overworld/ink.rs");
const [bj, key, reachArg, loopArg, outdir] = argv;
if (!bj || !key || !outdir) {
  console.error("beanfx-fit: <beanfx.json> <key> <reach> <loop:true|false> <outdir> [--ink ink.rs]");
  process.exit(2);
}
const reach = Number(reachArg || 96);
const loop = String(loopArg).toLowerCase() === "true";

// ---- read beanfx metadata ----
const meta = JSON.parse(readFileSync(bj, "utf8"));
const b = meta.meta?.beanfx ?? {};
const [fw, fh] = b.frameSize ?? [];
if (!fw || !fh) {
  console.error("beanfx-fit: no meta.beanfx.frameSize");
  process.exit(3);
}
// beanfx "frames" is frames PER ROW; rows are heading rows (our dirs).
const frames = b.frames ?? Math.ceil((meta.frames?.length ?? 0) / (b.rows ?? 1));
const rows = b.rows ?? 1;
if (frames * rows > (meta.frames?.length ?? frames * rows) && meta.frames?.length) {
  console.error(`beanfx-fit: ${frames}x${rows} grid but only ${meta.frames.length} frames listed`);
  process.exit(3);
}
const [px, py] = b.pivot ?? [fw / 2, fh / 2];
const cols = b.columns ?? frames;
const pages = b.pages?.length ? b.pages : [b.sheet ?? basename(bj).replace(/\.json$/, ".png")];
if (pages.length !== 1) {
  console.error(`beanfx-fit: ${pages.length} pages; only single-page sheets are wired`);
  process.exit(3);
}

// ---- decode the beanfx PNG (RGBA, filter 0 rows only; beanfx encodes flat) ----
function decodePNG(file) {
  const buf = readFileSync(file);
  if (buf.readUInt32BE(0) !== 0x89504e47) throw new Error("not a PNG");
  let w = 0, h = 0, color = 0, depth = 0, idat = [];
  for (let o = 8; o < buf.length; ) {
    const len = buf.readUInt32BE(o), type = buf.toString("ascii", o + 4, o + 8);
    const data = buf.subarray(o + 8, o + 8 + len);
    if (type === "IHDR") {
      w = data.readUInt32BE(0); h = data.readUInt32BE(4);
      depth = data[8]; color = data[9];
      if (depth !== 8 || color !== 6) throw new Error(`PNG must be 8-bit RGBA, got depth ${depth} color ${color}`);
    } else if (type === "IDAT") idat.push(data);
    o += 12 + len;
    if (type === "IEND") break;
  }
  const raw = zlib.inflateSync(Buffer.concat(idat));
  const stride = w * 4;
  const out = Buffer.alloc(w * h * 4);
  let prev = Buffer.alloc(stride);
  for (let y = 0; y < h; y++) {
    const filter = raw[y * (stride + 1)];
    const line = raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1));
    const cur = out.subarray(y * stride, (y + 1) * stride);
    for (let x = 0; x < stride; x++) {
      const a = x >= 4 ? cur[x - 4] : 0, bb = prev[x], c = x >= 4 ? prev[x - 4] : 0;
      let v = line[x];
      if (filter === 1) v = (v + a) & 255;
      else if (filter === 2) v = (v + bb) & 255;
      else if (filter === 3) v = (v + ((a + bb) >> 1)) & 255;
      else if (filter === 4) {
        const p = a + bb - c, pa = Math.abs(p - a), pb = Math.abs(p - bb), pc = Math.abs(p - c);
        v = (v + (pa <= pb && pa <= pc ? a : pb <= pc ? bb : c)) & 255;
      }
      cur[x] = v;
    }
    prev = cur;
  }
  return { w, h, rgba: out };
}

// ---- delve-ink palette snap (weighted nearest, same metric as fxfit) ----
const PAL = inks(inkRs);
const near = new Map();
function snap(r, g, bl) {
  const k = (r << 16) | (g << 8) | bl;
  let best = near.get(k);
  if (best) return best;
  let bd = Infinity;
  for (const c of PAL) {
    const rm = (r + c[0]) / 2, dr = r - c[0], dg = g - c[1], db = bl - c[2];
    const d = (2 + rm / 256) * dr * dr + 4 * dg * dg + (2 + (255 - rm) / 256) * db * db;
    if (d < bd) (bd = d), (best = c);
  }
  near.set(k, best);
  return best;
}

// ---- encode PNG (propbake-shaped writer) ----
const CRC = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c >>> 0;
  }
  return t;
})();
function crc32(buf) {
  let c = 0xffffffff;
  for (let i = 0; i < buf.length; i++) c = CRC[(c ^ buf[i]) & 255] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function chunk(type, data) {
  const len = Buffer.alloc(4), td = Buffer.concat([Buffer.from(type, "ascii"), data]), crc = Buffer.alloc(4);
  len.writeUInt32BE(data.length);
  crc.writeUInt32BE(crc32(td));
  return Buffer.concat([len, td, crc]);
}
function writePNG(file, w, h, rgba) {
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 6;
  const raw = Buffer.alloc((w * 4 + 1) * h);
  for (let y = 0; y < h; y++) {
    raw[y * (w * 4 + 1)] = 0;
    rgba.copy(raw, y * (w * 4 + 1) + 1, y * w * 4, (y + 1) * w * 4);
  }
  writeFileSync(
    file,
    Buffer.concat([
      Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
      chunk("IHDR", ihdr),
      chunk("IDAT", zlib.deflateSync(raw, { level: 9 })),
      chunk("IEND", Buffer.alloc(0)),
    ])
  );
}

// ---- slice cells, snap to delve inks, write the sheet + manifest entry ----
const dir = dirname(bj);
const pngFile = join(dir, pages[0]);
const sheet = decodePNG(pngFile);
const cw = cols * fw;
if (sheet.w < cw || sheet.h < rows * fh) {
  console.error(`beanfx-fit: sheet ${sheet.w}x${sheet.h} smaller than ${cw}x${rows * fh} grid`);
  process.exit(3);
}
const out = Buffer.alloc(fw * fh * frames * rows * 4);
let touched = 0;
for (let r = 0; r < rows; r++) {
  for (let f = 0; f < frames; f++) {
    const dst = (r * frames + f) * fw * fh * 4;
    const sy = r * fh, sx = f * fw;
    for (let y = 0; y < fh; y++) {
      for (let x = 0; x < fw; x++) {
        const s = ((sy + y) * sheet.w + (sx + x)) * 4;
        const d = dst + (y * fw + x) * 4;
        const a = sheet.rgba[s + 3];
        if (a === 0) {
          out[d + 3] = 0;
          continue;
        }
        const [nr, ng, nb] = snap(sheet.rgba[s], sheet.rgba[s + 1], sheet.rgba[s + 2]);
        out[d] = nr; out[d + 1] = ng; out[d + 2] = nb; out[d + 3] = 255;
        touched++;
      }
    }
  }
}
mkdirSync(outdir, { recursive: true });
writePNG(join(outdir, `${key}.png`), fw * frames, fh * rows, out);
const entry = {
  fx: `beanfx/${key}`,
  w: fw,
  h: fh,
  ox: Math.round(px),
  oy: Math.round(py),
  frames,
  dirs: rows,
  reach,
  loop,
};
writeFileSync(join(outdir, `${key}.json`), JSON.stringify(entry, null, 1) + "\n");
console.log(JSON.stringify({ key, png: join(outdir, `${key}.png`), px: touched, entry }));
