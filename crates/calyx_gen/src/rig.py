"""Gives a person made by `prop.py` a skeleton that stands and walks.

`calyx_gen` puts this file in front of `prop.py`, whose helpers it uses.

The person stands in a T-pose, looks along -Y and is already mirrored for
Calyx. Its joints are found from the shape. The bones and clips are those of the
Mesh2Motion skeleton, without fingers. A clip's rotations are copied to the new
bones, and each leg is then bent so that the foot goes where the clip has it.
"""

import bpy
import numpy as np
from mathutils import Quaternion, Vector
from mathutils.kdtree import KDTree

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
    ("lowerarm", "upperarm", "elbow", "wrist"),
    ("hand", "lowerarm", "wrist", "fingertip"),
]
LEG = [
    ("thigh", "pelvis", "hip", "knee"),
    ("calf", "thigh", "knee", "ankle"),
    ("foot", "calf", "ankle", "ball"),
    ("ball", "foot", "ball", "toe"),
]
# These take the direction the clip gives them. The others keep the angle they
# have to it in the T-pose, so that a foot stays flat and the shoulders low.
LIMBS = {"upperarm", "lowerarm", "hand", "thigh", "calf"}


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

    # The legs join where nothing is left of the gap between them.
    center = middle(level(0.7 * height))[0]
    apart = [
        z
        for z in np.arange(0.1, 0.6, 0.005) * height
        if abs(level(z)[:, 0] - center).min() > 0.004 * height
    ]
    if not apart or apart[-1] < 0.35 * height:
        raise Unfit("its legs are not apart")
    crotch = apart[-1]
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
        toe = foot[:, 1].min()
        heel = foot[:, 1].max()
        joints["ankle" + side][1:] = heel - 0.28 * (heel - toe), ankle
        if joints["ankle" + side][1] - toe < 0.06 * height:
            raise Unfit("its feet do not point to the front")
        x = middle(foot)[0]
        joints["ball" + side] = np.array((x, toe + 0.3 * (heel - toe), 0.012 * height))
        joints["toe" + side] = np.array((x, toe, 0.012 * height))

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
        joints["fingertip" + side] = middle(across(tip - step))

    chest = (joints["shoulder_l"] + joints["shoulder_r"]) / 2
    neck = min(
        np.arange(chest[2] + 0.04 * height, 0.93 * height, step / 2),
        key=lambda z: np.ptp(level(z)[:, 0]),
    )
    hips = (joints["hip_l"] + joints["hip_r"]) / 2
    back = middle(level((hips[2] + chest[2]) / 2))[1]
    joints["pelvis"] = np.array((center, back, hips[2]))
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


def bones():
    """Every bone with its parent and its two joints."""
    yield from BODY
    for name, parent, start, end in ARM + LEG:
        for side in ("_l", "_r"):
            above = parent if parent in ("pelvis", "spine_03") else parent + side
            yield name + side, above, start + side, end + side


def make_skeleton(joints, clip):
    """An armature with the bones between `joints`. Each is turned around itself
    as in the `clip`'s skeleton."""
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
        bone.align_roll(clip.data.bones[name].z_axis)
        bone.parent = edit[other_side(parent)]
    bpy.ops.object.mode_set(mode="OBJECT")
    return skeleton


def attach(body, skeleton):
    """Gives every point of `body` the bones that move it, four at most."""
    activate(body, skeleton)
    bpy.ops.object.parent_set(type="ARMATURE_AUTO")
    activate(body)
    bpy.ops.object.vertex_group_limit_total(group_select_mode="ALL", limit=4)
    bpy.ops.object.vertex_group_normalize_all(group_select_mode="ALL", lock_active=False)
    loose = [v for v in body.data.vertices if sum(g.weight for g in v.groups) < 0.5]
    if len(loose) > 0.02 * len(body.data.vertices):
        raise Unfit("its skin does not hold on to the bones")
    # A few points inside a fold may get nothing. They follow the nearest one.
    held = set(range(len(body.data.vertices))) - {v.index for v in loose}
    tree = KDTree(len(held))
    for index in held:
        tree.insert(body.data.vertices[index].co, index)
    tree.balance()
    for vertex in loose:
        nearest = body.data.vertices[tree.find(vertex.co)[1]]
        for group in nearest.groups:
            body.vertex_groups[group.group].add([vertex.index], group.weight, "REPLACE")


def load_clip(path):
    """The skeleton of a clip's file, which plays the clip."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    new = [o for o in bpy.data.objects if o not in before]
    for obj in new:
        if obj.type != "ARMATURE":
            bpy.data.objects.remove(obj)
    return next(o for o in new if o.name in bpy.data.objects and o.type == "ARMATURE")


def bend_leg(hip, foot, thigh, calf, knee):
    """The directions of a thigh and a calf as long as given that lead from `hip`
    to `foot`, bent toward `knee`."""
    line = foot - hip
    length = min(line.length, 0.9995 * (thigh + calf))
    along = line.normalized()
    side = (knee - hip) - along * (knee - hip).dot(along)
    side = side.normalized()
    cos = (thigh**2 + length**2 - calf**2) / (2 * thigh * length)
    upper = along * cos + side * max(0, 1 - cos * cos) ** 0.5
    return upper, (along * length - upper * thigh).normalized()


def copy_clip(clip, skeleton, name, lift=None):
    """Bakes the clip that `clip` plays onto `skeleton` as the action `name`. In
    every frame each foot is raised by its `lift`, left and right in the file."""
    scene = bpy.context.scene
    source, target = clip.data.bones, skeleton.data.bones
    names = [bone[0] for bone in bones()]
    place = {name: target[other_side(name)] for name in names}
    leg = {side: [place[b + side].length for b in ("thigh", "calf")] for side in ("_l", "_r")}
    size = np.mean([sum(leg[side]) for side in leg])
    size /= source["thigh_l"].length + source["calf_l"].length

    def direction(bone):
        return (bone.tail_local - bone.head_local).normalized()

    # What turns a bone of the new skeleton into the direction of the clip's.
    align = {
        name: direction(place[name]).rotation_difference(direction(source[name]))
        if name[:-2] in LIMBS
        else Quaternion()
        for name in names
    }
    skeleton.animation_data_create()
    action = skeleton.animation_data.action = bpy.data.actions.new(name)
    first, last = (int(frame) for frame in clip.animation_data.action.frame_range)
    for pose in skeleton.pose.bones:
        pose.rotation_mode = "QUATERNION"
    # The clips leave out the last frame of their loop, which is the first again.
    for now, frame in enumerate([*range(first, last + 1), first]):
        scene.frame_set(frame)
        turn = {}
        for name in names:
            rest = source[name].matrix_local.to_quaternion()
            turn[name] = clip.pose.bones[name].matrix.to_quaternion() @ rest.inverted()
        matrices = {"root": target["root"].matrix_local}
        for name, parent, start, _ in bones():
            bone, above = place[name], target[other_side(parent)]
            head = matrices[parent] @ above.matrix_local.inverted() @ bone.head_local
            if name == "pelvis":
                moved = clip.pose.bones[name].head - source[name].head_local
                head = bone.head_local + moved * size
            rotation = turn[name] @ align[name]
            if name[:-2] == "thigh":
                side = name[-2:]
                ankle = "foot" + side
                foot = place[ankle].head_local.copy()
                moved = clip.pose.bones[ankle].head - source[ankle].head_local
                foot += moved * size
                # The feet stand as far apart as the clip has them, for these hips.
                foot.x = bone.head_local.x + size * (
                    clip.pose.bones[ankle].head.x - source[name].head_local.x
                )
                if lift is not None:
                    foot.z += lift[now][side == "_r"]
                knee = head + rotation @ direction(bone)
                bent = bend_leg(head, foot, *leg[side], knee)
                calf = "calf" + side
                for part, way in zip((name, calf), bent):
                    had = turn[part] @ align[part] @ direction(place[part])
                    fix = had.rotation_difference(way)
                    turn[part] = fix @ turn[part]
                rotation = turn[name] @ align[name]
            matrix = (rotation @ bone.matrix_local.to_quaternion()).to_matrix().to_4x4()
            matrix.translation = head
            matrices[name] = matrix
            relative = above.matrix_local.inverted() @ bone.matrix_local
            basis = relative.inverted() @ matrices[parent].inverted() @ matrix
            pose = skeleton.pose.bones[other_side(name)]
            spin = basis.to_quaternion()
            spin.make_compatible(pose.rotation_quaternion)
            pose.rotation_quaternion = spin
            pose.keyframe_insert("rotation_quaternion", frame=now)
            if name == "pelvis":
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


def rig(body, clips):
    """Rigs `body` and gives it every clip, by name. Returns the skeleton and the
    measurements."""
    loaded = {name: load_clip(path) for name, path in clips.items()}
    skeleton = make_skeleton(find_joints(body.data), next(iter(loaded.values())))
    attach(body, skeleton)
    actions = {}
    for name, clip in loaded.items():
        # The feet have another shape than the clip's, so a heel or toe may go
        # below the floor. The second time the foot is raised by that much.
        first = copy_clip(clip, skeleton, name)
        sunk = [-foot[:, :, 2].min(1) for foot in soles(body, skeleton, first)]
        bpy.data.actions.remove(first)
        actions[name] = copy_clip(clip, skeleton, name, np.maximum(sunk, 0).T.tolist())
    for clip in loaded.values():
        old = clip.animation_data.action
        bpy.data.objects.remove(clip)
        bpy.data.actions.remove(old)
    return skeleton, actions, measure(body, skeleton, actions["idle"], actions["walk"])


