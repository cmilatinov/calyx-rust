"""Makes modular walls, floors and ceilings: `calyx_gen` runs this in Blender.

Every piece belongs to one square cell of a grid. Its origin is the middle of
the cell on the floor, so a room is made by placing pieces at cell centers and
turning them by quarter turns. Coordinates here are Calyx's, with Y up. The
floor's top is at Y 0 and a wall stands on the cell's -Z side, with its inner
face on the cell's edge and its thickness outside the cell.

A piece is a list of boxes that are added or cut in order, each of one surface.
The planes of all its boxes cut space into blocks, and a face is made wherever a
filled block touches an empty one. So a piece is always closed, without
overlapping faces, and pieces cut by the same planes share their edges.

The leaf of a door is the one piece that belongs to no cell: its origin is its
hinge.

usage: blender --background --python pieces.py -- job.json
"""

import json
import shutil
import sys
from pathlib import Path

import bpy
import numpy as np

# The boards along the floor and the ceiling, inside and outside.
BOARD = 0.1
BOARD_DEPTH = 0.02
# Half the width of the lines between panels: at a joint each piece has half.
LINE = 0.012
LINE_DEPTH = 0.006
# The frame around an opening, which stands out as far as the boards.
FRAME = 0.08
# Half the width of the bars in a window.
BAR = 0.025
# The thickness of the floor and the ceiling.
SLAB = 0.1
# A door leaf hangs in the opening with a gap around it. Its front lies on the
# frame like a lid and covers the gap, but not the one above the floor.
LEAF_DEPTH = 0.065
LEAF_GAP = 0.01
LEAF_FLOOR_GAP = 0.004
LID = 0.03
LID_DEPTH = 0.02
# The raised border of a leaf's two panels.
LEAF_BORDER = 0.12
LEAF_RELIEF = 0.016
HANDLE_HEIGHT = 1.0
# How far each panel's texture starts after the one before it, in repeats. Many
# steps of the golden ratio never come back to the same place.
PANEL_STEP = 0.618034
# The pieces that are no walls.
LEVEL = ("floor", "ceiling")
LEAF = "door_leaf"


class Kit:
    """The measurements all pieces share."""

    def __init__(self, job):
        self.half = job["grid"] / 2
        self.height = job["height"]
        self.thickness = job["thickness"]
        self.door = job["door"]
        self.window = job["window"]
        self.sill = job["sill"]
        self.repeats = job["repeats_per_meter"]
        self.bottom = -SLAB
        self.top = self.height + SLAB


def wall(kit, corner=None):
    """A wall along the cell's -Z side as boxes: (surface or None to cut, X, Y,
    distance from the inner face towards the room). At a `corner` its +X or -X
    end meets another wall, and each layer runs on to that wall's same layer."""
    half, thick = kit.half, kit.thickness

    def ends(near, far):
        if corner == "inner":
            return -half + near, half
        if corner == "outer":
            return -half, half + far
        return -half, half

    def layer(surface, y, near, far):
        return surface, ends(near, far), y, (near, far)

    upper = kit.height - BOARD
    boxes = [
        layer("outside", (kit.bottom, kit.top), -thick, -thick / 2),
        # The edges of the floor and the ceiling are behind these two.
        layer("outside", (kit.bottom, 0), -thick / 2, 0),
        layer("outside", (kit.height, kit.top), -thick / 2, 0),
        layer("wall", (0, kit.height), -thick / 2, 0),
    ]
    for x in (-half, 0, half):
        meets = (corner == "inner" and x < 0) or (corner == "outer" and x > 0)
        if meets:
            continue
        line = (max(x - LINE, -half), min(x + LINE, half))
        # In the trim's color, since only the narrow sides of a line in the
        # wall's color would show, as dashes from afar.
        boxes += [
            ("trim", line, (BOARD, upper), (-thick, 0)),
            (None, line, (BOARD, upper), (-LINE_DEPTH, 0)),
            (None, line, (BOARD, upper), (-thick, -thick + LINE_DEPTH)),
        ]
    boxes += [
        layer("trim", (0, BOARD), 0, BOARD_DEPTH),
        layer("trim", (upper, kit.height), 0, BOARD_DEPTH),
        # The rim of a storey below goes into the space under this board.
        layer("trim", (kit.bottom + BOARD_DEPTH, BOARD), -thick - BOARD_DEPTH, -thick),
        layer("trim", (upper, kit.top), -thick - BOARD_DEPTH, -thick),
        # Over the joint with the ceiling, whose edge has other corners than the
        # wall. Without it the sun shines through single points of the joint.
        layer("trim", (kit.top, kit.top + BOARD_DEPTH), -thick - BOARD_DEPTH, BOARD_DEPTH),
    ]
    return boxes


def opening(kit, width, low, high):
    """A framed hole through a wall. One that starts at the floor gets a sill of
    the frame's surface instead of a frame below."""
    side = width / 2
    through = (-kit.thickness - BOARD_DEPTH, BOARD_DEPTH)
    if low > 0:
        below = [("trim", (-side - FRAME, side + FRAME), (low - FRAME, low), through)]
    else:
        slab = (-kit.thickness, 0)
        below = [("trim", (-side, side), (kit.bottom, 0), slab)]
    around = ("trim", (-side - FRAME, side + FRAME), (low, high + FRAME), through)
    return [*below, around, (None, (-side, side), (low, high), through)]


def bars(kit, width, low, high):
    """The bars of a window, in the middle of the wall."""
    middle = (-kit.thickness / 2 - BAR, -kit.thickness / 2 + BAR)
    side, center = width / 2, (low + high) / 2
    return [
        ("trim", (-BAR, BAR), (low, high), middle),
        ("trim", (-side, side), (center - BAR, center + BAR), middle),
    ]


def leaf(kit):
    """A closed door leaf as (surface, X, Y, Z). It turns around X 0 and Z 0,
    which is its front edge, and opens towards +Z. The edge at the hinge has to
    be the front one, or the lid would turn into the frame."""
    width, height = kit.door
    full = width + 2 * LID
    inside = (LID + LEAF_GAP, LID + width - LEAF_GAP)
    front, middle, back = 0, -LID_DEPTH, -LID_DEPTH - LEAF_DEPTH
    grip = min(HANDLE_HEIGHT, height / 2)
    boxes = [
        ("door", inside, (LEAF_FLOOR_GAP, height - LEAF_GAP), (back, middle)),
        ("door", (0, full), (LEAF_FLOOR_GAP, height + LID), (middle, front)),
    ]
    across = (LEAF_BORDER, full - LEAF_BORDER)
    for panel in [
        (LEAF_BORDER, grip - LEAF_BORDER / 2),
        (grip + LEAF_BORDER / 2, height + LID - LEAF_BORDER),
    ]:
        # A line in the trim's color goes around each panel, since the narrow
        # sides of the border hardly show.
        middle_of = [(low + LINE, high - LINE) for low, high in (across, panel)]
        for shown, hidden in ((front, middle), (back, middle)):
            floor = shown + (LEAF_RELIEF if hidden > shown else -LEAF_RELIEF)
            boxes += [
                ("trim", across, panel, tuple(sorted((floor, hidden)))),
                ("door", *middle_of, tuple(sorted((floor, hidden)))),
                (None, across, panel, tuple(sorted((shown, floor)))),
            ]
    x = full - LEAF_BORDER / 2 - LEAF_GAP

    def around(center, half):
        return center - half, center + half

    for face, way in ((front, 1), (back, -1)):
        for sides, tall, near, far in [
            (around(x, 0.022), 0.08, 0, 0.006),
            (around(x, 0.01), 0.01, 0, 0.055),
            ((x - 0.13, x + 0.01), 0.011, 0.037, 0.055),
        ]:
            depth = tuple(sorted((face + way * near, face + way * far)))
            boxes.append(("trim", sides, around(grip, tall), depth))
    for y in (0.25, height - 0.25):
        boxes.append(("trim", around(0, 0.012), around(y, 0.06), around(0, 0.012)))
    return boxes


def on_north(kit, boxes):
    """`boxes` of a wall on the cell's -Z side, as (surface, X, Y, Z)."""
    half = kit.half
    return [(s, x, y, (-half + d[0], -half + d[1])) for s, x, y, d in boxes]


def on_south(kit, boxes):
    """The same for a wall that is on the +Z side and looks out of the cell."""
    half = kit.half
    return [(s, x, y, (half + d[0], half + d[1])) for s, x, y, d in boxes]


def turned(boxes):
    """The mirror image that swaps X and Z: the other arm of a corner."""
    return [(s, z, y, x) for s, x, y, z in boxes]


def solids(kit, hole=None):
    """The boxes (X, Y, Z) a wall collides as, around a hole when it has one."""
    half, slab = kit.half, (-kit.half - kit.thickness, -kit.half)
    if hole is None:
        return [((-half, half), (kit.bottom, kit.top), slab)]
    (left, right), (low, high) = hole
    return [
        ((-half, left), (kit.bottom, kit.top), slab),
        ((right, half), (kit.bottom, kit.top), slab),
        ((left, right), (kit.bottom, low), slab),
        ((left, right), (high, kit.top), slab),
    ]


def pieces(kit):
    """Each piece's name, boxes, and boxes for collision (X, Y, Z). The boards
    and frames do not collide, so nothing gets caught on them."""
    half = kit.half
    cell = (-half, half)
    door_width, door_height = kit.door
    window_width, window_height = kit.window
    window = (kit.sill, kit.sill + window_height)
    cross = on_north(kit, bars(kit, window_width, *window))
    inner = on_north(kit, wall(kit, "inner"))
    outer = on_south(kit, wall(kit, "outer"))
    long = (-half - kit.thickness, half)
    full = (kit.bottom, kit.top)
    window_boxes = on_north(kit, wall(kit) + opening(kit, window_width, *window)) + cross
    window_solids = solids(kit, ((-window_width / 2, window_width / 2), window))
    window_solids += [bar[1:] for bar in cross]
    leaf_solid = (
        (LID + LEAF_GAP, LID + door_width - LEAF_GAP),
        (LEAF_FLOOR_GAP, door_height - LEAF_GAP),
        (-LID_DEPTH - LEAF_DEPTH, 0),
    )

    def ceiling_lines(surface, depth):
        y = (kit.height, kit.height + depth)
        sides = [(-half, -half + LINE), (half - LINE, half)]
        lines = [(surface, x, y, cell) for x in sides]
        return lines + turned(lines)

    return [
        # Alike but for the place of their textures, see `panel_shifts`.
        ("wall", on_north(kit, wall(kit)), solids(kit)),
        ("wall_2", on_north(kit, wall(kit)), solids(kit)),
        ("wall_3", on_north(kit, wall(kit)), solids(kit)),
        (
            "door",
            on_north(kit, wall(kit) + opening(kit, door_width, 0, door_height)),
            solids(kit, ((-door_width / 2, door_width / 2), (0, door_height))),
        ),
        ("window", window_boxes, window_solids),
        ("window_2", window_boxes, window_solids),
        (
            "inner_corner",
            inner + turned(inner),
            [
                (long, full, (-half - kit.thickness, -half)),
                ((-half - kit.thickness, -half), full, cell),
            ],
        ),
        (
            "outer_corner",
            outer + turned(outer),
            [
                (cell, full, (half - kit.thickness, half)),
                ((half - kit.thickness, half), full, (-half, half - kit.thickness)),
            ],
        ),
        (
            "floor",
            [
                ("outside", cell, (kit.bottom, kit.bottom / 2), cell),
                ("floor", cell, (kit.bottom / 2, 0), cell),
            ],
            [(cell, (kit.bottom, 0), cell)],
        ),
        (
            "ceiling",
            [
                ("ceiling", cell, (kit.height, kit.height + SLAB / 2), cell),
                ("outside", cell, (kit.height + SLAB / 2, kit.top), cell),
                *ceiling_lines("trim", SLAB / 2),
                *ceiling_lines(None, LINE_DEPTH),
            ],
            [(cell, (kit.height, kit.top), cell)],
        ),
        (LEAF, leaf(kit), [leaf_solid]),
    ]


def panel_shifts(made):
    """How far the texture of each wall panel starts to the side, in repeats, by
    the piece, the axis the panel faces and its half of the piece. The lines
    between the panels hide where one texture ends. Seams that run along the
    wall go on, since the height stays."""
    shifts = {}
    for name, *_ in made:
        if name in LEVEL or name == LEAF:
            continue
        for axis in (0, 2) if "corner" in name else (2,):
            for right in (False, True):
                shifts[name, axis, right] = len(shifts) * PANEL_STEP % 1
    return shifts


def faces(boxes, cuts):
    """The faces of the solid the `boxes` leave: surface, axis, direction and
    the four corners. `cuts` are the planes on each axis."""
    # Rounded, since sums of the same measurements can differ in the last digit.
    cuts = [np.unique(np.round(list(axis), 6)) for axis in cuts]
    names = sorted({surface for surface, *_ in boxes if surface})
    # One empty block on each side saves looking past the ends.
    blocks = np.zeros([len(axis) + 1 for axis in cuts], int)
    for surface, *box in boxes:
        inside = tuple(
            slice(*(np.abs(axis - end).argmin() + 1 for end in ends))
            for axis, ends in zip(cuts, box)
        )
        blocks[inside] = names.index(surface) + 1 if surface else 0
    for axis in range(3):
        u, v = (axis + 1) % 3, (axis + 2) % 3
        for way in (-1, 1):
            shown = (blocks > 0) & (np.roll(blocks, -way, axis) == 0)
            for block in np.argwhere(shown):
                corners = []
                for du, dv in [(0, 0), (1, 0), (1, 1), (0, 1)][::way]:
                    corner = block - 1
                    corner[axis] += way > 0
                    corner[u] += du
                    corner[v] += dv
                    corners.append(tuple(float(cuts[i][corner[i]]) for i in range(3)))
                yield names[blocks[tuple(block)] - 1], axis, way, corners


def texture_place(kit, axis, way, corner):
    """Where `corner` of a face lies in the texture, whose repeats start at the
    cell's edges. A cell holds whole repeats, so they run on in the next one.
    U grows to the right for who looks at the face in Calyx, whose space is
    left-handed: facing -Z, the right is -X."""
    x, y, z = corner
    half = kit.half
    if axis == 0:
        u, v = half + way * z, y
    elif axis == 1:
        u, v = half - x, half - way * z
    else:
        u, v = half - way * x, y
    return u * kit.repeats, v * kit.repeats


def make_mesh(kit, name, material, quads):
    """One object of the `quads` (axis, direction, corners, how far the texture
    is moved to the side) of one surface."""
    index = {}
    for _, _, corners, _ in quads:
        for corner in corners:
            index.setdefault(corner, len(index))
    mesh = bpy.data.meshes.new(name)
    # Blender has Z up, and its exporter turns that back.
    points = [(x, -z, y) for x, y, z in index]
    mesh.from_pydata(points, [], [[index[c] for c in corners] for _, _, corners, _ in quads])
    places = []
    for axis, way, corners, shift in quads:
        for corner in corners:
            u, v = texture_place(kit, axis, way, corner)
            places.append((u + shift, v))
    layer = mesh.uv_layers.new(name="UVMap")
    layer.uv.foreach_set("vector", np.array(places, np.float32).ravel())
    mesh.materials.append(material)
    bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, mesh))
    return len(quads) * 2


def make_material(surface, folder, images, work):
    """A material of the texture set in `folder`. `images` holds the ones loaded
    so far, so that surfaces with one texture share it."""

    def image(file, is_color):
        path = Path(folder, f"{file}.png")
        if path not in images:
            # The exporter names an image after its file, and every set has the
            # same file names.
            copy = shutil.copy(path, Path(work, f"{surface}_{file}.png"))
            loaded = bpy.data.images.load(str(copy))
            loaded.colorspace_settings.name = "sRGB" if is_color else "Non-Color"
            images[path] = loaded
        # Its sampler repeats, as every new node's does.
        node = nodes.new("ShaderNodeTexImage")
        node.image = images[path]
        return node.outputs["Color"]

    material = bpy.data.materials.new(surface)
    material.use_nodes = True
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = nodes["Principled BSDF"]
    links.new(image("color", True), shader.inputs["Base Color"])
    normal = nodes.new("ShaderNodeNormalMap")
    links.new(image("normal", False), normal.inputs["Color"])
    links.new(normal.outputs["Normal"], shader.inputs["Normal"])
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(image("orm", False), split.inputs["Color"])
    links.new(split.outputs["Green"], shader.inputs["Roughness"])
    links.new(split.outputs["Blue"], shader.inputs["Metallic"])
    # The exporter reads the occlusion from a group with this name.
    group_name = "glTF Material Output"
    group = bpy.data.node_groups.get(group_name)
    if group is None:
        group = bpy.data.node_groups.new(group_name, "ShaderNodeTree")
        group.interface.new_socket("Occlusion", socket_type="NodeSocketFloat")
    settings = nodes.new("ShaderNodeGroup")
    settings.node_tree = group
    links.new(split.outputs["Red"], settings.inputs["Occlusion"])
    return material


def make_pieces(job):
    """Writes `pieces.glb` and returns what `import` needs to know of it."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    kit = Kit(job)
    images = {}
    materials = {
        surface: make_material(surface, folder, images, job["folder"])
        for surface, folder in job["textures"].items()
    }
    made = pieces(kit)
    # Walls meet each other with any of their neighbours, so all are cut at the
    # same heights and depths.
    walls = {name: boxes for name, boxes, _ in made if name not in (*LEVEL, LEAF)}
    heights = {end for boxes in walls.values() for _, _, y, _ in boxes for end in y}
    straight = [boxes for name, boxes in walls.items() if "corner" not in name]
    depths = {end + kit.half for boxes in straight for *_, z in boxes for end in z}
    shifts = panel_shifts(made)
    report = []
    for name, boxes, collision in made:
        cuts = [{end for box in boxes for end in box[axis]} for axis in (1, 2, 3)]
        if name == "floor":
            # The corners of a door's threshold, whose joint no board covers. The
            # door can be on any side.
            side = kit.door[0] / 2
            for axis in (0, 2):
                cuts[axis] |= {-side, -LINE, LINE, side}
        if name in walls:
            cuts[1] |= heights
            face = kit.half if name == "outer_corner" else -kit.half
            for axis in (0, 2) if "corner" in name else (2,):
                cuts[axis] |= {face + depth for depth in depths}
        by_surface = {}
        for surface, axis, way, corners in faces(boxes, cuts):
            shift = 0
            # Only between the boards, where lines hide the joints. The outside
            # also shows below and above them.
            low, high = min(c[1] for c in corners), max(c[1] for c in corners)
            between = low >= BOARD and high <= kit.height - BOARD + 1e-6
            if surface in ("wall", "outside") and between:
                right = sum(corner[2 - axis] for corner in corners) > 0
                shift = shifts.get((name, axis, right), 0)
            by_surface.setdefault(surface, []).append((axis, way, corners, shift))
        triangles = sum(
            make_mesh(kit, f"{name}_{surface}", materials[surface], quads)
            for surface, quads in by_surface.items()
        )
        report.append(
            {
                "name": name,
                "surfaces": list(by_surface),
                "colliders": collision,
                "triangles": triangles,
            }
        )
    bpy.ops.export_scene.gltf(
        filepath=str(Path(job["folder"], "pieces.glb")),
        export_format="GLB",
        export_image_format="AUTO",
    )
    return {"pieces": report, "textures": [Path(image.filepath).stem for image in images.values()]}


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = make_pieces(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished pieces", flush=True)


main()
