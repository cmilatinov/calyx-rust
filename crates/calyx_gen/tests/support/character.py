"""Joins the clips of a small walker of boxes, and checks what `person.py` says about them.

usage: blender --background --python-exit-code 1 --python character.py -- the/folder/of/person.py
a/folder/for/files
"""

import math
import sys
from pathlib import Path

sys.dont_write_bytecode = True
source, folder = sys.argv[sys.argv.index("--") + 1 :]
sys.path.insert(0, source)

import bpy

import person

# The pictures take most of the time and are not looked at here.
person.save_review = lambda *_: None
BONES = {"hips": "hips", "spine": ["spine"], "head": "head"}
STEP, FRAMES = 0.6, 30


def box(name, middle, half, material):
    bpy.ops.mesh.primitive_cube_add(size=1, location=middle)
    obj = bpy.context.object
    obj.name, obj.scale = name, [2 * side for side in half]
    bpy.ops.object.transform_apply(location=True, scale=True)
    obj.data.materials.append(material)
    obj.vertex_groups.new(name=name).add(range(8), 1, "REPLACE")
    return obj


def clip(path, move, up=0.0, turned=0.0):
    """Writes a walker whose hips and feet are where `move` says in each frame."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    bpy.context.scene.render.fps = person.FPS
    image = bpy.data.images.new("atlas", 8, 8)
    image.pack()
    materials = []
    for name in ("skin", "eyes"):
        material = bpy.data.materials.new(name)
        material.use_nodes = True
        node = material.node_tree.nodes.new("ShaderNodeTexImage")
        node.image = image
        shader = next(n for n in material.node_tree.nodes if n.type == "BSDF_PRINCIPLED")
        material.node_tree.links.new(node.outputs[0], shader.inputs["Base Color"])
        materials.append(material)
    skin, eyes = materials
    boxes = [
        box("hips", (0, 0, 1 + up), (0.2, 0.1, 0.2), skin),
        box("head", (0, 0, 1.6 + up), (0.1, 0.1, 0.1), eyes),
        box("left_foot", (0.15, 0, 0.05 + up), (0.05, 0.1, 0.05), skin),
        box("right_foot", (-0.15, 0, 0.05 + up), (0.05, 0.1, 0.05), skin),
    ]
    rig = bpy.data.objects.new("rig", bpy.data.armatures.new("rig"))
    bpy.context.scene.collection.objects.link(rig)
    person.activate(rig)
    bpy.ops.object.mode_set(mode="EDIT")
    for name, above, spot in (
        ("hips", None, (0, 0, 1)),
        ("spine", "hips", (0, 0, 1.2)),
        ("head", "spine", (0, 0, 1.5)),
        ("left_foot", "hips", (0.15, 0, 0.1)),
        ("right_foot", "hips", (-0.15, 0, 0.1)),
    ):
        bone = rig.data.edit_bones.new(name)
        bone.head = (spot[0], spot[1], spot[2] + up)
        bone.tail = bone.head + person.Vector((0, 0, 0.1))
        bone.parent = rig.data.edit_bones[above] if above else None
    bpy.ops.object.mode_set(mode="OBJECT")
    for obj in boxes:
        obj.parent = rig
        obj.modifiers.new("rig", "ARMATURE").object = rig
    for frame in range(FRAMES + 1):
        bpy.context.scene.frame_set(frame)
        # The feet hang on the hips, so they take their way back.
        spots = {n: person.Vector(spot) for n, spot in move(frame / FRAMES).items()}
        for name in ("left_foot", "right_foot"):
            spots[name] -= spots["hips"]
        for name, spot in spots.items():
            pose = rig.pose.bones[name]
            spot.rotate(person.Quaternion((0, 0, 1), turned))
            pose.location = pose.bone.matrix_local.to_quaternion().inverted() @ spot
            pose.keyframe_insert("location", frame=frame)
    person.activate(*boxes, rig)
    bpy.ops.export_scene.gltf(filepath=path, use_selection=True, export_animations=True)


def walk(goes):
    """One foot stands while the other one swings, for half of the time each."""

    def move(part):
        spots = {"hips": (0, -STEP * part * goes, 0)}
        for name, late in (("left_foot", 0.0), ("right_foot", 0.5)):
            now = (part + late) % 1
            swings = max(0.0, now - 0.5) * 2
            # Where the foot is before the hips.
            ahead = STEP * (now - 0.25) if now < 0.5 else STEP * (0.25 - swings / 2)
            lift = 0.1 * math.sin(math.pi * swings)
            spots[name] = (0, ahead - STEP * part * goes, lift)
        return spots

    return move


def still(part):
    return {"hips": (0, 0, 0), "left_foot": (0, 0, 0), "right_foot": (0, 0, 0)}


def on_one_leg(part):
    return still(part) | {"right_foot": (0, 0, 0.3)}


def join(**files):
    job = {"folder": folder, "name": "box", "bones": BONES}
    return person.make_character(job | {k: str(Path(folder, f"{v}.glb")) for k, v in files.items()})


def refuses(why, **files):
    try:
        join(**files)
    except SystemExit as err:
        assert why in str(err), err
    else:
        raise AssertionError(f"{files} was not refused")


for name, move, more in (
    ("idle", still, {}),
    ("one_leg", on_one_leg, {}),
    ("goes", walk(1), {}),
    ("in_place", walk(0), {}),
    ("aside", walk(1), {"turned": 1.5}),
    ("high", still, {"up": 0.9}),
):
    clip(str(Path(folder, f"{name}.glb")), move, **more)

for name in ("goes", "in_place"):
    report = join(idle="idle", walk=name)
    walks = report["walk"]
    assert abs(walks["speed"] - STEP) < 0.02, (name, walks)
    assert walks["slip"] < 0.05 and walks["sink"] < 0.01, (name, walks)
    assert report["idle"]["slip"] < 0.01 and report["idle"]["slide"] < 0.01, report
    # Both parts have the one texture, which has one name.
    textures = [part["textures"] for part in report["parts"]]
    assert sorted(map(len, textures)) == [0, 1], textures
    assert bpy.data.images.get(sum(textures, [])[0]), textures

assert join(idle="one_leg", walk="goes")["idle"]["slip"] < 0.01
refuses("straight ahead", idle="idle", walk="aside")
refuses("above the origin", idle="high", walk="goes")
print("the clips join")
