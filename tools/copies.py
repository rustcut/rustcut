#!/usr/bin/env python3
"""Finds code that is there twice. tools/copies.py [BASE]: functions that changed since BASE (main) and look like another one.
tools/copies.py all: every pair. It is a hint for whoever reads the change, two functions may be alike for a good reason."""
import collections, pathlib, re, subprocess, sys

LINES = 8  # shorter ones are alike by chance
ALIKE = 0.6  # so much of the shorter one is in the other
ROOT = pathlib.Path(__file__).resolve().parent.parent


def functions(name, text):
    """(file, first line, last line, name, runs of five tokens) of every function that is long enough"""
    text = text.split("#[cfg(test)]\nmod tests {")[0]
    for m in re.finditer(r"^( *)(?:pub(?:\([a-z]+\))? )?fn (\w+)[^;{]*\{\n", text, re.M):
        end = text.find("\n" + m[1] + "}", m.end() - 1)
        body = re.sub(r"//.*", "", text[m.end() : end])
        if end < 0 or body.count("\n") + 1 < LINES:
            continue
        words = re.findall(r"[A-Za-z_]\w*|\d[\w.]*|[^\s\w]", body)
        runs = collections.Counter(zip(*(words[i:] for i in range(5))))
        yield name, text.count("\n", 0, m.start()) + 1, text.count("\n", 0, end) + 2, m[2], runs


def pairs(all, mine):
    """(how much, a, b), the worst first, with at least one of the two in `mine`"""
    where = collections.defaultdict(list)
    for i, f in enumerate(all):
        for run in f[4]:
            where[run].append(i)
    out = {}
    for a in mine:
        near = collections.Counter()
        for run, n in all[a][4].items():
            # what is everywhere says nothing
            if len(where[run]) <= 12:
                near.update(where[run])
        for b, n in near.items():
            # comparing takes the time, and with so little in common it is no copy
            if n < 10:
                continue
            x, y = all[a], all[b]
            inside = x[0] == y[0] and (x[1] <= y[1] <= x[2] or y[1] <= x[1] <= y[2])
            if inside or (min(a, b), max(a, b)) in out:
                continue
            same = sum((x[4] & y[4]).values()) / min(x[4].total(), y[4].total())
            if same >= ALIKE:
                out[min(a, b), max(a, b)] = same
    return sorted(((s, all[a], all[b]) for (a, b), s in out.items()), key=lambda p: -p[0] * min(p[1][4].total(), p[2][4].total()))


def changed(base):
    """the lines of each file that are new since `base`, also those nobody has committed"""
    git = lambda *a: subprocess.run(["git", *a], cwd=ROOT, check=True, capture_output=True, text=True).stdout
    lines, file = collections.defaultdict(set), None
    for l in git("diff", "-U0", git("merge-base", base, "HEAD").strip(), "--", "*.rs").splitlines():
        if l.startswith("+++ "):
            file = l[6:]
        elif m := re.match(r"@@ -\S+ \+(\d+)(?:,(\d+))? @@", l):
            lines[file].update(range(int(m[1]), int(m[1]) + int(m[2] or 1)))
    for f in git("ls-files", "-o", "--exclude-standard", "--", "*.rs").split():
        lines[f] = range(1 << 20)
    return lines


def check():
    body = "".join(f"    let v{i} = take(v{i - 1}, {i});\n" for i in range(1, 12))
    other = "".join(f"    give(w{i}, |x| x * {i}.5)?;\n" for i in range(12))
    all = [f for n, b in (("a", body), ("b", body), ("c", other)) for f in functions(n, f"fn {n}() {{\n{b}}}\n")]
    assert [(p[1][3], p[2][3]) for p in pairs(all, [0, 1, 2])] == [("a", "b")]
    assert pairs(all, [2]) == []


def main():
    base = sys.argv[1] if len(sys.argv) > 1 else "main"
    files = [p for p in sorted((ROOT / "src").rglob("*.rs")) if "test" not in p.name and "tests" not in p.parts]
    all = [f for p in files for f in functions(str(p.relative_to(ROOT)), p.read_text())]
    new = None if base == "all" else changed(base)
    mine = [i for i, f in enumerate(all) if new is None or any(l in new.get(f[0], ()) for l in range(f[1], f[2]))]
    for same, a, b in pairs(all, mine):
        print(f"{same:4.0%} alike: {a[0]}:{a[1]} {a[3]}, {b[0]}:{b[1]} {b[3]}")


check()
main()
