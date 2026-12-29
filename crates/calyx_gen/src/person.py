"""Makes a person who stands and walks: `calyx_gen` runs this in Blender.

MakeHuman's add-on MPFB makes the body, hair and clothes. The clips come from Kimodo as
the turns of the 30 bones of its own skeleton, which this puts on the person.

Until `mirror`, the person looks along -Y with their left at +X, as in Blender. Calyx
reads the points of a GLB unchanged into its left-handed space, which mirrors them. So the
finished person is mirrored first. From then on "_l" in this file is the side at +X, which
is their right, and `true_name` gives the name that a bone has in the file.

usage: blender --background --python person.py -- job.json
"""

import json
import math
import sys
from pathlib import Path

# `calyx_gen` puts `recorded.py` beside this file.
sys.path.insert(0, str(Path(__file__).parent))

import addon_utils
import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Quaternion, Vector
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree

import recorded
from recorded import NUMBER, RECORDED

FPS = 30
# Each bone with its parent and the joints it goes between. The bones of `ARM`, `HAND` and
# `LEG` exist on both sides.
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
    ("hand", "lowerarm_twist", "wrist", "middle_1"),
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

# The bones of MPFB's skeleton for game engines whose heads are the joints.
JOINTS = {
    "collar": "clavicle",
    "shoulder": "upperarm",
    "elbow": "lowerarm",
    "wrist": "hand",
    "hip": "thigh",
    "knee": "calf",
    "ankle": "foot",
    "ball": "ball",
}

# The recorded bone whose turn each bone of the body takes, and those of the limbs without
# their "Left" or "Right".
BODY_FROM = {
    "pelvis": "Hips",
    "spine_01": "Spine1",
    "spine_02": "Spine2",
    "spine_03": "Chest",
    "neck_01": "Neck2",
    "head": "Head",
}

# How matte the parts are. MakeHuman's textures do not say.
ROUGHNESS = {"skin": 0.55, "eyes": 0.2, "hair": 0.55, "brows": 0.7, "lashes": 0.7}
CLOTH_ROUGHNESS = 0.85
# Parts that are thin sheets with a cut-out texture. Calyx draws the front of a face only.
SHEETS = ("hair", "brows", "lashes")
# How far behind the edge of a garment its inner side is seen, in meters.
INSIDE = 0.1
THICKNESS = 0.002


def activate(*objects):
    """Selects `objects` and makes the last one active."""
    bpy.ops.object.select_all(action="DESELECT")
    for obj in objects:
        obj.select_set(True)
    bpy.context.view_layer.objects.active = objects[-1]


def positions(mesh):
    co = np.empty(len(mesh.vertices) * 3, np.float32)
    mesh.vertices.foreach_get("co", co)
    return co.reshape(-1, 3)


def set_positions(mesh, co):
    mesh.vertices.foreach_set("co", np.asarray(co, np.float32).ravel())
    mesh.update()


def triangle_count(mesh):
    mesh.calc_loop_triangles()
    return len(mesh.loop_triangles)


def smooth_step(low, high, x):
    x = np.clip((np.asarray(x) - low) / (high - low), 0, 1)
    return x * x * (3 - 2 * x)


def turned(axis, degrees):
    return Quaternion([axis == name for name in "XYZ"], math.radians(degrees))


def true_name(name):
    """The name in the file of the bone called `name` here."""
    return name[:-2] + {"_l": "_r", "_r": "_l"}.get(name[-2:], name[-2:])


def bones():
    """Every bone with its parent and its two joints."""
    yield from BODY
    for name, parent, start, end in ARM + HAND + LEG:
        for side in SIDES:
            above = parent if parent in ("pelvis", "spine_03") else parent + side
            yield name + side, above, start + side, end + side


# ---- The body and its clothes ----


def age_of(years):
    """`years` as MakeHuman counts them: 0.5 is 25 and 1 is 90."""
    return float(np.interp(years, (11, 25, 90), (0.1875, 0.5, 1)))


def make_body(job):
    """MakeHuman's body with hair and clothes. Returns its parts by name, the body first,
    and the skeleton they fit."""
    addon_utils.enable("bl_ext.user_default.mpfb", default_set=True)
    from bl_ext.user_default.mpfb.services.humanservice import HumanService
    from bl_ext.user_default.mpfb.services.locationservice import LocationService

    library = Path(LocationService.get_user_data())
    race = {name: float(name == job["ethnicity"]) for name in ("african", "asian", "caucasian")}
    look = {
        "gender": float(job["gender"] == "man"),
        "age": age_of(job["age"]),
        "muscle": job["muscle"],
        "weight": job["weight"],
        "height": 0.5,
        "proportions": 0.65,
        "cupsize": 0.35,
        "firmness": 0.4,
        "race": race,
    }
    body = HumanService.create_human(scale=0.1, macro_detail_dict=look)
    skeleton = HumanService.add_builtin_rig(body, "game_engine")
    skin = next((library / "skins" / job["skin"]).glob("*.mhmat"))
    HumanService.set_character_skin(str(skin), body, skin_type="GAMEENGINE")
    parts = {"skin": body}

    def add(part, folder, name, kind):
        before = set(bpy.data.objects)
        HumanService.add_mhclo_asset(
            str(next((library / folder / name).glob("*.mhclo"))),
            body,
            asset_type=kind,
            subdiv_levels=0,
            material_type="GAMEENGINE",
        )
        parts[part] = next(o for o in bpy.data.objects if o not in before and o.type == "MESH")

    add("eyes", "eyes", "high-poly", "Eyes")
    add(
        "brows",
        "eyebrows",
        "eyebrow012" if job["gender"] == "man" else "eyebrow001",
        "Eyebrows",
    )
    add("lashes", "eyelashes", "eyelashes01", "Eyelashes")
    if job["hair"]:
        add("hair", "hair", job["hair"], "Hair")
    for garment in job["clothes"]:
        add(garment["wear"], "clothes", garment["wear"], "Clothes")
    for obj in parts.values():
        activate(obj)
        if obj.data.shape_keys:
            bpy.ops.object.shape_key_remove(all=True, apply_mix=True)
        for modifier in list(obj.modifiers):
            if modifier.type == "ARMATURE":
                obj.modifiers.remove(modifier)
            else:
                bpy.ops.object.modifier_apply(modifier=modifier.name)
        place = obj.matrix_world.copy()
        obj.parent = None
        obj.matrix_world = place
        bpy.ops.object.transform_apply(location=True, rotation=True, scale=True)
    return parts, skeleton


def tree_of(points):
    tree = KDTree(len(points))
    for index, point in enumerate(points):
        tree.insert(point, index)
    tree.balance()
    return tree


def surface_of(obj):
    """Finds the nearest point of `obj`, and how far a point is from its open edges."""
    shape = bmesh.new()
    shape.from_mesh(obj.data)
    surface = BVHTree.FromBMesh(shape)
    edges = [v.co.copy() for edge in shape.edges if edge.is_boundary for v in edge.verts]
    shape.free()
    return surface, tree_of(edges or [(0, 0, 1e3)])


def hide(inner, outer):
    """Removes what `outer` covers of `inner`, and leaves a strip under its edges."""
    surface, edges = surface_of(outer)
    covered = set()
    for vertex in inner.data.vertices:
        point, _, _, distance = surface.find_nearest(vertex.co)
        # A collar stands around a neck that shows.
        weights = weights_of(inner, vertex)
        if any(weights.get(bone, 0) > 0.1 for bone in ("neck_01", "head")):
            continue
        if distance < 0.045 and edges.find(point)[2] > 0.03:
            covered.add(vertex.index)
    shape = bmesh.new()
    shape.from_mesh(inner.data)
    faces = [face for face in shape.faces if all(v.index in covered for v in face.verts)]
    bmesh.ops.delete(shape, geom=faces, context="FACES")
    shape.to_mesh(inner.data)
    shape.free()


def weights_of(obj, vertex):
    return {obj.vertex_groups[g.group].name: g.weight for g in vertex.groups if g.weight > 0}


def drape(outer, inner, gap=0.012):
    """Puts the lower part of `outer` outside of `inner` and lets it move with that."""
    surface, _ = surface_of(inner)
    points = positions(inner.data)
    nearest, top = tree_of(points), float(points[:, 2].max())
    near = [(v, *surface.find_nearest(v.co)) for v in outer.data.vertices]
    near = [
        (v, at, normal)
        for v, at, normal, _, distance in near
        if distance < 0.07 and v.co.z < top + 0.02
    ]
    if not near:
        return
    here = np.array([v.co for v, *_ in near])
    there = np.array([at for _, at, _ in near])
    normals = np.array([normal for *_, normal in near])
    normals[:, 2] = 0
    push = np.clip(gap - ((here - there) * normals).sum(1), 0, None)
    # Neighbors move together, so that the cloth does not crumple.
    around = tree_of(here)

    def neighbors(point):
        """Their indices, how far they are, and how much each counts."""
        found = around.find_range(point, 0.1)
        apart = np.array([distance for *_, distance in found])
        return [index for _, index, _ in found], apart, np.exp(-((apart / 0.03) ** 2))

    # One point at a time, since dense cloth has thousands of neighbors for each.
    largest, way = np.empty(len(here)), np.empty((len(here), 3))
    for number, point in enumerate(here):
        others, apart, share = neighbors(point)
        largest[number] = push[others][apart < 0.05].max()
        way[number] = share @ normals[others]
    most = np.empty(len(here))
    for number, point in enumerate(here):
        others, _, share = neighbors(point)
        most[number] = share @ largest[others] / share.sum()
    way /= np.maximum(np.linalg.norm(way, axis=1, keepdims=True), 1e-6)
    fade = 1 - smooth_step(top - 0.02, top + 0.02, here[:, 2])
    moved = here + way * (most * fade)[:, None]
    hem = here[:, 2].min()
    keeps = smooth_step(hem + 0.5 * (top - hem), top, here[:, 2])
    for (vertex, at, _), place, own in zip(near, moved, keeps):
        weights = {name: w * own for name, w in weights_of(outer, vertex).items()}
        for name, w in weights_of(inner, inner.data.vertices[nearest.find(at)[1]]).items():
            weights[name] = weights.get(name, 0) + w * (1 - own)
        vertex.co = place
        for group in outer.vertex_groups:
            group.remove([vertex.index])
        for name, w in weights.items():
            group = outer.vertex_groups.get(name) or outer.vertex_groups.new(name=name)
            group.add([vertex.index], w, "REPLACE")


def add_inside(obj, whole):
    """Gives thin cloth a second side near its open edges, or everywhere."""
    _, edges = surface_of(obj)
    shape = bmesh.new()
    shape.from_mesh(obj.data)
    faces = [
        face
        for face in shape.faces
        if whole or edges.find(face.calc_center_median())[2] < INSIDE
    ]
    if faces:
        copy = bmesh.ops.duplicate(shape, geom=faces)["geom"]
        # Not in the same place, or the two would shade each other.
        for vertex in [item for item in copy if isinstance(item, bmesh.types.BMVert)]:
            vertex.co -= vertex.normal * THICKNESS
        bmesh.ops.reverse_faces(
            shape, faces=[item for item in copy if isinstance(item, bmesh.types.BMFace)]
        )
    shape.to_mesh(obj.data)
    shape.free()


# ---- Colors ----


def pixels_of(image):
    pixels = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(pixels)
    return pixels.reshape(-1, 4)


def tint(pixels, color, pattern):
    """Dyes the cloth or hair in `pixels` in the sRGB `color`, and keeps this share of its
    pattern."""
    gray = pixels[:, :3].mean(1)
    shown = pixels[:, 3] > 0.5
    gray = gray / max(float(np.median(gray[shown])) if shown.any() else 1.0, 1e-3)
    pixels[:, :3] = np.clip((1 + (gray[:, None] - 1) * pattern) * np.array(color), 0, 1)


def make_material(obj, name, part, color, largest):
    """Gives `obj` one plain material that a GLB can hold, and returns the names of its
    textures."""
    used = [
        node.image
        for slot in obj.material_slots
        if slot.material and slot.material.node_tree
        for node in slot.material.node_tree.nodes
        if node.type == "TEX_IMAGE" and node.image and len(node.image.pixels)
    ]
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = nodes["Principled BSDF"]
    shader.inputs["Roughness"].default_value = ROUGHNESS.get(part, CLOTH_ROUGHNESS)
    shader.inputs["Metallic"].default_value = 0
    textures = []

    def texture(kind, image):
        image = image.copy()
        image.name = f"{name}_{kind}"
        image.pack()
        # The exporter would name it after its file.
        image.filepath_raw = ""
        longest = max(image.size)
        if longest > largest:
            image.scale(*(max(1, side * largest // longest) for side in image.size))
            image.pack()
        node = nodes.new("ShaderNodeTexImage")
        node.image = image
        textures.append(image.name)
        return node, image

    colors = [image for image in used if image.colorspace_settings.name == "sRGB"]
    if colors:
        node, image = texture("color", colors[0])
        pixels = pixels_of(image)
        if color:
            tint(pixels, color, 0.2 if part == "brows" else 0.8)
        cut_out = part != "skin" and float((pixels[:, 3] < 0.5).mean()) > 0.001
        if not cut_out:
            pixels[:, 3] = 1
        image.pixels.foreach_set(pixels.ravel())
        image.update()
        image.pack()
        links.new(node.outputs["Color"], shader.inputs["Base Color"])
        if cut_out:
            # The exporter reads this as a cut-out material.
            cut = nodes.new("ShaderNodeMath")
            cut.operation = "GREATER_THAN"
            cut.inputs[1].default_value = 0.4
            links.new(node.outputs["Alpha"], cut.inputs[0])
            links.new(cut.outputs[0], shader.inputs["Alpha"])
    elif color:
        linear = [c / 12.92 if c < 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in color]
        shader.inputs["Base Color"].default_value = (*linear, 1)
    bumps = [
        image for image in used if "norm" in Path(image.filepath or image.name).stem.lower()
    ]
    if bumps:
        node, image = texture("normal", bumps[0])
        image.colorspace_settings.name = "Non-Color"
        bump = nodes.new("ShaderNodeNormalMap")
        links.new(node.outputs["Color"], bump.inputs["Color"])
        links.new(bump.outputs["Normal"], shader.inputs["Normal"])
    obj.data.materials.clear()
    obj.data.materials.append(material)
    for face in obj.data.polygons:
        face.material_index = 0
        face.use_smooth = True
    return textures


# ---- The skeleton ----


def joints_of(parts, skeleton, height):
    """Scales the person to `height` on the origin, and returns their joints."""
    own = {bone.name: bone for bone in skeleton.data.bones}
    points = np.vstack([positions(obj.data) for obj in parts.values()])
    low, scale = points[:, 2].min(), height / np.ptp(points[:, 2])
    fit = lambda point: (np.array(point) - (0, 0, low)) * scale
    head = lambda name: fit(skeleton.matrix_world @ own[name].head_local)
    tail = lambda name: fit(skeleton.matrix_world @ own[name].tail_local)
    for obj in parts.values():
        set_positions(obj.data, fit(positions(obj.data)))
    joints = {
        name: head(name) for name in ("pelvis", "spine_01", "spine_02", "spine_03", "head")
    }
    joints["neck"], joints["top"] = head("neck_01"), tail("head")
    # The pelvis turns between the hips.
    joints["pelvis"][2] = head("thigh_l")[2]
    joints["spine_01"][2] = max(joints["spine_01"][2], joints["pelvis"][2] + 0.03)
    points = fit(points)
    for side, way in SIDES.items():
        for joint, bone in JOINTS.items():
            joints[joint + side] = head(bone + side)
        joints["forearm" + side] = (joints["elbow" + side] + joints["wrist" + side]) / 2
        for finger in FINGERS:
            for part in (1, 2, 3):
                joints[f"{finger}_{part}{side}"] = head(f"{finger}_0{part}{side}")
            joints[f"{finger}_4{side}"] = tail(f"{finger}_03{side}")
        # The first bone of MPFB's thumb is inside the hand.
        joints["thumb_1" + side] = head("thumb_02" + side)
        joints["thumb_2" + side] = head("thumb_03" + side)
        joints["thumb_3" + side] = tail("thumb_03" + side)
        foot = points[(points[:, 0] * way > 0) & (points[:, 2] < 0.06 * height)]
        ankle, ball = joints["ankle" + side], joints["ball" + side]
        joints["heel" + side] = np.array((ankle[0], foot[:, 1].max(), 0))
        joints["toe" + side] = tail("ball" + side)
        joints["toe" + side][1:] = foot[:, 1].min(), ball[2]
    return joints


def mirror(parts, joints):
    """Mirrors the person on X, faces still out, and returns their joints by the side
    they are on now."""
    flip = np.array((-1, 1, 1), np.float32)
    for obj in parts.values():
        set_positions(obj.data, positions(obj.data) * flip)
        obj.data.flip_normals()
    return {true_name(name): joint * flip for name, joint in joints.items()}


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
        bone = edit.new(true_name(name))
        bone.head, bone.tail = joints[start], joints[end]
        bone.parent = edit[true_name(parent)]
    bpy.ops.object.mode_set(mode="OBJECT")
    return skeleton


def attach(obj, skeleton, joints):
    """Renames MPFB's weights to the bones of `skeleton`, four at most for a point."""
    names = {true_name(name) for name, *_ in bones()}
    renamed = {"Root": "pelvis"}
    for side in SIDES:
        renamed |= {"thumb_01" + side: "hand" + side, "thumb_02" + side: "thumb_01" + side}
        renamed["thumb_03" + side] = "thumb_02" + side
    found = []
    for vertex in obj.data.vertices:
        weights = {}
        for name, weight in weights_of(obj, vertex).items():
            name = renamed.get(name, name)
            if name in names:
                weights[name] = weights.get(name, 0) + weight
        for side in SIDES:
            weight = weights.pop("lowerarm" + side, 0)
            if weight:
                # The skin twists more the closer it is to the hand.
                elbow, wrist = (joints[true_name(j + side)] for j in ("elbow", "wrist"))
                arm = wrist - elbow
                share = (np.array(vertex.co) - elbow) @ arm / (arm @ arm)
                share = float(smooth_step(0.25, 0.75, share))
                weights["lowerarm" + side] = weight * (1 - share)
                weights["lowerarm_twist" + side] = weight * share
        best = sorted(weights.items(), key=lambda item: -item[1])[:4]
        total = sum(weight for _, weight in best)
        found.append([(n, w / total) for n, w in best] if total > 0 else [("head", 1.0)])
    obj.vertex_groups.clear()
    groups = {name: obj.vertex_groups.new(name=name) for name in sorted(names)}
    for index, weights in enumerate(found):
        for name, weight in weights:
            groups[name].add([index], weight, "REPLACE")
    obj.modifiers.new("skeleton", "ARMATURE").object = skeleton
    obj.parent = skeleton


# ---- The clips ----


class Limbs:
    """The measures of the body that its motion depends on."""

    def __init__(self, joints):
        self.joints = {name: Vector(at) for name, at in joints.items()}
        j = self.joints
        self.leg = min(
            (j["knee" + s] - j["hip" + s]).length + (j["ankle" + s] - j["knee" + s]).length
            for s in SIDES
        )
        self.ankle = float(np.mean([j["ankle" + s].z for s in SIDES]))

    def along(self, start, end):
        return (self.joints[end] - self.joints[start]).normalized()

    def thumb_way(self, side):
        """The way across the hand to the side of the thumb."""
        way = self.joints["index_1" + side] - self.joints["pinky_1" + side]
        along = self.along("wrist" + side, "middle_1" + side)
        return (way - along * way.dot(along)).normalized()

    def foot_turn(self, side):
        """How far the foot points outward in the T-pose, in degrees."""
        way = self.joints["toe" + side] - self.joints["heel" + side]
        return math.degrees(math.atan2(way.x * SIDES[side], -way.y))


def relaxed_fingers(body, side):
    """The turn of every finger bone against the hand. Kimodo's hands have no fingers. A
    relaxed hand has them side by side, the little one most closed."""
    along, thumb = body.along("wrist" + side, "middle_1" + side), body.thumb_way(side)
    palm = along.cross(thumb) * SIDES[side]
    turns = {}

    def aim(finger, part, spread, closed):
        spread, closed = math.radians(spread), math.radians(closed)
        flat = along * math.cos(spread) + thumb * math.sin(spread)
        to = flat * math.cos(closed) + palm * math.sin(closed)
        rest = body.along(f"{finger}_{part}{side}", f"{finger}_{part + 1}{side}")
        turns[f"{finger}_0{part}{side}"] = rest.rotation_difference(to)

    for number, finger in enumerate(FINGERS):
        closed = 0
        for part, more in enumerate((18 + 4 * number, 28 + 3 * number, 14 + 2 * number), 1):
            closed += more
            aim(finger, part, 2 * number - 3, closed)
    aim("thumb", 1, 8, 30)
    aim("thumb", 2, -6, 42)
    return turns


class Motion:
    """One of Kimodo's motions, mirrored like the person and turned to walk along -Y. Every
    turn is one away from the T-pose."""

    def __init__(self, folder, walks):
        points, turns, rest = recorded.read(folder, mirrored=True)
        self.frames = len(points)
        self.rest = {name: Vector(rest[n]).normalized() for name, n in NUMBER.items() if n}

        def spot(*names):
            return np.stack([points[:, NUMBER[name]] for name in names], 1)

        hips, ankles = spot("LeftLeg", "RightLeg").mean(1), spot("LeftFoot", "RightFoot")
        if walks:
            ahead = (hips[-15] - hips[15])[:2]
        else:
            facing = [Quaternion(turn) @ Vector((0, -1, 0)) for turn in turns[:, 0]]
            ahead = np.mean(facing, axis=0)[:2]
        heading = Quaternion((0, 0, 1), -math.pi / 2 - math.atan2(ahead[1], ahead[0]))
        matrix = np.array(heading.to_matrix())
        self.points, self.hips, self.ankles = (
            points @ matrix.T,
            hips @ matrix.T,
            ankles @ matrix.T,
        )
        self.turns = np.array([[heading @ Quaternion(t) for t in frame] for frame in turns])
        self.floor = float(np.percentile(self.ankles[..., 2], 5))
        self.walks = walks

    def leg(self):
        """How long its legs are."""
        lengths = [
            sum(math.dist((0, 0, 0), RECORDED[NUMBER[s + n]][2]) for n in ("Shin", "Foot"))
            for s in ("Left", "Right")
        ]
        return sum(lengths) / 2

    def turn(self, frame, name):
        return Quaternion(self.turns[frame, NUMBER[name]])

    def loop(self, blend):
        """The first and the last frame of the part whose ends fit together best: two
        steps, or most of an idle."""
        shape = self.points - self.points[:, :1]
        speed = np.gradient(shape, axis=0) * 4
        # The legs tell the left step from the right one.
        legs = [NUMBER[side + part] for side in ("Left", "Right") for part in ("Foot", "Shin")]
        shape, speed = shape.copy(), speed.copy()
        shape[:, legs] *= 4
        speed[:, legs] *= 4
        state = np.concatenate([shape, speed], -1)
        first = 45 if self.walks else blend
        shortest, longest = (24, 76) if self.walks else (self.frames * 5 // 8, self.frames)
        best = (math.inf, first, self.frames - 1)
        for start in range(first, self.frames - shortest):
            for end in range(start + shortest, min(start + longest, self.frames)):
                apart = float(np.linalg.norm(state[start] - state[end], axis=1).mean())
                # Of two walks that fit as well, the one with fewer steps.
                apart += 0.0004 * (end - start) if self.walks else 0
                best = min(best, (apart, start, end))
        return best[1:]

    def slip(self):
        """How fast the feet move while they are on the floor, in meters per second."""
        down = self.ankles[..., 2] < self.floor + 0.02
        moved = np.linalg.norm(np.diff(self.ankles[..., :2], axis=0), axis=2) * FPS
        held = moved[down[1:] & down[:-1]]
        return float(np.median(held)) if len(held) else math.inf


def rest_turns(body, motion):
    """For each bone of the body the recorded bone that it follows, and the turn that
    takes it from its own T-pose to the recorded one."""
    found = {bone: (name, Quaternion()) for bone, name in BODY_FROM.items()}
    for side, way in SIDES.items():
        # The recorded left is at +X too.
        own = "Left" if way > 0 else "Right"

        def follow(bone, start, end, name, to):
            turn = body.along(start + side, end + side).rotation_difference(
                motion.rest[own + to]
            )
            found[bone + side] = (own + name, turn)
            return turn

        found["clavicle" + side] = (own + "Shoulder", Quaternion())
        follow("upperarm", "shoulder", "elbow", "Arm", "ForeArm")
        follow("lowerarm", "elbow", "wrist", "ForeArm", "Hand")
        turn = follow("hand", "wrist", "middle_1", "Hand", "HandMiddleEnd")
        along, thumb = motion.rest[own + "HandMiddleEnd"], motion.rest[own + "HandThumbEnd"]
        thumb = (thumb - along * along.dot(thumb)).normalized()
        twist = (turn @ body.thumb_way(side)).rotation_difference(thumb)
        found["hand" + side] = (own + "Hand", twist @ turn)
        follow("thigh", "hip", "knee", "Leg", "Shin")
        follow("calf", "knee", "ankle", "Shin", "Foot")
        straight = turned("Z", -way * body.foot_turn(side))
        found["foot" + side] = (own + "Foot", straight)
        found["ball" + side] = (own + "ToeBase", straight)
    return found


def pose_like(body, follows, fingers, turns, hips):
    """The place of the pelvis, and the turn of every bone away from the T-pose."""
    turn = {
        bone: Quaternion(turns[NUMBER[name]]).normalized() @ rest
        for bone, (name, rest) in follows.items()
    }
    for side in SIDES:
        # The forearm twists with the hand, most of it near the wrist.
        lower, hand = turn["lowerarm" + side], turn["hand" + side]
        axis = lower @ body.along("elbow" + side, "wrist" + side)
        between = hand @ lower.inverted()
        angle = 2 * math.atan2(Vector(between[1:]).dot(axis), between.w)
        angle = (angle + math.pi) % (2 * math.pi) - math.pi
        for name, share in (("lowerarm", 0.2), ("lowerarm_twist", 0.75)):
            turn[name + side] = Quaternion(axis, share * angle) @ lower
        for name, bent in fingers[side].items():
            turn[name] = hand @ bent
    middle = (body.joints["hip_l"] + body.joints["hip_r"]) / 2 - body.joints["pelvis"]
    pelvis = Vector(hips) - turn["pelvis"] @ middle
    pelvis.y += middle.y
    return pelvis, turn


def poses_of(body, motion):
    """The poses of the loop in `motion`, and what to know about them."""
    blend = 8 if motion.walks else 20
    start, end = motion.loop(blend)
    count = end - start
    scale = body.leg / motion.leg()
    hips = motion.hips.copy()
    step = (hips[end] - hips[start]) / count if motion.walks else np.zeros(3)
    step[2] = 0
    # The game moves whoever walks.
    hips -= np.arange(motion.frames)[:, None] * step
    hips[:, :2] -= hips[start:end, :2].mean(0)
    hips = hips * scale + (0, 0, body.ankle - motion.floor * scale)

    follows = rest_turns(body, motion)
    fingers = {side: relaxed_fingers(body, side) for side in SIDES}
    # Many motions look up or down all the time. The head keeps its moves but looks ahead.
    ahead = Vector((0, -1, 0))
    look = [
        math.asin(max(-1, min(1, (motion.turn(frame, "Head") @ ahead).z)))
        for frame in range(start, end)
    ]
    level = float(np.median(look)) + math.radians(2)
    poses = []
    for now in range(count):
        turns, place = motion.turns[start + now], hips[start + now]
        late = now - (count - blend)
        if late >= 0:
            # The end becomes what comes before the start.
            part = float(smooth_step(0, blend + 1, late + 1))
            before = start - blend + late
            other = motion.turns[before]
            other = other * np.where((turns * other).sum(1, keepdims=True) < 0, -1, 1)
            turns = turns * (1 - part) + other * part
            place = place * (1 - part) + hips[before] * part
        middle, turn = pose_like(body, follows, fingers, turns, place)
        side = turn["spine_03"] @ Vector((1, 0, 0))
        side = Vector((side.x, side.y, 0)).normalized()
        turn["head"] = Quaternion(side, level) @ turn["head"]
        turn["neck_01"] = Quaternion(side, level / 3) @ turn["neck_01"]
        poses.append((middle, turn))
    up = Vector((0, 0, 1))
    lean = [math.degrees((turn["spine_03"] @ up).angle(up)) for _, turn in poses]
    return poses, {
        "seconds": count / FPS,
        "speed": float(np.linalg.norm(step)) * scale * FPS,
        "slip": motion.slip(),
        "lean": float(np.median(lean)),
    }


def save_action(skeleton, body, name, poses):
    """Bakes `poses` as the action `name`. Its last frame is the first again."""
    target = skeleton.data.bones
    action = bpy.data.actions.new(name)
    skeleton.animation_data_create()
    skeleton.animation_data.action = action
    for pose in skeleton.pose.bones:
        pose.rotation_mode = "QUATERNION"
    pelvis = body.joints["pelvis"]
    for now, (middle, turn) in enumerate([*poses, poses[0]]):
        matrices = {"root": target["root"].matrix_local}
        for bone_name, parent, *_ in bones():
            bone, above = target[true_name(bone_name)], target[true_name(parent)]
            head = matrices[parent] @ above.matrix_local.inverted() @ bone.head_local
            if bone_name == "pelvis":
                head = middle.copy()
                head.y += pelvis.y
            matrix = (turn[bone_name] @ bone.matrix_local.to_quaternion()).to_matrix().to_4x4()
            matrix.translation = head
            matrices[bone_name] = matrix
            relative = above.matrix_local.inverted() @ bone.matrix_local
            basis = relative.inverted() @ matrices[parent].inverted() @ matrix
            pose = skeleton.pose.bones[true_name(bone_name)]
            spin = basis.to_quaternion()
            spin.make_compatible(pose.rotation_quaternion)
            pose.rotation_quaternion = spin
            pose.keyframe_insert("rotation_quaternion", frame=now)
            if bone_name == "pelvis":
                pose.location = basis.translation
                pose.keyframe_insert("location", frame=now)
    return action


def play(skeleton, action, frame=0):
    skeleton.animation_data.action = action
    skeleton.animation_data.action_slot = action.slots[0]
    bpy.context.scene.frame_set(frame)


def soles(parts, skeleton, action):
    """Where the points under each foot are in every frame of `action`."""
    low = {}
    for part, obj in parts.items():
        points = positions(obj.data)
        for way in SIDES.values():
            chosen = (points[:, 2] < 0.03) & (points[:, 0] * way > 0)
            if chosen.any():
                low[part, way] = chosen
    seen = {way: [] for way in SIDES.values()}
    for frame in range(int(action.frame_range[1]) + 1):
        play(skeleton, action, frame)
        graph = bpy.context.evaluated_depsgraph_get()
        now = {way: [] for way in seen}
        for (part, way), chosen in low.items():
            shown = parts[part].evaluated_get(graph)
            now[way].append(positions(shown.to_mesh())[chosen])
            shown.to_mesh_clear()
        for way, points in now.items():
            seen[way].append(np.vstack(points))
    return [np.array(points) for points in seen.values()]


def feet(parts, skeleton, action):
    """How far a foot slides in `action` and how deep the feet sink, in meters."""
    seen = soles(parts, skeleton, action)
    slide = max(float(np.ptp(foot[:, :, :2].mean(1), axis=0).max()) for foot in seen)
    return slide, max(0.0, -min(float(foot[:, :, 2].min()) for foot in seen))


# ---- The pictures ----


def light_scene(scene):
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.cycles.samples = 12
    scene.cycles.use_denoising = True
    scene.render.use_persistent_data = True
    scene.view_settings.view_transform = "Standard"
    world = bpy.data.worlds.new("review")
    scene.world = world
    world.use_nodes = True
    background = world.node_tree.nodes["Background"]
    background.inputs[0].default_value = (0.8, 0.85, 0.9, 1)
    background.inputs[1].default_value = 0.8
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 2.6
    sun.rotation_euler = (0.7, 0.2, -0.6)
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(sun)
    scene.collection.objects.link(camera)
    scene.camera = camera


def picture(folder, middle, high, way, wide, tall):
    """What is `high` meters around `middle`, seen from `way`."""
    scene = bpy.context.scene
    camera, distance = scene.camera, 3 * high
    camera.data.sensor_fit = "VERTICAL"
    camera.data.angle = 2 * math.atan(high / 2 / distance)
    camera.location = middle + Vector(way).normalized() * distance
    camera.rotation_euler = (middle - camera.location).to_track_quat("-Z", "Y").to_euler()
    scene.render.resolution_x, scene.render.resolution_y = wide, tall
    scene.render.filepath = str(folder / "view.png")
    bpy.ops.render.render(write_still=True)
    image = bpy.data.images.load(scene.render.filepath)
    pixels = pixels_of(image).reshape(tall, wide, 4)
    bpy.data.images.remove(image)
    # The person is mirrored already, and Calyx mirrors them back.
    return pixels[:, ::-1]


def save_review(folder, skeleton, actions, height, head="head"):
    """The person standing, their face, and eight moments of the walk."""
    light_scene(bpy.context.scene)
    middle, high = Vector((0, 0, height / 2)), 1.12 * height
    play(skeleton, actions["idle"])
    bpy.context.view_layer.update()
    head = skeleton.pose.bones[head]
    face = (head.head + head.tail) / 2
    top = [
        picture(folder, middle, high, way, 480, 720)
        for way in ((-0.3, -1, 0.08), (0.3, 1, 0.08), (-1, 0, 0.05))
    ]
    top.append(picture(folder, face, 0.36, (-0.35, -1, 0.02), 480, 720))
    walk = actions["walk"]
    below = []
    for part in range(8):
        play(skeleton, walk, round(part * walk.frame_range[1] / 8))
        below.append(picture(folder, middle, high, (-1, -0.12, 0.05), 240, 360))
    sheet = np.vstack([np.hstack(below), np.hstack(top)])
    image = bpy.data.images.new("review", sheet.shape[1], sheet.shape[0])
    image.pixels.foreach_set(sheet.astype(np.float32).ravel())
    image.filepath_raw = str(folder / "review.png")
    image.file_format = "PNG"
    image.save()


# ---- All together ----


def save_person(folder, parts, skeleton, actions):
    # The bones are saved as they are now, so that the person stands in the editor too.
    play(skeleton, actions["idle"])
    activate(*parts.values(), skeleton)
    bpy.ops.export_scene.gltf(
        filepath=str(folder / "person.glb"),
        use_selection=True,
        export_format="GLB",
        export_image_format="AUTO",
        export_tangents=True,
        export_rest_position_armature=False,
        export_animations=True,
        export_animation_mode="ACTIONS",
    )


def make_person(job):
    """Writes `person.glb` and `review.png`, and returns what to know about them."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    folder, name = Path(job["folder"]), job["name"]
    parts, made_for = make_body(job)
    clothes = {garment["wear"]: garment for garment in job["clothes"]}
    for wear, garment in clothes.items():
        if garment["over"]:
            drape(parts[wear], parts[garment["over"]])
    for wear in clothes:
        hide(parts["skin"], parts[wear])
    for wear, garment in clothes.items():
        if garment["over"]:
            hide(parts[garment["over"]], parts[wear])
    joints = joints_of(parts, made_for, job["height"])
    bpy.data.objects.remove(made_for)
    joints = mirror(parts, joints)
    skeleton = make_skeleton(joints)
    about = []
    for part, obj in parts.items():
        obj.name = obj.data.name = f"{name}_{part}_mesh"
        color = job["hair_color"] if part in ("hair", "brows") else None
        if part in clothes:
            color = clothes[part]["color"]
        textures = make_material(obj, f"{name}_{part}", part, color, job["texture"])
        if part in SHEETS or part in clothes:
            add_inside(obj, whole=part in SHEETS)
        attach(obj, skeleton, joints)
        about.append(
            {"name": part, "triangles": triangle_count(obj.data), "textures": textures}
        )

    bpy.context.scene.render.fps = FPS
    body, actions, clips = Limbs(joints), {}, {}
    for clip in ("idle", "walk"):
        poses, clips[clip] = poses_of(body, Motion(job[clip], walks=clip == "walk"))
        actions[clip] = save_action(skeleton, body, clip, poses)
        slide, sink = feet(parts, skeleton, actions[clip])
        clips[clip] |= {"slide": slide, "sink": sink}
    points = np.vstack([positions(obj.data) for obj in parts.values()])
    width, depth, height = np.ptp(points, axis=0).tolist()
    save_review(folder, skeleton, actions, height)

    save_person(folder, parts, skeleton, actions)
    return {"size": [width, height, depth], "parts": about, **clips}


# ---- A finished character ----


def load_clip(path, name):
    """The armature and the mesh in the GLB at `path`, whose only clip becomes `name`."""
    there = set(bpy.data.objects)
    actions = set(bpy.data.actions)
    # Frames are counted from 0, as in `save_action`.
    bpy.ops.import_scene.gltf(filepath=path)
    new = [obj for obj in bpy.data.objects if obj not in there]
    skeleton = next(obj for obj in new if obj.type == "ARMATURE")
    shapes = {pose.custom_shape for pose in skeleton.pose.bones}
    meshes = [obj for obj in new if obj.type == "MESH" and obj not in shapes]
    clips = [action for action in bpy.data.actions if action not in actions]
    if len(clips) != 1:
        raise SystemExit(f"{path} has {len(clips)} clips instead of one")
    clips[0].name = name
    return skeleton, meshes, clips[0]


def check_place(path, skeleton, meshes):
    """Fails when the character in `path` is not where Calyx needs them: standing on the
    origin, with no object moved, turned or scaled."""
    for obj in [skeleton, *meshes]:
        if any((obj.matrix_world.col[n] - Matrix.Identity(4).col[n]).length > 1e-4 for n in range(4)):
            raise SystemExit(f"{path}: {obj.name} is moved, turned or scaled. Apply that first")
    low = min(float(positions(obj.data)[:, 2].min()) for obj in meshes)
    if abs(low) > 0.03:
        raise SystemExit(f"{path}: the feet are {low:.2f} m above the origin instead of on it")


def stay(skeleton, action, hips):
    """Takes the way that `action` goes out of it, since the game moves whoever walks.
    Returns that way in a second."""
    bone = skeleton.pose.bones[hips]
    last = round(action.frame_range[1])
    places, heads = [], []
    for frame in range(last + 1):
        play(skeleton, action, frame)
        places.append(bone.location.copy())
        heads.append(bone.head.copy())
    way = heads[-1] - heads[0]
    way.z = 0
    middle = sum(heads[:-1], Vector()) / last - way * (last - 1) / 2 / last
    middle.z = 0
    turn = bone.bone.matrix_local.to_quaternion().inverted()
    for frame, place in enumerate(places):
        bone.location = place - turn @ (middle + way * frame / last)
        bone.keyframe_insert("location", frame=frame)
    return way / last * FPS


def on_floor(feet):
    """How the points of the feet that are on the floor move, in meters per second."""
    moves = []
    for points in feet:
        down = points[..., 2] < 0.02
        moved = np.diff(points[..., :2], axis=0) * FPS
        moves.append(moved[down[1:] & down[:-1]])
    return np.vstack(moves)


def clip_report(parts, skeleton, action, name, bones):
    """Keeps a clip in its place and measures it. The person has to walk along -Y."""
    way = np.array(stay(skeleton, action, bones["hips"]))[:2]
    slide, sink = feet(parts, skeleton, action)
    moves = on_floor(soles(parts, skeleton, action))
    if not len(moves):
        raise SystemExit(f"the feet never touch the floor in {name}")
    if name == "walk" and np.linalg.norm(way) < 0.1:
        # The clip was made in its place already. The floor goes back under the feet.
        way = -np.median(moves, axis=0)
    speed = float(np.linalg.norm(way))
    if speed >= 0.1 and -way[1] < 0.9 * speed:
        raise SystemExit(f"they do not go straight ahead, along +Z, in {name}")
    chest = skeleton.pose.bones[bones["spine"][-1]]
    up, lean = Vector((0, 0, 1)), []
    for frame in range(round(action.frame_range[1])):
        play(skeleton, action, frame)
        rest = chest.bone.matrix_local.to_quaternion().inverted()
        lean.append(math.degrees((chest.matrix.to_quaternion() @ rest @ up).angle(up)))
    return {
        "seconds": action.frame_range[1] / FPS,
        "speed": speed,
        "slip": float(np.median(np.linalg.norm(moves + way, axis=1))),
        "slide": slide,
        "sink": sink,
        "lean": float(np.median(lean)),
    }


def split_parts(meshes, name):
    """An object for every material, named as those of a person."""
    activate(*meshes)
    if len(meshes) > 1:
        bpy.ops.object.join()
    whole = bpy.context.view_layer.objects.active
    if len(whole.data.materials) > 1:
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.mesh.separate(type="MATERIAL")
        bpy.ops.object.mode_set(mode="OBJECT")
    parts, about, seen = {}, [], set()
    for obj in list(bpy.context.selected_objects):
        material = obj.data.materials[obj.data.polygons[0].material_index]
        part = material.name.removeprefix(name).strip("_") or "body"
        textures = []
        for node in material.node_tree.nodes:
            # A texture that two materials share belongs to the first one.
            if node.type == "TEX_IMAGE" and node.image and node.image not in seen:
                seen.add(node.image)
                node.image.name = f"{name}_{part}_{len(textures)}"
                textures.append(node.image.name)
        material.name = f"{name}_{part}"
        obj.name = obj.data.name = f"{name}_{part}_mesh"
        parts[part] = obj
        about.append(
            {"name": part, "triangles": triangle_count(obj.data), "textures": textures}
        )
    return parts, about


def make_character(job):
    """Joins the clips of a finished character and writes what `make_person` writes."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.scene.render.fps = FPS
    folder, bones = Path(job["folder"]), job["bones"]
    skeleton, meshes, idle = load_clip(job["idle"], "idle")
    other, spare, walk = load_clip(job["walk"], "walk")
    check_place(job["idle"], skeleton, meshes)
    rest = {bone.name: bone.matrix_local for bone in skeleton.data.bones}
    same = {bone.name: bone.matrix_local for bone in other.data.bones}
    if rest.keys() != same.keys() or any(
        (rest[name].translation - same[name].translation).length > 0.001
        or rest[name].to_quaternion().rotation_difference(same[name].to_quaternion()).angle
        > 0.01
        for name in rest
    ):
        raise SystemExit("the two clips are not of the same character")
    for obj in [*spare, other]:
        bpy.data.objects.remove(obj)
    parts, about = split_parts(meshes, job["name"])

    actions = {"idle": idle, "walk": walk}
    clips = {
        name: clip_report(parts, skeleton, action, name, bones)
        for name, action in actions.items()
    }
    points = np.vstack([positions(obj.data) for obj in parts.values()])
    width, depth, height = np.ptp(points, axis=0).tolist()
    save_review(folder, skeleton, actions, height, bones["head"])
    save_person(folder, parts, skeleton, actions)
    return {"size": [width, height, depth], "parts": about, **clips}


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = make_person(job) if "clothes" in job else make_character(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished person", report, flush=True)


if __name__ == "__main__":
    main()
