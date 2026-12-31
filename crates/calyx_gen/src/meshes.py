"""Helpers for the scripts that work on one object, put in front of `prop.py`,
`build.py` and `measure.py`."""

import json
import math
import sys
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector
from mathutils.bvhtree import BVHTree

# The smallest texture still shows more than single pixels up close, and the
# generated one is not larger than the largest.
SMALLEST_TEXTURE = 128
LARGEST_TEXTURE = 2048
REVIEW_VIEWS = [(0, -1, 0.35), (0, 1, 0.35), (1, 0, 0.35), (0, -0.01, 1)]
REVIEW_PIXELS = 640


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


def import_generated(path, size, tilt):
    """The generated object as one mesh, leaned back by `tilt` degrees, `size` meters
    along its longest side and standing on the origin."""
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
    high.data.transform(Matrix.Rotation(math.radians(-tilt), 4, "X"))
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


def mirror(mesh):
    """Mirrors the finished `mesh` on X, faces still out. Calyx reads the points
    of a GLB unchanged into its left-handed space, which mirrors them back. The
    front stays the front, and the baked normals stay right, since they follow
    the texture's directions on the mesh."""
    set_positions(mesh, positions(mesh) * np.array((-1, 1, 1), np.float32))
    mesh.flip_normals()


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
    mesh.uv_layers.active.uv.foreach_get("vector", uv)
    mesh.calc_loop_triangles()
    loops = np.empty(len(mesh.loop_triangles) * 3, np.int32)
    mesh.loop_triangles.foreach_get("loops", loops)
    a, b, c = uv.reshape(-1, 2)[loops.reshape(-1, 3)].transpose(1, 0, 2)
    (ux, uy), (vx, vy) = (b - a).T, (c - a).T
    return texture * math.sqrt(np.abs(ux * vy - uy * vx).sum() / 2 / surface_area(mesh))


def open_edges(mesh):
    edit = bmesh.new()
    edit.from_mesh(mesh)
    count = sum(not edge.is_manifold for edge in edit.edges)
    edit.free()
    return count


def render_review(low, path, ways=REVIEW_VIEWS, pixels=REVIEW_PIXELS):
    """The prop from each of `ways`, four side by side."""
    scene = bpy.context.scene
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
    for obj in scene.objects:
        obj.hide_render = obj.type == "MESH" and obj is not low
    scene.render.resolution_x = scene.render.resolution_y = pixels
    scene.cycles.samples = 16
    scene.cycles.use_denoising = True
    scene.view_settings.view_transform = "Standard"
    middle = Vector((0, 0, low.dimensions.z / 2))
    radius = low.dimensions.length / 2
    camera.data.clip_start = radius / 100
    # Far enough for the 33 degrees the camera sees.
    distance = radius / math.sin(camera.data.angle / 2) * 1.02
    views = []
    for way in ways:
        camera.location = middle + Vector(way).normalized() * distance
        camera.rotation_euler = (middle - camera.location).to_track_quat("-Z", "Y").to_euler()
        scene.render.filepath = str(path.with_name("view.png"))
        bpy.ops.render.render(write_still=True)
        view = bpy.data.images.load(scene.render.filepath)
        shown = np.empty(pixels * pixels * 4, np.float32)
        view.pixels.foreach_get(shown)
        bpy.data.images.remove(view)
        views.append(shown.reshape(pixels, pixels, 4))
    # The first row of an image is its lowest one.
    rows = [np.hstack(views[i : i + 4]) for i in range(0, len(views), 4)]
    sheet = np.vstack(rows[::-1])
    image = bpy.data.images.new("review", sheet.shape[1], sheet.shape[0])
    image.pixels.foreach_set(sheet.ravel())
    image.filepath_raw = str(path)
    image.file_format = "PNG"
    image.save()


def show_textures(material, nodes_of):
    """Links the baked textures to the shader of `material`. `nodes_of` has the
    image node of each kind."""
    nodes, links = material.node_tree.nodes, material.node_tree.links
    shader = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
    links.new(nodes_of["color"].outputs[0], shader.inputs["Base Color"])
    normal = nodes.new("ShaderNodeNormalMap")
    links.new(nodes_of["normal"].outputs[0], normal.inputs["Color"])
    links.new(normal.outputs[0], shader.inputs["Normal"])
    split = nodes.new("ShaderNodeSeparateColor")
    links.new(nodes_of["roughness_metalness"].outputs[0], split.inputs[0])
    links.new(split.outputs[1], shader.inputs["Roughness"])
    links.new(split.outputs[2], shader.inputs["Metallic"])


def export(levels, path):
    """Writes the finished levels as one GLB, the detailed one first."""
    activate(*reversed(levels))
    bpy.ops.export_scene.gltf(
        filepath=str(path),
        use_selection=True,
        export_format="GLB",
        export_image_format="AUTO",
        export_tangents=True,
    )


