"""What the network of its authors makes of a sound, to compare tools/speech/split.cpp with it:
python3 -I tools/split.py stem-fission folder [weights]
stem-fission is a checkout of github.com/facebookresearch/stem-fission, and torch, torchaudio and numpy are installed. With the
folder where its two files are it is the real v1-Small, which takes minutes. Without it is a small one of chance, made here. Then
RUSTCUT_SPEECH=.../rustcut-speech SPLIT=folder cargo test same_parts_as_its_authors -- --ignored --nocapture"""
import sys

code, out = sys.argv[1:3]
sys.path.insert(0, code)
import numpy as np
import torch
from stem_fission.encoder import AudioEncoder, EncoderConfig
from stem_fission.models import MODELS, load_pretrained
from stem_fission.separator import Separator, SeparatorConfig

torch.manual_seed(7)
RATE, CHUNK, STEP, FADE = 44100, 8 * 44100, 6 * 44100, 8 * 4410
if len(sys.argv) > 3:
    of = MODELS["v1-Small"]
    (weights,) = of.separator_weights.values()
    load = lambda kind, config, file: load_pretrained(kind, config, file, device=torch.device("cpu"), dtype=torch.float32, weights_dir=sys.argv[3])
    encoder, separator = load(AudioEncoder, of.encoder, of.encoder_weights), load(Separator, of.separator, weights)
else:
    encoder = AudioEncoder(EncoderConfig(dim=128, depth=2, heads=2))
    separator = Separator(SeparatorConfig(stems=4, dim=64, heads=1, bands=8, spectral_dim=16, spectral_heads=4, feature_layers=3, strides=(1, 2, 4, 8, 8, 4, 2, 1), conv_kernel=9, value_gain=True))
    for p in separator.parameters():
        if p.abs().max() == 0:
            torch.nn.init.normal_(p, std=0.3)
torch.save(encoder.state_dict(), out + "/encoder.pt")
torch.save(separator.state_dict(), out + "/separator.pt")

# a tone that climbs, a beat and a hum, 10 seconds
t = np.arange(10 * RATE) / RATE
beat = np.sin(2 * np.pi * 60 * t) * np.exp(-8 * (t % 0.5)) + np.random.default_rng(7).normal(0, 0.2, len(t)) * np.exp(-30 * ((t + 0.25) % 0.5))
climbs = np.sin(2 * np.pi * (220 * t + 30 * t**2))
song = np.stack([0.3 * beat + 0.2 * climbs, 0.3 * beat + 0.1 * climbs + 0.1 * np.sin(2 * np.pi * 110 * t)], 1).astype("<f4")
song.tofile(out + "/song.f32")

# piece after piece as on the processor, where two overlap by two seconds. Beyond the ends stands a mirror
n = len(song)
total, weight = np.zeros((8, n)), np.zeros(n)
fade = np.minimum(1, np.minimum(np.arange(CHUNK), np.arange(CHUNK)[::-1]) / (FADE - 1))
with torch.inference_mode():
    for start in range(STEP - CHUNK, n, STEP):
        at = np.arange(start, start + CHUNK)
        round_ = np.abs(at) % (2 * (n - 1))
        x = torch.from_numpy(song[np.where(round_ < n, round_, 2 * (n - 1) - round_)].T[None].copy())
        made = separator(x, encoder(x))[0].numpy()[[3, 0, 1, 2]].reshape(8, CHUNK)
        here = (at >= 0) & (at < n)
        total[:, at[here]] += made[:, here] * fade[here]
        weight[at[here]] += fade[here]
(total / weight).T.astype("<f4").tofile(out + "/parts.f32")
