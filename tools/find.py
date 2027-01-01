"""Makes the file with which rustcut finds footage by words (src/media/find/net.rs) out of SigLIP 2 B/32 256 by Google, Apache-2.0:
python3 tools/find.py make FOLDER OUT        the file, and beside it its licence with what was changed. Needs numpy
python3 tools/find.py compare FOLDER OUT PICTURES   what torch makes of pictures and words, for the test `same_as_its_authors`
python3 tools/find.py tiny OUT               src/media/find/tiny.safetensors, a made-up network with what torch says to it
FOLDER has model.safetensors and tokenizer.model of huggingface.co/google/siglip2-base-patch32-256 at the revision below. The last two
need torch, transformers, sentencepiece and pillow. The same input gives the same bytes every time."""
import hashlib, json, os, struct, sys
import numpy as np

FROM = "google/siglip2-base-patch32-256, revision 94dffa8cb1179de3e03f091dbc3917e5d5a9ae84"
SUMS = {"model.safetensors": "7d241bb3becad218f211f480487f491df4f8c0a472ecf7afdec5615815a301f1",
        "tokenizer.model": "61a7b147390c64585d6c3543dd6fc636906c9af3865a5548f27f31aee1d4c8e2"}
NAME = "siglip2-b32-256-int8.safetensors"
NOTE = f"""SigLIP 2 B/32, 256 pixels, by Google, under the Apache License 2.0
Source: https://huggingface.co/google/siglip2-base-patch32-256
({FROM})

Changed for rustcut by tools/find.py of https://github.com/rustcut/rustcut, nothing was trained again:
- Every matrix has whole numbers of 8 bit, and a factor for each of its rows beside it, instead of 32 bit floating point.
- Sixteen rows of a matrix lie side by side, and the one that looks at pixels has the colours of a pixel side by side.
- The matrix for the attention that sums a picture up is in three parts.
- The list of words out of tokenizer.model is in the same file.
"""


def fields(b):
    """a message of Protocol Buffers"""
    i = 0
    def number():
        nonlocal i
        n = s = 0
        while True:
            c = b[i]
            i, n, s = i + 1, n | (c & 127) << s, s + 7
            if c < 128:
                return n
    while i < len(b):
        tag = number()
        kind = tag & 7
        if kind == 0:
            yield tag >> 3, number()
            continue
        n = number() if kind == 2 else {1: 8, 5: 4}[kind]
        yield tag >> 3, b[i:i + n]
        i += n


def read(path):
    with open(path, "rb") as f:
        head = json.loads(f.read(struct.unpack("<Q", f.read(8))[0]))
        at = f.tell()
        for name in sorted(k for k in head if k != "__metadata__"):
            a, b = head[name]["data_offsets"]
            f.seek(at + a)
            yield name, np.frombuffer(f.read(b - a), "<f4").reshape(head[name]["shape"])


def eight(w):
    by = np.maximum(np.abs(w).max(1), np.float32(1e-9)) / np.float32(127)
    return np.rint(w / by[:, None]).astype(np.int8), by.astype("<f4")


def sixteen(w):
    """sixteen rows side by side, as they are worked out together"""
    return w.reshape(-1, 16, w.shape[1]).transpose(0, 2, 1).reshape(w.shape)


def shrink(tables):
    out = {}
    for name, w in tables:
        if name.startswith("logit"):
            continue
        if "in_proj_" in name:
            # three in one, by what they are everywhere else
            for which, part in zip("qkv", np.split(w, 3)):
                out |= shrink([(name.replace("in_proj_", which + "_proj."), part)])
            continue
        if w.ndim == 4:
            w = w.transpose(0, 2, 3, 1).reshape(len(w), -1)
        if w.ndim == 2 and "position" not in name:
            out[name], out[name.removesuffix("weight") + "scale"] = eight(w)
            if "token_embedding" not in name:
                out[name] = sixteen(out[name])
        else:
            out[name] = w.reshape(w.shape[-2:] if w.ndim == 2 else -1).astype("<f4")
    return out


def words(model):
    """Of each word its length and its letters. Those that are no letters, like the end, are empty. Earlier ones are joined first."""
    out, last = b"", 1.0
    for field, piece in fields(model):
        if field != 1:
            continue
        p = dict(fields(piece))
        usual = p.get(3, 1) == 1
        if usual:
            rank = struct.unpack("<f", p.get(2, b"\0\0\0\0"))[0]
            assert rank < last, "the list is not in order"
            last = rank
        out += struct.pack("<H", len(p[1]) if usual else 0) + (p[1] if usual else b"")
    return np.frombuffer(out, np.uint8)


def write(path, out, about):
    kinds = {"float32": "F32", "int8": "I8", "uint8": "U8"}
    # those of four bytes first, so that each lies where it can be read
    order = sorted(out, key=lambda n: (-out[n].itemsize, n))
    head, at = {"__metadata__": about}, 0
    for n in order:
        head[n] = {"dtype": kinds[out[n].dtype.name], "shape": list(out[n].shape), "data_offsets": [at, at + out[n].nbytes]}
        at += out[n].nbytes
    text = json.dumps(head, separators=(",", ":")).encode()
    text += b" " * (-len(text) % 64 + 56)
    sha = hashlib.sha256()
    with open(path, "wb") as f:
        for part in [struct.pack("<Q", len(text)), text] + [out[n].tobytes() for n in order]:
            f.write(part)
            sha.update(part)
    print(path, os.path.getsize(path), sha.hexdigest())


def make(folder, to):
    for name, sum in SUMS.items():
        with open(f"{folder}/{name}", "rb") as f:
            assert hashlib.file_digest(f, "sha256").hexdigest() == sum, f"{name} is another one"
    out = shrink(read(folder + "/model.safetensors"))
    out["words"] = words(open(folder + "/tokenizer.model", "rb").read())
    write(f"{to}/{NAME}", out, {"heads": "12", "licence": "Apache-2.0", "note": NOTE})
    with open(f"{to}/{NAME.removesuffix('.safetensors')}-LICENCE.txt", "w") as f:
        f.write(NOTE + "\n" + open("/usr/share/common-licenses/Apache-2.0").read())


def eight_in(net):
    """the same rounding in the network of its authors"""
    import torch
    with torch.no_grad():
        for name, p in net.named_parameters():
            if p.ndim >= 2 and "position" not in name and not name.endswith("probe"):
                w, by = eight(p.flatten(1).numpy())
                p.copy_(torch.from_numpy(w * by[:, None]).view_as(p))
    return net


def asked(net, pictures, tokens):
    """pictures as bytes, n x side x side x 3"""
    import torch
    f = lambda o: (o if torch.is_tensor(o) else o.pooler_output).numpy().astype("<f4")
    with torch.inference_mode():
        x = torch.from_numpy((pictures.astype(np.float32) / 127.5 - 1).transpose(0, 3, 1, 2))
        return f(net.get_image_features(pixel_values=x)), f(net.get_text_features(input_ids=torch.tensor(tokens)))


def compare(folder, to, pictures):
    from PIL import Image
    from transformers import AutoModel, AutoTokenizer
    net, split = AutoModel.from_pretrained(folder).eval(), AutoTokenizer.from_pretrained(folder)
    names = sorted(n for n in os.listdir(pictures) if n.endswith((".jpg", ".png")))
    rgb = np.stack([np.asarray(Image.open(f"{pictures}/{n}").convert("RGB").resize((256, 256), Image.BILINEAR)) for n in names])
    texts = [t for t in open(f"{pictures}/words.txt", encoding="utf-8").read().split("\n") if t]
    tokens = split([t.lower() for t in texts], padding="max_length", max_length=64, truncation=True)["input_ids"]
    real = asked(net, rgb, tokens)
    less = asked(eight_in(net), rgb, tokens)
    write(to + "/compare.safetensors", {
        "rgb": rgb.reshape(-1), "tokens": np.array(tokens, "<f4"), "see": real[0], "say": real[1], "see8": less[0], "say8": less[1],
        "words": np.zeros(0, np.uint8), "texts": np.frombuffer("\n".join(texts).encode(), np.uint8), "names": np.frombuffer("\n".join(names).encode(), np.uint8),
    }, {"heads": "12"})


def tiny(to):
    import torch
    from transformers import SiglipConfig, SiglipModel
    torch.manual_seed(1)
    both = dict(hidden_size=32, intermediate_size=48, num_hidden_layers=2, num_attention_heads=2, hidden_act="gelu_pytorch_tanh")
    net = SiglipModel(SiglipConfig(
        text_config=dict(vocab_size=40, max_position_embeddings=8, projection_size=32, **both),
        vision_config=dict(image_size=32, patch_size=8, **both))).eval()
    with torch.no_grad():
        for p in net.parameters():
            p.copy_(torch.randn(p.shape) * (1 / p.shape[-1] ** 0.5 if p.ndim >= 2 else 0.3) + (p.ndim < 2))
    out = shrink((n, p.detach().numpy().copy()) for n, p in net.named_parameters())
    rgb = np.array([[[x * 7 + y, y * 7, (x * y) % 256] for x in range(32)] for y in range(32)], np.uint8)
    tokens = [[5, 17, 39, 1, 0, 0, 0, 0]]
    see, say = asked(eight_in(net), rgb[None], tokens)
    out |= {"want.see": see[0], "want.say": say[0], "words": np.zeros(80, np.uint8)}
    write(to, out, {"heads": "2"})


if __name__ == "__main__":
    {"make": make, "compare": compare, "tiny": tiny}[sys.argv[1]](*sys.argv[2:])
