"""Makes modular walls, floors and ceilings: `calyx_gen` runs this in Blender.

Every piece belongs to one square cell of a grid. Its origin is the middle of
the cell on the floor, so a room is made by placing pieces at cell centers and
turning them by quarter turns. Coordinates here are Calyx's, with Y up. The
floor's top is at Y 0 and a wall stands on the cell's -Z side, with its inner
face on the cell's edge and its thickness outside the cell.

A piece is a shell and the parts on it. The shell is a list of boxes that are
added or cut in order, each of one surface. The planes of all its boxes cut space
into blocks, and a face is made wherever a filled block touches an empty one. So
a shell is always closed, without overlapping faces, and pieces cut by the same
planes share their edges. It keeps the light out.

The parts are what shows: panels, posts, boards, casings. Each is a closed box of
its own with rounded edges, and stands on the shell or goes into it.

The leaf of a door is the one piece that belongs to no cell: its origin is its
hinge.

usage: blender --background --python pieces.py -- job.json
"""

import json
import shutil
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np

# The boards along the floor and the ceiling, inside and outside.
BOARD = 0.1
BOARD_DEPTH = 0.02
# Around an opening, which stands out as far as the boards.
FRAME = 0.08
# Half the width of the lines around the panels of a door leaf.
LINE = 0.012
# How deep the panels sit in the wall, whose face they become.
RECESS = 0.02
# The gap between two parts.
GAP = 0.008
# The radius of the edges.
ROUND = 0.008
# How high and deep the parts are that stand on the wall inside.
SKIRTING = (0.14, 0.035)
CORNICE = (0.12, 0.045)
RAIL = (0.07, 0.045)
POST = (0.05, 0.025)
CASING = (0.09, 0.04)
CORNER = 0.07
# A window below this has no room for a rail under it.
LOWEST_RAIL = 0.6
# The same outside, where narrow boards cover the wall.
BASE_DEPTH = 0.035
FASCIA_DEPTH = 0.07
CLADDING = 0.25
# The frame that holds a window's glass, half as deep as it is wide.
SASH = 0.045
SILL = (0.04, 0.09)
GLASS = 0.004
BEAM = (0.07, 0.09)
TILE = 0.015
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
LEAF_RELIEF = 0.014
HANDLE_HEIGHT = 1.0
# How far each panel's texture starts after the one before it, to the side and up,
# in repeats. Many such steps never come back near the same place.
PANEL_STEP = (0.754878, 0.569840)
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
    solid = [
        layer("outside", (kit.bottom, kit.top), -thick, -thick / 2),
        # The edges of the floor and the ceiling are behind these two.
        layer("outside", (kit.bottom, 0), -thick / 2, 0),
        layer("outside", (kit.height, kit.top), -thick / 2, 0),
        # It shows only between the panels.
        layer("wall", (0, kit.height), -thick / 2, 0),
    ]
    hollow = [
        layer(None, (BOARD, upper), -RECESS, 0),
        layer(None, (BOARD, upper), -thick, -thick + RECESS),
    ]
    boards = [
        layer("trim", (0, BOARD), 0, BOARD_DEPTH),
        layer("trim", (upper, kit.height), 0, BOARD_DEPTH),
        # The rim of a storey below goes into the space under this board.
        layer("trim", (kit.bottom + BOARD_DEPTH, BOARD), -thick - BOARD_DEPTH, -thick),
        layer("trim", (upper, kit.top), -thick - BOARD_DEPTH, -thick),
        # Over the joint with the ceiling, whose edge has other corners than the
        # wall. Without it the sun shines through single points of the joint.
        layer("trim", (kit.top, kit.top + BOARD_DEPTH), -thick - BOARD_DEPTH, BOARD_DEPTH),
    ]
    return [solid, hollow, boards]


def joined(*walls):
    """The boxes of one or two walls. The second would fill what the first
    hollows out where they meet, so each step is done for both."""
    return [box for step in zip(*walls) for boxes in step for box in boxes]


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


def part(surface, x, y, z, along=None, radius=ROUND):
    """A box with rounded edges. A strip `along` an axis keeps its ends flat, so
    that it goes on in the next piece."""
    return surface, (x, y, z), along, radius


def without(rectangles, hole):
    """What is left of each (X, Y) of `rectangles` beside, below and above the
    `hole`, but no slivers."""
    if hole is None:
        return rectangles
    (left, right), (low, high) = hole
    rest = []
    for (x0, x1), (y0, y1) in rectangles:
        if x1 <= left or x0 >= right or y1 <= low or y0 >= high:
            rest.append(((x0, x1), (y0, y1)))
            continue
        inner = (max(x0, left), min(x1, right))
        rest += [
            ((x0, left), (y0, y1)),
            ((right, x1), (y0, y1)),
            (inner, (y0, low)),
            (inner, (high, y1)),
        ]
    return [(x, y) for x, y in rest if x[1] - x[0] > 0.03 and y[1] - y[0] > 0.03]


def grown(hole, by):
    (left, right), (low, high) = hole
    return (left - by, right + by), (low - by, high + by)


def inner_parts(kit, ends, posts, hole=None, door=False):
    """What stands on a wall inside, from one of `ends` to the other on X, as
    parts whose Z is the distance from the wall's face towards the room. `hole`
    is an opening's (X, Y)."""
    start, end = ends
    bottom, top = SKIRTING[0], kit.height - CORNICE[0]
    around = grown(hole, CASING[0]) if hole else None
    if door:
        around = (around[0], (0, around[1][1]))
    parts = []

    def strip(y, depth):
        """A board along the wall, on both sides of what is in its way."""
        for x, _ in without([(ends, y)], around):
            parts.append(part("trim", x, y, (-RECESS, depth), along=0))

    strip((0, bottom), SKIRTING[1])
    strip((top, kit.height), CORNICE[1])
    rail = kit.sill - CASING[0]
    rows = [(bottom + GAP, top - GAP)]
    if rail - RAIL[0] > LOWEST_RAIL:
        strip((rail - RAIL[0], rail), RAIL[1])
        rows = [(bottom + GAP, rail - RAIL[0] - GAP), (rail + GAP, top - GAP)]
    for x in posts:
        for y in rows:
            parts.append(part("trim", x, (y[0] - GAP, y[1] + GAP), (-RECESS, POST[1])))
    left = max([start, *(x[1] for x in posts if x[0] < 0)]) + GAP
    right = min([end, *(x[0] for x in posts if x[0] > 0)]) - GAP
    columns = [(left, -GAP), (GAP, right)]
    panels = [(x, y) for x in columns for y in rows]
    for x, y in without(panels, around and grown(around, GAP)):
        parts.append(part("wall", x, y, (-RECESS, 0)))
    return parts


def outer_parts(kit, ends, hole=None, door=False):
    """The same outside. Z is the distance from the wall's outer face, away from
    the room."""
    start, end = ends
    low, high = BOARD, kit.height - BOARD
    base = (kit.bottom + BOARD_DEPTH, low)
    around = grown(hole, CASING[0]) if hole else None
    if door:
        around = (around[0], (kit.bottom, around[1][1]))
    parts = [
        part("trim", x, y, (0, BASE_DEPTH), along=0) for x, y in without([(ends, base)], around)
    ]
    parts.append(part("trim", ends, (high, kit.top + BOARD_DEPTH), (0, FASCIA_DEPTH), along=0))
    count = max(1, round(2 * kit.half / CLADDING))
    width = 2 * kit.half / count
    boards = []
    # A corner's wall is longer or shorter by its thickness.
    for index in range(-count, 2 * count):
        x0 = -kit.half + index * width
        x = (max(x0, start) + GAP / 2, min(x0 + width, end) - GAP / 2)
        if x[1] - x[0] > 0.03:
            boards.append((x, (low, high)))
    for x, y in without(boards, around and grown(around, GAP)):
        parts.append(part("outside", x, y, (-RECESS, 0.006)))
    return parts


def casing(hole, reveal, door):
    """The boards around an opening. They start `reveal` beside its edge."""
    (left, right), (low, high) = hole
    width, depth = CASING
    left, right, high = left - reveal, right + reveal, high + reveal
    foot = low if door else low - width
    z = (0, depth)
    parts = [
        part("trim", (left - width, left), (foot, high), z),
        part("trim", (right, right + width), (foot, high), z),
        part(
            "trim",
            (left - width - 0.015, right + width + 0.015),
            (high, high + width),
            (0, depth + 0.01),
        ),
    ]
    if not door:
        parts.append(part("trim", (left, right), (foot, low - reveal), z))
        sill = (low - SILL[0], low - 0.002)
        parts.append(part("trim", (left - width - 0.03, right + width + 0.03), sill, (0, SILL[1])))
    return parts


def sash(kit, hole):
    """What fills a window, with Z from the middle of the wall: a frame, bars
    and the glass."""
    (left, right), (low, high) = hole
    center = (low + high) / 2
    deep, thin = (-SASH / 2, SASH / 2), (-SASH / 3, SASH / 3)
    bar = SASH / 3
    return [
        part("trim", (left, left + SASH), (low, high), deep),
        part("trim", (right - SASH, right), (low, high), deep),
        part("trim", (left + SASH, right - SASH), (low, low + SASH), deep),
        part("trim", (left + SASH, right - SASH), (high - SASH, high), deep),
        part("trim", (-bar, bar), (low + SASH, high - SASH), thin),
        part("trim", (left + SASH, right - SASH), (center - bar, center + bar), thin, radius=0.005),
        part(
            "glass",
            (left + 0.02, right - 0.02),
            (low + 0.02, high - 0.02),
            (-GLASS, GLASS),
            radius=0,
        ),
    ]


def moved(parts, face, way=1):
    """`parts` of a wall whose Z starts at `face` and grows in direction `way`."""
    return [
        (surface, (x, y, tuple(sorted((face + way * z[0], face + way * z[1])))), along, radius)
        for surface, (x, y, z), along, radius in parts
    ]


def turned_parts(parts):
    """The other arm of a corner, see `turned`."""
    swap = {0: 2, 2: 0, 1: 1, None: None}
    return [
        (surface, (z, y, x), swap[along], radius) for surface, (x, y, z), along, radius in parts
    ]


def straight_parts(kit, hole=None, door=False):
    """All parts of a wall on the cell's -Z side."""
    half = kit.half
    ends = (-half, half)
    # Two posts stand side by side where two pieces meet.
    posts = [(-half + GAP / 2, -half + POST[0]), (half - POST[0], half - GAP / 2)]
    inside = inner_parts(kit, ends, posts, hole, door)
    outside = outer_parts(kit, ends, hole, door)
    if hole:
        # The front of a door leaf lies beside the opening.
        inside += casing(hole, LID + 0.006 if door else 0.004, door)
        outside += casing(hole, 0.004, door)
    parts = moved(inside, -half) + moved(outside, -half - kit.thickness, -1)
    if hole and not door:
        parts += moved(sash(kit, hole), -half - kit.thickness / 2)
    return parts


def corner_post(kit, face, way, y, size, depth, surface="trim"):
    """A post around the edge of a corner. It runs from `size` behind the walls'
    faces to `depth` before them. `way` is where the room or the air is."""
    side = tuple(sorted((face - way * size, face + way * depth)))
    return part(surface, side, y, side)


def corner_parts(kit, outer):
    """All parts of a corner. The strips of both walls end inside its posts."""
    half, thick = kit.half, kit.thickness
    far = CORNICE[1] + 0.01
    full = (kit.bottom + BOARD_DEPTH, kit.top + BOARD_DEPTH)
    if outer:
        # The room is around the edge at +half, and outside is within the corner.
        post = [(-half + GAP / 2, -half + POST[0])]
        inside = inner_parts(kit, (-half, half - 0.02), post)
        outside = outer_parts(kit, (-half, half - thick - 0.02))
        arm = moved(inside, half) + moved(outside, half - thick, -1)
        posts = [
            corner_post(kit, half, 1, (0, kit.height), CORNER, far),
            corner_post(kit, half - thick, -1, full, RECESS, FASCIA_DEPTH + 0.01),
        ]
    else:
        post = [(half - POST[0], half - GAP / 2)]
        inside = inner_parts(kit, (-half + 0.02, half), post)
        outside = outer_parts(kit, (-half - thick + 0.02, half))
        arm = moved(inside, -half) + moved(outside, -half - thick, -1)
        posts = [
            corner_post(kit, -half, 1, (0, kit.height), RECESS, far),
            corner_post(kit, -half - thick, -1, full, CORNER, FASCIA_DEPTH + 0.01),
        ]
    return arm + turned_parts(arm) + posts


def ceiling_parts(kit):
    """Beams along Z at the edges of the cell, and four tiles between them."""
    half, (width, depth) = kit.half, BEAM
    cell = (-half, half)
    parts = []
    for side in (-1, 1):
        edge = tuple(sorted((side * (half - GAP / 2), side * (half - width))))
        parts.append(part("trim", edge, (kit.height - depth, kit.height), cell, along=2))
    beside, end = half - width - GAP, half - GAP / 2
    for x in ((-beside, -GAP / 2), (GAP / 2, beside)):
        for z in ((-end, -GAP / 2), (GAP / 2, end)):
            parts.append(part("ceiling", x, (kit.height - TILE, kit.height + 0.01), z))
    return parts


def leaf(kit):
    """A closed door leaf: its solid boxes as (surface, X, Y, Z), and its parts. It
    turns around X 0 and Z 0, which is its front edge, and opens towards +Z. The
    edge at the hinge has to be the front one, or the lid would turn into the
    frame."""
    width, height = kit.door
    full = width + 2 * LID
    inside = (LID + LEAF_GAP, LID + width - LEAF_GAP)
    floor = LEAF_FLOOR_GAP
    front, middle, back = 0, -LID_DEPTH, -LID_DEPTH - LEAF_DEPTH
    grip = min(HANDLE_HEIGHT, height / 2)
    boxes = [
        ("door", inside, (floor, height - LEAF_GAP), (back + LEAF_RELIEF, middle)),
        ("door", (0, full), (floor, height + LID), (middle, front - LEAF_RELIEF)),
    ]
    parts = []
    for (left, right), top, z in [
        ((0, full), height + LID, (front - LEAF_RELIEF, front)),
        (inside, height - LEAF_GAP, (back, back + LEAF_RELIEF)),
    ]:
        across = (left + LEAF_BORDER, right - LEAF_BORDER)
        rows = [
            (floor + LEAF_BORDER, grip - LEAF_BORDER / 2),
            (grip + LEAF_BORDER / 2, top - LEAF_BORDER),
        ]
        frame = [
            ((left, across[0]), (floor, top)),
            ((across[1], right), (floor, top)),
            (across, (floor, rows[0][0])),
            (across, (rows[0][1], rows[1][0])),
            (across, (rows[1][1], top)),
        ]
        parts += [part("door", x, y, z, radius=0.004) for x, y in frame]
        for y in rows:
            x, y = ((low + LINE, high - LINE) for low, high in (across, y))
            parts.append(part("door", x, y, z, radius=0.01))
    x = full - LEAF_BORDER / 2 - LEAF_GAP

    def around(center, half):
        return center - half, center + half

    for face, way in ((front, 1), (back, -1)):
        for sides, tall, near, far, radius in [
            (around(x, 0.022), 0.08, 0, 0.006, 0.003),
            (around(x, 0.01), 0.01, 0, 0.055, 0.004),
            ((x - 0.13, x + 0.011), 0.011, 0.035, 0.056, 0.008),
        ]:
            depth = tuple(sorted((face + way * near, face + way * far)))
            parts.append(part("metal", sides, around(grip, tall), depth, radius=radius))
    for y in (0.25, height - 0.25):
        side = around(0, 0.012)
        parts.append(part("metal", side, around(y, 0.06), side, radius=0.006))
    return boxes, parts


def on_north(kit, boxes):
    """`boxes` of a wall on the cell's -Z side, as (surface, X, Y, Z)."""
    half = kit.half
    if isinstance(boxes[0], list):
        return [on_north(kit, step) for step in boxes]
    return [(s, x, y, (-half + d[0], -half + d[1])) for s, x, y, d in boxes]


def on_south(kit, boxes):
    """The same for a wall that is on the +Z side and looks out of the cell."""
    half = kit.half
    if isinstance(boxes[0], list):
        return [on_south(kit, step) for step in boxes]
    return [(s, x, y, (half + d[0], half + d[1])) for s, x, y, d in boxes]


def turned(boxes):
    """The mirror image that swaps X and Z: the other arm of a corner."""
    if isinstance(boxes[0], list):
        return [turned(step) for step in boxes]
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
    """Each piece's name, the boxes of its shell, its parts, and boxes for
    collision (X, Y, Z). What stands on the walls does not collide, so nothing
    gets caught on it."""
    half = kit.half
    cell = (-half, half)
    door_width, door_height = kit.door
    window_width, window_height = kit.window
    window = ((-window_width / 2, window_width / 2), (kit.sill, kit.sill + window_height))
    door = ((-door_width / 2, door_width / 2), (0, door_height))
    plain = on_north(kit, joined(wall(kit)))
    inner = on_north(kit, wall(kit, "inner"))
    outer = on_south(kit, wall(kit, "outer"))
    long = (-half - kit.thickness, half)
    full = (kit.bottom, kit.top)
    window_boxes = on_north(kit, joined(wall(kit)) + opening(kit, window_width, *window[1]))
    middle = -half - kit.thickness / 2
    pane = (*window, (middle - SASH / 2, middle + SASH / 2))
    leaf_boxes, leaf_parts = leaf(kit)
    leaf_solid = (
        (LID + LEAF_GAP, LID + door_width - LEAF_GAP),
        (LEAF_FLOOR_GAP, door_height - LEAF_GAP),
        (-LID_DEPTH - LEAF_DEPTH, 0),
    )
    return [
        # Alike but for the place of their textures, see `PANEL_STEP`.
        *((name, plain, straight_parts(kit), solids(kit)) for name in ("wall", "wall_2", "wall_3")),
        (
            "door",
            on_north(kit, joined(wall(kit)) + opening(kit, door_width, *door[1])),
            straight_parts(kit, door, door=True),
            solids(kit, door),
        ),
        *(
            (name, window_boxes, straight_parts(kit, window), [*solids(kit, window), pane])
            for name in ("window", "window_2")
        ),
        (
            "inner_corner",
            joined(inner, turned(inner)),
            corner_parts(kit, outer=False),
            [
                (long, full, (-half - kit.thickness, -half)),
                ((-half - kit.thickness, -half), full, cell),
            ],
        ),
        (
            "outer_corner",
            joined(outer, turned(outer)),
            corner_parts(kit, outer=True),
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
            [],
            [(cell, (kit.bottom, 0), cell)],
        ),
        (
            "ceiling",
            [
                ("ceiling", cell, (kit.height, kit.height + SLAB / 2), cell),
                ("outside", cell, (kit.height + SLAB / 2, kit.top), cell),
            ],
            ceiling_parts(kit),
            [(cell, (kit.height, kit.top), cell)],
        ),
        (LEAF, leaf_boxes, leaf_parts, [leaf_solid]),
    ]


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


def texture_place(kit, axis, way, corner, long=None):
    """Where `corner` of a face lies in the texture, whose repeats start at the
    cell's edges. A cell holds whole repeats, so they run on in the next one.
    U grows to the right for who looks at the face in Calyx, whose space is
    left-handed: facing -Z, the right is -X. When U would run across the axis
    `long`, the texture is turned to run along it, as the grain of wood does."""
    x, y, z = corner
    half = kit.half
    if axis == 0:
        u, v = half + way * z, y
    elif axis == 1:
        u, v = half - x, half - way * z
    else:
        u, v = half - way * x, y
    if long is not None and axis != long and long == (2 if axis == 1 else 1):
        u, v = v, -u
    return u * kit.repeats, v * kit.repeats


def rounded(kit, box, along, radius, shift, lengthwise):
    """The faces of a `box` whose edges are rounded, or only those `along` an
    axis: corners, their normals and places in the texture. `lengthwise` turns the
    texture so that its U, and so the grain of wood, runs along the box."""
    shape = bmesh.new()
    low, high = np.array(box).T
    corners = {}
    for index in np.ndindex(2, 2, 2):
        corners[index] = shape.verts.new([(low, high)[i][axis] for axis, i in enumerate(index)])
    for axis in range(3):
        u, v = (axis + 1) % 3, (axis + 2) % 3
        for side in (0, 1):
            ring = []
            for du, dv in [(0, 0), (1, 0), (1, 1), (0, 1)][:: 1 if side else -1]:
                index = [0, 0, 0]
                index[axis], index[u], index[v] = side, du, dv
                ring.append(corners[tuple(index)])
            shape.faces.new(ring)

    def runs_along(edge):
        return np.argmax(np.abs(edge.verts[0].co - edge.verts[1].co))

    edges = [edge for edge in shape.edges if along is None or runs_along(edge) == along]
    radius = min(radius, 0.45 * min(high - low))
    if radius > 0:
        bmesh.ops.bevel(
            shape,
            geom=edges,
            offset=radius,
            segments=2,
            profile=0.5,
            affect="EDGES",
            clamp_overlap=True,
        )
    # A strip can be cut so short that its own axis is not its longest side.
    longest = int(np.argmax(high - low)) if along is None else along
    long = longest if lengthwise else None
    # The corner of the box that is inside by the radius is the middle of the
    # rounding, so the normals point away from it, and flat sides stay flat.
    inner = [(a + radius, b - radius) for a, b in zip(low, high)]
    if along is not None:
        inner[along] = (-np.inf, np.inf)
    made = []
    for face in shape.faces:
        flat = np.array(face.normal)
        axis = int(np.argmax(np.abs(flat)))
        way = 1 if flat[axis] > 0 else -1
        # The end of a strip.
        end = along == axis and abs(flat[axis]) > 0.999
        points, normals, places = [], [], []
        for vert in face.verts:
            point = np.array(vert.co)
            normal = point - [np.clip(p, *ends) for p, ends in zip(point, inner)]
            length = np.linalg.norm(normal)
            points.append(tuple(np.round(point, 6)))
            normals.append(flat if end or length < 1e-6 or radius == 0 else normal / length)
            u, v = texture_place(kit, axis, way, point, long)
            places.append((u + shift[0], v + shift[1]))
        made.append((points, normals, places))
    shape.free()
    return made


def make_mesh(name, material, polygons):
    """One object of the `polygons`: corners, their normals and places in the
    texture."""
    index = {}
    for corners, *_ in polygons:
        for corner in corners:
            index.setdefault(corner, len(index))

    # Blender has Z up, and its exporter turns that back.
    def in_blender(vector):
        x, y, z = vector
        return x, -z, y

    mesh = bpy.data.meshes.new(name)
    points = [in_blender(point) for point in index]
    mesh.from_pydata(points, [], [[index[c] for c in corners] for corners, *_ in polygons])
    places = [place for *_, places in polygons for place in places]
    layer = mesh.uv_layers.new(name="UVMap")
    layer.uv.foreach_set("vector", np.array(places, np.float32).ravel())
    mesh.shade_smooth()
    mesh.normals_split_custom_set([in_blender(n) for _, normals, _ in polygons for n in normals])
    mesh.materials.append(material)
    bpy.context.scene.collection.objects.link(bpy.data.objects.new(name, mesh))
    return sum(len(corners) - 2 for corners, *_ in polygons)


def make_plain(name, color, roughness, metalness=0, alpha=1):
    """A material without textures. One with an `alpha` below 1 blends over what
    is behind it."""
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    shader = material.node_tree.nodes["Principled BSDF"]
    shader.inputs["Base Color"].default_value = (*color, 1)
    shader.inputs["Roughness"].default_value = roughness
    shader.inputs["Metallic"].default_value = metalness
    shader.inputs["Alpha"].default_value = alpha
    return material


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
    materials["glass"] = make_plain("glass", (0.6, 0.7, 0.72), 0.08, alpha=0.12)
    materials["metal"] = make_plain("metal", (0.2, 0.2, 0.2), 0.45, metalness=0.8)
    made = pieces(kit)
    # Walls meet each other with any of their neighbours, so all are cut at the
    # same heights and depths.
    walls = {name: boxes for name, boxes, *_ in made if name not in (*LEVEL, LEAF)}
    heights = {end for boxes in walls.values() for _, _, y, _ in boxes for end in y}
    straight = [boxes for name, boxes in walls.items() if "corner" not in name]
    depths = {end + kit.half for boxes in straight for *_, z in boxes for end in z}
    report = []
    panels = 0
    for name, boxes, parts, collision in made:
        cuts = [{end for box in boxes for end in box[axis]} for axis in (1, 2, 3)]
        if name == "floor":
            # The corners of a door's threshold, whose joint no board covers. The
            # door can be on any side.
            side = kit.door[0] / 2
            for axis in (0, 2):
                cuts[axis] |= {-side, side}
        if name in walls:
            cuts[1] |= heights
            face = kit.half if name == "outer_corner" else -kit.half
            for axis in (0, 2) if "corner" in name else (2,):
                cuts[axis] |= {face + depth for depth in depths}
        by_surface = {}
        for surface, axis, way, corners in faces(boxes, cuts):
            normal = [0, 0, 0]
            normal[axis] = way
            # The sides of an opening, which are upright.
            long = 1 if surface == "trim" and axis == 0 and "corner" not in name else None
            places = [texture_place(kit, axis, way, corner, long) for corner in corners]
            by_surface.setdefault(surface, []).append((corners, [normal] * 4, places))
        for surface, box, along, radius in parts:
            shift = (0, 0)
            # A strip goes on in the next piece, and so does its texture.
            if along is None:
                panels += 1
                shift = tuple(panels * step % 1 for step in PANEL_STEP)
            by_surface.setdefault(surface, []).extend(
                rounded(kit, box, along, radius, shift, surface == "trim")
            )
        triangles = sum(
            make_mesh(f"{name}_{surface}", materials[surface], polygons)
            for surface, polygons in by_surface.items()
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
