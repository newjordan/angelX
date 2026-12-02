import zlib, struct, json, subprocess, sys, os, re

fw = fh = 32; frames = 4
W, H = fw * frames, fh
px = bytearray(W * H * 4)
for f in range(frames):
    for y in range(8, 24):
        for x in range(8 + f * 2, 24):
            i = ((y * W) + (x + f * fw)) * 4
            px[i] = 200 + f * 10; px[i + 1] = 60; px[i + 2] = 40; px[i + 3] = 255

def chunk(t, d):
    return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)

raw = bytearray()
for y in range(H):
    raw.append(0); raw.extend(px[y * W * 4:(y + 1) * W * 4])
png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', W, H, 8, 6, 0, 0, 0)) \
    + chunk(b'IDAT', zlib.compress(bytes(raw))) + chunk(b'IEND', b'')
os.makedirs('/tmp/bfx-in', exist_ok=True)
open('/tmp/bfx-in/synth.png', 'wb').write(png)
doc = {"frames": [{"filename": f"synth {i}", "frame": {"x": i * fw, "y": 0, "w": fw, "h": fh}, "duration": 66} for i in range(frames)],
       "meta": {"image": "synth.png", "size": {"w": W, "h": H},
                "beanfx": {"name": "synth", "fps": 15, "frames": 4, "rows": 1, "frameSize": [fw, fh],
                            "columns": 4, "pivot": [16, 28], "loop": False, "end": "remove", "sheet": "synth.png"}}}
open('/tmp/bfx-in/synth.json', 'w').write(json.dumps(doc))
print("synthetic sheet written", W, H)

ROOT = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))

r = subprocess.run(["node", "scripts/delve/beanfx-fit.mjs", "/tmp/bfx-in/synth.json", "wave-fire", "96", "false", "/tmp/bfx-out"],
                   cwd=ROOT, capture_output=True, text=True)
print(r.stdout.strip() or r.stderr.strip())
if r.returncode: sys.exit(1)

b = open('/tmp/bfx-out/wave-fire.png', 'rb').read()
o = 8; idat = b''; w = h = 0
while o < len(b):
    ln = struct.unpack('>I', b[o:o + 4])[0]; t = b[o + 4:o + 8]
    if t == b'IHDR': w, h = struct.unpack('>II', b[o + 8:o + 16])
    if t == b'IDAT': idat += b[o + 8:o + 8 + ln]
    o += 12 + ln
raw2 = zlib.decompress(idat); stride = w * 4
src = open(os.path.join(ROOT, 'crates/delve/src/render/overworld/ink.rs')).read()
i = src.index('pub fn ink(ch: char) -> Option<Rgb> {')
body = src[i:src.index('\n}\n', i)]
pal = set(int(m.group(1), 16) for m in re.finditer(r"=>\s*0x([0-9a-fA-F]{6})", body))
ok = True; opaque = 0
for row in range(h):
    base = row * (stride + 1) + 1
    if raw2[base - 1] != 0: print("unexpected filter", raw2[base - 1]); sys.exit(1)
    for col in range(w):
        idx = base + col * 4
        if raw2[idx + 3] == 0: continue
        opaque += 1
        c = (raw2[idx] << 16) | (raw2[idx + 1] << 8) | raw2[idx + 2]
        if c not in pal: ok = False; print('off-palette', hex(c)); break
    if not ok: break
entry = json.load(open('/tmp/bfx-out/wave-fire.json'))
contract = (w == entry['w'] * entry['frames'] and h == entry['h'] * entry['dirs']
            and {'w', 'h', 'ox', 'oy', 'frames', 'dirs', 'reach', 'loop'} <= set(entry))
print(f"out {w}x{h}, opaque {opaque}, on-palette: {ok}, manifest contract: {contract}, entry: {entry}")
sys.exit(0 if ok and contract else 1)
