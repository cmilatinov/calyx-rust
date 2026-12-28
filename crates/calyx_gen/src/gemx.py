"""Makes a motion from a video of a person with NVIDIA's GEM-X, in the Python that `doctor`
installs beside it.

It writes how SOMA's 77 joints turn. `video.rs` picks the bones that `recorded.py` reads.

usage: python -I gemx.py length video
       python -I gemx.py make job.json
"""

import json
import os
import sys
from pathlib import Path

FPS = 30


def length(video):
    """How many whole frames `video` has at 30 in a second, counted as GEM-X does."""
    import cv2

    capture = cv2.VideoCapture(video)
    frames = capture.get(cv2.CAP_PROP_FRAME_COUNT)
    speed = capture.get(cv2.CAP_PROP_FPS)
    if not capture.isOpened() or frames <= 0 or not speed > 0:
        sys.exit(f"cannot read {video} as a video")
    return int(frames / speed * FPS + 1e-6)


def make(job):
    tool, models, folder = (Path(job[key]) for key in ("tool", "models", "folder"))
    source = next(tool.glob("GEM-X-*"))
    # Two of the three weights are read by code that would run what a file tells it to.
    os.environ["TORCH_FORCE_WEIGHTS_ONLY_LOAD"] = "1"
    os.environ["HF_HUB_OFFLINE"] = "1"
    os.environ["PATH"] = os.pathsep.join([str(tool / "bin"), os.environ["PATH"]])
    sys.path.insert(0, str(source))

    import numpy as np
    import torch
    import yaml
    from gem.inference.body_video import run_body_video
    from gem.inference.postprocess import postprocess_motion_result
    from gem.motion.frontend.joint_sets import SOMA77_JOINT_NAMES

    config = yaml.safe_load(
        (source / "docs/configs/body_video_native77.yaml").read_text(encoding="utf-8")
    )
    for part in ("pose", "observations", "motion"):
        for key in ("checkpoint", "stats"):
            if key in config[part]:
                config[part][key] = str(models / Path(config[part][key]).name)
    config["detector"]["checkpoint"] = str(next(models.glob("yolox/**/end2end.onnx")))
    config["camera"]["mode"] = "static"

    frames = job["frames"]
    result = run_body_video(
        job["video"],
        config,
        device="cuda",
        duration=frames / FPS,
        progress=lambda message: print(message, flush=True),
    )
    result = postprocess_motion_result(result, soma_assets=str(models / "soma"), device="cuda")
    body = {
        key: result["pred_soma_params_global"][key][0].cpu().numpy()
        for key in ("transl", "global_orient", "body_pose")
    }
    made = len(body["transl"])
    if made < frames:
        sys.exit(f"the video gave {made} frames instead of {frames}")
    turns = np.concatenate(
        [body["global_orient"].reshape(made, 1, 3), body["body_pose"].reshape(made, 76, 3)], 1
    )
    body["transl"][:frames].astype("<f4").tofile(folder / "soma_hips.f32")
    turns[:frames].astype("<f4").tofile(folder / "soma_turns.f32")
    (folder / "soma_joints.json").write_text(json.dumps(SOMA77_JOINT_NAMES), encoding="utf-8")
    print(f"GPU memory of PyTorch: {torch.cuda.max_memory_reserved() >> 20} MiB")


if __name__ == "__main__":
    command, argument = sys.argv[1:]
    if command == "length":
        print(length(argument))
    else:
        make(json.loads(Path(argument).read_text(encoding="utf-8")))
