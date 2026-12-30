#!/usr/bin/env python3
"""Looks at every pack as closely as rustcut does, and makes the list that rustcut reads.

    check.py                 says what is wrong in packs/ beside this file
    check.py FOLDER          the same for another checkout, for the pull request of a stranger
    check.py FOLDER --to OUT writes what the website shows: index.json and the files
    check.py --test          tries itself

It only reads the files and runs nothing of them. Python 3.9 or later, no packages.
"""
import hashlib
import json
import re
import shutil
import struct
import sys
import tempfile
from pathlib import Path

K, M = 1 << 10, 1 << 20
# the same as in src/packs.rs of rustcut: endings and the most bytes
KINDS = {
    "template": (["rustcut-template"], 50 * M),
    "effect": (["wgsl"], 64 * K),
    "transition": (["wgsl"], 64 * K),
    "animation": (["json"], 1 * M),
    "text": (["json"], 1 * M),
    "look": (["json"], 1 * M),
    "lut": (["cube"], 10 * M),
    "sticker": (["png", "webp", "gif"], 5 * M),
    "sound": (["ogg", "mp3", "wav", "flac"], 20 * M),
}
# Every one allows videos that earn money. One that wants the author named only goes where rustcut can remind people of it
FREE, NAMED, CODE = ["CC0-1.0"], ["CC-BY-4.0", "CC-BY-3.0"], ["MIT"]
LICENCES = {kind: FREE for kind in KINDS} | {k: FREE + NAMED for k in ("sticker", "sound")} | {k: FREE + CODE for k in ("effect", "transition")}
PICTURE, PICTURE_SIDE = 512 * K, 640
STICKER_SIDE = 2048
PACK_MOST, PACK_ITEMS = 100 * M, 200
PLAIN = re.compile(r"[a-z0-9-]{1,60}")
DEVICES = re.compile(r"(CON|PRN|AUX|NUL|COM[1-9]|LPT[1-9])", re.I)
MEDIA = """mp4 m4v mov mkv webm avi gif ts mts m2ts flv wmv asf 3gp 3g2 mpg mpeg vob mxf ogv dv mp3 m4a aac flac ogg oga opus wma aif aiff
wav mka ac3 caf wv jpg jpeg png apng webp bmp tif tiff tga avif heic heif""".split()


class Wrong(Exception):
    pass


def need(ok, says):
    if not ok:
        raise Wrong(says)


def line(v, what, most, name=False):
    """a text of one line that shows as it is written"""
    need(isinstance(v, str) and v.strip() == v and 0 < len(v) <= most, f"{what} has to be a text of 1 to {most} letters")
    need(v.isprintable() and not re.search("[​-‏ -‮⁠-⁯﻿]", v), f"{what} has a letter in it that nobody sees")
    if name:  # it becomes the name of a file
        need(all(c.isalnum() or c in " -_" for c in v), f"{what} may have letters, figures, spaces, - and _")
        need(not DEVICES.fullmatch(v), f"{what} is a name that Windows does not allow")
    return v


def png_side(b, most, what):
    need(b[:8] == b"\x89PNG\r\n\x1a\n" and b[12:16] == b"IHDR", f"{what} is not a PNG")
    w, h = struct.unpack(">II", b[16:24])
    need(0 < w <= most and 0 < h <= most, f"{what} is {w} x {h}, it can be up to {most} on each side")


def effect(b, kind, licence, said):
    text = b.decode("utf-8")
    head = [l[3:].strip() for l in text.splitlines() if l.startswith("//!")]
    need(text.splitlines()[0].strip() == f"//! rustcut {kind} 1", f"the first line has to be //! rustcut {kind} 1")
    lines = dict(l.split(":", 1) for l in head[1:] if ":" in l)
    id = lines.get("id", "").strip()
    need(re.fullmatch("[a-z0-9_-]{3,64}", id), "the line //! id: is missing or odd")
    if licence == "MIT":
        need(lines.get("by", "").strip() and "MIT" in lines.get("licence", ""), "MIT wants the lines //! by: and //! licence: MIT in the file")
    need(said.setdefault(id, 1) and said[id] == 1, f"the id {id} is there twice")
    said[id] = 2


def cube(b):
    side, rows = 0, 0
    for l in b.decode("utf-8-sig").splitlines():
        l = l.strip()
        if m := re.fullmatch(r"LUT_3D_SIZE\s+(\d+)", l):
            side = int(m[1])
        elif re.match(r"[-+.\d]", l):
            need(len([float(x) for x in l.split()]) == 3, "a line of numbers does not have three")
            rows += 1
    need(2 <= side <= 65 and rows == side**3, f"a table with LUT_3D_SIZE {side} needs {side ** 3} lines of numbers, there are {rows}")


def template(b):
    """the same rules as src/template.rs: a tar with nothing but the names that rustcut writes"""
    at, names, project = 0, set(), None
    while True:
        h = b[at : at + 512]
        need(len(h) == 512, "it ends too early")
        if not any(h):
            break
        text = lambda a, z: h[a:z].split(b"\0")[0].decode("ascii")
        name, size = text(0, 100), int(text(124, 136).strip() or "x", 8)
        need(h[257:262] == b"ustar" and h[156:158] == b"0\0" and h[345] == 0, f"{name} is not a plain file")
        need(sum(h) - sum(h[148:156]) + 8 * 32 == int(text(148, 156).strip(), 8), "it is damaged")
        media = re.fullmatch(r"media/\d{1,6}\.([a-z0-9]+)", name)
        need(name in ("project.rustcut", "picture.png", "moving.jpg") or media and media[1] in MEDIA, f"{name} does not belong in there")
        need(name not in names and at + 512 + size <= len(b), "it is damaged")
        names.add(name)
        if name == "project.rustcut":
            project = json.loads(b[at + 512 : at + 512 + size])
        at += 512 + (size + 511) // 512 * 512
    need(project and "picture.png" in names, "the project or its picture is missing")
    for m in project.get("media", []):
        c = m.get("credit")
        need(not c or c.get("licence") in ("Zero", "By"), f"{m.get('name')} in it may not be in videos that earn money")
        need(m.get("line") or m.get("path") in names, f"{m.get('name')} in it is not packed")


def sound(b):
    need(b[:4] in (b"OggS", b"fLaC", b"RIFF") or b[:3] == b"ID3" or b[0] == 0xFF and b[1] & 0xE0 == 0xE0, "it is not a sound")


def sticker(b, ending):
    if ending == "png":
        png_side(b, STICKER_SIDE, "it")
    elif ending == "gif":
        need(b[:4] == b"GIF8" and max(struct.unpack("<HH", b[6:10])) <= STICKER_SIDE, f"it is no GIF of up to {STICKER_SIDE} on each side")
    else:
        need(b[:4] == b"RIFF" and b[8:12] == b"WEBP", "it is not a WebP")
        need(not (b[12:16] == b"VP8X" and b[20] & 2), "a WebP that moves is not shown everywhere, make an APNG or a GIF of it")


def read(folder, name, endings, most):
    need(isinstance(name, str) and "." in name, "a file is missing")
    stem, end = name.split(".", 1)
    need(PLAIN.fullmatch(stem) and end in endings, f"{name}: small letters, figures and - for its name, and {' or '.join(endings)} at its end")
    path = folder / name
    need(path.is_file() and not path.is_symlink(), f"{name} is not there")
    size = path.stat().st_size
    need(0 < size <= most, f"{name} has {size} bytes, the limit is {most}")
    return path.read_bytes()


def about(name, b):
    return {"file": name, "size": len(b), "sha256": hashlib.sha256(b).hexdigest()}


def item(folder, pack, v, said, used):
    need(isinstance(v, dict), "an item has to be { }")
    odd = set(v) - {"kind", "name", "file", "picture", "by", "licence", "words"}
    need(not odd, f"nobody knows {', '.join(sorted(odd))}")
    kind = v.get("kind")
    need(kind in KINDS, f"kind has to be one of {', '.join(KINDS)}")
    licence = v.get("licence", pack.get("licence"))
    need(licence in LICENCES[kind], f"the licence for the kind {kind} can be {' or '.join(LICENCES[kind])}")
    out = {"kind": kind, "name": line(v.get("name"), "name", 40, True), "by": line(v.get("by", pack.get("by")), "by", 60), "licence": licence}
    b = read(folder, v.get("file"), *KINDS[kind])
    out |= about(v["file"], b)
    used.add(v["file"])
    try:
        if kind in ("effect", "transition"):
            effect(b, kind, licence, said)
        elif kind == "lut":
            cube(b)
        elif kind == "template":
            template(b)
        elif kind == "sound":
            sound(b)
        elif kind == "sticker":
            sticker(b, v["file"].rsplit(".", 1)[1])
        else:
            json.loads(b)
    except (ValueError, IndexError, AttributeError, TypeError, struct.error) as e:
        raise Wrong(f"{v['file']} can't be read: {e}")
    need("picture" in v or kind == "sound", "a picture is missing, only sounds can be without one")
    if "picture" in v:
        p = read(folder, v["picture"], ["png"], PICTURE)
        png_side(p, PICTURE_SIDE, v["picture"])
        out["picture"] = about(v["picture"], p)
        used.add(v["picture"])
    if "words" in v:
        out["words"] = line(v["words"], "words", 200)
    return out


def pack(folder, said):
    """what the list says about a pack, and what is wrong with it"""
    wrong, items, used = [], [], {"pack.json"}
    try:
        need(PLAIN.fullmatch(folder.name) and folder.is_dir() and not folder.is_symlink(), "a pack is a folder, with small letters, figures and - for its name")
        v = json.loads(read(folder, "pack.json", ["json"], M))
        need(isinstance(v, dict) and isinstance(v.get("items"), list) and v["items"], "there are no items")
        odd = set(v) - {"name", "by", "licence", "about", "items"}
        need(not odd, f"nobody knows {', '.join(sorted(odd))}")
        need(len(v["items"]) <= PACK_ITEMS, f"a pack can have up to {PACK_ITEMS} items")
        out = {"id": folder.name, "name": line(v.get("name"), "name", 40), "about": line(v.get("about"), "about", 200)}
    except (Wrong, ValueError) as e:
        return None, [f"{folder.name}: {e}"]
    for i in v["items"]:
        try:
            items.append(item(folder, v, i, said, used))
        except Wrong as e:
            wrong.append(f"{folder.name}, {i.get('name') if isinstance(i, dict) else i}: {e}")
    all = {p.relative_to(folder).as_posix(): p for p in folder.rglob("*")}
    wrong += [f"{folder.name}: {p} belongs to no item" for p in sorted(set(all) - used)]
    for what in ("name", "file"):
        seen = [i[what] for i in items]
        wrong += [f"{folder.name}: {x} is there twice" for x in sorted({x for x in seen if seen.count(x) > 1})]
    size = sum(p.lstat().st_size for p in all.values())
    if size > PACK_MOST:
        wrong.append(f"{folder.name}: {size // M} MB, the limit is {PACK_MOST // M}")
    return out | {"items": items}, wrong


def look(root):
    said, packs, wrong = {}, [], []
    for folder in sorted((root / "packs").iterdir()):
        p, w = pack(folder, said)
        packs += [p] if p else []
        wrong += w
    return {"rustcut_packs": 1, "packs": packs}, wrong


def main(args):
    to = Path(args[args.index("--to") + 1]) if "--to" in args else None
    rest = args[: args.index("--to")] if to else args
    root = Path(rest[0]) if rest else Path(__file__).resolve().parent
    index, wrong = look(root)
    for w in wrong:
        print("wrong:", w)
    if wrong:
        return 1
    for p in index["packs"]:
        print(f"{p['id']}: {len(p['items'])} items, " + ", ".join(sorted({f"{i['by']}, {i['licence']}" for i in p["items"]})))
    if to:
        for p in index["packs"]:
            shutil.copytree(root / "packs" / p["id"], to / p["id"], dirs_exist_ok=True)
        (to / "index.json").write_text(json.dumps(index, ensure_ascii=False, separators=(",", ":")), "utf-8")
    return 0


def test():
    png = lambda w, h: b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" + struct.pack(">II", w, h) + b"rest"
    wgsl = b"//! rustcut effect 1\n//! id: one\n//! name: One\nfn draw(uv: vec2f) -> vec4f { return src_at(uv); }\n"
    good = {"a.wgsl": wgsl, "a.png": png(320, 180), "b.ogg": b"OggS and more"}
    fx = {"kind": "effect", "name": "One", "file": "a.wgsl", "picture": "a.png"}
    hum = {"kind": "sound", "name": "Hum", "file": "b.ogg", "licence": "CC-BY-4.0", "by": "Bea"}
    head = {"name": "A pack", "by": "Anna", "licence": "CC0-1.0", "about": "Two things"}

    def tried(files=good, items=(fx, hum), folder="a-pack", **more):
        with tempfile.TemporaryDirectory() as d:
            at = Path(d) / "packs" / folder
            at.mkdir(parents=True)
            for name, b in files.items():
                (at / name).write_bytes(b)
            (at / "pack.json").write_text(json.dumps(head | {"items": list(items)} | more))
            index, wrong = look(Path(d))
            code = main([d, "--to", f"{d}/site"])
            assert (code == 0) == (not wrong)
            if not wrong:
                assert json.loads((Path(d) / "site/index.json").read_text()) == index
                assert (Path(d) / "site" / folder / "a.wgsl").read_bytes() == files["a.wgsl"]
            return index, " ".join(wrong)

    index, wrong = tried()
    assert not wrong, wrong
    one, two = index["packs"][0]["items"]
    assert (one["by"], one["licence"], two["by"], two["licence"]) == ("Anna", "CC0-1.0", "Bea", "CC-BY-4.0")
    assert one["sha256"] == hashlib.sha256(wgsl).hexdigest() and one["size"] == len(wgsl) and one["picture"]["file"] == "a.png"
    for says, how in {
        "the limit is 65536": dict(files=good | {"a.wgsl": wgsl + b"/" * 70000}),
        "first line": dict(items=[fx | {"kind": "transition"}, hum]),
        "MIT wants": dict(items=[fx | {"licence": "MIT"}, hum]),
        "kind effect can be": dict(items=[fx | {"licence": "CC-BY-4.0"}, hum]),
        "kind sound can be": dict(items=[fx, hum | {"licence": "CC-BY-NC-4.0"}]),
        "belongs to no item": dict(files=good | {"run.exe": b"MZ"}),
        "not a sound": dict(files=good | {"b.ogg": b"MZ and more"}),
        "up to 640": dict(files=good | {"a.png": png(4000, 180)}),
        "small letters": dict(items=[fx | {"file": "../a.wgsl"}, hum]),
        "is not there": dict(items=[fx | {"file": "c.wgsl"}, hum]),
        "nobody sees": dict(items=[fx, hum | {"by": "Bea‮"}]),
        "letters, figures": dict(items=[fx | {"name": "../One"}, hum]),
        "Windows": dict(items=[fx | {"name": "con"}, hum]),
        "nobody knows price": dict(price=3),
        "picture is missing": dict(items=[{k: v for k, v in fx.items() if k != "picture"}, hum]),
        "there twice": dict(items=[fx, fx, hum]),
        "a pack is a folder": dict(folder="A pack"),
    }.items():
        wrong = tried(**how)[1]
        assert says in wrong, (says, wrong)
    cube(b"LUT_3D_SIZE 2\n" + b"0 0 1\n" * 8)
    for bad in (b"LUT_3D_SIZE 2\n0 0 1\n", b"hello"):
        try:
            cube(bad)
        except Wrong:
            continue
        raise AssertionError(bad)
    print("all is well")
    return 0


if __name__ == "__main__":
    sys.exit(test() if sys.argv[1:] == ["--test"] else main(sys.argv[1:]))
