"""Reads recorded motions, for the scripts that put them on a body.

Kimodo makes them, and `video.rs` writes those of GEM-X in the same form.
"""

import math
from pathlib import Path

import numpy as np
from mathutils import Quaternion, Vector

# The skeleton of Kimodo's motions: every bone with its parent and its place in that one
# while they stand in a T-pose, in meters, with Y up and the front at +Z. From
# scripts/export_bvh.py of https://github.com/localai-org/kimodo.cpp (Apache-2.0).
RECORDED = [
    ("Hips", None, (0, 0, 0)),
    ("Spine1", "Hips", (-0.00014, 0.05004, -0.00054)),
    ("Spine2", "Spine1", (0, 0.07125, -0.0003)),
    ("Chest", "Spine2", (0, 0.0755, -0.00816)),
    ("Neck1", "Chest", (-0.00182, 0.26311, -0.00553)),
    ("Neck2", "Neck1", (0, 0.07709, 0.02303)),
    ("Head", "Neck2", (0, 0.06129, 0.01954)),
    ("Jaw", "Head", (0.00003, 0.00476, 0.03095)),
    ("LeftEye", "Head", (0.03206, 0.0538, 0.07587)),
    ("RightEye", "Head", (-0.03222, 0.05362, 0.07558)),
    ("LeftShoulder", "Chest", (0.01622, 0.23237, 0.05113)),
    ("LeftArm", "LeftShoulder", (0.1492, 0, -0.05502)),
    ("LeftForeArm", "LeftArm", (0.28739, 0, -0.00003)),
    ("LeftHand", "LeftForeArm", (0.27094, 0, 0.00003)),
    ("LeftHandThumbEnd", "LeftHand", (0.12269, -0.0322, 0.04833)),
    ("LeftHandMiddleEnd", "LeftHand", (0.19012, -0.00313, -0.00034)),
    ("RightShoulder", "Chest", (-0.0138, 0.2318, 0.05214)),
    ("RightArm", "RightShoulder", (-0.15037, 0, -0.05546)),
    ("RightForeArm", "RightArm", (-0.28737, 0, -0.00003)),
    ("RightHand", "RightForeArm", (-0.27134, 0, 0.00003)),
    ("RightHandThumbEnd", "RightHand", (-0.12264, -0.03211, 0.04804)),
    ("RightHandMiddleEnd", "RightHand", (-0.19001, -0.00307, -0.00032)),
    ("LeftLeg", "Hips", (0.10043, -0.08435, 0.02596)),
    ("LeftShin", "LeftLeg", (0, -0.43222, -0.00803)),
    ("LeftFoot", "LeftShin", (0, -0.42155, -0.03482)),
    ("LeftToeBase", "LeftFoot", (0, -0.05059, 0.13232)),
    ("RightLeg", "Hips", (-0.10047, -0.08295, 0.0262)),
    ("RightShin", "RightLeg", (0, -0.43362, -0.00806)),
    ("RightFoot", "RightShin", (0, -0.42117, -0.03478)),
    ("RightToeBase", "RightFoot", (0, -0.0508, 0.13284)),
]
NUMBER = {name: number for number, (name, *_) in enumerate(RECORDED)}


def other(name):
    """The same bone on the other side."""
    if name.startswith("Left"):
        return "Right" + name[4:]
    return "Left" + name[5:] if name.startswith("Right") else name


def read(folder, mirrored):
    """The place of every bone in every frame, its turn away from the T-pose as w, x, y, z,
    and its place in the bone that holds it while in that pose. Z is up, and the front of the
    T-pose is at -Y. `mirrored` swaps left and right."""
    root = np.fromfile(Path(folder, "root_positions.f32"), "<f4").reshape(-1, 3)
    frames = len(root)
    local = np.fromfile(Path(folder, "local_rotations_xyzw.f32"), "<f4")
    local = local.reshape(frames, len(RECORDED), 4).astype(float)
    upright = Quaternion((1, 0, 0), math.pi / 2)
    points = np.zeros((frames, len(RECORDED), 3))
    turns = np.zeros((frames, len(RECORDED), 4))
    for frame in range(frames):
        whole = []
        for number, (_, parent, offset) in enumerate(RECORDED):
            x, y, z, w = local[frame, number]
            turn = Quaternion((w, x, y, z))
            place = Vector(root[frame].tolist())
            if parent:
                above = NUMBER[parent]
                place = Vector(points[frame, above]) + whole[above] @ Vector(offset)
                turn = whole[above] @ turn
            whole.append(turn)
            points[frame, number] = place
            turns[frame, number] = upright @ turn @ upright.inverted()
    points = np.stack([points[..., 0], -points[..., 2], points[..., 1]], -1)
    rest = np.array([upright @ Vector(offset) for *_, offset in RECORDED])
    if mirrored:
        # What was the left is at the place of the right now.
        swapped = [NUMBER[other(name)] for name, *_ in RECORDED]
        points = (points * (-1, 1, 1))[:, swapped]
        turns = (turns * (1, 1, -1, -1))[:, swapped]
        rest = (rest * (-1, 1, 1))[swapped]
    return points, turns, rest
