"""What the network of its authors makes of the first pictures of a video, to compare src/media/things/net.rs with it:
python3 tools/things.py EdgeTAM edgetam.pt film.mp4 folder [pictures]
EdgeTAM is a checkout of github.com/facebookresearch/EdgeTAM, and torch, timm, hydra-core, iopath and pillow are installed. Then
THINGS=folder cargo test same_as_its_authors -- --ignored --nocapture"""
import os, shutil, subprocess, sys

code, weights, film, out = sys.argv[1:5]
many = sys.argv[5] if len(sys.argv) > 5 else "5"
# not this folder, there is another copy.py in it
sys.path[0] = code
import numpy as np
import torch
from PIL import Image
from sam2.build_sam import build_sam2_video_predictor

os.makedirs(out + "/jpg", exist_ok=True)
shutil.copy(weights, out + "/edgetam.pt")
subprocess.run(["ffmpeg", "-v", "error", "-y", "-i", film, "-vf", "scale=1024:1024", "-frames:v", many, "-q:v", "1", out + "/jpg/%05d.jpg"], check=True)
net = build_sam2_video_predictor("edgetam.yaml", weights, device="cpu")
with torch.inference_mode():
    state = net.init_state(video_path=out + "/jpg")
    # a dog in 01_dog.mp4 of its examples
    net.add_new_points_or_box(state, 0, 1, points=np.array([[0.476 * 1024, 0.6 * 1024]], np.float32), labels=np.array([1], np.int32))
    for i, _, _ in net.propagate_in_video(state):
        both = state["output_dict"]
        one = both["cond_frame_outputs"].get(i) or both["non_cond_frame_outputs"][i]
        one["pred_masks"][0, 0].float().numpy().astype("<f4").tofile(f"{out}/{i}.mask")
        np.asarray(Image.open(f"{out}/jpg/{i + 1:05d}.jpg").convert("RGB")).tofile(f"{out}/{i}.rgb")
