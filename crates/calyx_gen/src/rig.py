"""Gives a person made by `prop.py` a skeleton that stands and walks.

`calyx_gen` puts this file in front of `prop.py`, whose helpers it uses.

The person stands in a T-pose, looks along -Y and is already mirrored for
Calyx. Its joints are found from the shape. `walk` and `stand` say how people move,
with numbers from studies of the human gait, and fit that to the joints: the planted
foot stays where it is, and each leg is bent to reach it.
"""

import math

import bpy
import numpy as np
from mathutils import Quaternion, Vector

# Each bone with its parent and the joints it goes between. The bones of the arms
# and legs, `ARM` and `LEG`, exist on both sides.
BODY = [
    ("pelvis", "root", "pelvis", "spine_01"),
    ("spine_01", "pelvis", "spine_01", "spine_02"),
    ("spine_02", "spine_01", "spine_02", "spine_03"),
    ("spine_03", "spine_02", "spine_03", "neck"),
    ("neck_01", "spine_03", "neck", "head"),
    ("head", "neck_01", "head", "top"),
]
ARM = [
    ("clavicle", "spine_03", "collar", "shoulder"),
    ("upperarm", "clavicle", "shoulder", "elbow"),
    ("lowerarm", "upperarm", "elbow", "forearm"),
    ("lowerarm_twist", "lowerarm", "forearm", "wrist"),
    ("hand", "lowerarm_twist", "wrist", "fingertip"),
]
LEG = [
    ("thigh", "pelvis", "hip", "knee"),
    ("calf", "thigh", "knee", "ankle"),
    ("foot", "calf", "ankle", "ball"),
    ("ball", "foot", "ball", "toe"),
]
FINGERS = ("index", "middle", "ring", "pinky")
HAND = [
    (
        f"{finger}_0{part}",
        "hand" if part == 1 else f"{finger}_0{part - 1}",
        f"{finger}_{part}",
        f"{finger}_{part + 1}",
    )
    for finger, parts in [(finger, 3) for finger in FINGERS] + [("thumb", 2)]
    for part in range(1, parts + 1)
]
# The two sides, and where each is on X.
SIDES = {"_l": 1, "_r": -1}
# How far apart the feet of a walking person are, against their hips.
STEP_WIDTH = 0.55


class Unfit(Exception):
    """Why the shape is no person in a T-pose."""


def other_side(name):
    """The file is a mirror image of what Calyx shows, so the bone on its left
    is the right one there."""
    return {"_l": name[:-2] + "_r", "_r": name[:-2] + "_l"}.get(name[-2:], name)


def middle(points):
    if not len(points):
        raise Unfit("a part of the body is missing")
    return (points.min(0) + points.max(0)) / 2


def find_joints(mesh):
    """Where the joints of the person `mesh` are. Those of the limbs have a pair,
    `<name>_l` on +X and `<name>_r` on -X."""
    surface = surface_points(positions(mesh)[triangles(mesh)], 0.01)
    height = surface[:, 2].max()
    step = height / 100
    if np.ptp(surface[:, 0]) < 0.75 * height:
        raise Unfit("its arms are not stretched out to the sides")

    def level(z, points=surface):
        return points[abs(points[:, 2] - z) < step]

    # The legs join where nothing is left of the gap between them, but wide trousers
    # touch lower. People have at least 0.45 of their height below that.
    center = middle(level(0.7 * height))[0]
    apart = [
        z
        for z in np.arange(0.1, 0.6, 0.005) * height
        if abs(level(z)[:, 0] - center).min() > 0.004 * height
    ]
    if not apart or apart[-1] < 0.25 * height:
        raise Unfit("its legs are not apart")
    crotch = max(apart[-1], 0.45 * height)
    joints = {}
    for side, way in (("_l", 1), ("_r", -1)):
        half = surface[(surface[:, 0] - center) * way > 0]

        def leg(z):
            return middle(level(z, half))

        ankle, below = 0.055 * height, crotch - 0.06 * height
        # A leg that stands apart goes on in its direction above the crotch.
        lean = (leg(below) - leg(0.5 * below)) / (0.5 * below)
        hip = crotch + 0.045 * height
        joints["hip" + side] = leg(below) + lean * (hip - below)
        joints["knee" + side] = leg((hip + ankle) / 2)
        joints["ankle" + side] = leg(1.6 * ankle)
        foot = half[half[:, 2] < ankle]
        if not len(foot) or foot[:, 2].min() > 0.015 * height:
            raise Unfit("its feet are not level")
        toe = foot[:, 1].min()
        heel = foot[:, 1].max()
        joints["ankle" + side][1:] = heel - 0.28 * (heel - toe), ankle
        if joints["ankle" + side][1] - toe < 0.06 * height:
            raise Unfit("its feet do not point to the front")
        x = middle(foot)[0]
        joints["ball" + side] = np.array((x, toe + 0.3 * (heel - toe), 0.012 * height))
        front, rear = (
            foot[foot[:, 1] < toe + 0.2 * (heel - toe)],
            foot[foot[:, 1] > heel - 0.2 * (heel - toe)],
        )
        joints["toe" + side] = np.array((middle(front)[0], toe, 0.012 * height))
        joints["heel" + side] = np.array((middle(rear)[0], heel, 0))

        out = (half[:, 0] - center) * way
        tip = out.max()

        def across(x):
            """The arm where it is `x` away from the middle."""
            return half[abs(out - x) < step]

        def thickness(x):
            return np.ptp(across(x)[:, 2])

        # From the hand inward, the body begins where the arm is no longer thin.
        inward = np.arange(tip - 0.2 * height, 0, -step / 2)
        armpit = next((x for x in inward if thickness(x) > 0.17 * height), None)
        if armpit is None or tip - armpit < 0.25 * height:
            raise Unfit("its arms do not stand off its body")
        # Under a sleeve the shoulder does not show, so it is where people have it.
        shoulder = 0.24 * tip
        wrist = min(np.arange(0.08, 0.13, 0.005) * height, key=lambda x: thickness(tip - x))
        wrist = tip - wrist
        arm = middle(across(armpit + 0.03 * height))
        above = across(shoulder)
        above = above[above[:, 2] < 0.9 * height][:, 2].max() - 0.05 * height
        elbow = (shoulder + wrist) / 2
        joints["shoulder" + side] = np.array((center + way * shoulder, arm[1], above))
        joints["elbow" + side] = middle(across(elbow))
        joints["wrist" + side] = middle(across(wrist))
        joints["forearm" + side] = (joints["elbow" + side] + joints["wrist" + side]) / 2
        joints.update(find_fingers(half[out > wrist], joints["wrist" + side], side))

    chest = (joints["shoulder_l"] + joints["shoulder_r"]) / 2
    neck = min(
        np.arange(chest[2] + 0.04 * height, 0.93 * height, step / 2),
        key=lambda z: np.ptp(level(z)[:, 0]),
    )
    hips = (joints["hip_l"] + joints["hip_r"]) / 2
    back = middle(level((hips[2] + chest[2]) / 2))[1]
    joints["pelvis"] = np.array((center, back, hips[2]))
    # The seat hides where the hip is from front to back. People stand with their
    # knees straight, so it is above the knee, or a little toward the middle.
    for side in ("_l", "_r"):
        joints["hip" + side][1] = (back + joints["knee" + side][1]) / 2
    joints["neck"] = np.array((center, chest[1], chest[2] + 0.4 * (neck - chest[2])))
    for number, part in ((1, 0.2), (2, 0.42), (3, 0.68)):
        spine = joints["pelvis"] + (joints["neck"] - joints["pelvis"]) * part
        joints[f"spine_0{number}"] = spine
    joints["head"] = np.array((center, middle(level(neck))[1], neck + 0.01 * height))
    joints["top"] = np.array((center, joints["head"][1], height))
    for side, way in (("_l", 1), ("_r", -1)):
        collar = joints["neck"] + (0.02 * height * way, 0, -0.015 * height)
        joints["collar" + side] = collar
    return joints


def find_fingers(hand, wrist, side):
    """The joints of the flat `hand`, whatever way its palm looks. The generator often
    joins the fingers, so they share its width."""
    away = hand - wrist
    reach = np.linalg.norm(away, axis=1)
    along = away[reach > 0.8 * reach.max()].mean(0)
    along /= np.linalg.norm(along)
    far = away @ along
    length = far.max()
    # A hand is wider than thick.
    flat = away[(far > 0.35 * length)] - np.outer(far[far > 0.35 * length], along)
    across = np.linalg.svd(flat - flat.mean(0), full_matrices=False)[2][0]
    across -= along * (across @ along)
    across /= np.linalg.norm(across)
    front = away @ across
    row = front[(far > 0.68 * length) & (far < 0.82 * length)]
    if not len(row):
        raise Unfit("it has no hands")
    # With the arms out, the thumb is in front or on top.
    if across[2] < across[1]:
        across, front, row = -across, -front, -row
    near, width = row.max(), np.ptp(row)

    def at(u, v):
        close = np.argsort((far - u) ** 2 + (front - v) ** 2)[:24]
        depth = away[close] - np.outer(far[close], along) - np.outer(front[close], across)
        return wrist + along * u + across * v + middle(depth)

    joints = {"fingertip" + side: at(0.97 * length, near - width / 2)}
    for number, (finger, knuckle) in enumerate(zip(FINGERS, (0.5, 0.52, 0.5, 0.46))):
        lane = near - width * (number + 0.5) / 4
        inside = abs(front - lane) < width / 8
        tip = far[inside & (far > 0.6 * length)].max(initial=0.8 * length)
        for part, share in enumerate((0, 0.45, 0.75, 0.98), 1):
            u = knuckle * length + (tip - knuckle * length) * share
            joints[f"{finger}_{part}{side}"] = at(u, lane)
    beside = (far > 0.25 * length) & (far < 0.66 * length)
    end = np.flatnonzero(beside)[front[beside].argmax()]
    base = at(0.17 * length, near - 0.3 * width)
    for part, share in enumerate((0, 0.55, 0.95), 1):
        joints[f"thumb_{part}{side}"] = base + (hand[end] - base) * share
    return joints


def hold_fingers(body, skeleton, joints):
    """Gives the points of the fingers, which so far follow the hand, to the bones of
    the fingers. Joined fingers bend together, each a little more than the last."""
    points = positions(body.data).astype(float)
    for side in SIDES:
        real = other_side("hand" + side)
        group = body.vertex_groups[real]
        wrist = joints["wrist" + side]
        along = joints["fingertip" + side] - wrist
        length = np.linalg.norm(along) / 0.97
        along = along / np.linalg.norm(along)
        across = joints["index_1" + side] - joints["pinky_1" + side]
        across -= along * (across @ along)
        lane = np.linalg.norm(across) / 3
        across /= np.linalg.norm(across)
        base, top = joints["thumb_1" + side], joints["thumb_3" + side]
        thumb = top - base
        first = (joints["index_1" + side] - wrist) @ across
        for vertex in body.data.vertices:
            held = next((g.weight for g in vertex.groups if g.group == group.index), 0)
            if held < 0.05:
                continue
            point = points[vertex.index]
            u, v = (point - wrist) @ along, (point - wrist) @ across
            t = (point - base) @ thumb / (thumb @ thumb)
            off = np.linalg.norm(point - base - thumb * np.clip(t, 0, 1))
            shares = {}
            is_thumb = float(
                smooth_step(0.05, 0.4, t) * (1 - smooth_step(0.13, 0.2, off / length))
            )
            is_thumb *= (
                float(1 - smooth_step(0.0, 0.5, (first - v) / lane)) if u > 0.45 * length else 1
            )
            if is_thumb > 0.02:
                bent = float(smooth_step(0.45, 0.68, t))
                shares = {"thumb_01": is_thumb * (1 - bent), "thumb_02": is_thumb * bent}
            else:
                spot = np.clip((first - v) / lane, 0, 3)
                low = min(int(spot), 2)
                mix = float(smooth_step(0.38, 0.62, spot - low))
                for number, share in ((low, 1 - mix), (low + 1, mix)):
                    finger = FINGERS[number]
                    knots = [
                        (joints[f"{finger}_{part}{side}"] - wrist) @ along for part in (1, 2, 3)
                    ]
                    passed = [
                        float(smooth_step(k - 0.045 * length, k + 0.045 * length, u))
                        for k in knots
                    ]
                    passed.append(0.0)
                    for part in (1, 2, 3):
                        shares[f"{finger}_0{part}"] = share * (passed[part - 1] - passed[part])
            for name, share in shares.items():
                if share > 0.004:
                    body.vertex_groups[other_side(name + side)].add(
                        [vertex.index], held * share, "REPLACE"
                    )
            group.add([vertex.index], held * max(0, 1 - sum(shares.values())), "REPLACE")
    activate(body)
    bpy.ops.object.vertex_group_limit_total(group_select_mode="ALL", limit=4)
    bpy.ops.object.vertex_group_normalize_all(group_select_mode="ALL", lock_active=False)


def bones():
    """Every bone with its parent and its two joints."""
    yield from BODY
    for name, parent, start, end in ARM + HAND + LEG:
        for side in ("_l", "_r"):
            above = parent if parent in ("pelvis", "spine_03") else parent + side
            yield name + side, above, start + side, end + side


def make_skeleton(joints):
    """An armature with the bones between `joints`."""
    skeleton = bpy.data.objects.new("skeleton", bpy.data.armatures.new("skeleton"))
    bpy.context.scene.collection.objects.link(skeleton)
    activate(skeleton)
    bpy.ops.object.mode_set(mode="EDIT")
    edit = skeleton.data.edit_bones
    root = edit.new("root")
    root.head, root.tail = (0, 0, 0), (0, -0.2, 0)
    root.use_deform = False
    for name, parent, start, end in bones():
        bone = edit.new(other_side(name))
        bone.head, bone.tail = joints[start], joints[end]
        bone.parent = edit[other_side(parent)]
    bpy.ops.object.mode_set(mode="OBJECT")
    # Fingers this close to each other confuse the automatic weights.
    for name, *_ in HAND:
        for side in SIDES:
            skeleton.data.bones[name + side].use_deform = False
    return skeleton


def attach(body, skeleton):
    """Gives every point of `body` the bones that move it, four at most."""
    # Blender finds the weights only on one closed surface, and the head is a part of
    # its own that reaches into the collar. So they are found on a fused copy.
    fused = body.copy()
    fused.data = body.data.copy()
    bpy.context.scene.collection.objects.link(fused)
    activate(fused)
    modifier = fused.modifiers.new("fused", "REMESH")
    modifier.mode = "VOXEL"
    modifier.voxel_size = 0.007 * body.dimensions.z
    bpy.ops.object.modifier_apply(modifier=modifier.name)
    # One crumb that no bone reaches, and nothing gets a weight.
    points, tris, _ = largest_part(positions(fused.data), triangles(fused.data))
    fused.data = bpy.data.meshes.new("fused")
    fused.data.from_pydata(points.tolist(), [], tris.tolist())
    activate(fused, skeleton)
    bpy.ops.object.parent_set(type="ARMATURE_AUTO")
    loose = sum(sum(g.weight for g in v.groups) < 0.5 for v in fused.data.vertices)
    # Sharp borders between the bones would fold the cloth at the shoulders.
    activate(fused)
    bpy.ops.object.mode_set(mode="WEIGHT_PAINT")
    bpy.ops.object.vertex_group_smooth(group_select_mode="ALL", factor=0.5, repeat=6)
    bpy.ops.object.mode_set(mode="OBJECT")
    if loose > 0.02 * len(fused.data.vertices):
        raise Unfit("its skin does not hold on to the bones")

    activate(body, skeleton)
    bpy.ops.object.parent_set(type="ARMATURE_NAME")
    activate(body)
    copy = body.modifiers.new("weights", "DATA_TRANSFER")
    copy.object = fused
    copy.use_vert_data = True
    copy.data_types_verts = {"VGROUP_WEIGHTS"}
    copy.vert_mapping = "POLYINTERP_NEAREST"
    bpy.ops.object.modifier_apply(modifier=copy.name)
    bpy.data.objects.remove(fused)
    bpy.ops.object.vertex_group_limit_total(group_select_mode="ALL", limit=4)
    bpy.ops.object.vertex_group_normalize_all(group_select_mode="ALL", lock_active=False)


# One stride of a real person, from one heel strike of a foot to the next, at even steps.
# Measured in walk 35_01 of the Carnegie Mellon motion capture database
# (mocap.cs.cmu.edu), which "may be copied, modified, or redistributed without
# permission". Both sides are averaged, so the walk is even.
STRIDE = 1.667  # Leg lengths per stride.
STRIDE_TIME = 1.117  # Seconds, for a person of 1.8 m.
WALK = {
    # The ankle ahead of the hips
    "ahead": [
        36.2,
        31.8,
        26.4,
        19.0,
        10.7,
        2.5,
        -5.8,
        -13.9,
        -21.9,
        -30.0,
        -37.4,
        -43.6,
        -45.9,
        -41.3,
        -34.4,
        -25.0,
        -13.7,
        -0.6,
        14.6,
        29.7,
    ],
    # and above its lowest place, in percent of the leg.
    "lift": [
        1.3,
        0.2,
        0.1,
        0.4,
        0.7,
        1.0,
        1.1,
        1.4,
        1.5,
        2.1,
        3.4,
        6.7,
        11.9,
        17.0,
        20.8,
        20.5,
        15.8,
        9.7,
        4.1,
        1.9,
    ],
    # The toes up from the floor, in degrees.
    "foot": [
        24.5,
        14.7,
        3.4,
        -0.3,
        -2.3,
        -2.9,
        -4.1,
        -4.3,
        -5.3,
        -6.7,
        -10.6,
        -20.3,
        -41.8,
        -72.3,
        -74.3,
        -56.8,
        -40.2,
        -20.6,
        -7.2,
        11.6,
    ],
    # The upper arm ahead, its elbow bent and the arm away from the body.
    "arm": [
        -9.0,
        -9.0,
        -7.8,
        -7.0,
        -6.0,
        -4.0,
        -2.5,
        -1.0,
        0.7,
        2.8,
        4.4,
        4.7,
        4.0,
        2.2,
        1.1,
        -0.3,
        -2.4,
        -4.6,
        -6.6,
        -7.8,
    ],
    "elbow": [
        27.1,
        25.4,
        23.1,
        22.9,
        23.2,
        23.6,
        26.2,
        29.4,
        32.0,
        32.9,
        33.2,
        33.0,
        32.0,
        31.5,
        30.2,
        29.3,
        29.3,
        29.6,
        29.8,
        28.4,
    ],
    "out": [
        -0.4,
        -0.7,
        -0.7,
        -0.3,
        1.0,
        2.7,
        4.7,
        6.7,
        8.3,
        9.3,
        9.4,
        9.2,
        8.1,
        6.7,
        5.6,
        4.2,
        3.2,
        2.3,
        1.3,
        0.3,
    ],
    # The hips up, to the left and ahead, in percent of the leg.
    "rise": [
        -1.3,
        -1.6,
        -1.1,
        -0.1,
        0.9,
        1.5,
        1.4,
        0.6,
        0.1,
        -0.4,
        -1.3,
        -1.6,
        -1.1,
        -0.1,
        0.9,
        1.5,
        1.4,
        0.6,
        0.1,
        -0.4,
    ],
    "sway": [
        -2.6,
        -1.5,
        -0.1,
        1.3,
        2.4,
        2.8,
        3.0,
        3.2,
        3.2,
        3.0,
        2.6,
        1.5,
        0.1,
        -1.3,
        -2.4,
        -2.8,
        -3.0,
        -3.2,
        -3.2,
        -3.0,
    ],
    "surge": [
        -1.8,
        -1.0,
        0.6,
        1.6,
        1.7,
        1.4,
        0.7,
        -0.2,
        -1.2,
        -1.7,
        -1.8,
        -1.0,
        0.6,
        1.6,
        1.7,
        1.4,
        0.7,
        -0.2,
        -1.2,
        -1.7,
    ],
    # The pelvis and the chest with their left side turned back and lifted.
    "pelvis_yaw": [
        -2.1,
        -2.1,
        -1.3,
        -1.1,
        -0.9,
        -0.2,
        -0.0,
        0.7,
        0.7,
        1.2,
        2.1,
        2.1,
        1.3,
        1.1,
        0.9,
        0.2,
        0.0,
        -0.7,
        -0.7,
        -1.2,
    ],
    "pelvis_drop": [
        -5.4,
        -4.6,
        -2.6,
        -0.3,
        2.1,
        2.5,
        2.8,
        3.8,
        4.4,
        4.9,
        5.4,
        4.6,
        2.6,
        0.3,
        -2.1,
        -2.5,
        -2.8,
        -3.8,
        -4.4,
        -4.9,
    ],
    "chest_yaw": [
        4.2,
        4.4,
        4.8,
        4.4,
        2.8,
        1.3,
        -0.4,
        -1.8,
        -2.9,
        -3.8,
        -4.2,
        -4.4,
        -4.8,
        -4.4,
        -2.8,
        -1.3,
        0.4,
        1.8,
        2.9,
        3.8,
    ],
    "chest_drop": [
        -1.6,
        -1.6,
        -1.6,
        -1.5,
        -1.1,
        -0.5,
        0.2,
        0.8,
        1.1,
        1.4,
        1.6,
        1.6,
        1.6,
        1.5,
        1.1,
        0.5,
        -0.2,
        -0.8,
        -1.1,
        -1.4,
    ],
}
# A foot leaves the floor after this part of the stride.
STANCE = 0.615
# The path of a foot is blurred over this many frames, so it lands softly.
SOFT = 1.0
# The toes bend up to this far while the heel rises.
TOE_BEND = 25
FPS = 30
# In a T-pose the shoulders are raised this far.
SHOULDER_DROP = 13


def walked(name, parts):
    """The smooth periodic curve through the values of `WALK`, at `parts` of the stride."""
    values = np.array(WALK[name])
    waves = np.fft.rfft(values) / len(values) * 2
    waves[0] /= 2
    waves[-1] = 0
    angle = 2 * np.pi * np.outer(np.asarray(parts) % 1, np.arange(len(waves)))
    return np.cos(angle) @ waves.real - np.sin(angle) @ waves.imag


def turned(axis, degrees):
    return Quaternion([axis == "X", axis == "Y", axis == "Z"], math.radians(degrees))


def smooth_step(low, high, x):
    t = np.clip((np.asarray(x, float) - low) / (high - low), 0, 1)
    return t * t * (3 - 2 * t)


class Limbs:
    """The measures of the body that its motion depends on."""

    def __init__(self, joints, height):
        self.height = height
        self.joints = {name: Vector(at) for name, at in joints.items()}
        j = self.joints
        self.thigh = {s: (j["knee" + s] - j["hip" + s]).length for s in SIDES}
        self.calf = {s: (j["ankle" + s] - j["knee" + s]).length for s in SIDES}
        self.leg = min(self.thigh[s] + self.calf[s] for s in SIDES)
        self.ankle = float(np.mean([j["ankle" + s].z for s in SIDES]))
        self.hip = abs(j["hip_l"].x - j["hip_r"].x) / 2

    def along(self, start, end):
        return (self.joints[end] - self.joints[start]).normalized()

    def thumb_way(self, side):
        """The way across the hand to the side of the thumb."""
        way = self.joints["index_1" + side] - self.joints["pinky_1" + side]
        along = self.along("wrist" + side, "middle_1" + side)
        return (way - along * way.dot(along)).normalized()

    def along_hip(self, side):
        """The way from the pelvis to the hip."""
        return self.joints["hip" + side] - self.joints["pelvis"]

    def foot_turn(self, side):
        """How far the foot points outward in the T-pose, in degrees."""
        way = self.joints["toe" + side] - self.joints["heel" + side]
        return math.degrees(math.atan2(way.x * SIDES[side], -way.y))

    def sole(self, side):
        """How far the heel is behind the ankle, and the ball and toes before it."""
        j = self.joints
        heel, ankle, ball, toe = (
            Vector(j[name + side].xy) for name in ("heel", "ankle", "ball", "toe")
        )
        return (ankle - heel).length, (ball - ankle).length, (toe - ball).length


def bend_leg(hip, foot, thigh, calf, front):
    """The directions of a thigh and a calf as long as given that lead from `hip`
    to `foot`, with the knee bent to the `front`."""
    line = foot - hip
    length = min(line.length, 0.9999 * (thigh + calf))
    along = line.normalized()
    side = (front - along * front.dot(along)).normalized()
    cos = (thigh**2 + length**2 - calf**2) / (2 * thigh * length)
    upper = along * cos + side * max(0, 1 - cos * cos) ** 0.5
    return upper, (along * length - upper * thigh).normalized()


def arm_turns(body, turn, side, forward, out, elbow, curl):
    """Lets an arm hang from the shoulder, swung `forward` and held `out`, with a bent
    `elbow` and relaxed fingers, which `curl` closes further."""
    way = SIDES[side]
    chest = turn["spine_03"]
    collar = turn["clavicle" + side] = chest @ turned("Y", SHOULDER_DROP * way)

    def hang(start, end, degrees):
        """From the T-pose down to the side."""
        lean = math.radians(degrees)
        down = Vector((way * math.sin(lean), 0, -math.cos(lean)))
        return body.along(start + side, end + side).rotation_difference(down)

    swing = collar @ turned("Y", -SHOULDER_DROP * way) @ turned("X", -forward)
    turn["upperarm" + side] = swing @ hang("shoulder", "elbow", out)
    # The forearm turns until the palm looks at the thigh and a little back, most of it
    # near the wrist.
    lower = swing @ turned("X", -elbow)
    hand = hang("wrist", "middle_1", out - 7)
    thumb = hand @ body.thumb_way(side)
    inward = 14 * way - math.degrees(math.atan2(thumb.x, -thumb.y))
    inward = (inward + 180) % 360 - 180
    down = hang("elbow", "wrist", out - 4)
    for name, share in (("lowerarm", 0.2), ("lowerarm_twist", 0.75)):
        turn[name + side] = lower @ turned("Z", share * inward) @ down
    turn["hand" + side] = lower @ turned("X", 4) @ turned("Z", inward) @ hand
    # Every part of a finger gets its own way, so it does not matter how the hand was
    # held before. A relaxed hand has its fingers side by side, the little one most closed.
    along, thumb = body.along("wrist" + side, "middle_1" + side), body.thumb_way(side)
    palm = along.cross(thumb) * way

    def aim(finger, part, spread, closed):
        spread, closed = math.radians(spread), math.radians(closed)
        flat = along * math.cos(spread) + thumb * math.sin(spread)
        to = flat * math.cos(closed) + palm * math.sin(closed)
        rest = body.along(f"{finger}_{part}{side}", f"{finger}_{part + 1}{side}")
        turn[f"{finger}_0{part}{side}"] = turn["hand" + side] @ rest.rotation_difference(to)

    for number, finger in enumerate(FINGERS):
        closed = 0
        for part, more in enumerate((18 + 4 * number, 28 + 3 * number, 14 + 2 * number), 1):
            closed += more + curl
            aim(finger, part, 2 * number - 3, closed)
    aim("thumb", 1, 8, 30)
    aim("thumb", 2, -6, 42 + curl)


def leg_turns(body, turn, side, hip, ankle, pitch, toe, out):
    """Bends a leg from `hip` to `ankle`. The foot has its toes `pitch` degrees up and
    points `out`, and the toes bend up by `toe`."""
    way = SIDES[side]
    front = turned("Z", way * out) @ Vector((0, -1, 0))
    ways = bend_leg(hip, ankle, body.thigh[side], body.calf[side], front)
    for name, direction, (start, end) in zip(
        ("thigh", "calf"), ways, (("hip", "knee"), ("knee", "ankle"))
    ):
        # First upright with the front where the foot points, then into place.
        down = Vector((0, 0, -1))
        rest = body.along(start + side, end + side).rotation_difference(down)
        twist = turned("Z", way * (out - body.foot_turn(side)))
        turn[name + side] = down.rotation_difference(direction) @ twist @ rest
    heading = turned("Z", way * out)
    straight = turned("Z", -way * body.foot_turn(side))
    turn["foot" + side] = heading @ turned("X", -pitch) @ straight
    turn["ball" + side] = heading @ turned("X", -pitch - toe) @ straight


def torso_turns(turn, pelvis, chest, head):
    """Spreads the way from the `pelvis` to the `chest` over the spine, and from there
    to the `head` over the neck."""
    turn["pelvis"] = pelvis
    for name, part in (("spine_01", 0.3), ("spine_02", 0.65), ("spine_03", 1)):
        turn[name] = pelvis.slerp(chest, part)
    turn["neck_01"] = chest.slerp(head, 0.45)
    turn["head"] = head


def smoothed(values, frames=1.0):
    """The periodic `values`, each blurred with its neighbors."""
    at = np.arange(len(values))
    apart = np.minimum(at, len(values) - at)
    weights = np.exp(-0.5 * (apart / frames) ** 2)
    weights = np.fft.rfft(weights / weights.sum())
    return np.fft.irfft(np.fft.rfft(values) * weights, len(values))


def walk(body):
    """The poses of one stride, and its speed. The person walks in place."""
    leg = body.leg / 100
    stride = STRIDE * body.leg
    frames = round(STRIDE_TIME * math.sqrt(body.height / 1.8) * FPS)
    parts = np.arange(frames) / frames
    now_at = {name: walked(name, parts) for name in WALK}
    sway, surge = leg * now_at["sway"], leg * now_at["surge"]
    pelvis = [
        turned("Z", yaw) @ turned("Y", -drop) @ turned("X", 2)
        for yaw, drop in zip(now_at["pelvis_yaw"], now_at["pelvis_drop"])
    ]
    feet, reach = {}, np.full(frames, np.inf)
    for side, late in (("_l", 0.0), ("_r", 0.5)):
        part = (parts - late) % 1
        back, ball, toes = body.sole(side)
        # While it carries, the foot rolls over the heel, lies flat and rolls over the ball.
        rolling = walked("foot", part)
        flat = smooth_step(0.1, 0.18, part) * (1 - smooth_step(0.27, 0.37, part))
        pitch = rolling * (1 - flat)
        angle = np.radians(pitch)
        pivot = np.where(pitch > 0, -back, ball)
        # What the toes cannot bend lifts the ball.
        rise = toes * np.sin(np.radians(np.maximum(-pitch - TOE_BEND, 0)))
        x = pivot - pivot * np.cos(angle) - body.ankle * np.sin(angle) - stride * part
        z = body.ankle * np.cos(angle) - pivot * np.sin(angle) + rise
        ahead = leg * walked("ahead", part)
        x += (ahead - x)[(part > 0.05) & (part < 0.5)].mean()
        # The free foot moves as recorded, from where it leaves the floor to where it
        # comes down.
        order = np.argsort(part)
        gone = smooth_step(STANCE, 1, part)
        for held, free in ((x, ahead), (z, body.ankle + leg * walked("lift", part))):
            apart = (held - free)[order]
            leave = np.interp(STANCE, part[order], apart)
            land = apart[0]
            moved = free + leave * (1 - gone) + land * gone
            held[:] = smoothed(np.where(part >= STANCE, moved, held), SOFT)
        feet[side] = {"part": part, "pitch": pitch, "x": x, "z": z}
        # How high the hip can be over the foot.
        hip = np.array([turn @ body.along_hip(side) for turn in pelvis])
        aside = sway + hip[:, 0] - SIDES[side] * body.hip * STEP_WIDTH
        ground = aside**2 + (hip[:, 1] - surge - body.along_hip(side).y + x) ** 2
        high = z - hip[:, 2] + np.sqrt((0.995 * body.leg) ** 2 - ground)
        reach = np.where(part < STANCE, np.minimum(reach, high), reach)
    hips = leg * now_at["rise"]
    hips += (reach - hips).min()
    poses = []
    for now in range(frames):
        turn = {}
        chest = (
            turned("Z", now_at["chest_yaw"][now])
            @ turned("Y", -now_at["chest_drop"][now])
            @ turned("X", 2)
        )
        torso_turns(turn, pelvis[now], chest, turned("X", 1))
        middle = Vector((float(sway[now]), -float(surge[now]), float(hips[now])))
        for side, foot in feet.items():
            part = foot["part"][now]
            pitch = float(foot["pitch"][now])
            ankle = Vector(
                (
                    SIDES[side] * body.hip * STEP_WIDTH,
                    body.along_hip(side).y - float(foot["x"][now]),
                    float(foot["z"][now]),
                )
            )
            toe = min(max(-pitch, 0), TOE_BEND) * float(
                1 - smooth_step(STANCE, STANCE + 0.14, part)
            )
            hip = middle + pelvis[now] @ body.along_hip(side)
            leg_turns(body, turn, side, hip, ankle, pitch, toe, 6)
            arm, elbow, out = (float(walked(n, [part])[0]) for n in ("arm", "elbow", "out"))
            # The fingers trail behind the arm.
            curl = -0.4 * float(walked("arm", [part - 0.08])[0])
            arm_turns(body, turn, side, arm, 4 + out, elbow, curl)
        poses.append((middle, turn))
    return poses, stride / (frames / FPS)


def stand(body):
    """The poses of a person who stands at ease: the weight on one leg, the other
    knee loose. They breathe, sway a little and look around."""
    frames = 6 * FPS
    around = 2 * np.pi * np.arange(frames) / frames
    height = body.height
    poses = []
    for angle in around:
        # Two breaths while the weight moves once.
        breath = math.sin(2 * angle)
        drift = math.sin(angle)
        look = math.sin(angle - 0.6) + 0.35 * math.sin(2 * angle + 1)
        turn = {}
        side_way = 0.0135 * height + 0.0022 * height * drift
        pelvis = turned("Z", 3) @ turned("Y", -1.8 - 0.3 * drift) @ turned("X", 1)
        chest = (
            turned("Z", -1.5) @ turned("Y", 1.8 + 0.4 * drift) @ turned("X", 1.5 - 0.9 * breath)
        )
        head = turned("Z", -2 + 5 * look) @ turned("Y", -0.8) @ turned("X", 1.5 + 0.6 * breath)
        torso_turns(turn, pelvis, chest, head)
        feet = {"_l": (0.0, 0.62, 7), "_r": (0.022 * height, 0.95, 15)}
        hip = {s: pelvis @ body.along_hip(s) for s in SIDES}
        ankles = {}
        for side, (ahead, apart, _) in feet.items():
            x = SIDES[side] * max(apart * body.hip, 0.034 * height)
            ankles[side] = Vector((x, body.along_hip(side).y - ahead, body.ankle))
        # The leg that carries is almost straight.
        carried = ankles["_l"]
        flat = Vector((side_way + hip["_l"].x - carried.x, hip["_l"].y - carried.y))
        up = math.sqrt((0.999 * body.leg) ** 2 - flat.length_squared)
        middle = Vector((side_way, 0.004 * height * drift, carried.z + up - hip["_l"].z))
        for side, (_, _, out) in feet.items():
            leg_turns(body, turn, side, middle + hip[side], ankles[side], 0, 0, out)
        arm_turns(body, turn, "_l", 1 + 0.8 * drift, 9 + 0.5 * breath, 13 + breath, 2 * drift)
        arm_turns(
            body, turn, "_r", 4 - 0.8 * drift, 8 + 0.5 * breath, 18 + breath, 4 - 2 * drift
        )
        poses.append((middle, turn))
    return poses


def save_action(skeleton, body, name, poses, lift=None):
    """Bakes `poses` as the action `name`. Its last frame is the first again."""
    target = skeleton.data.bones
    action = bpy.data.actions.new(name)
    skeleton.animation_data_create()
    skeleton.animation_data.action = action
    names = [bone[0] for bone in bones()]
    for pose in skeleton.pose.bones:
        pose.rotation_mode = "QUATERNION"
    pelvis = body.joints["pelvis"]
    for now, (middle, turn) in enumerate([*poses, poses[0]]):
        matrices = {"root": target["root"].matrix_local}
        for bone_name, parent, *_ in bones():
            bone, above = target[other_side(bone_name)], target[other_side(parent)]
            head = matrices[parent] @ above.matrix_local.inverted() @ bone.head_local
            if bone_name == "pelvis":
                head = middle.copy()
                head.y += pelvis.y
            matrix = (turn[bone_name] @ bone.matrix_local.to_quaternion()).to_matrix().to_4x4()
            matrix.translation = head
            matrices[bone_name] = matrix
            relative = above.matrix_local.inverted() @ bone.matrix_local
            basis = relative.inverted() @ matrices[parent].inverted() @ matrix
            pose = skeleton.pose.bones[other_side(bone_name)]
            spin = basis.to_quaternion()
            spin.make_compatible(pose.rotation_quaternion)
            pose.rotation_quaternion = spin
            pose.keyframe_insert("rotation_quaternion", frame=now)
            if bone_name == "pelvis":
                pose.location = basis.translation
                pose.keyframe_insert("location", frame=now)
    return action


def play(skeleton, action):
    skeleton.animation_data.action = action
    skeleton.animation_data.action_slot = action.slots[0]


def soles(body, skeleton, action):
    """The points of each foot's sole in every frame of `action`."""
    points = positions(body.data)
    low = points[:, 2] < 0.02 * points[:, 2].max()
    feet = [low & (points[:, 0] > 0), low & (points[:, 0] < 0)]
    play(skeleton, action)
    frames = []
    for frame in range(int(action.frame_range[1]) + 1):
        bpy.context.scene.frame_set(frame)
        shown = body.evaluated_get(bpy.context.evaluated_depsgraph_get())
        mesh = shown.to_mesh()
        co = positions(mesh)
        frames.append([co[foot] for foot in feet])
        shown.to_mesh_clear()
    return [np.array([frame[side] for frame in frames]) for side in (0, 1)]


def measure(body, skeleton, idle, walk):
    """How far a foot slides and how deep it sinks while standing, in meters,
    and the speed in meters per second at which the walk's feet do not slide."""
    standing = soles(body, skeleton, idle)
    slide = max(float(np.ptp(foot[:, :, :2].mean(1), axis=0).max()) for foot in standing)
    sink = max(0.0, -min(float(foot[:, :, 2].min()) for foot in standing))
    fps = bpy.context.scene.render.fps
    speeds = []
    for foot in soles(body, skeleton, walk):
        highest = foot[:, :, 2].max(1)
        flat = highest[1:] < highest.min() + 0.01
        speeds.extend(np.diff(foot[:, :, 1].mean(1))[flat] * fps)
    return {"slide": slide, "sink": sink, "walk_speed": float(np.median(speeds))}


def render_poses(body, skeleton, actions):
    """Pictures of the person standing, from the front and the side, and of two
    steps."""
    views = []
    for name, part, way in (
        ("idle", 0, (0, -1, 0.35)),
        ("idle", 0, (1, 0, 0.1)),
        ("walk", 0, (1, 0, 0.1)),
        ("walk", 0.3, (0.6, -1, 0.35)),
    ):
        play(skeleton, actions[name])
        bpy.context.scene.frame_set(round(part * actions[name].frame_range[1]))
        # The person is mirrored already, and Calyx mirrors them back.
        views.append(render_views(body, [way])[:, ::-1])
    return np.hstack(views)


def rig(body):
    """Gives `body` a skeleton, and the clips `idle` and `walk`. Returns the skeleton,
    the clips and the measurements."""
    joints = find_joints(body.data)
    skeleton = make_skeleton(joints)
    attach(body, skeleton)
    for name, *_ in HAND:
        for side in SIDES:
            skeleton.data.bones[name + side].use_deform = True
            body.vertex_groups.new(name=name + side)
    hold_fingers(body, skeleton, joints)
    bpy.context.scene.render.fps = FPS
    limbs = Limbs(joints, body.dimensions.z)
    steps, speed = walk(limbs)
    actions = {
        "idle": save_action(skeleton, limbs, "idle", stand(limbs)),
        "walk": save_action(skeleton, limbs, "walk", steps),
    }
    return skeleton, actions, measure(body, skeleton, actions["idle"], actions["walk"])
