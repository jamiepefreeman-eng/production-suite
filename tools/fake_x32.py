"""Pretend X32 for testing: answers OSC queries from stored values, stores sets,
and logs every set so we can check what the app sent. UDP 127.0.0.1:10023.
After "/meters /meters/1" it streams fake signal meters (20 Hz, for 10 s, like a desk).

`python3 tools/fake_x32.py --xair` pretends to be an XR18 instead (UDP 10024, X Air address map:
16 channels, buses /bus/1-6, sends 07-10 = FX, /rtn/1-4, 4 DCAs, insrc + USB return switch)."""
import math, socket, struct, sys, threading, time

XAIR = "--xair" in sys.argv
CHANNELS = 16 if XAIR else 32

def pad(b):
    b += b"\0"
    return b + b"\0" * ((4 - len(b) % 4) % 4)

def enc(addr, val):
    if isinstance(val, int):
        return pad(addr.encode()) + pad(b",i") + struct.pack(">i", val)
    if isinstance(val, float):
        return pad(addr.encode()) + pad(b",f") + struct.pack(">f", val)
    return pad(addr.encode()) + pad(b",s") + pad(val.encode())

def rstr(b, p):
    e = b.index(b"\0", p)
    return b[p:e].decode(), (e + 4) & ~3

def dec(b):
    addr, p = rstr(b, 0)
    if p >= len(b):
        return addr, None
    tags, p = rstr(b, p)
    if tags == ",":
        return addr, None
    t = tags[1]
    if t == "i":
        return addr, struct.unpack(">i", b[p:p + 4])[0]
    if t == "f":
        return addr, struct.unpack(">f", b[p:p + 4])[0]
    return addr, rstr(b, p)[0]

state = {}
for c in range(1, CHANNELS + 1):
    ch = f"/ch/{c:02d}"
    state.update({
        f"{ch}/mix/fader": 0.75, f"{ch}/mix/on": 1, f"{ch}/mix/pan": 0.5, f"{ch}/config/name": "",
        f"{ch}/preamp/hpon": 0, f"{ch}/preamp/hpf": 0.4, f"{ch}/eq/on": 1,
        f"{ch}/gate/on": 0, f"{ch}/gate/thr": 0.5, f"{ch}/gate/range": 0.5, f"{ch}/gate/attack": 0.1,
        f"{ch}/gate/hold": 0.5, f"{ch}/gate/release": 0.5,
        f"{ch}/dyn/on": 0, f"{ch}/dyn/thr": 0.66, f"{ch}/dyn/ratio": 5, f"{ch}/dyn/knee": 0.4,
        f"{ch}/dyn/mgain": 0.0, f"{ch}/dyn/attack": 0.1, f"{ch}/dyn/hold": 0.3, f"{ch}/dyn/release": 0.5,
    })
    for b, (t, f) in enumerate([(1, 0.25), (2, 0.45), (2, 0.65), (4, 0.85)], 1):
        state.update({f"{ch}/eq/{b}/type": t, f"{ch}/eq/{b}/f": f, f"{ch}/eq/{b}/g": 0.5, f"{ch}/eq/{b}/q": 0.46})
def ha(h):
    """Head-amp address as the desk numbers it (X32 000-127, X Air 01-24)."""
    return f"/headamp/{h:02d}" if XAIR else f"/headamp/{h:03d}"

for h in (range(1, 25) if XAIR else range(128)):
    state.update({f"{ha(h)}/gain": 0.1667, f"{ha(h)}/phantom": 0})
for c in range(1, CHANNELS + 1):
    ch = f"/ch/{c:02d}"
    state.update({f"{ch}/preamp/invert": 0, f"{ch}/grp/dca": 0, f"{ch}/grp/mute": 0})
    if XAIR:
        state.update({f"{ch}/config/insrc": c - 1, f"{ch}/preamp/rtnsw": 0})
        for m in range(1, 11):
            state[f"{ch}/mix/{m:02d}/level"] = 0.0
    else:
        state.update({f"{ch}/preamp/trim": 0.5, f"{ch}/config/source": c})
        for m in range(1, 17):
            state.update({f"{ch}/mix/{m:02d}/level": 0.0, f"{ch}/mix/{m:02d}/on": 1})
first = 1 if XAIR else 0
state.update({f"{ha(first)}/gain": 0.5, f"{ha(first + 1)}/phantom": 1, f"{ha(first + 1)}/gain": 0.35})
# Buses, DCAs, mute groups, FX rack.
for b in range(1, 7 if XAIR else 17):
    bus = f"/bus/{b}" if XAIR else f"/bus/{b:02d}"
    state.update({f"{bus}/mix/fader": 0.75, f"{bus}/mix/on": 1, f"{bus}/config/name": ""})
    if not XAIR:
        state[f"{bus}/mix/st"] = 0
for d in range(1, 5 if XAIR else 9):
    state.update({f"/dca/{d}/fader": 0.75, f"/dca/{d}/on": 1, f"/dca/{d}/config/name": ""})
for g in range(1, 5 if XAIR else 7):
    state[f"/config/mute/{g}"] = 0
for f in range(1, 5):
    state[f"/fx/{f}/type"] = [0, 10, 13, 5][f - 1]  # Hall, Delay, Chorus, Plate
    for i in range(1, 65):
        state[f"/fx/{f}/par/{i:02d}"] = 0.5
    if XAIR:
        state.update({f"/rtn/{f}/mix/fader": 0.75, f"/rtn/{f}/mix/on": 1})
    else:
        state[f"/fx/{f}/source/l"] = 12 + f  # fed by mix bus 13-16
        for r in (2 * f - 1, 2 * f):
            state.update({f"/fxrtn/{r:02d}/mix/fader": 0.75, f"/fxrtn/{r:02d}/mix/on": 1})
if not XAIR:
    for blk in ["1-8", "9-16", "17-24", "25-32"]:
        state[f"/config/routing/IN/{blk}"] = ["1-8", "9-16", "17-24", "25-32"].index(blk)
    state.update({"/bus/01/config/name": "Wedge L", "/bus/02/config/name": "Wedge R", "/bus/13/config/name": "Reverb",
                  "/dca/1/config/name": "Vocals", "/dca/2/config/name": "Band", "/ch/01/grp/dca": 1, "/ch/02/grp/dca": 2,
                  "/ch/03/grp/dca": 2, "/ch/01/mix/13/level": 0.55, "/ch/01/mix/01/level": 0.7})
else:
    state.update({"/bus/1/config/name": "Mon 1", "/dca/1/config/name": "Vocals", "/ch/01/grp/dca": 1, "/ch/01/mix/07/level": 0.55})
# A realistically set-up vocal on channel 1.
state.update({
    "/ch/01/config/name": "Pastor", "/ch/01/preamp/hpon": 1, "/ch/01/preamp/hpf": 0.5,
    "/ch/01/eq/2/g": 0.4, "/ch/01/eq/3/g": 0.6, "/ch/01/dyn/on": 1, "/ch/01/dyn/thr": 0.6,
    "/ch/01/gate/on": 1, "/ch/01/mix/fader": 0.6,
    "/ch/02/config/name": "Keys", "/ch/03/config/name": "Guitar", "/ch/04/config/name": "Kick", "/ch/04/mix/on": 0,
})

s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
s.bind(("127.0.0.1", 10024 if XAIR else 10023))
meters_until = 0.0
meters_peer = None

def meter_blob(t):
    """96 floats: 32 channel levels, 32 gate gains, 32 compressor gains (1.0 = no reduction)."""
    vals = []
    for c in range(32):
        if c >= 8:
            vals.append(0.0)
            continue
        # A different "song" per channel; gain setting moves the level like a real pre-amp.
        g = state.get(f"{ha(c + first)}/gain", 0.1667) * 72 - 12
        env = 0.5 + 0.5 * math.sin(t * (1.3 + c * 0.37) + c) * math.sin(t * 0.21 + c)
        db = -48 + g + env * 30 + (6 if c == 0 and int(t) % 7 == 0 else 0)
        vals.append(min(1.2, 10 ** (db / 20)))
    gates = [1.0] * 32
    comps = [1.0] * 32
    gates[0] = 0.3 if vals[0] < 0.01 else 1.0
    comps[0] = max(0.25, min(1.0, 0.1 / max(vals[0], 1e-6)))
    if XAIR:
        # X Air: little-endian int16 in 1/256 dB, first 16 = channels.
        dbs = [max(-32768, min(0, int(20 * math.log10(max(v, 1e-5)) * 256))) for v in vals[:16]]
        blob = struct.pack("<i", 40) + struct.pack("<40h", *(dbs + [-32768] * 24))
        return pad(b"/meters/1") + pad(b",b") + struct.pack(">i", len(blob)) + blob
    blob = struct.pack("<i", 96) + struct.pack("<96f", *(vals + gates + comps))
    return pad(b"/meters/1") + pad(b",b") + struct.pack(">i", len(blob)) + blob

def meter_loop():
    while True:
        time.sleep(0.05)
        if meters_peer and time.time() < meters_until:
            try:
                s.sendto(meter_blob(time.time()), meters_peer)
            except OSError:
                pass

threading.Thread(target=meter_loop, daemon=True).start()
print("fake XR18 listening on 10024" if XAIR else "fake X32 listening on 10023", flush=True)
while True:
    data, peer = s.recvfrom(4096)
    try:
        addr, val = dec(data)
    except Exception:
        continue
    if addr == "/xremote":
        continue
    if addr == "/meters":
        if val == "/meters/1":
            meters_peer, meters_until = peer, time.time() + 10
        continue
    if val is None:
        if addr in state:
            s.sendto(enc(addr, state[addr]), peer)
    else:
        state[addr] = val
        print(f"SET {addr} {val}", flush=True)
        s.sendto(enc(addr, val), peer)  # echo like /xremote would
