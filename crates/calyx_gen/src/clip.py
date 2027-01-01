"""Makes a clip for a rigged character: `calyx_gen` runs this in Blender.

A clip starts from a base: a motion that Kimodo made, or the character standing still. The
key poses of the job then move hips, chest, head, hands and feet away from it.

Everything here happens with the character standing on Z = 0 at the origin, looking along -Y.
A GLB that Calyx reads is mirrored, so a character's right may be at -X or at +X. `Figure.right`
says which, and "right" always means the bones that are called so.

usage: blender --background --python clip.py -- job.json
"""

import csv
import json
import math
import sys
from pathlib import Path

# `calyx_gen` puts `recorded.py` beside this file.
sys.path.insert(0, str(Path(__file__).parent))

import bpy
import numpy as np
from mathutils import Matrix, Quaternion, Vector

import recorded
from recorded import NUMBER, RECORDED

FPS = 30
SIDES = ("left", "right")
AHEAD, UP = Vector((0, -1, 0)), Vector((0, 0, 1))
TORSO = ("Spine1", "Spine2", "Chest")
# The recorded bone that each bone of a limb follows, and where that one points.
LIMBS = {
    "upper_arm": ("Arm", "ForeArm"),
    "forearm": ("ForeArm", "Hand"),
    "hand": ("Hand", "HandMiddleEnd"),
    "thigh": ("Leg", "Shin"),
    "shin": ("Shin", "Foot"),
}
# A limb as its two bones, its end, the word for its joint, and where that one points at rest.
CHAINS = {
    "hand": ("upper_arm", "forearm", "elbow", Vector((0, 1, 0))),
    "foot": ("thigh", "shin", "knee", AHEAD),
}
FINGERS = ("index", "middle", "ring", "pinky", "little")
# How far the bones of a finger in a fist turn from the way along the hand, in degrees.
FIST = (88, 178, 235)
# The same for a loose hand, which is no small fist: it bends most in the middle joints, and
# more from finger to finger.
LOOSE = {
    "index": (12, 38, 50),
    "middle": (18, 47, 62),
    "ring": (23, 54, 70),
    "pinky": (27, 48, 55),
    "little": (27, 48, 55),
}
# How far a loose finger points away from the middle one at most, in degrees, if it was modelled
# to. It is less in half a fist and nothing from 0.7 of one on, where the tips point back.
# The little finger leans to the ring finger, since it seems to stick out otherwise.
FANS = {"index": 7, "ring": 3, "pinky": -5, "little": -5}
# Where the bones of a thumb point in a loose hand: along it, across to the thumb, to the palm.
LOOSE_THUMB = ((0.78, 0.5, 0.38), (0.93, 0.2, 0.3), (0.92, -0.15, 0.36))
# How often a loose finger would swing in a second on its own. The slower, the later it follows.
SWINGS = {"index": 1.5, "middle": 1.3, "ring": 1.15, "pinky": 1.1, "little": 1.1, "thumb": 1.7}
# How much of the arm's swing goes into the fingers, and the most that is, in radians.
SWAY, MOST = 0.6, 0.15
# How much of it each bone of a finger has turned against the hand, and the hand itself.
JOINTS, WRIST = (0.6, 1.1, 1.4), 0.8
# How much higher than at rest an ankle that carries weight is, in meters.
LOW = 0.025


def smooth(x):
    x = np.clip(x, 0, 1)
    return x * x * (3 - 2 * x)


def unit(v):
    v = Vector(v)
    return v.normalized() if v.length > 1e-9 else v


def heading(turn):
    """The turn around Z that makes AHEAD look where `turn` does."""
    way = turn @ AHEAD
    return Quaternion(UP, math.atan2(way.x, -way.y))


def degrees_between(a, b):
    return math.degrees(2 * math.acos(min(1.0, abs(a.normalized().dot(b.normalized())))))


# ---- The character ----


class Figure:
    """The character of the job, its bones by their roles, and where its joints are at rest."""

    def __init__(self, job):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        bpy.ops.import_scene.gltf(filepath=job["character"])
        roles = job["bones"]
        self.roles = roles
        self.rig = next(
            obj
            for obj in bpy.context.scene.objects
            if obj.type == "ARMATURE" and roles["hips"] in obj.data.bones
        )
        for obj in list(bpy.context.scene.objects):
            obj.animation_data_clear()
        for action in list(bpy.data.actions):
            bpy.data.actions.remove(action)
        for pose in self.rig.pose.bones:
            pose.matrix_basis = Matrix()
        # The importer makes shapes for bones.
        shapes = {pose.custom_shape for pose in self.rig.pose.bones if pose.custom_shape}
        self.objects = [obj for obj in bpy.context.scene.objects if obj not in shapes]
        self.meshes = [obj for obj in self.objects if obj.type == "MESH"]
        bpy.context.view_layer.update()

        # The bones from the hips up, and those of each side.
        self.torso = ["hips", *(f"spine{n}" for n in range(len(roles["spine"])))]
        self.neck = [f"neck{n}" for n in range(len(roles["neck"]))]
        self.bone = {"hips": roles["hips"], "head": roles["head"]}
        self.bone |= dict(zip(self.torso[1:], roles["spine"]))
        self.bone |= dict(zip(self.neck, roles["neck"]))
        for role, name in roles["limbs"].items():
            self.bone[role] = name
        self.parent = {"hips": None}
        line = [*self.torso, *self.neck, "head"]
        self.parent |= dict(zip(line[1:], line))
        for side in SIDES:
            arm = [f"{side}_{part}" for part in ("shoulder", "upper_arm", "forearm", "hand")]
            leg = [f"{side}_{part}" for part in ("thigh", "shin", "foot", "toe")]
            for start, limb in ((self.torso[-1], arm), ("hips", leg)):
                limb = [role for role in limb if role in self.bone]
                self.parent |= dict(zip(limb, [start, *limb]))

        self.place_on_floor()
        self.rest = {role: self.joint(name) for role, name in self.bone.items()}
        self.right = 1 if self.rest["right_thigh"].x > self.rest["left_thigh"].x else -1
        self.fingers = {side: self.fingers_of(side) for side in SIDES}
        self.held = {side: job[side + "_holds"] for side in SIDES}
        # The two ends of what each hand holds, at rest. The first is on the side of the thumb.
        self.ends = {}
        # Where the middle of the fist is on it, and whose keys move it in the hand.
        self.fist = {}
        self.moved = {side for side in SIDES if any(side + "_held" in key for key in job["keys"])}
        self.stick = {side: self.stick_of(side) for side in SIDES}
        self.leg = sum(
            (self.rest[s + "_shin"] - self.rest[s + "_thigh"]).length
            + (self.rest[s + "_foot"] - self.rest[s + "_shin"]).length
            for s in SIDES
        ) / 2
        self.ankle = sum(self.rest[s + "_foot"].z for s in SIDES) / 2

    def joint(self, name):
        return self.rig.matrix_world @ self.rig.data.bones[name].head_local

    def place_on_floor(self):
        """Holds the character by an object that makes it look along -Y on Z = 0."""
        spot = {role: self.joint(name) for role, name in self.bone.items()}
        toes = [side for side in SIDES if side + "_toe" in spot]
        if toes:
            ahead = sum((spot[s + "_toe"] - spot[s + "_foot"] for s in toes), Vector())
        else:
            # Without toes, it is taken for a character that is not mirrored.
            ahead = (spot["left_thigh"] - spot["right_thigh"]).cross(UP)
        # The clip may begin crouched, so the pictures need the height at rest.
        low, high = self.height()
        # They stand on their feet, although a weapon may hang lower.
        feet = [name for role, name in self.bone.items() if role.endswith(("_foot", "_toe"))]
        soles = self.points_of(feet)
        if len(soles):
            low = float(soles[:, 2].min())
        self.high = high - low
        middle = (spot["left_thigh"] + spot["right_thigh"]) / 2
        turn = Quaternion(UP, -math.atan2(ahead.x, -ahead.y)).to_matrix().to_4x4()
        self.holder = bpy.data.objects.new("holder", None)
        bpy.context.scene.collection.objects.link(self.holder)
        for obj in self.objects:
            if obj.parent is None:
                obj.parent = self.holder
        self.holder.matrix_world = turn @ Matrix.Translation((-middle.x, -middle.y, -low))
        bpy.context.view_layer.update()

    def parts_of(self, names):
        """Of each mesh its corners at rest, and which of them follow the bones `names` more
        than any other."""
        for obj in self.meshes:
            points = np.empty(len(obj.data.vertices) * 3, np.float32)
            obj.data.vertices.foreach_get("co", points)
            ours = np.full(len(obj.data.vertices), obj.parent_bone in names)
            groups = {group.index for group in obj.vertex_groups if group.name in names}
            for vertex in obj.data.vertices if groups else ():
                most = max(vertex.groups, key=lambda group: group.weight, default=None)
                ours[vertex.index] |= most is not None and most.group in groups
            world = np.array(obj.matrix_world)
            yield obj.data, points.reshape(-1, 3) @ world[:3, :3].T + world[:3, 3], ours

    def points_of(self, names):
        """The corners at rest that follow the bones `names` more than any other."""
        found = [points[ours] for _, points, ours in self.parts_of(names)]
        return np.concatenate([np.empty((0, 3)), *found])

    def longest_way(self, names):
        """The way in which the surface that follows the bones `names` reaches farthest. Every
        part counts by its area, since a small guard can have more corners than a long blade."""
        found = [np.empty((0, 3, 3))]
        for mesh, points, ours in self.parts_of(names):
            mesh.calc_loop_triangles()
            corners = np.empty(len(mesh.loop_triangles) * 3, np.int32)
            mesh.loop_triangles.foreach_get("vertices", corners)
            corners = corners.reshape(-1, 3)
            found.append(points[corners[ours[corners].all(1)]])
        found = np.concatenate(found)
        a, b, c = found.transpose(1, 0, 2)
        areas = np.linalg.norm(np.cross(b - a, c - a), axis=1) / 2
        if areas.sum() < 1e-12:
            return None
        middles = found.mean(1)
        found = found - np.average(middles, axis=0, weights=areas)
        whole = found.sum(1)
        spread = np.einsum("f,fki,fkj->ij", areas, found, found)
        spread += np.einsum("f,fi,fj->ij", areas, whole, whole)
        return unit(np.linalg.eigh(spread)[1][:, -1])

    def height(self):
        """How low and how high its meshes reach as they are now."""
        graph = bpy.context.evaluated_depsgraph_get()
        heights = []
        for obj in self.meshes:
            shown = obj.evaluated_get(graph)
            mesh = shown.to_mesh()
            co = np.empty(len(mesh.vertices) * 3, np.float32)
            mesh.vertices.foreach_get("co", co)
            world = np.array(shown.matrix_world)
            heights.append(co.reshape(-1, 3) @ world[2, :3] + world[2, 3])
            shown.to_mesh_clear()
        heights = np.concatenate(heights)
        return float(heights.min()), float(heights.max())

    def fingers_of(self, side):
        """The finger bones, the way along the hand, the way across it to its thumb, and the
        way its palm looks."""
        hand = self.rig.data.bones[self.bone[side + "_hand"]]
        found = [
            bone
            for bone in hand.children_recursive
            if any(word in bone.name.lower() for word in (*FINGERS, "thumb"))
        ]

        def first(*words):
            for word in words:
                for bone in found:
                    if word in bone.name.lower():
                        return self.joint(bone.name)
            return None

        wrist = self.rest[side + "_hand"]
        along = unit(wrist - self.rest[side + "_forearm"])
        middle, index = first("middle", "index"), first("index")
        last = first("pinky", "little", "ring")
        if middle:
            along = unit(middle - wrist)
        # In a T-pose with the palms down, the thumbs point ahead.
        thumb = index - last if index and last else AHEAD
        thumb = unit(thumb - along * along.dot(thumb))
        # Not every character has its palms down at rest, but no hand is the other one.
        palm = along.cross(thumb) * (1 if wrist.x > 0 else -1)
        return found, along, thumb, palm

    def stick_of(self, side):
        """The way that a hand's `aim` turns: along what it holds, else along a stick in its fist.
        It points out of the fist on the side of the thumb."""
        thumb, name = self.fingers[side][2], self.held[side]
        if not name:
            return thumb
        bones = self.rig.data.bones
        names = [name, *(bone.name for bone in bones[name].children_recursive)]
        way = self.longest_way(names)
        if way is None:
            raise SystemExit(f"error: {side}_holds is {name}, but nothing of the mesh follows it")
        way = way if way.dot(thumb) >= 0 else -way
        points = self.points_of(names)
        middle = Vector(points.mean(0))
        along = (points - points.mean(0)) @ np.array(way)
        self.ends[side] = [middle + way * float(far) for far in (along.max(), along.min())]
        wrist = self.rest[side + "_hand"]
        self.fist[side] = middle + way * way.dot(wrist - middle)
        return way

    def follows(self):
        """What a hand holds that does not simply hang on it, with the side of that hand. It may
        hang on a finger, which bends, or keys move it in the hand."""
        found = {}
        for side, name in self.held.items():
            above = self.rig.data.bones[name].parent if name else None
            hangs = above is not None and above.name == self.bone[side + "_hand"]
            if name and (side in self.moved or not hangs):
                found[name] = side
        return found

    def along(self, start, end):
        return unit(self.rest[end] - self.rest[start])

    def way(self, direction):
        """A direction or place of a key, which is [right, up, ahead]."""
        right, up, ahead = direction
        return Vector((right * self.right, -ahead, up))

    def shown(self, place):
        """The reverse of `way`."""
        return [place[0] * self.right, place[2], -place[1]]

    def spin(self, lean, turn, tilt, facing):
        """The turn of a key: it leans ahead, turns to the right and tilts to the right, for
        somebody whose hips are turned by `facing`."""
        parts = [
            Quaternion((0, 0, 1), math.radians(self.right * turn)),
            Quaternion((1, 0, 0), math.radians(lean)),
            Quaternion((0, 1, 0), math.radians(self.right * tilt)),
        ]
        whole = parts[0] @ parts[1] @ parts[2]
        return facing @ whole @ facing.inverted()


# ---- The base ----


class Base:
    """The motion before any key: in every frame the middle of the hip joints, the two ankles,
    and how far each bone is turned away from rest."""

    def __init__(self, hips, ankles, turns):
        self.hips, self.ankles, self.turns = hips, ankles, turns

    def __len__(self):
        return len(self.hips)

    def part(self, start, end):
        cut = slice(start, end + 1)
        turns = {role: turn[cut].copy() for role, turn in self.turns.items()}
        return Base(self.hips[cut].copy(), self.ankles[cut].copy(), turns)

    def move(self, way):
        """Moves every frame by its row of `way`."""
        self.hips += way
        self.ankles += way[:, None] if way.ndim > 1 else way

    def rotate(self, turn):
        matrix = np.array(turn.to_matrix())
        self.hips, self.ankles = self.hips @ matrix.T, self.ankles @ matrix.T
        for role, turns in self.turns.items():
            self.turns[role] = np.array([turn @ Quaternion(t) for t in turns])


def standing(figure, frames):
    """Somebody who stands still with hanging arms."""
    turns = {role: Quaternion() for role in figure.bone}
    for side in SIDES:
        out = 1 if figure.rest[side + "_thigh"].x > 0 else -1
        upper = figure.along(side + "_upper_arm", side + "_forearm")
        lower = figure.along(side + "_forearm", side + "_hand")
        hangs = upper.rotation_difference(Vector((0.22 * out, 0.05, -1)).normalized())
        turns[side + "_upper_arm"] = hangs
        bent = lower.rotation_difference(Vector((0.12 * out, -0.25, -1)).normalized())
        turns[side + "_forearm"] = turns[side + "_hand"] = bent
    hips = (figure.rest["left_thigh"] + figure.rest["right_thigh"]) / 2
    ankles = np.array([figure.rest[side + "_foot"] for side in SIDES])
    return Base(
        np.tile(np.array(hips), (frames, 1)),
        np.tile(ankles, (frames, 1, 1)),
        {role: np.tile(np.array(turn), (frames, 1)) for role, turn in turns.items()},
    )


def followed(figure, rest):
    """For each bone the recorded one that it follows, and the turn from its own rest pose to
    the recorded T-pose."""
    points = {name: unit(rest[n]) for name, n in NUMBER.items() if n}
    found = {"hips": ("Hips", Quaternion()), "head": ("Head", Quaternion())}
    spine = figure.torso[1:]
    for number, role in enumerate(spine):
        share = number / (len(spine) - 1) if len(spine) > 1 else 1
        found[role] = (TORSO[round(share * 2)], Quaternion())
    for number, role in enumerate(figure.neck):
        last = number == len(figure.neck) - 1
        found[role] = ("Neck2" if last else "Neck1", Quaternion())
    for side in SIDES:
        own = side.capitalize()
        ends = ("upper_arm", "forearm", "hand", None), ("thigh", "shin", "foot")
        for line in ends:
            for part, end in zip(line, line[1:]):
                name, to = LIMBS[part]
                role = f"{side}_{part}"
                along = figure.along(role, f"{side}_{end}") if end else figure.fingers[side][1]
                found[role] = (own + name, along.rotation_difference(points[own + to]))
        # The hand has its index finger on the right side too. The recorded thumb is lower
        # than that finger, so it does not show the way across the hand.
        name, turn = found[side + "_hand"]
        along = points[own + "HandMiddleEnd"]
        across = unit(AHEAD - along * along.dot(AHEAD))
        twist = (turn @ figure.fingers[side][2]).rotation_difference(across)
        found[side + "_hand"] = (name, twist @ turn)
        if side + "_shoulder" in figure.bone:
            found[side + "_shoulder"] = (own + "Shoulder", Quaternion())
        straight = Quaternion()
        if side + "_toe" in figure.bone:
            way = figure.rest[side + "_toe"] - figure.rest[side + "_foot"]
            straight = Quaternion(UP, -math.atan2(way.x, -way.y))
            found[side + "_toe"] = (own + "ToeBase", straight)
        found[side + "_foot"] = (own + "Foot", straight)
    return found


def recorded_base(figure, folder):
    """The motion in `folder` on this character."""
    points, turns, rest = recorded.read(folder, mirrored=figure.right > 0)
    if figure.right > 0:
        # `read` calls the side at +X the left one, and here "right" is what the bones say.
        named = [NUMBER[recorded.other(name)] for name, *_ in RECORDED]
        points, turns, rest = points[:, named], turns[:, named], rest[named]
    sizes = [np.linalg.norm(rest[NUMBER["Left" + name]]) for name in ("Shin", "Foot")]
    scale = figure.leg / sum(sizes)

    def spots(name):
        return points[:, [NUMBER[side.capitalize() + name] for side in SIDES]] * scale

    hips, ankles = spots("Leg").mean(1), spots("Foot")
    up = (0, 0, figure.ankle - float(np.percentile(ankles[..., 2], 5)))
    base = Base(hips + up, ankles + up, {})
    for role, (name, own) in followed(figure, rest).items():
        base.turns[role] = np.array([Quaternion(t) @ own for t in turns[:, NUMBER[name]]])
    for side in SIDES:
        share_twist(figure, base, side)
    plant(base, figure.ankle)
    return base


def twist_around(turn, axis):
    """How far `turn` goes around `axis`, from half a circle back to half a circle ahead."""
    angle = 2 * math.atan2(Vector(turn[1:]).dot(axis), turn.w)
    return (angle + math.pi) % (2 * math.pi) - math.pi


def share_twist(figure, base, side):
    """Gives the forearm half of the hand's twist, or the sleeve would wring at the wrist."""
    hand, lower = base.turns[side + "_hand"], base.turns[side + "_forearm"]
    axis = figure.along(side + "_forearm", side + "_hand")
    last = None
    for frame, turn in enumerate(lower):
        turn = Quaternion(turn)
        angle = twist_around(turn.inverted() @ Quaternion(hand[frame]), axis)
        if last is not None:
            # A twist by about half a circle stays on its side.
            angle += 2 * math.pi * round((last - angle) / (2 * math.pi))
        last = angle
        lower[frame] = turn @ Quaternion(axis, angle / 2)


def plant(base, floor):
    """Holds each foot where it stands. Recorded feet creep while they carry weight."""
    frames = len(base)
    for foot in range(2):
        path = base.ankles[:, foot]
        speed = np.linalg.norm(np.gradient(path[:, :2], axis=0), axis=1) * FPS
        still = (path[:, 2] < floor + LOW) & (speed < 0.3)
        knots, first = {}, None
        for frame in range(frames + 1):
            if frame < frames and still[frame]:
                first = frame if first is None else first
            elif first is not None:
                if frame - first >= 3:
                    held = np.median(path[first:frame, :2], axis=0)
                    for now in range(first, frame):
                        knots[now] = held - path[now, :2]
                first = None
        for now in list(knots):
            for beside in (now - 5, now + 5):
                near = range(min(now, beside) + 1, max(now, beside))
                if beside not in knots and not any(n in knots for n in near):
                    knots[beside] = np.zeros(2)
        if knots:
            at = sorted(knots)
            for axis in range(2):
                path[:, axis] += np.interp(range(frames), at, [knots[n][axis] for n in at])


def best_loop(base):
    """The first and last frame of the part whose ends fit together best."""
    hips = base.hips * (0, 0, 1)
    middle = (base.hips * (1, 1, 0))[:, None]
    bones = [np.array([Quaternion(t).to_matrix() for t in turns]) for turns in base.turns.values()]
    shape = np.concatenate(
        [hips, ((base.ankles - middle) * 4).reshape(len(base), -1)]
        + [matrix.reshape(len(base), 9) * 0.3 for matrix in bones],
        axis=1,
    )
    state = np.concatenate([shape, np.gradient(shape, axis=0) * 4], axis=1)
    shortest, best = 20, (math.inf, 0, len(base) - 1)
    for start in range(min(8, len(base) - shortest - 1), len(base) - shortest):
        apart = np.linalg.norm(state[start + shortest :] - state[start], axis=1)
        # Of two loops that fit as well, the shorter one has fewer steps.
        apart = apart + 0.002 * np.arange(len(apart))
        end = int(apart.argmin())
        best = min(best, (float(apart[end]), start, start + shortest + end))
    return best[1:]


def prepare(whole, job):
    """The part of a take that the job wants, where and how it wants it."""
    start, end = job["cut"] or (best_loop(whole) if job["loop"] else (0, len(whole) - 1))
    if end >= len(whole):
        raise SystemExit(f"error: cut ends at {end}, but the last frame is {len(whole) - 1}")
    base = whole.part(start, end)
    frames = end - start
    drift = (base.hips[-1] - base.hips[0]) * (1, 1, 0) / max(1, frames)
    if job["loop"]:
        # The end turns into what came before the start.
        base.move(-np.arange(len(base))[:, None] * drift)
        blend = min(8, frames // 3)
        for late in range(blend + 1):
            now, before = frames - blend + late, start - blend + late
            part = float(smooth(late / blend))
            move = (now - frames) * drift
            hips, ankles = base.hips[0], base.ankles[0]
            if before >= 0:
                hips = whole.hips[before] - move
                ankles = whole.ankles[before] - move
            base.hips[now] = base.hips[now] * (1 - part) + hips * part
            base.ankles[now] = base.ankles[now] * (1 - part) + ankles * part
            for role, turns in base.turns.items():
                other = whole.turns[role][before] if before >= 0 else turns[0]
                turns[now] = Quaternion(turns[now]).slerp(Quaternion(other), part)
        base.move(np.arange(len(base))[:, None] * drift)
    if job["in_place"]:
        base.move(-np.arange(len(base))[:, None] * drift)
    begins = heading(Quaternion(base.turns["hips"][0]))
    base.move(-base.hips[0] * (1, 1, 0))
    return base, begins, (start, end), Vector(drift)


# ---- The keys ----


def curve(at, values, frames):
    """A smooth curve through `values` that never goes beyond them, so that a foot with two
    equal keys stands still between them."""
    at, values = np.array(at, float), np.array(values, float)
    if len(at) == 1:
        return np.tile(values[0], (frames, 1))
    gap = np.diff(at)[:, None]
    slope = np.diff(values, axis=0) / gap
    speed = np.zeros_like(values)
    for n in range(1, len(at) - 1):
        a, b = slope[n - 1], slope[n]
        before, after = gap[n - 1], gap[n]
        w = 2 * after + before, after + 2 * before
        same = a * b > 0
        speed[n][same] = sum(w)[0] / (w[0] / a[same] + w[1] / b[same])
    now = np.clip(np.arange(frames), at[0], at[-1])
    n = np.clip(np.searchsorted(at, now, "right") - 1, 0, len(at) - 2)
    h = gap[n]
    x = ((now - at[n]) / (at[n + 1] - at[n]))[:, None]
    return (
        values[n] * (1 + 2 * x) * (1 - x) ** 2
        + speed[n] * h * x * (1 - x) ** 2
        + values[n + 1] * x * x * (3 - 2 * x)
        + speed[n + 1] * h * x * x * (x - 1)
    )


def track(job, name, frames, base=None):
    """What the keys say about `name`: a value for every frame, and how much it counts there
    against the base. None without a key. A run of keys begins and ends at the values of
    `base`, if there is one, else at its own first and last key."""
    events = [(key["frame"], key[name]) for key in job["keys"] if name in key]
    events += [(key["frame"], None) for key in job["keys"] if name in key["free"]]
    events.sort(key=lambda event: event[0])
    if not any(value for _, value in events):
        return None
    if events[0][0] > 0:
        events.insert(0, (0, None))
    values, weight = np.zeros((frames, 3)), np.zeros(frames)
    n = 0
    while n < len(events):
        if events[n][1] is None:
            n += 1
            continue
        last = n
        while last + 1 < len(events) and events[last + 1][1] is not None:
            last += 1
        run = events[n : last + 1]
        first, end = run[0][0], run[-1][0]
        before = events[n - 1][0] if n else first
        after = events[last + 1][0] if last + 1 < len(events) else frames - 1
        at, through = [f for f, _ in run], [value for _, value in run]
        if base is not None:
            if before < first:
                at, through = [before, *at], [base[before], *through]
            if last + 1 < len(events):
                at, through = [*at, after], [*through, base[after]]
        part = slice(before, after + 1)
        values[part] = curve(at, through, frames)[part]
        now = np.arange(frames)
        counts = np.ones(frames)
        if before < first:
            counts = np.minimum(counts, smooth((now - before) / (first - before)))
        if last + 1 < len(events):
            counts = np.minimum(counts, smooth((after - now) / (after - end)))
        weight[part] = np.maximum(weight[part], counts[part])
        n = last + 1
    return values, weight


def frame_of(along, normal):
    """The axes of a bone in a limb that bends around `normal`."""
    normal = unit(normal - along * along.dot(normal))
    return Matrix((along, normal, along.cross(normal))).transposed().to_quaternion()


class Pose:
    """One frame while it is worked on: the turn of every bone and the place of its joint."""

    def __init__(self, figure, base, frame):
        self.figure = figure
        self.turn = {role: Quaternion(base.turns[role][frame]) for role in figure.bone}
        self.hips = Vector(base.hips[frame])
        self.place = {}
        self.missed = {}
        # How far what a hand holds has gone through the fist, and how it is turned in it.
        self.slid = dict.fromkeys(SIDES, 0.0)
        self.leans = {side: Quaternion() for side in SIDES}
        self.update()

    def update(self):
        rest = self.figure.rest
        middle = (rest["left_thigh"] + rest["right_thigh"]) / 2 - rest["hips"]
        self.place["hips"] = self.hips - self.turn["hips"] @ middle
        for role, parent in self.figure.parent.items():
            if parent:
                self.place[role] = self.place[parent] + self.turn[parent] @ (
                    rest[role] - rest[parent]
                )

    def spin(self, roles, by):
        for role in roles:
            self.turn[role] = by @ self.turn[role]

    def reach(self, side, end, target, joint=None):
        """Bends a limb until its end is at `target`. `joint` is where its elbow or knee
        points, and how much that counts."""
        figure = self.figure
        upper, lower, _, back = CHAINS[end]
        upper, lower, end = f"{side}_{upper}", f"{side}_{lower}", f"{side}_{end}"
        root = self.place[upper]
        ways = [unit(self.place[lower] - root), unit(self.place[end] - self.place[lower])]
        sizes = [
            (figure.rest[lower] - figure.rest[upper]).length,
            (figure.rest[end] - figure.rest[lower]).length,
        ]

        def across(v, along):
            return v - along * along.dot(v)

        was = unit(self.place[end] - root)
        bent = across(self.place[lower] - root, was) + 0.03 * across(self.turn[upper] @ back, was)
        normal = was.cross(unit(bent))
        far = (target - root).length
        near = min(max(far, abs(sizes[0] - sizes[1]) + 0.02), 0.998 * sum(sizes))
        self.missed[end] = max(0.0, far - near)
        now = unit(target - root)
        pole = was.rotation_difference(now) @ unit(bent)
        if joint and joint[1] > 0:
            wanted = unit(across(joint[0], now))
            angle = math.atan2(pole.cross(wanted).dot(now), pole.dot(wanted))
            pole = Quaternion(now, angle * joint[1]) @ pole
        cos = (sizes[0] ** 2 + near**2 - sizes[1] ** 2) / (2 * sizes[0] * near)
        cos = max(-1.0, min(1.0, cos))
        middle = root + sizes[0] * (now * cos + pole * math.sqrt(1 - cos * cos))
        turned = [unit(middle - root), unit(root + now * near - middle)]
        for role, old, new in zip((upper, lower), ways, turned):
            by = frame_of(new, now.cross(pole)) @ frame_of(old, normal).inverted()
            self.turn[role] = by @ self.turn[role]
        if "hand" in end:
            self.turn[end] = by @ self.turn[end]
        self.update()

    def hold(self, side, slid, aslant, out):
        """Moves what a hand holds in it: how far through the fist to the side of the thumb, and by
        how many degrees it leans to the fingers and out of the palm."""
        _, along, thumb, palm = self.figure.fingers[side]
        self.slid[side] = slid
        self.leans[side] = Quaternion(thumb.cross(along), math.radians(aslant)) @ Quaternion(
            thumb.cross(palm), math.radians(out)
        )

    def held_turn(self, side):
        return self.turn[side + "_hand"] @ self.leans[side]

    def held_at(self, side, spot):
        """Where the point of a held object is that is at `spot` at rest."""
        hand, fist = side + "_hand", self.figure.fist[side]
        moved = spot - fist + self.figure.stick[side] * self.slid[side]
        return (
            self.place[hand]
            + self.turn[hand] @ (fist - self.figure.rest[hand])
            + self.held_turn(side) @ moved
        )

    def grab(self, side, far, reach, out, counts, joint=None):
        """Puts a hand on what the other one holds, `far` from that one's fist to the side of its
        thumb. The object is `reach` ahead of the wrist and `out` of the palm."""
        other = SIDES[1 - SIDES.index(side)]
        figure, hand = self.figure, side + "_hand"
        way = self.held_turn(other) @ figure.stick[other]
        fist = self.place[other + "_hand"] + self.turn[other + "_hand"] @ (
            figure.fist[other] - figure.rest[other + "_hand"]
        )
        spot = fist + way * far
        _, along, _, palm = figure.fingers[side]
        was, before = self.place[hand].copy(), dict(self.turn)

        def wrist():
            return spot - self.turn[hand] @ (along * reach + palm * out)

        # The hand turns as the arm reaches, which moves the wrist again.
        for _ in range(5):
            target = wrist()
            self.turn = dict(before)
            self.update()
            self.reach(side, "hand", target, joint)
            self.aim(side, way, 1)
        target, turned = wrist(), self.turn[hand]
        # Only now it goes a part of that way, since parts of each step add up to nearly all of it.
        self.turn = dict(before)
        self.update()
        self.reach(side, "hand", was.lerp(target, counts), joint)
        self.turn_hand(
            side, before[hand].slerp(turned, counts) @ self.turn[hand].inverted()
        )

    def aim(self, side, way, counts):
        """Turns the hand until what it holds points along `way`."""
        held = self.held_turn(side) @ self.figure.stick[side]
        self.turn_hand(side, Quaternion().slerp(held.rotation_difference(unit(way)), counts))

    def turn_hand(self, side, by):
        hand, lower = side + "_hand", side + "_forearm"
        self.turn[hand] = by @ self.turn[hand]
        # The forearm twists with it.
        axis = self.turn[lower] @ self.figure.along(lower, hand)
        self.turn[lower] = Quaternion(axis, twist_around(by, axis) / 2) @ self.turn[lower]
        self.update()

    def wrist(self, side):
        hand, lower = side + "_hand", side + "_forearm"
        along = self.turn[lower] @ self.figure.along(lower, hand)
        return math.degrees(along.angle(self.turn[hand] @ self.figure.fingers[side][1]))


def key(figure, base, job):
    """The poses of `base` with the keys of the job in them."""
    frames = len(base)
    hips = track(job, "hips", frames, np.zeros((frames, 3)))
    spins = {
        name: track(job, name, frames, np.zeros((frames, 3)))
        for name in ("hips_turn", "chest_turn", "head_turn", "left_foot_turn", "right_foot_turn")
    }
    poses = []
    for frame in range(frames):
        pose = Pose(figure, base, frame)
        faces = heading(pose.turn["hips"])
        if hips:
            pose.hips += figure.way(hips[0][frame])
        legs = ("thigh", "shin", "foot", "toe")
        above = [role for role in figure.bone if not role.endswith(legs)]
        if spins["hips_turn"]:
            pose.spin(above, figure.spin(*spins["hips_turn"][0][frame], faces))
            for side in SIDES:
                pose.spin(
                    [f"{side}_{part}" for part in ("thigh", "shin")],
                    figure.spin(*spins["hips_turn"][0][frame], faces),
                )
        spine = figure.torso[1:]
        if spins["chest_turn"]:
            whole = figure.spin(*spins["chest_turn"][0][frame], heading(pose.turn["hips"]))
            for number, role in enumerate(spine):
                pose.spin([role], Quaternion().slerp(whole, (number + 1) / len(spine)))
            pose.spin([r for r in above if r not in figure.torso], whole)
        if spins["head_turn"]:
            whole = figure.spin(*spins["head_turn"][0][frame], heading(pose.turn[spine[-1]]))
            for number, role in enumerate(figure.neck):
                pose.spin([role], Quaternion().slerp(whole, (number + 1) / (len(figure.neck) + 1)))
            pose.spin(["head"], whole)
        pose.update()
        poses.append(pose)

    for side in SIDES:
        held = track(job, side + "_held", frames, np.zeros((frames, 3)))
        for frame, pose in enumerate(poses):
            if held:
                pose.hold(side, *(float(value) for value in held[0][frame]))
    # A hand that grabs what the other one holds comes after it.
    hands = sorted(SIDES, key=lambda side: any(side + "_hand_on" in key for key in job["keys"]))
    limbs = [(side, end) for end, sides in (("foot", SIDES), ("hand", hands)) for side in sides]
    for side, end in limbs:
        role = f"{side}_{end}"
        if end == "foot":
            was = base.ankles[:, SIDES.index(side)]
        else:
            was = np.array([pose.place[role] for pose in poses])
        moved = track(job, role, frames, [figure.shown(place) for place in was])
        points = track(job, f"{side}_{CHAINS[end][2]}", frames)
        aims = track(job, f"{side}_hand_aim", frames) if end == "hand" else None
        grabs = track(job, f"{side}_hand_on", frames) if end == "hand" else None
        for frame, pose in enumerate(poses):
            target, wanted = Vector(was[frame]), 0
            if moved:
                wanted = moved[1][frame]
                target = target.lerp(figure.way(moved[0][frame]), wanted)
            joint = points and (figure.way(points[0][frame]), points[1][frame])
            if end == "foot" or wanted > 0 or (joint and joint[1] > 0):
                pose.reach(side, end, target, joint)
            if end == "foot" and spins[role + "_turn"]:
                by = figure.spin(*spins[role + "_turn"][0][frame], heading(pose.turn[role]))
                pose.spin([r for r in (role, side + "_toe") if r in pose.turn], by)
            if aims and aims[1][frame] > 0:
                pose.aim(side, figure.way(aims[0][frame]), aims[1][frame])
            if grabs and grabs[1][frame] > 0:
                pose.grab(side, *(float(n) for n in grabs[0][frame]), grabs[1][frame], joint)
    return poses


# ---- The result ----


def digits_of(figure, side):
    """The bones of each finger of a hand from the knuckle on, without those in the palm."""
    digits = {}
    for bone in figure.fingers[side][0]:
        name = bone.name.lower()
        word = next(word for word in (*FINGERS, "thumb") if word in name)
        if "metacarpal" not in name:
            digits.setdefault(word, []).append(bone)
    return digits


def lengths_of(points):
    """How long the bones that start at `points` are. The last one has no end to measure."""
    found = [(end - start).length for start, end in zip(points, points[1:])]
    return [*found, 0.9 * found[-1]] if found else [0.0]


def thumb_ways(points, tip, palm, thumb, along):
    """Where the bones of a thumb point when it lies across a fist, with its end at `tip`."""
    base, middle, end = lengths_of(points)[:3]
    first = unit(0.8 * along + 0.3 * thumb + 0.5 * palm)
    start = points[0] + first * base
    reach = tip - start
    far = min(reach.length, 0.98 * (middle + end))
    chord = unit(reach)
    # Its joint stands away from the fingers.
    out = 0.6 * palm + thumb
    out = unit(out - chord * chord.dot(out))
    on = (far**2 + middle**2 - end**2) / (2 * far)
    joint = start + chord * on + out * math.sqrt(max(middle**2 - on**2, 0))
    return [first, unit(joint - start), unit(start + chord * far - joint)]


def sway(drive, often, loops):
    """How something loose that swings `often` in a second follows `drive`, always too late."""
    drive = np.asarray(drive, float)
    if loops:
        # After some rounds it moves the same way in each. The last frame is the first one.
        rounds, drive = 6, drive[:-1]
    else:
        rounds = 1
    speed, steps = 2 * math.pi * often, 8
    place, fast, found = drive[0], 0.0, []
    for wanted in np.tile(drive, rounds):
        for _ in range(steps):
            fast += (speed**2 * (wanted - place) - 0.7 * speed * fast) / (FPS * steps)
            place += fast / (FPS * steps)
        found.append(place)
    found = found[-len(drive) :]
    return np.array([*found, found[0]] if loops else found)


def grip(job, side, frames):
    """How closed a hand is in every frame. Up to its first key it comes from the clip's own grip."""
    name = side + "_grip"
    given = sorted((key["frame"], key[name]) for key in job["keys"] if key.get(name) is not None)
    if not given or given[0][0] > 0:
        given.insert(0, (0, job[name]))
    at, closed = zip(*given)
    return curve(at, [[value] for value in closed], frames)[:, 0]


def finger_sways(figure, poses, job, grips):
    """How far each finger bends in every frame because the arm swings, in radians."""
    found = {}
    for side in SIDES:
        swings = []
        for pose in poses:
            ahead = heading(pose.turn["hips"]) @ AHEAD
            # The whole arm, since either half of it may rest while the other one swings.
            arm = pose.place[side + "_hand"] - pose.place[side + "_upper_arm"]
            swings.append(math.atan2(arm.dot(ahead), -arm.z))
        swings = np.unwrap(swings)
        drive = MOST * np.tanh(SWAY * (swings - swings.mean()) / MOST)
        # A hand that hangs is nearer to closed than to flat, so it closes by less than it opens.
        drive = np.where(drive > 0, 0.2 * drive, drive)
        # Only a loose hand gives way, neither a flat one nor half a fist.
        closed = grips[side]
        drive *= np.clip(5 * closed, 0, 1) * np.clip(2 - 4 * closed, 0, 1)
        for word, often in SWINGS.items():
            found[side, word] = sway(drive, often, job["loop"])
    return found


def loosen_wrists(figure, poses, job, sways):
    """Lets loose hands swing with their fingers, unless a key aims a hand or both are on one
    object."""
    if any(side + "_hand_on" in key for key in job["keys"] for side in SIDES):
        return
    for side in SIDES:
        hand = side + "_hand"
        if any(hand + "_aim" in key for key in job["keys"]):
            continue
        _, along, _, palm = figure.fingers[side]
        for pose, by in zip(poses, sways[side, "middle"]):
            pose.turn[hand] = pose.turn[hand] @ Quaternion(along.cross(palm), WRIST * by)


def finger_turns(figure, grips, sways=None, frame=0):
    """The turn of each finger bone against the hand. `grips` has how closed each hand is."""
    turns = {}
    for side in SIDES:
        _, along, thumb, palm = figure.fingers[side]
        closed = grips[side]
        # A hand may rest with its fingers spread or bent in any way. It is a loose one from a
        # fifth of a fist on.
        loose = min(1, 5 * closed)
        digits = digits_of(figure, side)
        points = {
            word: [figure.joint(bone.name) for bone in bones] for word, bones in digits.items()
        }
        knuckles = [points[word][0] for word in FINGERS if word in points]
        center = points["middle"][0] if "middle" in points else knuckles and knuckles[0]
        for word, bones in digits.items():
            if word == "thumb":
                continue
            spots = points[word]
            ways = [unit(end - start) for start, end in zip(spots, spots[1:])]
            ways = [*ways, ways[-1]] if ways else [along]
            outward = math.copysign(1, (spots[0] - center).dot(thumb))
            modelled = math.atan2(ways[0].dot(thumb) * outward, ways[0].dot(along))
            fan = min(math.radians(FANS.get(word, 0)), max(0, modelled))
            fan *= loose * min(1, max(0, 1.4 - 2 * closed))
            away = thumb * outward * math.sin(fan)
            leans = along.rotation_difference(along * math.cos(fan) + away)
            for number, bone in enumerate(bones):
                way = ways[number]
                angle = math.atan2(way.dot(palm), way.dot(along))
                flat = along * math.cos(angle) + palm * math.sin(angle)
                beside = Quaternion().slerp(way.rotation_difference(flat), loose)
                # The ends turn by more than half a circle, so the angle grows, not a slerp.
                hangs, folds = LOOSE[word][min(number, 2)], FIST[min(number, 2)]
                wanted = hangs + (folds - hangs) * max(0, 5 * closed - 1) / 4
                bent = loose * (math.radians(wanted) - angle)
                if sways:
                    bent += sways[side, word][frame] * JOINTS[min(number, 2)]
                turn = leans @ Quaternion(along.cross(palm), bent) @ beside
                turns[bone.name] = (side + "_hand", turn)
        bones, spots = digits.get("thumb", []), points.get("thumb", [])
        if len(bones) < 3 or len(knuckles) < 2:
            continue
        # It lies on the middle bones of the first two fingers.
        wide = (knuckles[1] - knuckles[0]).length
        finger = next(points[word] for word in FINGERS if word in points)
        first, second = (*lengths_of(finger), 0)[:2]
        tip = knuckles[1] + palm * (first + 0.6 * wide) - along * 0.5 * second
        ways = thumb_ways(spots, tip, palm, thumb, along)
        for number, bone in enumerate(bones):
            # The last bone may have no end that shows where it points.
            start = min(number, len(spots) - 2)
            way = unit(spots[min(start, 2) + 1] - spots[min(start, 2)])
            a, t, p = LOOSE_THUMB[min(number, 2)]
            hangs = unit(along * a + thumb * t + palm * p)
            turn = Quaternion().slerp(way.rotation_difference(hangs), loose)
            fist = way.rotation_difference(ways[min(number, 2)])
            turn = turn.slerp(fist, max(0, 5 * closed - 1) / 4)
            if sways:
                by = sways[side, "thumb"][frame] * 0.2 * (number + 1)
                turn = Quaternion(along.cross(palm), by) @ turn
            turns[bone.name] = (side + "_hand", turn)
    return turns


def save(figure, poses, fingers, name):
    """Bakes the poses as the action `name`. `fingers` has their turns in every frame."""
    rig = figure.rig
    action = bpy.data.actions.new(name)
    rig.animation_data_create().action = action
    world = rig.matrix_world
    into, spin = world.inverted(), world.to_quaternion()
    roles = {bone: role for role, bone in figure.bone.items()}
    order = [b for b in rig.data.bones if b.parent is None]
    for bone in order:
        order.extend(bone.children)
    follows = figure.follows()
    moved = [b.name for b in order if b.name in {*roles, *fingers[0], *follows}]
    for pose in rig.pose.bones:
        pose.rotation_mode = "QUATERNION"
    for frame, now in enumerate(poses):
        whole = {}
        for bone in order:
            rest = bone.matrix_local
            held = rest
            if bone.parent:
                held = whole[bone.parent.name] @ bone.parent.matrix_local.inverted() @ rest
            turn = None
            if bone.name in roles:
                turn = now.turn[roles[bone.name]]
            elif bone.name in follows:
                turn = now.held_turn(follows[bone.name])
            elif bone.name in fingers[frame]:
                hand, bent = fingers[frame][bone.name]
                turn = now.turn[hand] @ bent
            matrix = held.copy()
            if turn is not None:
                own = spin.inverted() @ turn @ spin @ rest.to_quaternion()
                matrix = own.to_matrix().to_4x4()
                matrix.translation = held.translation
                if roles.get(bone.name) == "hips":
                    matrix.translation = into @ now.place["hips"]
                elif bone.name in follows:
                    spot = figure.joint(bone.name)
                    matrix.translation = into @ now.held_at(follows[bone.name], spot)
            whole[bone.name] = matrix
            if bone.name in moved:
                pose = rig.pose.bones[bone.name]
                basis = held.inverted() @ matrix
                turned = basis.to_quaternion()
                turned.make_compatible(pose.rotation_quaternion)
                pose.rotation_quaternion = turned
                pose.keyframe_insert("rotation_quaternion", frame=frame)
                if roles.get(bone.name) == "hips" or bone.name in follows:
                    pose.location = basis.translation
                    pose.keyframe_insert("location", frame=frame)
    return action


def measure(figure, poses, job, drift):
    """What shows whether the clip is good. `drift` is how far the take travels in a frame."""
    way = [heading(pose.turn["hips"]) @ AHEAD for pose in poses]
    faces = [math.degrees(math.atan2(w.x * figure.right, -w.y)) for w in way]
    faces = np.degrees(np.unwrap(np.radians(faces)))
    # The game moves whoever stays in place, and the floor goes back below them.
    ahead = drift if job["in_place"] else Vector()
    skid = {"meters": 0.0, "frame": 0, "limb": ""}
    for side in SIDES:
        start = None
        for frame, pose in enumerate(poses):
            place = pose.place[side + "_foot"]
            # A foot that swings in low to land on its heel has its toes up.
            parts = [side + "_foot", side + "_toe"]
            if any(
                pose.place[part].z > figure.rest[part].z + LOW
                for part in parts
                if part in figure.rest
            ):
                start = None
                continue
            start = (frame, place) if start is None else start
            moved = place - start[1] + ahead * (frame - start[0])
            slid = Vector(moved[:2]).length
            if slid > skid["meters"]:
                skid = {"meters": slid, "frame": frame, "limb": side + "_foot"}
    snaps = []
    for role in figure.bone:
        for frame in range(1, len(poses)):
            angle = degrees_between(poses[frame - 1].turn[role], poses[frame].turn[role])
            snaps.append({"limb": role, "frame": frame, "degrees": angle})
    wrists = [
        {"limb": side + "_hand", "frame": frame, "degrees": pose.wrist(side)}
        for side in SIDES
        for frame, pose in enumerate(poses)
    ]
    missed = [
        {"limb": limb, "frame": frame, "meters": meters}
        for frame, pose in enumerate(poses)
        for limb, meters in pose.missed.items()
    ]
    sink = {"meters": 0.0, "frame": 0, "limb": "the character"}
    for frame in range(len(poses)):
        bpy.context.scene.frame_set(frame)
        low, _ = figure.height()
        if -low > sink["meters"]:
            sink["meters"], sink["frame"] = -low, frame
    seam = max(degrees_between(poses[0].turn[r], poses[-1].turn[r]) for r in figure.bone)
    return {
        "frames": len(poses),
        "faces": [float(faces[0]), float(faces[len(faces) // 2]), float(faces[-1])],
        "speed": drift.length * FPS,
        "skid": skid,
        "sink": sink,
        "snap": max(snaps, key=lambda s: s["degrees"]),
        "wrist": max(wrists, key=lambda w: w["degrees"]),
        "missed": max(missed, key=lambda m: m["meters"]),
        "seam": seam if job["loop"] else 0.0,
    }


def save_places(figure, poses, path):
    """Where everything a key can move is in each frame, in the numbers of a key."""
    roles = ["left_hand", "right_hand", "left_foot", "right_foot"]
    with open(path, "w", newline="", encoding="utf-8") as file:
        table = csv.writer(file)
        held = [f"{side}_{end}" for side in figure.ends for end in ("held_top", "held_end")]
        named = ("hips", *roles, *held)
        head = [f"{role}_{axis}" for role in named for axis in ("right", "up", "ahead")]
        table.writerow(["frame", *head])
        for frame, pose in enumerate(poses):
            places = [pose.hips, *(pose.place[role] for role in roles)]
            for side, ends in figure.ends.items():
                places += [pose.held_at(side, end) for end in ends]
            numbers = [round(n, 3) for place in places for n in figure.shown(place)]
            table.writerow([frame, *numbers])


# ---- The pictures ----

DIGITS = ("75557", "26227", "71747", "71717", "55711", "74717", "74757", "71111", "75757", "75717")
ORANGE, BLUE, GRAY = (1, 0.45, 0.2, 1), (0.25, 0.55, 1, 1), (0.42, 0.4, 0.42, 1)


def paint(mesh, colors):
    layer = mesh.color_attributes.new("side", "FLOAT_COLOR", "POINT")
    layer.data.foreach_set("color", np.asarray(colors, np.float32).ravel())
    mesh.color_attributes.active_color = layer


def color_sides(figure):
    """Paints what belongs to the right limbs orange and to the left ones blue."""
    side_of = {}
    for side, color in (("right", ORANGE), ("left", BLUE)):
        for part in ("upper_arm", "thigh"):
            bone = figure.rig.data.bones[figure.bone[f"{side}_{part}"]]
            for name in (bone.name, *(b.name for b in bone.children_recursive)):
                side_of[name] = color
    for obj in figure.meshes:
        groups = {g.index: side_of.get(g.name) for g in obj.vertex_groups}
        colors = np.tile(side_of.get(obj.parent_bone, GRAY), (len(obj.data.vertices), 1))
        for vertex in obj.data.vertices:
            for group in vertex.groups:
                if color := groups.get(group.group):
                    colors[vertex.index] += (np.array(color) - GRAY) * group.weight
        paint(obj.data, np.clip(colors, 0, 1))


def lay_floor(size):
    """Tiles of 25 cm that stand still, so that a sliding foot shows."""
    points, faces, colors = [], [], []
    count = math.ceil(size / 0.25)
    for i in range(-count, count):
        for j in range(-count, count):
            start = len(points)
            for x, y in ((0, 0), (1, 0), (1, 1), (0, 1)):
                points.append(((i + x) * 0.25, (j + y) * 0.25, -0.004))
            faces.append(tuple(range(start, start + 4)))
            colors += [(0.1, 0.1, 0.12, 1) if (i + j) % 2 else (0.2, 0.2, 0.23, 1)] * 4
    mesh = bpy.data.meshes.new("floor")
    mesh.from_pydata(points, [], faces)
    paint(mesh, colors)
    floor = bpy.data.objects.new("floor", mesh)
    bpy.context.scene.collection.objects.link(floor)


def stamp(pixels, number):
    """Writes `number` into the upper left corner."""
    dot, left = 3, 6
    for digit in str(number):
        for row, bits in enumerate(DIGITS[int(digit)]):
            for column in range(3):
                if int(bits) >> (2 - column) & 1:
                    top = len(pixels) - 6 - row * dot
                    at = left + column * dot
                    pixels[top - dot : top, at : at + dot] = 1
        left += 4 * dot


class Studio:
    """Takes the pictures of a clip with Workbench, which needs hardly any GPU memory."""

    def __init__(self, figure, poses, size):
        self.figure, self.size = figure, size
        scene = self.scene = bpy.context.scene
        scene.render.engine = "BLENDER_WORKBENCH"
        scene.display.render_aa = "8"
        shading = scene.display.shading
        shading.light, shading.color_type, shading.show_cavity = "STUDIO", "VERTEX", True
        shading.background_type, shading.background_color = "VIEWPORT", (0.3, 0.32, 0.36)
        scene.world = bpy.data.worlds.new("world")
        scene.view_settings.view_transform = "Standard"
        scene.render.resolution_x = scene.render.resolution_y = size
        self.camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
        scene.collection.objects.link(self.camera)
        scene.camera = self.camera
        # The camera goes along without shaking.
        path = np.array([pose.hips for pose in poses])
        reach = np.arange(-12, 13)
        share = np.exp(-((reach / 5) ** 2) / 2)
        padded = np.pad(path, ((12, 12), (0, 0)), "edge")
        self.path = np.stack(
            [np.convolve(padded[:, axis], share / share.sum(), "valid") for axis in range(3)], 1
        )
        self.high = figure.high
        # How high the hips are at rest.
        self.stands = (figure.rest["left_thigh"].z + figure.rest["right_thigh"].z) / 2
        lay_floor(float(np.abs(path[:, :2]).max()) + 2.5 * self.high)
        color_sides(figure)

    def picture(self, frame, way, path):
        """One frame, seen from `way`, which is [right, up, ahead]. Left and right are as
        the character has them."""
        self.scene.frame_set(frame)
        middle = Vector(self.path[frame])
        middle.z = 0.52 * self.high + 0.5 * (middle.z - self.stands)
        return self.shoot(middle, way, 1.3 * self.high, 5 * self.high, path)

    def hand(self, frame, side, way, path):
        """One hand from close by, without what is between it and the camera."""
        self.scene.frame_set(frame)
        rig, fingers = self.figure.rig, self.figure.fingers[side][0]
        names = [self.figure.bone[side + "_hand"], *(bone.name for bone in fingers)]
        joints = [rig.matrix_world @ rig.pose.bones[name].head for name in names]
        width = HAND * self.high
        return self.shoot(sum(joints, Vector()) / len(joints), way, width, 0.6 * width, path)

    def shoot(self, middle, way, width, distance, path):
        way = self.figure.way(way).normalized()
        lens = self.camera.data
        lens.type, lens.ortho_scale = "ORTHO", width
        self.camera.location = middle + way * distance
        lens.clip_start, lens.clip_end = 0.001 * self.high, 20 * self.high
        self.camera.rotation_euler = way.to_track_quat("Z", "Y").to_euler()
        self.scene.render.filepath = str(path)
        bpy.ops.render.render(write_still=True)
        image = bpy.data.images.load(str(path))
        pixels = np.empty(self.size * self.size * 4, np.float32)
        image.pixels.foreach_get(pixels)
        bpy.data.images.remove(image)
        pixels = pixels.reshape(self.size, self.size, 4)
        # Blender shows the mirrored characters of Calyx the wrong way around.
        return pixels[:, ::-1].copy() if self.figure.right > 0 else pixels


def save_image(pixels, path):
    image = bpy.data.images.new("picture", pixels.shape[1], pixels.shape[0])
    image.pixels.foreach_set(pixels.astype(np.float32).ravel())
    image.filepath_raw, image.file_format = str(path), "PNG"
    image.save()
    bpy.data.images.remove(image)


SIDE, FRONT = (1, 0.1, 0.12), (-0.75, 0.22, 1)
# How much a picture of a hand shows, as a share of the character's height.
HAND = 0.24


def save_sheets(studio, folder, frames):
    """At most 32 moments of the clip from its right side and from its front left, and of each
    hand from its outer side and from the front, beside each other."""
    view = folder / "view.png"
    shown = range(0, frames, math.ceil(frames / 32))
    for name, way in (("side", SIDE), ("front", FRONT)):
        pictures = [(frame, studio.picture(frame, way, view)) for frame in shown]
        save_sheet(pictures, studio.size, folder / f"{name}.png")
    for side, out in (("left", -1), ("right", 1)):
        pictures = [
            (frame, studio.hand(frame, side, way, view))
            for frame in shown
            for way in ((out, 0.1, 0.12), (0, 0.1, 1))
        ]
        save_sheet(pictures, studio.size, folder / f"{side}_hand.png")


def save_sheet(pictures, size, path):
    """Rows of eight pictures, each with the number of its frame."""
    columns = 8
    rows = math.ceil(len(pictures) / columns)
    sheet = np.zeros((rows * size, columns * size, 4), np.float32)
    sheet[..., 3] = 1
    for number, (frame, pixels) in enumerate(pictures):
        stamp(pixels, frame)
        row, column = rows - 1 - number // columns, number % columns
        sheet[row * size : (row + 1) * size, column * size : (column + 1) * size] = pixels
    save_image(sheet, path)


def save_film(studio, folder, frames):
    """Both views beside each other, twice at full speed and once at a third of it."""
    views = folder / "views"
    views.mkdir(exist_ok=True)
    for frame in range(frames):
        both = [studio.picture(frame, way, folder / "view.png") for way in (SIDE, FRONT)]
        save_image(np.hstack(both), views / f"{frame:04}.png")
    order = [*range(frames)] * 2 + [frame for frame in range(frames) for _ in range(3)]
    scene = bpy.data.scenes.new("film")
    bpy.context.window.scene = scene
    strips = scene.sequence_editor_create().strips
    strip = strips.new_image("film", str(views / "0000.png"), 1, 1)
    for frame in order[1:]:
        strip.elements.append(f"{frame:04}.png")
    strip.frame_final_duration = len(order)
    scene.render.resolution_x, scene.render.resolution_y = 2 * studio.size, studio.size
    scene.render.fps, scene.frame_start, scene.frame_end = FPS, 1, len(order)
    scene.view_settings.view_transform = "Standard"
    settings = scene.render.image_settings
    if hasattr(settings, "media_type"):
        settings.media_type = "VIDEO"
    settings.file_format = "FFMPEG"
    video = scene.render.ffmpeg
    video.format, video.codec, video.constant_rate_factor = "MPEG4", "H264", "HIGH"
    scene.render.use_file_extension = False
    scene.render.filepath = str(folder / "film.mp4")
    bpy.ops.render.render(animation=True, scene=scene.name)


# ---- All together ----


def make_clip(job):
    folder = Path(job["folder"])
    figure = Figure(job)
    if job["motion"]:
        whole = recorded_base(figure, job["motion"])
        base, begins, cut, drift = prepare(whole, job)
    else:
        base = standing(figure, job["frames"])
        begins, cut, drift = Quaternion(), (0, job["frames"] - 1), Vector()
    turn = Quaternion(UP, math.radians(figure.right * job["turn"]))
    turn = turn @ begins.inverted()
    base.rotate(turn)
    poses = key(figure, base, job)
    scene = bpy.context.scene
    scene.render.fps, scene.frame_start, scene.frame_end = FPS, 0, len(poses) - 1
    grips = {side: grip(job, side, len(poses)) for side in SIDES}
    sways = finger_sways(figure, poses, job, grips)
    loosen_wrists(figure, poses, job, sways)
    fingers = [
        finger_turns(figure, {side: grips[side][frame] for side in SIDES}, sways, frame)
        for frame in range(len(poses))
    ]
    save(figure, poses, fingers, job["name"])
    report = {"cut": cut, **measure(figure, poses, job, turn @ drift)}
    save_places(figure, poses, folder / "places.csv")

    # The file keeps the character where and how it was.
    held = figure.holder.matrix_world.copy()
    figure.holder.matrix_world = Matrix()
    bpy.ops.object.select_all(action="DESELECT")
    for obj in figure.objects:
        if obj.parent == figure.holder:
            obj.parent = None
        obj.select_set(True)
    scene.frame_set(0)
    bpy.ops.export_scene.gltf(
        filepath=str(folder / "clip.glb"),
        use_selection=True,
        export_format="GLB",
        export_image_format="AUTO",
        export_animations=True,
        export_animation_mode="ACTIONS",
    )
    for obj in figure.objects:
        if obj.parent is None:
            obj.parent = figure.holder
    figure.holder.matrix_world = held

    studio = Studio(figure, poses, 240)
    save_sheets(studio, folder, len(poses))
    studio.size = scene.render.resolution_x = scene.render.resolution_y = 480
    save_film(studio, folder, len(poses))
    return report


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = make_clip(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished clip", report, flush=True)


if __name__ == "__main__":
    main()
