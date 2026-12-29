"""The shapes that an asset's own script builds from. `build.py` runs that script
with the names in `SHAPES`.

Lengths are in meters. The object stands on z = 0 with its front at -Y, so its
left side is at +X, as in the pictures of `measure`. A color is "#rrggbb", or
what `paint` gives.
"""

import contextlib
import traceback

# The folder of the asset's script, whose lines name the parts.
SCRIPT = None
ROUGH = None
# Every part made so far. A loaded one keeps its own surface.
PARTS = []
PAINTS = {}


def paint(color, roughness=0.9, metalness=0.0):
    """A material of one color."""
    if not isinstance(color, str):
        return color
    key = (color.lower(), roughness, metalness)
    if key not in PAINTS:
        srgb = [int(color.lstrip("#")[i : i + 2], 16) / 255 for i in (0, 2, 4)]
        linear = [c / 12.92 if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in srgb]
        material = bpy.data.materials.new(color)
        material.use_nodes = True
        shader = material.node_tree.nodes["Principled BSDF"]
        shader.inputs["Base Color"].default_value = (*linear, 1)
        shader.inputs["Roughness"].default_value = roughness
        shader.inputs["Metallic"].default_value = metalness
        material["made"] = True
        PAINTS[key] = material
    return PAINTS[key]


def script_line():
    """Where the asset's script is, for messages about a part."""
    for frame in reversed(traceback.extract_stack()):
        if SCRIPT and frame.filename == str(SCRIPT):
            return f"line {frame.lineno}"
    return "a part"


def add_part(edit, color, bevel=0, segments=2, crease=35):
    """Makes a part of the closed faces in `edit`, facing outward."""
    bmesh.ops.remove_doubles(edit, verts=edit.verts, dist=1e-5)
    # A bevel between two faces that do not look out alike grows outward.
    bmesh.ops.recalc_face_normals(edit, faces=edit.faces)
    mesh = bpy.data.meshes.new("part")
    edit.to_mesh(mesh)
    edit.free()
    part = bpy.data.objects.new("part", mesh)
    bpy.context.scene.collection.objects.link(part)
    mesh.materials.append(paint(color))
    if bevel:
        activate(part)
        modifier = part.modifiers.new("bevel", "BEVEL")
        modifier.width = bevel
        modifier.segments = segments
        modifier.limit_method = "ANGLE"
        modifier.angle_limit = math.radians(28)
        bpy.ops.object.modifier_apply(modifier=modifier.name)
    part["crease"], part["line"], part["loaded"] = crease, script_line(), False
    face_out(mesh)
    PARTS.append(part)
    return part


def face_out(mesh):
    edit = bmesh.new()
    edit.from_mesh(mesh)
    bmesh.ops.dissolve_degenerate(edit, edges=edit.edges, dist=1e-5)
    bmesh.ops.recalc_face_normals(edit, faces=edit.faces)
    if edit.calc_volume(signed=True) < 0:
        bmesh.ops.reverse_faces(edit, faces=edit.faces)
    edit.to_mesh(mesh)
    edit.free()


def loft(rings, color, bevel=0, segments=2, crease=35):
    """A skin over `rings`, each a closed line of equally many points, with the
    first and the last one filled."""
    edit = bmesh.new()
    rings = [[edit.verts.new(point) for point in ring] for ring in rings]
    count = len(rings[0])
    for ring, following in zip(rings, rings[1:]):
        for i in range(count):
            j = (i + 1) % count
            edit.faces.new((ring[i], ring[j], following[j], following[i]))
    edit.faces.new(rings[0])
    edit.faces.new(rings[-1][::-1])
    return add_part(edit, color, bevel, segments, crease)


def solid(outline, start, end, color, axis="x", bevel=0.0, segments=2):
    """A flat outline pushed along `axis` from `start` to `end`. Its points are
    (y, z) for x, (x, z) for y and (x, y) for z."""
    at = {
        "x": lambda a, b, t: (t, a, b),
        "y": lambda a, b, t: (a, t, b),
        "z": lambda a, b, t: (a, b, t),
    }[axis]
    rings = [[at(a, b, t) for a, b in outline] for t in (start, end)]
    return loft(rings, color, bevel, segments)


def box(x, y, z, color, bevel=0.0, segments=2):
    """A box between two values of each axis, such as `box((-1, 1), (0, 2), (0, 1), RED)`."""
    outline = [(x[0], z[0]), (x[1], z[0]), (x[1], z[1]), (x[0], z[1])]
    return solid(outline, *y, color, "y", bevel, segments)


def across(direction):
    """Two directions at right angles to `direction` and to each other."""
    direction = direction.normalized()
    up = Vector((0, 0, 1)) if abs(direction.z) < 0.9 else Vector((1, 0, 0))
    side = direction.cross(up).normalized()
    return side, side.cross(direction)


def tube(path, radius, color, sides=12, crease=50):
    """A round rod along `path`. `radius` is one number, or one for each point."""
    path = [Vector(point) for point in path]
    radii = radius if isinstance(radius, (list, tuple)) else [radius] * len(path)
    rings, before, side = [], None, None
    for i, (point, size) in enumerate(zip(path, radii)):
        ahead = (path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]).normalized()
        # Each ring turns only as much as the path does, so that no two of them
        # are twisted against each other.
        if before is None:
            side, _ = across(ahead)
        else:
            side.rotate(before.rotation_difference(ahead))
        before, up = ahead, side.cross(ahead)
        turns = [2 * math.pi * k / sides for k in range(sides)]
        rings.append([point + (side * math.cos(a) + up * math.sin(a)) * size for a in turns])
    return loft(rings, color, crease=crease)


def bar(start, end, width, height, color, bevel=0.0):
    """A beam with four sides from `start` to `end`."""
    start, end = Vector(start), Vector(end)
    side, up = across(end - start)
    corners = [side * width / 2 * i + up * height / 2 * j for i, j in ((-1, -1), (1, -1), (1, 1), (-1, 1))]
    return loft([[end_ + corner for corner in corners] for end_ in (start, end)], color, bevel)


def on_axis(axis, center):
    """Turns (along the axis, two across it) into a place."""
    x, y, z = center
    return {
        "x": lambda t, a, b: (x + t, y + a, z + b),
        "y": lambda t, a, b: (x + a, y + t, z + b),
        "z": lambda t, a, b: (x + a, y + b, z + t),
    }[axis]


def turned(profile, center, color, axis="z", sides=24, crease=40):
    """What a lathe makes: `profile` lists (place along the axis, radius)."""
    at = on_axis(axis, center)
    turns = [2 * math.pi * k / sides for k in range(sides)]
    rings = [[at(t, r * math.cos(a), r * math.sin(a)) for a in turns] for t, r in profile]
    return loft(rings, color, crease=crease)


def ring(center, radius, thickness, color, normal=(0, 0, 1), sides=24):
    """A round bar bent to a circle, such as a steering wheel or a handle."""
    center, normal = Vector(center), Vector(normal).normalized()
    side, up = across(normal)
    edit = bmesh.new()
    points = []
    for i in range(sides):
        a = 2 * math.pi * i / sides
        out = side * math.cos(a) + up * math.sin(a)
        turns = [2 * math.pi * j / 8 for j in range(8)]
        points.append(
            [edit.verts.new(center + out * (radius + thickness * math.cos(b)) + normal * thickness * math.sin(b)) for b in turns]
        )
    for i in range(sides):
        for j in range(8):
            a, b = points[i], points[(i + 1) % sides]
            edit.faces.new((a[j], b[j], b[(j + 1) % 8], a[(j + 1) % 8]))
    return add_part(edit, color, crease=80)


def curve(points, steps=6):
    """`points` with `steps` for each part of a smooth curve through them."""
    points = [Vector(point) for point in points]
    points = [2 * points[0] - points[1], *points, 2 * points[-1] - points[-2]]
    line = []
    for i in range(1, len(points) - 2):
        a, b, c, d = points[i - 1 : i + 3]
        for k in range(steps):
            t = k / steps
            line.append(0.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t**2 + (3 * b - a - 3 * c + d) * t**3))
    return [tuple(point) for point in [*line, points[-2]]]


def between(table, x):
    """The value at `x` in a table of (x, value), on a straight line between
    its rows. The rows are in the order of x."""
    return float(np.interp(x, *zip(*table)))


def fender(line, inner, outer, color, axis="x", thickness=0.03, lip=0.1):
    """A plate bent along `line` over a wheel, with a rounded outer edge that
    reaches `lip` down. `line` is as in `solid`, from one end over the top to
    the other. `inner` and `outer` are its two edges along `axis`, each a number
    or a table for `between`."""
    line = [Vector((a, b)) for a, b, _ in curve([(a, b, 0) for a, b in line], 5)]
    # The lip is outside, whichever side of the object the fender is on.
    edge = lambda width, a: width if isinstance(width, (int, float)) else between(width, a)
    center = sum(line, Vector((0, 0))) / len(line)
    at = on_axis(axis, (0, 0, 0))
    rings = []
    for i, point in enumerate(line):
        ahead = (line[min(i + 1, len(line) - 1)] - line[max(i - 1, 0)]).normalized()
        out = Vector((-ahead.y, ahead.x))
        if out.dot(point - center) < 0:
            out = -out
        near, far = edge(inner, point.x), edge(outer, point.x)
        side = 1 if far > near else -1
        over = [(0.09, 0), (0.045, -0.01), (0.012, -0.034), (0, -0.07), (0, -lip)]
        under = [(0.03, -lip), (0.034, -0.075), (0.055, -thickness - 0.008), (0.1, -thickness)]
        cut = [(near, 0), *((far - side * w, h) for w, h in over + under), (near, -thickness)]
        rings.append([at(w, *(point + out * h)) for w, h in cut])
    return loft(rings, color, crease=40)


def wheel(center, radius, width, rim, color, tire="#1D1F23", axis="x", lugs=0, bolts=8):
    """A wheel whose outer side looks along +`axis`: a tire with `lugs` bars on
    each half of its tread, or smooth, and a deep rim with a hub. `rim` is the
    radius of the rim."""
    half, tread = width / 2, radius * (0.935 if lugs else 0.99)
    deep = radius - rim
    sides = 46 if radius > 0.8 else 38
    side = [
        (0.80 * half, rim),
        (0.90 * half, rim + 0.06 * deep),
        (half, rim + 0.30 * deep),
        (0.985 * half, rim + 0.58 * deep),
        (0.90 * half, rim + 0.76 * deep),
        (0.76 * half, tread - 0.03 * deep),
        (0.52 * half, tread),
    ]
    outline = [(-t, r) for t, r in side] + [(0, tread + 0.008 * radius)] + side[::-1]
    outline += [(0.74 * half, rim - 0.02), (-0.74 * half, rim - 0.02)]
    at = on_axis(axis, center)
    edit = bmesh.new()
    turns = [2 * math.pi * k / sides for k in range(sides)]
    rings = [[edit.verts.new(at(t, r * math.cos(a), r * math.sin(a))) for t, r in outline] for a in turns]
    for k in range(sides):
        a, b = rings[k], rings[(k + 1) % sides]
        for i in range(len(outline)):
            j = (i + 1) % len(outline)
            edit.faces.new((a[i], a[j], b[j], b[i]))
    add_part(edit, tire, crease=50)

    # Each bar runs from the middle of the tread down to the side, and the two
    # halves are offset by half a step.
    run = [
        (-0.03 * half, tread, 0.8, 1, 0),
        (0.30 * half, tread, 0.9, 1, 0.16),
        (0.56 * half, tread - 0.004 * radius, 1, 1, 0.27),
        (0.80 * half, tread - 0.04 * deep, 1.1, 1, 0.37),
        (0.95 * half, rim + 0.70 * deep, 1.1, 0.62, 0.42),
        (0.985 * half, rim + 0.56 * deep, 0.9, 0.12, 0.45),
    ]
    for half_side in (1, -1) if lugs else ():
        for i in range(lugs):
            start = 2 * math.pi * (i + (0.5 if half_side < 0 else 0)) / lugs
            rings = []
            for k, (t, r, wide, high, turn) in enumerate(run):
                before, after = run[max(k - 1, 0)], run[min(k + 1, len(run) - 1)]
                dt, dr = after[0] - before[0], after[1] - before[1]
                out_t, out_r = -dr / math.hypot(dt, dr), dt / math.hypot(dt, dr)
                wide *= 0.65 / lugs

                def corner(up, a):
                    r_, a = r + out_r * up, start - turn + a
                    return at(half_side * (t + out_t * up), r_ * math.cos(a), r_ * math.sin(a))

                top = (radius - tread) * high
                rings.append([corner(-0.02, -1.25 * wide), corner(-0.02, 1.25 * wide), corner(top, 0.8 * wide), corner(top, -0.8 * wide)])
            loft(rings, tire, crease=30)

    lip, sides = 0.80 * half, int(sides * 0.8)
    hub = 0.36 * rim
    s = rim / 0.5
    dish = [(-0.27, rim - 0.05 * s), (-0.06, rim + 0.012), (0.012, rim + 0.012), (0.026, rim - 0.004)]
    dish += [(0.022, rim - 0.03 * s), (-0.005, rim - 0.05 * s), (-0.09, rim - 0.062 * s), (-0.11, rim - 0.085 * s)]
    dish += [(-0.22, rim - 0.105 * s), (-0.235, rim * 0.6), (-0.20, rim * 0.5), (-0.20, 0.001)]
    turned([(lip + t * s, r) for t, r in dish], center, color, axis, sides, 35)
    back = [(0.17, rim - 0.05 * s), (0.06, rim + 0.012), (-0.012, rim + 0.012), (-0.022, rim - 0.01)]
    back += [(-0.005, rim - 0.05 * s), (0.12, rim - 0.075 * s), (0.14, rim * 0.4), (0.14, 0.001)]
    turned([(-lip + t * s, r) for t, r in back], center, color, axis, sides, 35)
    cap = [(-0.22, hub * 1.1), (-0.03, hub * 1.1), (-0.01, hub * 1.02), (-0.01, hub * 0.62), (0.012, hub * 0.56), (0.012, 0.001)]
    turned([(lip + t * s, r) for t, r in cap], center, color, axis, 24, 35)
    for k in range(bolts):
        a = 2 * math.pi * (k + 0.5) / bolts
        bolt = at(0, hub * 0.83 * math.cos(a), hub * 0.83 * math.sin(a))
        turned([(lip + t * s, r) for t, r in ((-0.03, rim * 0.042), (0.006, rim * 0.042), (0.006, 0.001))], bolt, color, axis, 6, 30)


@contextlib.contextmanager
def mirrored(axis="x"):
    """Adds the mirror image of every part made inside the `with`, on the other
    side of 0 of `axis`."""
    before = list(PARTS)
    yield
    for part in [part for part in PARTS if part not in before]:
        copy = part.copy()
        copy.data = part.data.copy()
        bpy.context.scene.collection.objects.link(copy)
        flip(copy, axis)
        PARTS.append(copy)


def turn(degrees):
    """Turns everything made so far around the middle, to the left as seen from
    above."""
    for part in PARTS:
        part.data.transform(Matrix.Rotation(math.radians(degrees), 4, "Z"))


def cut(part, cutter):
    """Takes the part `cutter` out of `part`. The cut gets the color of `cutter`."""
    activate(part)
    modifier = part.modifiers.new("cut", "BOOLEAN")
    modifier.object = cutter
    modifier.solver = "EXACT"
    modifier.material_mode = "TRANSFER"
    bpy.ops.object.modifier_apply(modifier=modifier.name)
    PARTS.remove(cutter)
    bpy.data.objects.remove(cutter)
    return part


def load(path, triangles=None):
    """The object in a GLB beside the script, with its own textures. With a
    count of `triangles` it is simplified."""
    before = set(bpy.data.objects)
    bpy.ops.import_scene.gltf(filepath=str(SCRIPT.parent / path))
    added = [o for o in bpy.data.objects if o not in before]
    meshes = [o for o in added if o.type == "MESH"]
    activate(*meshes)
    part = meshes[-1]
    if len(meshes) > 1:
        bpy.ops.object.join()
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.transform_apply()
    for other in added:
        if other not in meshes:
            bpy.data.objects.remove(other)
    # The GLB splits the points where its texture has a seam.
    edit = bmesh.new()
    edit.from_mesh(part.data)
    bmesh.ops.remove_doubles(edit, verts=edit.verts, dist=1e-6)
    edit.to_mesh(part.data)
    edit.free()
    name_uv(part, f"loaded {len(PARTS)}")
    if triangles:
        simplify(part, triangles)
    part["crease"], part["line"], part["loaded"] = 0, script_line(), True
    PARTS.append(part)
    return part


def name_uv(part, name):
    """Gives the texture coordinates of a loaded part a name of their own, which
    they keep when all parts become one."""
    if not part.data.uv_layers:
        return
    part.data.uv_layers[0].name = name
    for material in part.data.materials:
        nodes, links = material.node_tree.nodes, material.node_tree.links
        for node in list(nodes):
            if node.type == "TEX_IMAGE" and not node.inputs[0].is_linked:
                place_ = nodes.new("ShaderNodeUVMap")
                place_.uv_map = name
                links.new(place_.outputs[0], node.inputs[0])
            elif node.type == "NORMAL_MAP":
                node.uv_map = name


def rough(triangles=None):
    """The object that `measure` was run on, in its size and place."""
    if ROUGH is None:
        raise SystemExit("there is no rough object; run `calyx_gen measure`")
    return load(ROUGH, triangles)


def nearness(mesh, center, radius):
    """How strongly each point is meant: 1 in the middle of a ball, 0 at its edge."""
    away = np.linalg.norm(positions(mesh) - np.array(center), axis=1) / radius
    return np.clip(1 - away**2, 0, 1) ** 2


def pull(part, center, radius, by):
    """Moves the surface within `radius` of `center` by `by`, less toward the edge."""
    strength = nearness(part.data, center, radius)[:, None]
    set_positions(part.data, (positions(part.data) + strength * np.array(by)).astype(np.float32))


def smooth(part, center, radius, times=10):
    """Evens out the surface within `radius` of `center`."""
    mesh = part.data
    edges = np.empty(len(mesh.edges) * 2, np.int32)
    mesh.edges.foreach_get("vertices", edges)
    a, b = edges.reshape(-1, 2).T
    count = np.maximum(np.bincount(np.concatenate([a, b]), minlength=len(mesh.vertices)), 1)[:, None]
    strength = nearness(mesh, center, radius)[:, None]
    co = positions(mesh)
    for _ in range(times):
        total = np.zeros_like(co)
        np.add.at(total, a, co[b])
        np.add.at(total, b, co[a])
        co += strength * (total / count - co)
    set_positions(mesh, co)


def recolor(part, where, color):
    """Paints the faces that `where` picks, as in `piece`."""
    slot = len(part.data.materials)
    part.data.materials.append(paint(color))
    for face in part.data.polygons:
        if where(*face.center):
            face.material_index = slot


def split(part, point, direction):
    """Adds edges to `part` where a plane through `point` crosses it, so that
    `piece` and `remove` cut along a straight line there. `direction` is square
    to the plane."""
    edit = bmesh.new()
    edit.from_mesh(part.data)
    everything = [*edit.verts, *edit.edges, *edit.faces]
    bmesh.ops.bisect_plane(edit, geom=everything, plane_co=point, plane_no=direction)
    edit.to_mesh(part.data)
    edit.free()


def piece(part, where):
    """A copy of some faces of `part`, such as a hand. `where` tells from the
    x, y and z of a face's middle whether it is one of them."""
    copy = part.copy()
    copy.data = part.data.copy()
    bpy.context.scene.collection.objects.link(copy)
    keep_faces(copy, where)
    copy["line"] = script_line()
    PARTS.append(copy)
    return copy


def remove(part, where):
    """Takes away the faces that `where` picks, as in `piece`."""
    keep_faces(part, lambda x, y, z: not where(x, y, z))


def keep_faces(part, where):
    edit = bmesh.new()
    edit.from_mesh(part.data)
    bmesh.ops.delete(edit, geom=[f for f in edit.faces if not where(*f.calc_center_median())], context="FACES")
    edit.to_mesh(part.data)
    edit.free()


def flip(part, axis="x"):
    """Mirrors `part`, to the other side of 0 of `axis`."""
    way = [-1 if name == axis else 1 for name in "xyz"]
    set_positions(part.data, positions(part.data) * np.array(way, np.float32))
    part.data.flip_normals()


def move(part, by):
    set_positions(part.data, positions(part.data) + np.array(by, np.float32))


SHAPES = [
    paint, box, solid, loft, tube, bar, turned, ring, fender, wheel, curve, between, mirrored,
    turn, cut, load, rough, pull, smooth, recolor, split, piece, remove, flip,
    move,
]


