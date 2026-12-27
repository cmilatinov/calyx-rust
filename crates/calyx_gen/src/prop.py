"""Turns a generated 3D object into a prop: `calyx_gen` runs this in Blender.

The generated mesh has open edges, single-sheet walls and hidden inner faces,
so simplifying it directly tears it. This fills it into one solid on a voxel
grid, simplifies the solid, moves it back onto the generated surface and bakes
that surface's textures onto it. Everything runs on the CPU.

usage: blender --background --python prop.py -- job.json
"""

import itertools
import json
import math
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np
import openvdb
from mathutils import Vector
from mathutils.bvhtree import BVHTree
from mathutils.kdtree import KDTree

# Voxels along the prop's longest side.
GRID = 320
# Holes in the generated surface up to twice as many voxels wide are closed.
HOLE_RADIUS = 4
# A part is missing or made up where the prop and the generated surface are
# further apart than this share of the longest side.
FAR = 0.02
# The smallest texture still shows more than single pixels up close, and the
# generated one is not larger than the largest.
SMALLEST_TEXTURE = 128
LARGEST_TEXTURE = 2048
REVIEW_VIEWS = [(0, -1, 0.35), (0, 1, 0.35), (1, 0, 0.35), (0, -0.01, 1)]
REVIEW_PIXELS = 640
# Skin and cloth are matte, but the generated ones shine like plastic.
PERSON_ROUGHNESS = 0.7
# How far the colors of a part of the texture go on around it, in pixels.
MARGIN = 16
# How much sharper the texture of a person's head is, and the share of the triangles
# that it gets.
HEAD_SHARPNESS = 2.6
HEAD_TRIANGLES = 0.4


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
    mesh.vertices.foreach_set("co", co.ravel())
    mesh.update()


def triangles(mesh):
    mesh.calc_loop_triangles()
    index = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("vertices", index)
    return index.reshape(-1, 3)


def import_generated(path, size):
    """The generated object as one mesh, `size` meters along its longest side
    and standing on the origin."""
    before = set(bpy.context.scene.objects)
    bpy.ops.import_scene.gltf(filepath=path)
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH" and o not in before]
    if not meshes:
        return None
    activate(*meshes)
    high = meshes[-1]
    if len(meshes) > 1:
        bpy.ops.object.join()
    bpy.ops.object.parent_clear(type="CLEAR_KEEP_TRANSFORM")
    bpy.ops.object.transform_apply()
    if not high.data.polygons:
        return None
    place([high.data], size)
    return high


def place(meshes, size, upright=False):
    """Scales the first mesh to `size` along its longest side, or its height when
    `upright`, and centers its base on the origin. The others move with it."""
    co = positions(meshes[0])
    low, top = co.min(0), co.max(0)
    base = [(low[0] + top[0]) / 2, (low[1] + top[1]) / 2, low[2]]
    for mesh in meshes:
        set_positions(
            mesh,
            (positions(mesh) - base)
            * (size / (top[2] - low[2] if upright else (top - low).max())),
        )


def surface_points(corners, step):
    """Points on the triangles, at most `step` apart."""
    sides = [np.linalg.norm(corners[:, i] - corners[:, i - 1], axis=1) for i in range(3)]
    cuts = np.ceil(np.max(sides, axis=0) / step).astype(int).clip(1)
    points = []
    for n in np.unique(cuts):
        a, b, c = corners[cuts == n].transpose(1, 0, 2)
        for i in range(n + 1):
            for j in range(n + 1 - i):
                points.append(a + (b - a) * (i / n) + (c - a) * (j / n))
    return np.concatenate(points)


def grow(cells, times=1):
    """Adds the six neighbors of every set cell."""
    for _ in range(times):
        grown = cells.copy()
        for axis in range(3):
            here, there = np.moveaxis(grown, axis, 0), np.moveaxis(cells, axis, 0)
            here[1:] |= there[:-1]
            here[:-1] |= there[1:]
        cells = grown
    return cells


def outside_of(walls):
    """The cells reached from the grid's border without crossing `walls`."""
    outside = np.zeros_like(walls)
    for axis in range(3):
        ends = np.moveaxis(outside, axis, 0)
        ends[0] = ends[-1] = True
    outside &= ~walls
    count = -1
    while count != (now := int(outside.sum())):
        count = now
        for axis in range(3):
            for way in (1, -1):
                out = np.moveaxis(outside, axis, 0)[::way]
                wall = np.moveaxis(walls, axis, 0)[::way]
                step = np.arange(1, len(out) + 1, dtype=np.int16)[:, None, None]
                # A cell is reached when the last outside cell before it is
                # nearer than the last wall.
                out |= np.maximum.accumulate(out * step) > np.maximum.accumulate(wall * step)
    return outside


def seen_from_outside(walls):
    """The free cells that can be seen from at least a few of the 26 directions to the
    neighbors of a cell. One alone looks far into the gap under a jacket."""
    free = ~walls
    count = np.zeros(walls.shape, np.int8)
    for way in np.ndindex(3, 3, 3):
        way = np.array(way) - 1
        if not way.any():
            continue
        axis = int(np.flatnonzero(way)[0])
        cells = np.moveaxis(free, axis, 0)[:: way[axis]]
        side = np.delete(way, axis)
        seen = np.moveaxis(np.zeros_like(free), axis, 0)[:: way[axis]]
        now = np.ones(cells.shape[1:], bool)
        for index, layer in enumerate(cells):
            now = np.roll(now, side, (0, 1))
            for edge, step in enumerate(side):
                if step:
                    np.moveaxis(now, edge, 0)[0 if step > 0 else -1] = True
            now &= layer
            seen[index] = now
        count += np.moveaxis(seen[:: way[axis]], 0, axis)
    return count >= 3


def solid_mesh(corners, size, clothed=False):
    """The surface filled into one solid. What nobody sees counts as inside when it is
    `clothed`. Returns its mesh, the share of its surface that was in loose parts and is
    dropped, and the voxel grid."""
    voxel = size / GRID
    origin = corners.min((0, 1)) - (HOLE_RADIUS + 3) * voxel
    shape = np.ceil((corners.max((0, 1)) - origin) / voxel).astype(int) + HOLE_RADIUS + 4
    cell = np.round((surface_points(corners, voxel / 2) - origin) / voxel).astype(int)
    surface = np.zeros(shape, bool)
    surface[cell[:, 0], cell[:, 1], cell[:, 2]] = True

    # Thicker walls close larger holes, but also fill narrow rooms. So take
    # what is inside for any thickness, grown back by that thickness.
    inside = np.zeros_like(surface)
    walls = surface
    for radius in range(1, HOLE_RADIUS + 1):
        walls = grow(walls)
        inside |= grow(~walls & ~outside_of(walls), radius + 1)
    solid = grow(surface) | inside
    if clothed:
        solid |= ~seen_from_outside(solid)

    field = solid.astype(np.float32)
    for axis in range(3):
        field = (np.roll(field, 1, axis) + 2 * field + np.roll(field, -1, axis)) / 4
    grid = openvdb.FloatGrid()
    grid.copyFromArray(0.5 - field)
    # Smoothed cells are multiples of 1/64, and a gap one cell wide, such as the
    # one around a drawer, is exactly a half. At that level its two walls would
    # meet in triangles without an area. Those cannot be simplified away, and too
    # many of them make the simplification tear the rest. So the surface is
    # where no cell can be.
    points, tris, quads = grid.convertToPolygons(-1 / 128)
    points = points * voxel + origin
    tris = np.concatenate([tris, quads[:, [0, 1, 2]], quads[:, [0, 2, 3]]])
    points, tris, loose = largest_part(points, tris)
    mesh = bpy.data.meshes.new("solid")
    mesh.from_pydata(points.tolist(), [], tris.tolist())
    mesh.update()
    return mesh, loose, (origin, voxel, field > 0.5)


def largest_part(points, tris):
    """Keeps the connected part with the largest surface, and returns the share
    of the others. Closed rooms inside do not count: nobody sees them."""
    label = np.arange(len(points))
    while True:
        lowest = label[tris].min(1)
        new = label.copy()
        for corner in range(3):
            np.minimum.at(new, tris[:, corner], lowest)
        new = new[new]
        if (new == label).all():
            break
        label = new
    a, b, c = points[tris].transpose(1, 0, 2)
    cross = np.cross(b - a, c - a)
    part = label[tris[:, 0]]
    volume = np.bincount(part, (a * cross).sum(1), len(points))
    area = np.bincount(part, np.linalg.norm(cross, axis=1), len(points))
    area[volume <= 0] = 0
    keep = area.argmax()
    tris = tris[part == keep]
    used, tris = np.unique(tris, return_inverse=True)
    return points[used], tris.reshape(-1, 3), 1 - float(area[keep] / area.sum())


def simplify(obj, count):
    """Reduces `obj` to at most `count` triangles."""
    for _ in range(4):
        now = len(triangles(obj.data))
        if now <= count:
            break
        activate(obj)
        modifier = obj.modifiers.new("simplify", "DECIMATE")
        modifier.ratio = count / now
        modifier.use_collapse_triangulate = True
        if "coarse" in obj.vertex_groups:
            modifier.vertex_group = "coarse"
            modifier.vertex_group_factor = 10
        bpy.ops.object.modifier_apply(modifier=modifier.name)


def move_onto(obj, target):
    activate(obj)
    modifier = obj.modifiers.new("onto", "SHRINKWRAP")
    modifier.target = target
    modifier.wrap_method = "NEAREST_SURFACEPOINT"
    bpy.ops.object.modifier_apply(modifier=modifier.name)


def mirror(mesh):
    """Mirrors the finished `mesh` on X, faces still out. Calyx reads the points
    of a GLB unchanged into its left-handed space, which mirrors them back. The
    front stays the front, and the baked normals stay right, since they follow
    the texture's directions on the mesh."""
    set_positions(mesh, positions(mesh) * np.array((-1, 1, 1), np.float32))
    mesh.flip_normals()


def smooth(obj):
    """Smooths the normals, but not across a crease, where they would point
    away from the viewer."""
    activate(obj)
    bpy.ops.object.shade_smooth_by_angle(angle=math.radians(45))


def texture_size(mesh, density):
    """The size in pixels that gives the unwrapped `mesh` about `density` of
    them per meter."""
    side = density / texture_density(mesh, 1)
    return 2 ** round(math.log2(min(max(side, SMALLEST_TEXTURE), LARGEST_TEXTURE)))


def surface_area(mesh):
    a, b, c = positions(mesh)[triangles(mesh)].transpose(1, 0, 2)
    return float(np.linalg.norm(np.cross(b - a, c - a), axis=1).sum() / 2)


def texture_density(mesh, texture):
    """The texture pixels per meter of the surface, on average."""
    uv = np.empty(len(mesh.loops) * 2, np.float32)
    mesh.uv_layers[0].uv.foreach_get("vector", uv)
    mesh.calc_loop_triangles()
    loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    a, b, c = uv.reshape(-1, 2)[loops.reshape(-1, 3)].transpose(1, 0, 2)
    (ux, uy), (vx, vy) = (b - a).T, (c - a).T
    return texture * math.sqrt(np.abs(ux * vy - uy * vx).sum() / 2 / surface_area(mesh))


def unwrap(obj, texture, head=None):
    """Unwraps `obj` with room between the parts for a `texture` pixels wide. The
    triangles that `head` marks get more of it."""
    if not obj.data.uv_layers:
        obj.data.uv_layers.new(name="UVMap")
    activate(obj)
    smooth(obj)
    shape = positions(obj.data)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    if head is not None:
        # Without the folds and curls, which would become thousands of tiny parts.
        bpy.ops.mesh.vertices_smooth(factor=0.5, repeat=12)
    bpy.ops.uv.smart_project(angle_limit=math.radians(60), island_margin=6 / texture)
    bpy.ops.object.mode_set(mode="OBJECT")
    if head is None:
        return
    set_positions(obj.data, shape)
    # A part that covers itself, such as a collar over a shirt, would mix their colors.
    # What lies double is cut out and laid beside it.
    bpy.context.scene.tool_settings.use_uv_select_sync = True
    for angle in (40, 20, 5):
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.mesh.select_all(action="DESELECT")
        bpy.ops.uv.select_overlap()
        bpy.ops.object.mode_set(mode="OBJECT")
        double = sum(face.select for face in obj.data.polygons)
        if not double:
            break
        bpy.ops.object.mode_set(mode="EDIT")
        bpy.ops.uv.smart_project(angle_limit=math.radians(angle), island_margin=6 / texture)
        bpy.ops.mesh.select_all(action="SELECT")
        bpy.ops.uv.average_islands_scale()
        bpy.ops.uv.pack_islands(margin=6 / texture, rotate=True)
        bpy.ops.object.mode_set(mode="OBJECT")
    uv = np.empty(len(obj.data.loops) * 2, np.float32)
    layer = obj.data.uv_layers[0].uv
    layer.foreach_get("vector", uv)
    uv = uv.reshape(-1, 2)
    uv[np.repeat(head, 3)] *= HEAD_SHARPNESS
    layer.foreach_set("vector", uv.ravel())
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.select_all(action="SELECT")
    bpy.ops.uv.pack_islands(margin=6 / texture, rotate=True)
    bpy.ops.object.mode_set(mode="OBJECT")


class Source:
    """The material of a generated object, which can glow with one of its textures."""

    def __init__(self, tree):
        self.nodes, self.links = tree.nodes, tree.links
        self.shader = next(n for n in tree.nodes if n.type == "BSDF_PRINCIPLED")
        self.output = next(n for n in tree.nodes if n.type == "OUTPUT_MATERIAL")
        self.emission = tree.nodes.new("ShaderNodeEmission")

    def socket(self, input_name, kind):
        """What feeds an input of the generated material."""
        found = self.shader.inputs[input_name]
        if found.is_linked:
            return found.links[0].from_socket
        node = self.nodes.new(kind)
        node.outputs[0].default_value = found.default_value
        return node.outputs[0]

    def show_color(self):
        self.links.new(self.emission.outputs[0], self.output.inputs[0])
        self.links.new(self.socket("Base Color", "ShaderNodeRGB"), self.emission.inputs[0])

    def show_roughness_metalness(self, smoothest):
        combine = self.nodes.new("ShaderNodeCombineColor")
        combine.inputs[0].default_value = 1
        limit = self.nodes.new("ShaderNodeMath")
        limit.operation = "MAXIMUM"
        limit.inputs[1].default_value = smoothest
        self.links.new(self.socket("Roughness", "ShaderNodeValue"), limit.inputs[0])
        self.links.new(limit.outputs[0], combine.inputs[1])
        self.links.new(self.socket("Metallic", "ShaderNodeValue"), combine.inputs[2])
        self.links.new(combine.outputs[0], self.emission.inputs[0])


def bake_textures(pairs, low, name, texture, size, smoothest=0.0):
    """Bakes color, normal, and roughness with metalness, and gives `low` a material
    with them. Each of the `pairs` is a generated object and the part of `low` that
    looks like it. No roughness is below `smoothest`. Returns the
    share that got no color."""
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    for obj in {low, *(part for _, part in pairs)}:
        obj.data.materials.clear()
        obj.data.materials.append(material)
    nodes, links = material.node_tree.nodes, material.node_tree.links
    images = {}
    for kind in ("color", "normal", "roughness_metalness"):
        image = bpy.data.images.new(f"{name}_{kind}", texture, texture, is_data=kind != "color")
        images[kind] = nodes.new("ShaderNodeTexImage")
        images[kind].image = image

    sources = [Source(high.data.materials[0].node_tree) for high, _ in pairs]

    scene = bpy.context.scene
    scene.cycles.samples = 4
    settings = scene.render.bake
    settings.use_selected_to_active = True
    # Far enough to start outside a thin layer the simplified mesh cuts through,
    # near enough to miss a wire beside it.
    settings.cage_extrusion = 0.008 * size
    settings.max_ray_distance = 0.024 * size
    # The margin of one part would run over the other parts, so `fill_unpainted` adds it.
    settings.margin = 0

    def bake(pass_type, kind):
        nodes.active = images[kind]
        for number, (high, part) in enumerate(pairs):
            settings.use_clear = number == 0
            activate(high, part)
            bpy.ops.object.bake(type=pass_type)
        if kind == "normal":
            face_outward(images[kind].image)
        images[kind].image.pack()

    bake("NORMAL", "normal")
    for source in sources:
        source.show_color()
    bake("EMIT", "color")
    for source in sources:
        source.show_roughness_metalness(smoothest)
    bake("EMIT", "roughness_metalness")

    shader = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    links.new(images["color"].outputs[0], shader.inputs["Base Color"])
    normal = nodes.new("ShaderNodeNormalMap")
    links.new(images["normal"].outputs[0], normal.inputs["Color"])
    links.new(normal.outputs[0], shader.inputs["Normal"])
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(images["roughness_metalness"].outputs[0], split.inputs[0])
    links.new(split.outputs[1], shader.inputs["Roughness"])
    links.new(split.outputs[2], shader.inputs["Metallic"])
    painted = images["roughness_metalness"].image
    share = unpainted_share(low, painted)
    fill_unpainted(low, images["color"].image, images["normal"].image, painted)
    return share


def fill_unpainted(low, color, normal, painted):
    """Gives the triangles where the bake found nothing the look of the nearest one on
    the mesh, and every part of the texture a margin in its own colors. `painted` has
    red where the bake found something."""
    side = painted.size[0]
    layers = []
    for image in (color, painted, normal):
        pixels = np.empty(side * side * 4, np.float32)
        image.pixels.foreach_get(pixels)
        layers.append(pixels.reshape(-1, 4))
    spots = texture_spots(low.data, side)
    done = layers[1][:, 0] > 0.5
    x, y = spots.mean(1).astype(int).T
    centers = y * side + x
    middles = positions(low.data)[triangles(low.data)].mean(1)
    good = np.flatnonzero(done[centers])
    # Which pixel each pixel takes its look from.
    source = np.where(done, np.arange(side * side), -1)
    if len(good):
        tree = KDTree(len(good))
        for index in good.tolist():
            tree.insert(middles[index].tolist(), index)
        tree.balance()
        nearest = np.full(len(middles), -1)
        for index in np.flatnonzero(~done[centers]).tolist():
            nearest[index] = centers[tree.find(middles[index].tolist())[1]]
        owner = owners(spots, (side, side)).reshape(-1)
        hole = np.flatnonzero(~done & (owner >= 0))
        source[hole] = nearest[owner[hole]]
    flat = ~done & (source >= 0)
    source = source.reshape(side, side)
    for _ in range(MARGIN):
        for axis, way in ((0, 1), (0, -1), (1, 1), (1, -1)):
            beside = np.roll(source, way, axis)
            source = np.where(source < 0, beside, source)
    source = source.reshape(-1)
    known = source >= 0
    for image, layer in zip((color, painted, normal), layers):
        layer[known] = layer[source[known]]
        if image is normal:
            layer[flat] = (0.5, 0.5, 1, 1)
        save_pixels(image, layer)


def face_outward(image):
    """Limits the baked normals to 60 degrees from the surface. In a crease the
    bake finds hidden inner faces, whose normals point away from the viewer and
    shine white. Those become the surface's own normal."""
    pixels = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(pixels)
    normal = pixels.reshape(-1, 4)[:, :3] * 2 - 1
    normal[normal[:, 2] <= 0] = (0, 0, 1)
    steep = normal[:, 2] < 0.5
    side = normal[steep, :2]
    normal[steep, :2] = side / np.linalg.norm(side, axis=1, keepdims=True) * math.sqrt(0.75)
    normal[steep, 2] = 0.5
    pixels.reshape(-1, 4)[:, :3] = normal / 2 + 0.5
    image.pixels.foreach_set(pixels)


def unpainted_share(low, painted):
    """The share of the surface where the bake found nothing. `painted` has red
    where it found something. One look at each triangle's middle is enough, and beside
    it for those thinner than a pixel."""
    mesh = low.data
    triangles(mesh)
    side = painted.size[0]
    pixels = np.empty(side * side * 4, np.float32)
    painted.pixels.foreach_get(pixels)
    red = pixels.reshape(side, side, 4)[:, :, 0]
    uv = np.empty(len(mesh.loops) * 2, np.float32)
    mesh.uv_layers[0].uv.foreach_get("vector", uv)
    loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    middle = uv.reshape(-1, 2)[loops.reshape(-1, 3)].mean(1)
    x, y = (middle * side).astype(int).clip(0, side - 1).T
    a, b, c = positions(mesh)[triangles(mesh)].transpose(1, 0, 2)
    area = np.linalg.norm(np.cross(b - a, c - a), axis=1)
    beside = [(dy, dx) for dy in (-1, 0, 1) for dx in (-1, 0, 1)]
    found = np.max(
        [red[(y + dy).clip(0, side - 1), (x + dx).clip(0, side - 1)] for dy, dx in beside],
        axis=0,
    )
    return float(area[found < 0.5].sum() / area.sum())


def far_share(points, mesh, distance):
    """The share of `points` further than `distance` from `mesh`."""
    tree = BVHTree.FromPolygons(positions(mesh).tolist(), triangles(mesh).tolist())
    # Enough for a share to a tenth of a percent.
    points = points[:: max(1, len(points) // 40000)].tolist()
    return sum(tree.find_nearest(p, distance)[0] is None for p in points) / len(points)


def visible_points(corners, voxel_grid):
    """Points on the generated surface that can be seen from outside. Not deep
    inside the solid, and not in a closed room, which the prop leaves out."""
    origin, voxel, solid = voxel_grid
    points = surface_points(corners, voxel)
    cell = np.round((points - origin) / voxel).astype(int)
    shown = grow(outside_of(solid), 2)
    return points[shown[cell[:, 0], cell[:, 1], cell[:, 2]]]


def open_edges(mesh):
    edit = bmesh.new()
    edit.from_mesh(mesh)
    count = sum(not edge.is_manifold for edge in edit.edges)
    edit.free()
    return count


def render_views(low, ways):
    """Pictures of the prop from every direction in `ways`, side by side."""
    scene = bpy.context.scene
    if scene.camera is None:
        light_scene(scene)
    camera = scene.camera
    for obj in scene.objects:
        obj.hide_render = obj.type == "MESH" and obj is not low
    middle = Vector((0, 0, low.dimensions.z / 2))
    radius = low.dimensions.length / 2
    camera.data.clip_start = radius / 100
    # Far enough for the 33 degrees the camera sees.
    distance = radius / math.sin(camera.data.angle / 2) * 1.02
    views = []
    for way in ways:
        camera.location = middle + Vector(way).normalized() * distance
        camera.rotation_euler = (middle - camera.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = str(Path(bpy.app.tempdir, "view.png"))
        bpy.ops.render.render(write_still=True)
        view = bpy.data.images.load(scene.render.filepath)
        pixels = np.empty(REVIEW_PIXELS * REVIEW_PIXELS * 4, np.float32)
        view.pixels.foreach_get(pixels)
        bpy.data.images.remove(view)
        views.append(pixels.reshape(REVIEW_PIXELS, REVIEW_PIXELS, 4))
    return np.hstack(views)


def light_scene(scene):
    """Adds what the review pictures need: light, a camera and their settings."""
    world = bpy.data.worlds.new("review")
    scene.world = world
    world.use_nodes = True
    background = world.node_tree.nodes["Background"]
    background.inputs[0].default_value = (0.8, 0.85, 0.9, 1)
    background.inputs[1].default_value = 0.8
    sun = bpy.data.objects.new("sun", bpy.data.lights.new("sun", "SUN"))
    sun.data.energy = 3
    sun.rotation_euler = (0.7, 0.2, 0.6)
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    camera.data.lens = 60
    scene.collection.objects.link(sun)
    scene.collection.objects.link(camera)
    scene.camera = camera
    scene.render.resolution_x = scene.render.resolution_y = REVIEW_PIXELS
    scene.cycles.samples = 16
    scene.cycles.use_denoising = True
    scene.view_settings.view_transform = "Standard"


def save_review(rows, path):
    """Writes the `rows` of pictures, the first on top."""
    sheet = np.vstack(rows[::-1])
    image = bpy.data.images.new("review", sheet.shape[1], sheet.shape[0])
    image.pixels.foreach_set(sheet.ravel())
    image.filepath_raw = str(path)
    image.file_format = "PNG"
    image.save()


def drop_hidden(high):
    """Removes the triangles of `high` that nobody can see. Under clothes the generator
    makes a body, whose skin would show in the bake where it nearly touches them."""
    mesh = high.data
    corners = positions(mesh)[triangles(mesh)]
    normals = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    normals /= np.linalg.norm(normals, axis=1, keepdims=True).clip(1e-12)
    tree = BVHTree.FromPolygons(positions(mesh).tolist(), triangles(mesh).tolist())
    starts = (corners.mean(1) + normals * 1e-4 * np.ptp(corners, axis=(0, 1)).max()).tolist()
    ways = np.random.default_rng(0).normal(size=(12, 3))
    ways /= np.linalg.norm(ways, axis=1, keepdims=True)
    escaped = np.zeros(len(corners), int)
    for way in ways:
        # One lucky way out through a cuff does not count.
        left = np.flatnonzero(escaped < 2)
        for index, ray in zip(left.tolist(), (normals[left] + 0.8 * way).tolist()):
            escaped[index] += tree.ray_cast(starts[index], ray)[0] is None
    kept = only(high, escaped >= 2)
    high.data = kept.data
    bpy.data.objects.remove(kept)


def make_low(high, corners, size, count, name, fine=None):
    """The solid of `high` with at most `count` triangles, the share of its loose parts
    and its voxels. The points that `fine` marks keep more triangles."""
    mesh, loose, voxel_grid = solid_mesh(corners, size, clothed=fine is not None)
    low = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(low)
    mesh.name = name
    if fine is not None:
        marked = fine(positions(mesh))
        group = low.vertex_groups.new(name="coarse")
        group.add(np.flatnonzero(~marked).tolist(), 1, "REPLACE")
        # Points without any weight would stay as they are.
        group.add(np.flatnonzero(marked).tolist(), 0.01, "REPLACE")
        drop_hidden(high)
    simplify(low, count)
    low.vertex_groups.clear()
    move_onto(low, high)
    return low, loose, voxel_grid


def load_photo(path):
    """The pixels of a photo from the bottom up, and which of them show its subject
    before the plain background."""
    photo = bpy.data.images.load(path)
    wide, tall = photo.size
    pixels = np.empty(wide * tall * 4, np.float32)
    photo.pixels.foreach_get(pixels)
    pixels = pixels.reshape(tall, wide, 4)[:, :, :3]
    # The background gets darker toward the corners, and has no color.
    border = np.concatenate((pixels[-8:].reshape(-1, 3), pixels[:, :8].reshape(-1, 3)))
    light = np.median(border, axis=0)
    gray = pixels.mean(2)
    colored = np.abs((pixels - gray[:, :, None]) - (light - light.mean())).max(2) > 0.09
    # Light hair is neither colored nor dark, but has strands. Beside the outline only
    # one neighbor differs.
    beside = [np.roll(gray, way, axis) for axis in (0, 1) for way in (-3, 3)]
    strands = (np.abs(np.array(beside) - gray) > 0.06).sum(0) > 1
    strands[:3] = strands[-3:] = strands[:, :3] = strands[:, -3:] = False
    subject = colored | (gray < 0.45) | strands
    # A few stray pixels do not count.
    near = sum(np.roll(subject, (y, x), (0, 1)) for y in (-1, 0, 1) for x in (-1, 0, 1))
    return pixels, subject & (near > 6)


def bounds(subject):
    """The first and last row and column of the photo's subject."""
    rows = np.flatnonzero(subject.sum(1) > 3)
    columns = np.flatnonzero(subject.sum(0) > 3)
    return rows[0], rows[-1], columns[0], columns[-1]


def texture_spots(mesh, side):
    """The pixels of each triangle's corners on a texture `side` pixels wide."""
    triangles(mesh)
    uv = np.empty(len(mesh.loops) * 2, np.float32)
    mesh.uv_layers[0].uv.foreach_get("vector", uv)
    loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    return (uv.reshape(-1, 2)[loops.reshape(-1, 3)] % 1 * side).astype(int).clip(0, side - 1)


def owners(spots, shape):
    """Which triangle each pixel of a texture belongs to, or -1. The pixels right
    beside a triangle are its own too when no other one covers them."""
    owner = np.full(shape, -1, np.int32)
    start, end = spots.min(1), spots.max(1)
    first = (start - 1).clip(0)
    wide, high = (np.minimum(end + 2, (shape[1], shape[0])) - first).T
    for reach in (1.5, 0.1):
        for part in np.array_split(np.arange(len(spots)), len(spots) // 20000 + 1):
            index = np.repeat(part, (wide * high)[part])
            step = np.arange(len(index)) - np.repeat(
                np.cumsum((wide * high)[part]) - (wide * high)[part], (wide * high)[part]
            )
            pixel = first[index] + np.stack((step % wide[index], step // wide[index]), 1)
            inside = np.ones(len(index), bool)
            a, b, c = np.moveaxis(spots[part].astype(np.float32), 1, 0)
            u, v = b - a, c - a
            around = u[:, 0] * v[:, 1] - u[:, 1] * v[:, 0]
            for one, other in ((a, b), (b, c), (c, a)):
                way = other - one
                out = (
                    np.stack((-way[:, 1], way[:, 0]), 1) * np.where(around < 0, -1, 1)[:, None]
                )
                out /= np.linalg.norm(way, axis=1, keepdims=True).clip(1e-6)
                near = index - part[0]
                inside &= ((pixel - one[near]) * out[near]).sum(1) >= -reach
            inside &= ((pixel >= start[index] - 1) & (pixel <= end[index] + 1)).all(1)
            x, y = pixel[inside].T
            owner[y, x] = index[inside]
    return owner


def color_image(high):
    """The color texture of a generated object, its pixels, and the texture spot of each
    triangle's corners."""
    image = (
        Source(high.data.materials[0].node_tree)
        .socket("Base Color", "ShaderNodeRGB")
        .node.image
    )
    side = image.size[0]
    texture = np.empty(side * image.size[1] * 4, np.float32)
    image.pixels.foreach_get(texture)
    spots = texture_spots(high.data, side)
    return image, texture.reshape(image.size[1], side, 4), spots


def save_pixels(image, texture):
    image.pixels.foreach_set(texture.ravel())
    image.update()
    image.pack()


def match_photo(high, path, materials, height=None, skip=None):
    """Moves the colors of `high` to those of the photo it was made from, which the
    generator makes duller. The front of the object fills the photo's subject. Clothes
    of several `materials` are each off by another color. An object that has lost its
    top gives the `height` it had. The triangles that `skip` holds keep their colors."""
    pixels, subject = load_photo(path)
    bottom, upper, left, right = bounds(subject)
    mesh = high.data
    corners = positions(mesh)[triangles(mesh)]
    middles = corners.mean(1)
    facing = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    facing /= np.linalg.norm(facing, axis=1, keepdims=True).clip(1e-12)
    front = facing[:, 1] < -0.8
    if skip is not None:
        front &= ~skip
    front = np.flatnonzero(front)
    front = front[:: max(1, len(front) // 20000)]
    tree = BVHTree.FromPolygons(positions(mesh).tolist(), triangles(mesh).tolist())
    ahead = Vector((0, -1, 0))
    front = [
        i for i in front if tree.ray_cast(Vector(middles[i]) + ahead * 1e-3, ahead)[0] is None
    ]
    low, top = corners.min((0, 1)), corners.max((0, 1))
    top[2] = height or top[2]
    across = (middles[front, 0] - low[0]) / (top[0] - low[0])
    up = (middles[front, 2] - low[2]) / (top[2] - low[2])
    x = (left + across * (right - left)).astype(int)
    y = (bottom + up * (upper - bottom)).astype(int)
    wanted, inside = pixels[y, x], subject[y, x]

    image, texture, spots = color_image(high)
    spot = spots[front].mean(1).astype(int)
    had = texture[spot[:, 1], spot[:, 0], :3]
    had, wanted = had[inside], wanted[inside]
    if len(had) < 100:
        return
    # The outline and small features do not lie exactly over each other, so the worst
    # fitting points are left out, or the median counts.
    flat = texture.reshape(-1, 4)
    if not materials:
        rows = np.hstack((had, np.ones((len(had), 1))))
        keep = np.ones(len(had), bool)
        calm = 0.03 * len(had) * np.diag((1, 1, 1, 0.2))
        aim = np.vstack((np.eye(3), np.zeros(3)))
        for _ in range(5):
            a, b = rows[keep], wanted[keep]
            mix = np.linalg.solve(a.T @ a + calm, a.T @ b + calm @ aim)
            off = np.abs(rows @ mix - wanted).max(1)
            keep = off <= np.quantile(off, 0.7)
        flat[:, :3] = (np.hstack((flat[:, :3], np.ones((len(flat), 1)))) @ mix).clip(0, 1)
        return save_pixels(image, texture)
    # The same color can be off by another one on the boots than on the jacket, so the
    # place on the photo counts too.
    height = top[2] - low[2]

    def described(colors, places):
        return np.hstack((colors, 1.2 * places[:, [0, 2]] / height))

    seen = described(had, middles[front][inside])
    count = 48
    centers = seen[np.linspace(0, len(seen) - 1, count).astype(int)]
    for _ in range(20):
        group = np.linalg.norm(seen[:, None] - centers, axis=2).argmin(1)
        centers = np.array(
            [
                seen[group == k].mean(0) if (group == k).any() else centers[k]
                for k in range(count)
            ]
        )
    large = np.flatnonzero(np.bincount(group, minlength=count) > 0.002 * len(seen))
    moves = np.array([np.median(wanted[group == k] - had[group == k], axis=0) for k in large])
    # The generator is not further off than this. There the photo shows something else,
    # such as the trousers below a hem that is a little higher.
    near = np.linalg.norm(moves, axis=1) < 0.33
    if not near.any():
        return
    large, moves = large[near], moves[near]
    every = spots.mean(1).astype(int)
    all_seen = described(texture[every[:, 1], every[:, 0], :3], middles)
    shifts = []
    for part in np.array_split(np.arange(len(all_seen)), 32):
        away = ((all_seen[part][:, None] - centers[large]) ** 2).sum(2)
        share = np.exp(-(away - away.min(1, keepdims=True)) / (2 * 0.08**2))
        share /= share.sum(1, keepdims=True)
        shifts.append(share @ moves)
    owner = owners(spots, texture.shape[:2])
    owned = owner >= 0
    owned &= ~skip[owner]
    move = np.concatenate(shifts)[owner[owned]]
    texture[owned, :3] = (texture[owned, :3] + move).clip(0, 1)
    save_pixels(image, texture)


def head_in_photo(whole, body):
    """The top and the width of the head in the photo of the `whole` person, in shares
    of the height of the one in the photo of the `body`."""
    _, person = load_photo(whole)
    _, other = load_photo(body)
    bottom, upper, left, right = bounds(other)
    tall = upper - bottom
    top = bounds(person)[1]
    middle, reach = (left + right) // 2, (right - left) // 8
    # Below the ears may be a wider beard.
    rows = person[top - round(0.07 * tall) : top, middle - reach : middle + reach]
    return (top - bottom) / tall, max(
        np.ptp(np.flatnonzero(row)) for row in rows if row.any()
    ) / tall


def level_of(points, height, thick):
    """The least and the largest corner of the `points` around `height`, or None."""
    level = points[abs(points[:, 2] - height) < thick]
    return np.array((level.min(0), level.max(0))) if len(level) else None


def neck_of(points, low, high, flat):
    """The height between `low` and `high` where `points` are narrowest, and their
    corners there. `flat` looks only from the front, where a beard does not count."""
    thick = (high - low) / 40
    levels = [(z, level_of(points, z, thick)) for z in np.linspace(low, high, 60)]
    return min(
        (level for level in levels if level[1] is not None),
        key=lambda level: np.prod(np.ptp(level[1], axis=0)[: 1 if flat else 2]),
    )


def under_chin(points, low, high, least):
    """The height between `low` and `high` where the front of `points` goes back the
    most toward the neck, or None if that is not `least` far."""
    rows = np.linspace(low, high, 40)
    front = np.array(
        [
            points[abs(points[:, 2] - row) < 1.2 * (rows[1] - rows[0])][:, 1].min(
                initial=np.inf
            )
            for row in rows
        ]
    )
    way = front[:-4] - front[4:]
    way[~np.isfinite(way)] = 0
    return rows[way.argmax()] if way.max() > least else None


def take_off_head(high):
    """Cuts the plain head off the generated body, whose neck then ends in a flat cut.
    Returns its height, and which triangles are the skin of the neck, that of the hands,
    spots of skin on the clothes, and the clothes."""
    corners = positions(high.data)[triangles(high.data)]
    height = corners[:, :, 2].max()
    points = surface_points(corners, 0.002 * height)
    points = points[abs(points[:, 0]) < 0.08 * height]
    z, _ = neck_of(points, 0.84 * height, 0.93 * height, flat=False)
    central = points[abs(points[:, 0]) < 0.02 * height]
    z = min(z, under_chin(central, z - 0.06 * height, z + 0.01 * height, 0.015 * height) or z)
    cut(high, (Vector((0, 0, z)), Vector((0, 0, 1))), below=False, reach=0.2 * height)

    middles = positions(high.data)[triangles(high.data)].mean(1)
    _, texture, corner = color_image(high)
    has = texture[corner[:, :, 1], corner[:, :, 0], :3].mean(1)
    # In front the collar is open.
    top = (abs(middles[:, 0]) < 0.03 * height) & (
        abs(z - middles[:, 2] - 0.008 * height) < 0.007 * height
    )
    top &= middles[:, 1] < np.median(middles[top, 1])
    off = np.linalg.norm(has - np.median(has[top], axis=0), axis=1)
    # A dull sweater is nearly as pale as skin.
    chest = (abs(middles[:, 0]) < 0.07 * height) & (off > 0.1)
    chest &= abs(z - middles[:, 2] - 0.13 * height) < 0.03 * height
    cloth = np.median(has[chest], axis=0) if chest.any() else np.full(3, 9)
    skin = (off < 0.16) & (off < np.linalg.norm(has - cloth, axis=1))
    # Skin farther out than the neck is wide came through the collar.
    rim = middles[skin & (abs(z - middles[:, 2]) < 0.01 * height)][:, :2]
    rim = rim[np.hypot(*rim.T) < 0.07 * height]
    if not len(rim):
        raise Unfit("no neck shows above its clothes")
    center = np.median(rim, axis=0)
    wide = 1.3 * np.quantile(np.hypot(*(rim - center).T), 0.8)
    neck = skin & (np.hypot(*(middles[:, :2] - center).T) < wide)
    neck &= middles[:, 2] > z - 0.09 * height

    if not neck.any():
        raise Unfit("no neck shows above its clothes")

    tree = KDTree(len(middles))
    for index, middle in enumerate(middles.tolist()):
        tree.insert(middle, index)
    tree.balance()

    def around(marks, some, reach):
        """The share of the triangles near each of `some` that `marks` holds."""
        near = [[k for _, k, _ in tree.find_range(middles[i], reach * height)] for i in some]
        return np.array([marks[k].mean() for k in near])

    hands = hands_of(middles, has)
    # A single spot in the cloth or on the skin does not count.
    ends = middles[neck]
    some = np.flatnonzero(((middles >= ends.min(0)) & (middles <= ends.max(0))).all(1))
    neck[some] = around(neck.copy(), some, 0.006) > 0.5
    # The generator makes a body under the clothes too, which comes through in spots.
    cloth = ~skin & ~neck & ~hands
    spots = skin & ~neck & ~hands
    some = np.flatnonzero(spots)
    if len(some):
        spots[some] = around(skin & ~neck, some, 0.02) <= 0.7
    return z, neck, hands, spots, cloth


def cover(high, spots, cloth):
    """Gives the triangles that `spots` holds the color of the `cloth` around them, as
    far as it shows. Its hidden inner side has other colors, and so have the trousers
    behind the hem of a jacket."""
    corners = positions(high.data)[triangles(high.data)]
    middles = corners.mean(1)
    facing = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    facing /= np.linalg.norm(facing, axis=1, keepdims=True).clip(1e-12)
    surface = BVHTree.FromPolygons(positions(high.data).tolist(), triangles(high.data).tolist())
    around = KDTree(len(middles))
    for index, middle in enumerate(middles.tolist()):
        around.insert(middle, index)
    around.balance()
    image, texture, corner = color_image(high)
    has = texture[corner[:, :, 1], corner[:, :, 0], :3].mean(1)
    shows = {}

    def shown(index):
        if index not in shows:
            start = Vector(middles[index] + 1e-3 * facing[index])
            shows[index] = surface.ray_cast(start, Vector(facing[index]))[0] is None
        return shows[index]

    wanted = np.zeros((len(middles), 3), np.float32)
    painted = np.zeros(len(middles), bool)
    height = middles[:, 2].max()
    # A spot that shows has a mixed edge.
    wide = np.zeros(len(middles), bool)
    for index in np.flatnonzero(spots):
        if shown(index):
            near = around.find_range(middles[index], 0.004 * height)
            wide[[k for _, k, _ in near]] = True
    wide &= spots | cloth
    good = cloth & ~wide
    for index in np.flatnonzero(wide):
        near = sorted(
            around.find_range(middles[index], 0.03 * height), key=lambda found: found[2]
        )
        near = [k for _, k, _ in near if good[k]]
        ahead = (middles[near] - middles[index]) @ facing[index]
        near = (k for k, far in zip(near, ahead) if far > -0.004 * height and shown(k))
        near = list(itertools.islice(near, 12))
        if near:
            wanted[index] = np.median(has[near], axis=0)
            painted[index] = True
    owner = owners(corner, texture.shape[:2])
    mask = (owner >= 0) & painted[owner]
    texture[mask, :3] = wanted[owner[mask]]
    save_pixels(image, texture)


def hands_of(middles, has):
    """Which triangles of a person in a T-pose, with the colors `has`, are the skin of
    the hands, or of the whole arms if those are bare."""
    out = abs(middles[:, 0]) / abs(middles[:, 0]).max()
    hand = np.median(has[out > 0.88], axis=0)
    sleeve = np.median(has[(out > 0.6) & (out < 0.72)], axis=0)
    way = hand - sleeve
    if np.linalg.norm(way) < 0.06:
        return (out > 0.25) & (np.linalg.norm(has - hand, axis=1) < 0.16)
    # From the sleeve outward, the hand begins where the color is nearer to its own.
    marks = np.zeros(len(out), bool)
    like = (has - sleeve) @ way / (way @ way)
    for side in (middles[:, 0] >= 0, middles[:, 0] < 0):
        steps = np.arange(0.68, 0.88, 0.004)
        cuff = next(
            (at for at in steps if np.median(like[side & (abs(out - at) < 0.004)]) > 0.5), 0.8
        )
        marks |= side & (out > cuff)
    return marks


def join_necks(body, neck, hands, z, high, person):
    """Moves the head `high`, which was generated on its own and so has a face, to its
    place on the `body`, whose `neck` triangles end at the height `z`. The head's neck
    goes over that one and ends on its skin. The neck and the `hands` get its color."""
    top, wide = head_in_photo(person["photo"], person["body_photo"])
    corners = positions(high.data)[triangles(high.data)]
    tall = corners[:, :, 2].max()
    points = surface_points(corners, 0.004 * tall)
    levels = [(at, level_of(points, at, tall / 60)) for at in np.arange(0, tall, tall / 60)]
    widths = {at: np.ptp(level[:, 0]) for at, level in levels if level is not None}
    size = person["size"]
    scale = wide * size / max(width for at, width in widths.items() if at > 0.4 * tall)
    thin, level = neck_of(points, 0.08 * tall, 0.5 * tall, flat=True)
    # The photo's neck ends in shoulders, which are not needed.
    flares = [
        at for at, width in widths.items() if at < thin and width > 1.07 * np.ptp(level[:, 0])
    ]
    end = max(flares, default=0.01 * tall)
    # Below the chin the front goes back to the neck. The cut leans forward and down, so
    # that it passes under the chin.
    central = points[abs(points[:, 0] - level[:, 0].mean()) < 0.15 * np.ptp(level[:, 0])]
    chin = under_chin(central, end - 0.05 * tall, thin + 0.12 * tall, 0.05 * tall)
    lean = 0.0
    if chin is not None:
        front = central[abs(central[:, 2] - chin - 0.04 * tall) < 0.01 * tall][:, 1].min()
        ahead = level[1, 1] - 0.56 * np.ptp(level[:, 0]) - front
        lean = float(np.clip((end - chin + 0.01 * tall) / max(ahead, 0.02 * tall), 0, 0.8))

    # The backs of the necks lie on each other. In front may be a beard.
    old = positions(body.data)[triangles(body.data)][neck].reshape(-1, 3)
    rim = old[old[:, 2] > z - 0.015 * size]
    left, right = np.quantile(rim[:, 0], (0.02, 0.98))
    back = np.quantile(rim[:, 1], 0.98)
    move = np.array(((left + right) / 2, back, top * size))
    move -= np.array((level[:, 0].mean(), level[1, 1], tall)) * scale
    radius = np.array((0.5, 0.56)) * np.ptp(level[:, 0]) * scale
    middle = np.array(((left + right) / 2, back - radius[1]))

    # Under the jaw is a shadow, so the color comes from the side of the neck below it.
    image, texture, spots = color_image(high)
    middles = corners.mean(1)
    facing = np.cross(corners[:, 1] - corners[:, 0], corners[:, 2] - corners[:, 0])
    facing /= np.linalg.norm(facing, axis=1, keepdims=True).clip(1e-12)
    tree = BVHTree.FromPolygons(positions(high.data).tolist(), triangles(high.data).tolist())

    def colors(marks):
        """The colors of the triangles that `marks` holds and nothing hides, and where
        they are on the texture."""
        some = [
            k
            for k in np.flatnonzero(marks)[:: max(1, marks.sum() // 5000)]
            if tree.ray_cast(Vector(middles[k] + 1e-3 * facing[k]), Vector(facing[k]))[0]
            is None
        ]
        spot = spots[some].mean(1).astype(int)
        return texture[spot[:, 1], spot[:, 0], :3], spot

    side = (middles[:, 2] < thin) & (middles[:, 2] > thin - 0.12 * tall)
    side &= abs(middles[:, 0] - level[:, 0].mean()) > 0.35 * np.ptp(level[:, 0])
    has, spot = colors(side)
    skin = np.median(has, axis=0)
    color = (spot[np.linalg.norm(has - skin, axis=1).argmin()] + 0.5) / image.size[0]
    recolor(body, neck, skin)
    face = facing[:, 1] < -0.6
    face &= abs(middles[:, 0] - level[:, 0].mean()) < 0.3 * np.ptp(level[:, 0])
    face &= abs((middles[:, 2] - thin) / (tall - thin) - 0.55) < 0.2
    # The bright half, without the eyes, a beard and hair.
    has, _ = colors(face)
    light = has.sum(1)
    dark, shine = np.quantile(light, (0.5, 0.9))
    face = np.median(has[(light > dark) & (light < shine)], axis=0)
    recolor(body, hands, 0.3 * skin + 0.7 * face)

    set_positions(high.data, (positions(high.data) * scale + move).astype(np.float32))
    end = end * scale + move[2]
    low = min(z - 0.035 * size, end - 0.01 * size)
    plane = Vector((*middle, end)), Vector((0, -lean, 1)).normalized()

    # The old neck shrinks until it is inside the new one, as far as that goes down.
    co = positions(body.data)
    inside = np.unique(triangles(body.data)[neck])
    way = (co[inside, :2] - middle) / radius
    far = np.linalg.norm(way, axis=1, keepdims=True)
    above = co[inside, 2:] - low - lean * (co[inside, 1:2] - middle[1])
    share = (above / (0.006 * size)).clip(0, 1)
    co[inside, :2] += share * np.minimum(0.9 / far.clip(1e-6) - 1, 0) * way * radius
    set_positions(body.data, co)
    tree = BVHTree.FromPolygons(co.tolist(), triangles(body.data).tolist())

    cut(high, plane, below=True)
    own = BVHTree.FromPolygons(positions(high.data).tolist(), triangles(high.data).tolist())

    # A smooth piece from the neck of the head down to the skin of the body.
    angles = np.linspace(0, 2 * np.pi, 64, endpoint=False)
    ways = np.stack((np.cos(angles), np.sin(angles)), 1) * radius

    def ring(height, tree, inward, least, most, deeper):
        """Points around the middle on the surface that `tree` holds."""
        shares = []
        for x, y in ways:
            out = Vector((x, y, 0))
            start = Vector((*middle, height + lean * y))
            if inward:
                distance = tree.ray_cast(start + 1.6 * out, -out)[3]
                share = None if distance is None else 1.6 - distance / out.length
            else:
                distance = tree.ray_cast(start, out)[3]
                share = None if distance is None else distance / out.length
            shares.append(1 if share is None else min(max(share, least), most))
        shares = np.array([np.median(np.roll(shares, 3 - k)[:7]) for k in range(len(shares))])
        around = ways * (shares[:, None] - deeper)
        return np.column_stack((middle + around, height + lean * ways[:, 1]))

    first = ring(end + 0.002 * size, own, True, 0.85, 1.12, 0.01)
    last = ring(low, tree, False, 0.7, 1.35, 0.03)
    add_tube(high, [first + (0, 0, 0.004 * size), first, last], color)


def add_tube(obj, rings, color):
    """Adds a closed tube through the `rings` of points to `obj`, with the color at
    `color` on the texture."""
    edit = bmesh.new()
    edit.from_mesh(obj.data)
    rows = [[edit.verts.new(point) for point in ring] for ring in rings]
    faces = [edit.faces.new(rows[0]), edit.faces.new(rows[-1][::-1])]
    for upper, lower in zip(rows, rows[1:]):
        for k in range(len(upper)):
            faces.append(edit.faces.new((upper[k - 1], lower[k - 1], lower[k], upper[k])))
            faces[-1].smooth = True
    for face in faces:
        for loop in face.loops:
            loop[edit.loops.layers.uv.active].uv = color
    bmesh.ops.triangulate(edit, faces=faces)
    edit.to_mesh(obj.data)
    edit.free()


def recolor(high, marks, color):
    """Moves the color of the triangles that `marks` holds to `color`."""
    image, texture, spots = color_image(high)
    has = texture[spots[marks][:, :, 1], spots[marks][:, :, 0], :3].mean(1)
    owner = owners(spots, texture.shape[:2])
    mask = (owner >= 0) & marks[owner]
    texture[mask, :3] = (texture[mask, :3] + color - np.median(has, axis=0)).clip(0, 1)
    save_pixels(image, texture)


def cut(obj, plane, below, reach=math.inf):
    """Removes what is `below` the `plane`, a point and a normal, or else above it, and
    closes the rest with a flat face. What is further than `reach` from the middle on X,
    such as a raised thumb, stays."""
    edit = bmesh.new()
    edit.from_mesh(obj.data)

    def near(part):
        points = [part] if isinstance(part, bmesh.types.BMVert) else part.verts
        return all(abs(point.co.x) < reach for point in points)

    parts = [part for part in edit.verts[:] + edit.edges[:] + edit.faces[:] if near(part)]
    bmesh.ops.bisect_plane(
        edit,
        geom=parts,
        plane_co=plane[0],
        plane_no=plane[1],
        clear_inner=below,
        clear_outer=not below,
    )
    rim = [
        e
        for e in edit.edges
        if e.is_boundary and all(abs((v.co - plane[0]).dot(plane[1])) < 1e-4 for v in e.verts)
    ]
    bmesh.ops.triangle_fill(edit, edges=rim, use_beauty=True)
    bmesh.ops.triangulate(edit, faces=edit.faces)
    edit.to_mesh(obj.data)
    edit.free()


def only(obj, marks):
    """A copy of `obj` with only the triangles that `marks` holds."""
    part = obj.copy()
    part.data = obj.data.copy()
    bpy.context.scene.collection.objects.link(part)
    edit = bmesh.new()
    edit.from_mesh(part.data)
    edit.faces.ensure_lookup_table()
    gone = [edit.faces[i] for i in np.flatnonzero(~marks)]
    bmesh.ops.delete(edit, geom=gone, context="FACES")
    edit.to_mesh(part.data)
    edit.free()
    return part


# What the search for parts of a person raises when a part is not there.
ODD_SHAPE = (Unfit, ValueError, IndexError)


def unfit(size, why):
    """The report of a person who is rejected before anything is made of them."""
    shares = dict.fromkeys(("loose", "missing", "made_up", "unpainted"), 0.0)
    return {"size": [size] * 3, "triangles": [0], "open_edges": 0, **shares, "unfit": str(why)}


def make_prop(job):
    """Writes `prop.glb` and `review.png`, and returns the measurements that
    decide whether the prop is good."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    folder, name, size = Path(job["folder"]), job["name"], job["size"]

    high = import_generated(job["generated"], size)
    if high is None:
        return None
    person = job["person"]
    if person:
        head_high = import_generated(person["head"], 1)
        if head_high is None:
            return None
        # The head's place is known in shares of the body's height.
        person["size"] = positions(high.data)[:, 2].max()
        try:
            find_joints(high.data)
            z, neck, hands, spots, cloth = take_off_head(high)
            match_photo(
                high, person["photo"], materials=True, height=person["size"], skip=neck | hands
            )
            cover(high, spots, cloth)
            match_photo(head_high, person["head_photo"], materials=False)
            join_necks(high, neck, hands, z, head_high, person)
        except ODD_SHAPE as why:
            return unfit(size, why)
    corners = positions(high.data)[triangles(high.data)]
    count = round(job["triangles"] * (1 - HEAD_TRIANGLES)) if person else job["triangles"]
    fine = (lambda points: abs(points[:, 0]) > 0.4 * size) if person else None
    low, loose, voxel_grid = make_low(high, corners, size, count, f"{name}_LOD0", fine)
    voxel = voxel_grid[1]
    head = None
    if person:
        own = positions(head_high.data)[triangles(head_high.data)]
        head_size = float(np.ptp(own, axis=(0, 1)).max())
        on_top, head_loose, _ = make_low(
            head_high, own, head_size, job["triangles"] - count, "head"
        )
        head = np.arange(len(low.data.polygons) + len(on_top.data.polygons)) >= len(
            low.data.polygons
        )
        loose = max(loose, head_loose)
        activate(on_top, low)
        bpy.ops.object.join()
    density = job["texture_density"]
    texture = job["texture"] or 1024
    unwrap(low, texture, head)
    if density and not job["texture"]:
        texture = texture_size(low.data, density)
        unwrap(low, texture, head)
    smoothest = PERSON_ROUGHNESS if person else 0.0
    pairs = [(high, low)]
    if person:
        # On their own, so that the collar leaves no color on the beard.
        pairs = [(high, only(low, ~head)), (head_high, only(low, head))]
    unpainted = bake_textures(pairs, low, name, texture, size, smoothest)
    if person:
        for _, part in pairs:
            bpy.data.objects.remove(part)
        activate(head_high, high)
        bpy.ops.object.join()

    seen = visible_points(corners, voxel_grid)
    made = positions(low.data)[triangles(low.data)]
    missing = far_share(seen, low.data, FAR * size)
    made_up = far_share(surface_points(made, voxel), high.data, FAR * size)

    levels = [low]
    for level in range(1, job["lods"]):
        simpler = low.copy()
        simpler.data = low.data.copy()
        simpler.name = simpler.data.name = f"{name}_LOD{level}"
        scene.collection.objects.link(simpler)
        # Triangles without an area stop the simplification early, so shake
        # the corners a little.
        co = positions(simpler.data)
        shake = np.random.default_rng(level).normal(0, voxel / 10, co.shape)
        set_positions(simpler.data, (co + shake).astype(np.float32))
        simplify(simpler, job["triangles"] // 2**level)
        move_onto(simpler, high)
        smooth(simpler)
        levels.append(simpler)
    # Loose parts of the generated object counted for its size.
    place([level.data for level in levels], size, upright=bool(person))
    width, depth, height = np.ptp(positions(low.data), axis=0).tolist()
    rows = [render_views(low, REVIEW_VIEWS)]
    for level in levels:
        mirror(level.data)
    moving = {}
    if person:
        try:
            skeleton, actions, moving["motion"] = rig(low)
            levels.append(skeleton)
            rows.append(render_poses(low, skeleton, actions))
            # The bones are saved as they are now, so that the person stands in the
            # editor too.
            play(skeleton, actions["idle"])
            scene.frame_set(0)
        except ODD_SHAPE as why:
            moving["unfit"] = str(why)
    save_review(rows, folder / "review.png")
    activate(*reversed(levels))
    bpy.ops.export_scene.gltf(
        filepath=str(folder / "prop.glb"),
        use_selection=True,
        export_format="GLB",
        export_image_format="AUTO",
        export_tangents=True,
        export_rest_position_armature=False,
        export_animations=bool(person),
        export_animation_mode="ACTIONS",
    )
    levels = [level for level in levels if level.type == "MESH"]
    return {
        "size": [width, height, depth],
        "triangles": [len(triangles(level.data)) for level in levels],
        "open_edges": sum(open_edges(level.data) for level in levels),
        "loose": loose,
        "missing": missing,
        "made_up": made_up,
        "unpainted": unpainted,
        "texture_density": texture_density(low.data, texture),
        **moving,
    }


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = make_prop(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished prop", report, flush=True)


main()
