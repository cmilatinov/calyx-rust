"""Turns a generated 3D object into a prop: `calyx_gen` runs this in Blender.

The generated mesh has open edges, single-sheet walls and hidden inner faces,
so simplifying it directly tears it. This fills it into one solid on a voxel
grid, simplifies the solid, moves it back onto the generated surface and bakes
that surface's textures onto it. Everything runs on the CPU.

usage: blender --background --python prop.py -- job.json
"""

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
    bpy.ops.import_scene.gltf(filepath=path)
    meshes = [o for o in bpy.context.scene.objects if o.type == "MESH"]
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


def place(meshes, size):
    """Scales the first mesh to `size` and centers its base on the origin. The
    others move with it."""
    co = positions(meshes[0])
    low, top = co.min(0), co.max(0)
    base = [(low[0] + top[0]) / 2, (low[1] + top[1]) / 2, low[2]]
    for mesh in meshes:
        set_positions(mesh, (positions(mesh) - base) * (size / (top - low).max()))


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


def solid_mesh(corners, size):
    """The surface filled into one solid. Returns its mesh, the share of its
    surface that was in loose parts and is dropped, and the voxel grid."""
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


def unwrap(obj, texture):
    """Unwraps `obj` with room between the parts for a `texture` pixels wide."""
    if not obj.data.uv_layers:
        obj.data.uv_layers.new(name="UVMap")
    activate(obj)
    smooth(obj)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(60), island_margin=6 / texture)
    bpy.ops.object.mode_set(mode="OBJECT")


def bake_textures(high, low, name, texture, size, smoothest=0.0):
    """Bakes color, normal, and roughness with metalness from `high`, and gives
    `low` a material with them. No roughness is below `smoothest`. Returns the
    share that got no color."""
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    low.data.materials.clear()
    low.data.materials.append(material)
    nodes, links = material.node_tree.nodes, material.node_tree.links
    images = {}
    for kind in ("color", "normal", "roughness_metalness"):
        image = bpy.data.images.new(f"{name}_{kind}", texture, texture, is_data=kind != "color")
        images[kind] = nodes.new("ShaderNodeTexImage")
        images[kind].image = image

    source = high.data.materials[0].node_tree
    shader = next(n for n in source.nodes if n.type == "BSDF_PRINCIPLED")
    output = next(n for n in source.nodes if n.type == "OUTPUT_MATERIAL")
    emission = source.nodes.new("ShaderNodeEmission")

    def socket(input_name, kind):
        """What feeds an input of the generated material."""
        found = shader.inputs[input_name]
        if found.is_linked:
            return found.links[0].from_socket
        node = source.nodes.new(kind)
        node.outputs[0].default_value = found.default_value
        return node.outputs[0]

    scene = bpy.context.scene
    scene.cycles.samples = 4
    settings = scene.render.bake
    settings.use_selected_to_active = True
    # Far enough to start outside a thin layer the simplified mesh cuts through,
    # near enough to miss a wire beside it.
    settings.cage_extrusion = 0.008 * size
    settings.max_ray_distance = 0.024 * size
    settings.margin = 16

    def bake(pass_type, kind):
        nodes.active = images[kind]
        activate(high, low)
        bpy.ops.object.bake(type=pass_type)
        if kind == "normal":
            face_outward(images[kind].image)
        images[kind].image.pack()

    bake("NORMAL", "normal")
    source.links.new(emission.outputs[0], output.inputs[0])
    source.links.new(socket("Base Color", "ShaderNodeRGB"), emission.inputs[0])
    bake("EMIT", "color")
    combine = source.nodes.new("ShaderNodeCombineColor")
    combine.inputs[0].default_value = 1
    limit = source.nodes.new("ShaderNodeMath")
    limit.operation = "MAXIMUM"
    limit.inputs[1].default_value = smoothest
    source.links.new(socket("Roughness", "ShaderNodeValue"), limit.inputs[0])
    source.links.new(limit.outputs[0], combine.inputs[1])
    source.links.new(socket("Metallic", "ShaderNodeValue"), combine.inputs[2])
    source.links.new(combine.outputs[0], emission.inputs[0])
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
    return unpainted_share(low, images["roughness_metalness"].image)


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
    where it found something. One look at each triangle's middle is enough."""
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
    return float(area[red[y, x] < 0.5].sum() / area.sum())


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
    corners = positions(high.data)[triangles(high.data)]
    mesh, loose, voxel_grid = solid_mesh(corners, size)
    voxel = voxel_grid[1]
    low = bpy.data.objects.new(f"{name}_LOD0", mesh)
    scene.collection.objects.link(low)
    mesh.name = low.name
    simplify(low, job["triangles"])
    move_onto(low, high)
    density = job["texture_density"]
    texture = job["texture"] or 1024
    unwrap(low, texture)
    if density and not job["texture"]:
        texture = texture_size(low.data, density)
        unwrap(low, texture)
    smoothest = PERSON_ROUGHNESS if job["clips"] else 0.0
    unpainted = bake_textures(high, low, name, texture, size, smoothest)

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
    place([level.data for level in levels], size)
    width, depth, height = low.dimensions
    rows = [render_views(low, REVIEW_VIEWS)]
    for level in levels:
        mirror(level.data)
    person = {}
    if job["clips"]:
        try:
            skeleton, actions, person["motion"] = rig(low, job["clips"])
            levels.append(skeleton)
            rows.append(render_poses(low, skeleton, actions))
            # The bones are saved as they are now, so that the person stands in the
            # editor too.
            play(skeleton, actions["idle"])
            scene.frame_set(0)
        except Unfit as why:
            person["unfit"] = str(why)
    save_review(rows, folder / "review.png")
    activate(*reversed(levels))
    bpy.ops.export_scene.gltf(
        filepath=str(folder / "prop.glb"),
        use_selection=True,
        export_format="GLB",
        export_image_format="AUTO",
        export_tangents=True,
        export_rest_position_armature=False,
        export_animations=bool(job["clips"]),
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
        **person,
    }


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = make_prop(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished prop", report, flush=True)


main()
