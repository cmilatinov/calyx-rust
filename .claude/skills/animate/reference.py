"""Draws the sheets of a downloaded clip as `motion` draws those of a take.

blender --background --python-exit-code 1 --python reference.py -- <file> [clip=<name>] [cut=<first>-<last>] [<role>=<bone>...]

It writes <file>_side.png, _front.png, _left_hand.png and _right_hand.png beside the GLB or
FBX, with the clip and the cut in the name when they are given. In a folder called
`references` it also makes Git ignore everything. A role is one of ROLES with its side, such as `left_hand`.
"""

import re
import sys
from pathlib import Path
from types import SimpleNamespace

import bpy

sys.dont_write_bytecode = True
sys.path.insert(0, str(Path(__file__).resolve().parents[3] / "crates/calyx_gen/src"))
import clip
from clip import SIDES, Figure, Studio, save_sheets

# What files call the bones, as in `figure.rs`.
ROLES = {
    "upper_arm": ("arm", "upperarm"),
    "forearm": ("forearm", "lowerarm"),
    "hand": ("hand", "wrist"),
    "thigh": ("upleg", "thigh", "upperleg"),
    "foot": ("foot", "ankle"),
    "toe": ("toebase", "toe", "toes", "ball"),
}
NOISE = {"mixamorig", "bip", "def", "bone", "joint", "jnt"}


def read(name):
    """The side and the part that a bone's name speaks of."""
    words = re.findall(r"[A-Z]?[a-z]+|[A-Z]+", name.split(":")[-1])
    words = [word.lower() for word in words if word.lower() not in NOISE]
    side = next((s for w in words for s in SIDES if w in (s, s[0])), None)
    return side, "".join(word for word in words if word not in (side, (side or " ")[0]))


class Reference(Figure):
    """A character that keeps the clip it came with, which starts at frame 0."""

    def __init__(self, path, bones, name, cut):
        bpy.ops.wm.read_factory_settings(use_empty=True)
        scene = bpy.context.scene
        scene.render.fps = clip.FPS
        if path.suffix.lower() == ".fbx":
            bpy.ops.import_scene.fbx(filepath=str(path))
        else:
            bpy.ops.import_scene.gltf(filepath=str(path))
        rate = scene.render.fps / scene.render.fps_base
        scene.render.fps, scene.render.fps_base = clip.FPS, 1
        rigs = [obj for obj in scene.objects if obj.type == "ARMATURE"]
        self.rig = max(rigs, key=lambda rig: len(rig.data.bones), default=None)
        shapes = {p.custom_shape for rig in rigs for p in rig.pose.bones if p.custom_shape}
        self.objects = [obj for obj in scene.objects if obj not in shapes]
        self.meshes = [obj for obj in self.objects if obj.type == "MESH"]
        if not self.rig or not self.meshes:
            sys.exit("the file needs a character: download it with its skin")

        names = [bone.name for bone in self.rig.data.bones]
        self.bone = {}
        for bone in names:
            side, part = read(bone)
            for role, words in ROLES.items():
                if side and part in words:
                    self.bone.setdefault(f"{side}_{role}", bone)
        self.bone |= bones
        needed = {f"{side}_{role}" for side in SIDES for role in ROLES if role != "toe"}
        if missing := sorted(needed - self.bone.keys()):
            sys.exit(f"name the bones of {', '.join(missing)} out of {', '.join(names)}")

        self.play(name, cut, rate)
        self.rig.data.pose_position = "REST"
        bpy.context.view_layer.update()
        self.place_on_floor()
        self.rig.data.pose_position = "POSE"
        self.rest = {role: self.joint(bone) for role, bone in self.bone.items()}
        self.right = 1 if self.rest["right_thigh"].x > self.rest["left_thigh"].x else -1
        self.fingers = {side: self.fingers_of(side) for side in SIDES}

    def play(self, name, cut, rate):
        """Runs the clip, or the frames of `cut`, from frame 0 on at the speed of the sheets."""
        clips = {action.name: action for action in bpy.data.actions}
        if name is None and len(clips) == 1:
            name = next(iter(clips))
        if name not in clips:
            sys.exit(f"choose one with clip=<name>: {', '.join(sorted(clips)) or 'it has none'}")
        for obj in self.objects:
            if obj != self.rig:
                obj.animation_data_clear()
        data = self.rig.animation_data_create()
        for track in list(data.nla_tracks):
            data.nla_tracks.remove(track)
        data.action = None
        strip = data.nla_tracks.new().strips.new("clip", 0, clips[name])
        strip.scale = clip.FPS / rate
        if cut:
            begins, scale = strip.action_frame_start, strip.scale
            first, last = (begins + int(frame) / scale for frame in cut.split("-"))
            strip.action_frame_start, strip.action_frame_end = first, last
            strip.frame_end = strip.frame_start + (last - first) * scale
        self.frames = round(strip.frame_end) + 1

    def hips(self, frame):
        bpy.context.scene.frame_set(frame)
        thighs = [self.rig.pose.bones[self.bone[side + "_thigh"]].head for side in SIDES]
        return self.rig.matrix_world @ ((thighs[0] + thighs[1]) / 2)


def main():
    path, *settings = sys.argv[sys.argv.index("--") + 1 :]
    path = Path(path).resolve()
    bones = dict(setting.split("=", 1) for setting in settings)
    name, cut = bones.pop("clip", None), bones.pop("cut", None)
    figure = Reference(path, bones, name, cut)
    poses = [SimpleNamespace(hips=figure.hips(frame)) for frame in range(figure.frames)]
    if path.parent.name == "references":
        (path.parent / ".gitignore").write_text("*\n", encoding="utf-8")
    parts = [path.stem, *(re.sub(r"[^\w-]+", "_", part) for part in (name, cut) if part)]
    folder = path.with_name("_".join(parts) + "_sheets")
    folder.mkdir(exist_ok=True)
    save_sheets(Studio(figure, poses, 240), folder, figure.frames)
    (folder / "view.png").unlink()
    for sheet in folder.glob("*.png"):
        sheet.replace(path.with_name("_".join([*parts, sheet.name])))
    folder.rmdir()
    print(f"{figure.frames} frames, {figure.frames / clip.FPS:.2f} s", flush=True)


if __name__ == "__main__":
    main()
