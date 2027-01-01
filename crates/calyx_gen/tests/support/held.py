"""Gives a figure a club that lies aslant in its right hand and hangs on its hips, or on a finger
that bends. The club has a guard with far more corners than itself. Checks
that the club goes where the hand does, points where the key says, and does not lift the feet.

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
from mathutils import Quaternion, Vector

from clip import Figure, key, loosen_wrists, save, save_places, standing, unit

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


def armed(path, holder):
    """Writes the figure with a club that hangs on the bone `holder`."""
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
    finger = rig.data.edit_bones.new("index")
    finger.head, finger.tail = into @ hand, into @ (hand + way * 0.1)
    finger.parent = rig.data.edit_bones["arm_joint_R_3"]
    bone.parent = rig.data.edit_bones[holder]
    bpy.ops.object.mode_set(mode="OBJECT")
    across = way.orthogonal().normalized() * 0.03
    ring = [across, way.cross(across), -across, -way.cross(across)]
    mesh = bpy.data.meshes.new("club")
    faces = [(n, (n + 1) % 4, 4 + (n + 1) % 4, 4 + n) for n in range(4)]
    corners = [end + side for end in ends for side in ring]
    # A thin plate as wide as an arm is long, in many pieces.
    guard = unit(across) * 0.8
    for n in range(400):
        start = hand + way * 0.2 + guard * (n / 400 - 0.5)
        first = len(corners)
        corners += [start, start + guard / 400, start + guard / 400 + way * 0.01, start + way * 0.01]
        faces.append(tuple(range(first, first + 4)))
    mesh.from_pydata([into @ corner for corner in corners], [], faces)
    club = bpy.data.objects.new("club", mesh)
    bpy.context.scene.collection.objects.link(club)
    club.parent = rig
    club.vertex_groups.new(name="club").add(range(len(corners)), 1.0, "REPLACE")
    club.modifiers.new("rig", "ARMATURE").object = rig
    bpy.ops.export_scene.gltf(filepath=path, export_animations=False)


def check(holder):
    with tempfile.TemporaryDirectory() as work:
        path = os.path.join(work, "armed.glb")
        armed(path, holder)
        hold = {"frame": 0, "free": [], "right_hand": [0.2, 0.9, 0.4], "right_hand_aim": AIM}
        held = {"left_holds": None, "right_holds": "club"}
        job = {"character": path, "bones": BONES, "keys": [hold], **held}
        figure = Figure(job)
        poses = key(figure, standing(figure, 5), job)
        table = os.path.join(work, "places.csv")
        save_places(figure, poses, table)
        with open(table, newline="", encoding="utf-8") as file:
            row = list(csv.DictReader(file))[3]

    soles = figure.points_of([BONES["limbs"][side + "_foot"] for side in SIDES])
    assert abs(soles[:, 2].min()) < 1e-4, f"the feet are at {soles[:, 2].min()}"
    rest = figure.points_of(["club"])
    assert rest[:, 2].min() < -0.1, "the club is not below the feet"

    bent = {"index": ("right_hand", Quaternion((1, 0, 0), 1.5))}
    save(figure, poses, [bent] * 5, "strike")
    bpy.context.scene.frame_set(3)
    club = next(obj for obj in figure.meshes if obj.name.startswith("club"))
    shown = club.evaluated_get(bpy.context.evaluated_depsgraph_get())
    points = np.array([shown.matrix_world @ v.co for v in shown.data.vertices])
    way = unit(figure.way(AIM))
    hand = poses[3].place["right_hand"]
    along = (points - np.array(hand)) @ np.array(way)
    # The club is 2.5 m long below the hand and 0.5 m above it, and 3 cm thick.
    assert abs(along.min() + 2.5) < 0.01 and abs(along.max() - 0.5) < 0.01, along
    ends = {"end": points[along < -2.4].mean(0), "top": points[along > 0.4].mean(0)}
    for name, end in ends.items():
        off = Vector(end) - hand
        assert (off - way * off.dot(way)).length < 0.01, f"the {name} is beside the line of the key"
        told = [float(row[f"right_held_{name}_{axis}"]) for axis in ("right", "up", "ahead")]
        assert np.abs(np.array(told) - figure.shown(end)).max() < 0.05, f"{told} for the {name}"


def check_moved():
    """A club that slides and leans in the fist still points where the key says, and the other hand
    is on it."""
    with tempfile.TemporaryDirectory() as work:
        path = os.path.join(work, "armed.glb")
        armed(path, "arm_joint_R_3")
        hold = {"frame": 0, "free": [], "right_hand": [0.1, 0.9, 0.35], "right_hand_aim": AIM}
        hold |= {"right_held": [0.3, 20, 10], "left_hand_on": [-0.25, 0.06, 0.02]}
        held = {"left_holds": None, "right_holds": "club"}
        figure = Figure({"character": path, "bones": BONES, "keys": [hold], **held})
        poses = key(figure, standing(figure, 5), {"keys": [hold]})
        # The left hand takes hold of it in the course of ten frames.
        hangs = {name: value for name, value in hold.items() if name != "left_hand_on"}
        takes = hold | {"frame": 10}
        slow = key(figure, standing(figure, 11), {"keys": [hangs, takes]})
    turned = [slow[0].turn["left_hand"].rotation_difference(p.turn["left_hand"]).angle for p in slow]
    assert turned[10] > 0.3, f"the left hand turns by {turned[10]}, which is too little to judge"
    assert 0 < turned[2] < 0.2 * turned[10], f"the left hand snaps onto the club: {turned}"
    assert abs(turned[5] - turned[10] / 2) < 0.1 * turned[10], f"not half of the way: {turned}"

    sways = {(side, "middle"): [0.5] * 5 for side in SIDES}
    for aim in ({}, {"right_hand_aim": AIM}):
        was = [dict(pose.turn) for pose in poses]
        loosen_wrists(figure, poses, {"keys": [{"left_hand_on": [-0.25, 0.06, 0.02]} | aim]}, sways)
        assert was == [pose.turn for pose in poses], "a hand on the club swings"
    save(figure, poses, [{}] * 5, "strike")
    bpy.context.scene.frame_set(3)
    club = next(obj for obj in figure.meshes if obj.name.startswith("club"))
    shown = club.evaluated_get(bpy.context.evaluated_depsgraph_get())
    points = np.array([shown.matrix_world @ v.co for v in shown.data.vertices])
    way, pose = unit(figure.way(AIM)), poses[3]
    top, end = (pose.held_at("right", spot) for spot in figure.ends["right"])
    assert unit(top - end).dot(way) > 0.9999, "the club does not point along the key"
    along = points @ np.array(way)
    assert abs(along.max() - top.dot(way)) < 0.01 and abs(along.min() - end.dot(way)) < 0.01
    fist = pose.place["right_hand"]
    assert abs((top - fist).dot(way) - 0.8) < 0.03, f"it slid by {(top - fist).dot(way) - 0.5}"
    _, fingers, _, palm = figure.fingers["left"]
    turn = pose.turn["left_hand"]
    spot = pose.place["left_hand"] + turn @ (fingers * 0.06 + palm * 0.02) - end
    off = (spot - way * spot.dot(way)).length
    assert off < 0.01, f"the left hand is {off} beside the club"


for holder in ("torso_joint_1", "index"):
    check(holder)
check_moved()
print("the club follows")
