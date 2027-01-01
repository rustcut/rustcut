#!/bin/bash
# What rustcut and its ffmpeg take on a small computer without a graphics card. Runs on the build machine:
#   tools/remote.sh "tools/weak.sh project.rustcut"
# CORES=4 threads and MEMORY=8192 MB is what the computer has, LIMIT=4096 MB what rustcut may take before the system ends it.
# PLAY=20 seconds of playing. SET='"proxies": "Never"' goes into the settings, CACHE=folder keeps the cache for the next time.
# Below each part: who took the processor, by the names of threads, and who wanted the window to be drawn.
# ONLY="open idle play" leaves the other parts out, SIZE=1600x900 is the window.
# Others work on that machine too, so look at the processor time for each round of the window, not at how many there are.
# For times that mean something: CARGO_PROFILE_DEV_OPT_LEVEL=2. BUILT=1 skips the build. It reads what RUSTCUT_PACE writes.
set -e
[ -n "$BUILT" ] || { cargo build 2>&1 | grep -E '^error' -A9 && exit 1; }
tmp=$(mktemp -d /tmp/rustcut-weak.XXXX); trap 'rm -rf "$tmp"' EXIT
cores=${CORES:-4}
mkdir -p "$tmp/config/rustcut" "$tmp/p" "${CACHE:=$tmp/cache}"
cp "$1" "$tmp/p/"
echo "{\"start_page\": false, \"snow\": false ${SET:+, $SET}}" > "$tmp/config/rustcut/settings.json"
export tmp project=$tmp/p/$(basename "$1") PLAY=${PLAY:-20} XDG_CONFIG_HOME=$tmp/config XDG_CACHE_HOME=$CACHE ALSA_CONFIG_PATH=/dev/null
export RUSTCUT_MEMORY=${MEMORY:-8192} RUSTCUT_PACE=$tmp/pace RUSTCUT_NAMES=$tmp/names LP_NUM_THREADS=${LP:-$cores} LIMIT=${LIMIT:-4096}
# The quietest ones of those we may have, their numbers are not in a row
on=$(CORES=$cores python3 -c '
import os, time
def now(): return {l.split()[0]: list(map(int, l.split()[1:9])) for l in open("/proc/stat") if l.startswith("cpu")}
a = now(); time.sleep(2); b = now()
idle = lambda c: (b[f"cpu{c}"][3] - a[f"cpu{c}"][3]) / max(1, sum(b[f"cpu{c}"]) - sum(a[f"cpu{c}"]))
best = sorted((c for c in os.sched_getaffinity(0) if f"cpu{c}" in a), key=idle)[-int(os.environ["CORES"]):]
print(",".join(map(str, best)))')
echo "on the processor cores $on"
export on unit=rustcut-weak-$$
cat > "$tmp/run.py" <<'P'
import os, re, subprocess, time, glob
e = os.environ
tmp, unit = e["tmp"], e["unit"]
scope = ["systemd-run", "--user", "--scope", "-q", "--unit", unit, "-p", f"MemoryMax={e['LIMIT']}M", "-p", "MemorySwapMax=0", "-p", "OOMPolicy=continue"]
app = subprocess.Popen(scope + ["taskset", "-c", e["on"], "target/debug/rustcut", e["project"]], stderr=open(tmp + "/log", "w"))
time.sleep(1)
found = glob.glob(f"/sys/fs/cgroup/user.slice/*/*/app.slice/{unit}.scope")
if not found: raise SystemExit("it did not start: " + open(tmp + "/log").read())
group = found[0]
read = lambda f: open(f"{group}/{f}").read()
table = lambda f: {k: int(v) for k, v in (l.split() for l in read(f).splitlines())}
def parts():
    own, other, count = 0, 0, 0
    for p in read("cgroup.procs").split():
        try: s = dict(l.split(":", 1) for l in open(f"/proc/{p}/status").read().splitlines())
        except OSError: continue
        mb = int(s.get("RssAnon", "0 kB").split()[0]) // 1024
        # one that is being started is called so too, and shares all memory for a moment
        if s["Name"].strip() == "rustcut": own = max(own, mb)
        elif s["Name"].strip() == "ffmpeg": other += mb; count += 1
    return own, other, count
def threads():
    out = {}
    for p in read("cgroup.procs").split():
        try: tasks = os.listdir(f"/proc/{p}/task")
        except OSError: continue
        for t in tasks:
            try: a, b = open(f"/proc/{p}/task/{t}/stat").read().rsplit(")", 1)
            except OSError: continue
            name = a.split("(", 1)[1].rstrip("0123456789-:")
            out[name, t] = sum(map(int, b.split()[11:13]))
    return out
def phase(name, secs, act=lambda t: None, until=None):
    if e.get("ONLY") and name not in e["ONLY"].split(): return
    start, cpu, seen = time.time(), table("cpu.stat")["usage_usec"], []
    most, had, busy = [], threads(), {}
    while time.time() - start < secs and not (until and until(time.time() - start)):
        if app.poll() is not None: raise SystemExit(f"{name}: the app is gone\n" + open(tmp + "/log").read()[-600:])
        act(time.time() - start)
        most.append(parts())
        time.sleep(0.05)
    took = time.time() - start
    for k, v in threads().items(): busy[k[0]] = busy.get(k[0], 0) + v - had.get(k, 0)
    busy = sorted(((v / took, k) for k, v in busy.items()), reverse=True)[:7]
    cpu = (table("cpu.stat")["usage_usec"] - cpu) / 1e4 / took
    lines = [l.split() for l in open(tmp + "/pace") if "." in l.split()[0]]
    lines = [l for l in lines if start <= float(l[0]) <= start + took]
    new = [float(l[0]) for l in lines if l[2] != "0"]
    whole = sum(l[2] == "2" for l in lines)
    gaps = sorted(b - a for a, b in zip(new, new[1:])) or [0]
    ms = sorted(float(l[1]) for l in lines) or [0]
    st = table("memory.stat")
    total = max(a + b for a, b, _ in most)
    print(f"{name:10} {took:5.0f} s  cpu {cpu:4.0f} %  rustcut {max(m[0] for m in most):5} MB  ffmpeg {max(m[1] for m in most):5} MB ({max(m[2] for m in most):2})  "
          f"both {total:5} MB  end {most[-1][0]:5} + {most[-1][1]:4} MB  files {st['file'] >> 20:5} MB | "
          f"window {len(lines) / took:5.1f}/s  processor {cpu * took * 10 / max(len(lines), 1):5.0f} ms each  pictures {len(new) / took:5.1f}/s whole {whole / took:5.1f}/s  worst gap {gaps[-1] * 1e3:5.0f} ms", flush=True)
    drawn = sum(v for v, k in busy if k == "llvmpipe") * took * 10 / max(len(lines), 1)
    print(f"           drawing {drawn:.0f} ms each  " + "  ".join(f"{k} {v:.0f}%" for v, k in busy), flush=True)
    why = {}
    for l in lines:
        for c in set(re.findall(r"[\w/]+\.rs:\d+", " ".join(l[3:]))): why[c] = why.get(c, 0) + 1
    print("           drawn for: " + "  ".join(f"{k} {v}" for k, v in sorted(why.items(), key=lambda w: -w[1])[:5]), flush=True)
x = lambda *a: subprocess.run(["xdotool", *map(str, a)], check=False)
for _ in range(100):
    w = subprocess.run(["xdotool", "search", "--onlyvisible", "--name", "rustcut"], capture_output=True, text=True).stdout.split()
    if w: break
    time.sleep(0.1)
x("windowmove", w[-1], 0, 0, "windowsize", w[-1], *e.get("SIZE", "1600x900").split("x")); time.sleep(0.5); x("windowfocus", w[-1])
quiet = [0]
def still(t):
    quiet[0] = 0 if parts()[2] else quiet[0] + 1
    return t > 5 and quiet[0] > 40
shot = lambda n: subprocess.run(["import", "-window", "root", f"shots/weak-{n}.png"])
phase("open", float(e.get("OPEN", 240)), until=still)
phase("idle", 8)
x("key", "Home"); time.sleep(0.5); x("key", "space")
phase("play", float(e["PLAY"]))
shot("play"); x("key", "space")
phase("stopped", 8)
phase("scrub", 12, lambda t: x("mousemove", 250 + int(abs((t * 220) % 1800 - 900)), 640 + (int(t * 20) % 2)) if t > 0.3 else (x("mousemove", 250, 640), x("mousedown", 1)))
x("mouseup", 1)
phase("after", 8)
shot("end")
ev = table("memory.events")
print(f"peak with files {int(read('memory.peak')) >> 20} MB, killed by the limit {ev['oom_kill']}")
subprocess.run(["systemctl", "--user", "kill", unit + ".scope"])
P
xvfb-run -a -s "-screen 0 1600x900x24" timeout "${LONG:-400}" python3 "$tmp/run.py" < /dev/null
