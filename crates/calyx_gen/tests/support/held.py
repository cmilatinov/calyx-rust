"""Gives a figure a club that hangs on its hips and lies aslant in its right hand, and checks that
the club goes where the hand does, points where the key says, and does not lift the feet.

usage: blender --background --python-exit-code 1 --python held.py -- the/folder/of/clip.py figure.glb
"""

import csv
import os
import sys
import tempfile

sys.dont_write_bytecode = True
folder, model = sys.argv[sys.argv.index("--") + 1 :]
sys.path.insert(0, folder)

import bpy
import numpy as np
from mathutils import Vector

from clip import Figure, key, save, save_places, standing, unit

LIMBS = {"upper_arm": "arm_joint_{}_1", "forearm": "arm_joint_{}_2", "hand": "arm_joint_{}_3"}
LIMBS |= {"thigh": "leg_joint_{}_1", "shin": "leg_joint_{}_2", "foot": "leg_joint_{}_3"}
SIDES = {"left": "L", "right": "R"}
BONES = {
    "hips": "torso_joint_1",
    "spine": ["torso_joint_2", "torso_joint_3"],
    "neck": ["neck_joint_1"],
    "head": "neck_joint_2",
    "limbs": {
        f"{side}_{part}": name.format(letter)
        for side, letter in SIDES.items()
        for part, name in LIMBS.items()
    },
}
AIM = (0.3, 0.5, 0.8)


def armed(path):
    """Writes the figure with a club, and returns the way it points and where it is held."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.ops.import_scene.gltf(filepath=model)
    rig = next(obj for obj in bpy.context.scene.objects if obj.type == "ARMATURE")
    hand = rig.matrix_world @ rig.data.bones["arm_joint_R_3"].head_local
    # Long enough to be below the feet.
    way = unit((0.3, -0.5, 0.8))
    ends = [hand - way * 2.5, hand + way * 0.5]
    bpy.context.view_layer.objects.active = rig
    bpy.ops.object.mode_set(mode="EDIT")
    into = rig.matrix_world.inverted()
    bone = rig.data.edit_bones.new("club")
    bone.head, bone.tail = (into @ end for end in ends)
    bone.parent = rig.data.edit_bones["torso_joint_1"]
    bpy.ops.object.mode_set(mode="OBJECT")
    across = way.orthogonal().normalized() * 0.03
    ring = [across, way.cross(across), -across, -way.cross(across)]
    mesh = bpy.data.meshes.new("club")
    faces = [(n, (n + 1) % 4, 4 + (n + 1) % 4, 4 + n) for n in range(4)]
    mesh.from_pydata([into @ (end + side) for end in ends for side in ring], [], faces)
    club = bpy.data.objects.new("club", mesh)
    bpy.context.scene.collection.objects.link(club)
    club.parent = rig
    club.vertex_groups.new(name="club").add(range(8), 1.0, "REPLACE")
    club.modifiers.new("rig", "ARMATURE").object = rig
    bpy.ops.export_scene.gltf(filepath=path, export_animations=False)


with tempfile.TemporaryDirectory() as work:
    path = os.path.join(work, "armed.glb")
    armed(path)
    job = {
        "character": path,
        "bones": BONES,
        "left_holds": None,
        "right_holds": "club",
        "keys": [
            {"frame": 0, "free": [], "right_hand": [0.2, 0.9, 0.4], "right_hand_aim": list(AIM)}
        ],
    }
    figure = Figure(job)

soles = figure.points_of([BONES["limbs"][side + "_foot"] for side in SIDES])
assert abs(soles[:, 2].min()) < 1e-4, f"the feet are at {soles[:, 2].min()}"
assert figure.points_of(["club"])[:, 2].min() < -0.1, "the club is not below the feet"

poses = key(figure, standing(figure, 5), job)
save(figure, poses, [{}] * 5, "strike")
bpy.context.scene.frame_set(3)
club = min(figure.meshes, key=lambda obj: len(obj.data.vertices))
shown = club.evaluated_get(bpy.context.evaluated_depsgraph_get())
points = np.array([shown.matrix_world @ v.co for v in shown.data.vertices])
rest = figure.points_of(["club"])
upper = rest[:, 2] > rest[:, 2].mean()
low, high = points[~upper].mean(0), points[upper].mean(0)
way = unit(high - low)
assert way.dot(unit(figure.way(AIM))) > 0.9999, f"the club points to {way}"
hand = poses[3].place["right_hand"]
held = Vector(high) - way * 0.5
assert (hand - held).length < 1e-3, f"the club is held at {held}, the hand is at {hand}"

with tempfile.TemporaryDirectory() as work:
    path = os.path.join(work, "places.csv")
    save_places(figure, poses, path)
    with open(path, newline="", encoding="utf-8") as file:
        row = list(csv.DictReader(file))[3]
for name, end in (("top", high), ("end", low)):
    told = [float(row[f"right_held_{name}_{axis}"]) for axis in ("right", "up", "ahead")]
    assert np.abs(np.array(told) - figure.shown(end)).max() < 0.002, f"{told} for the {name}"
print("the club follows")
