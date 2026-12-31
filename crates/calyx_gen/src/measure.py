"""Photographs an object straight from every side with rulers over it, to build
a clean one from: `calyx_gen` runs this in Blender."""

PIXELS = 1300
# Each picture: where the camera is, and the share of the object that is cut
# away in front of it.
VIEWS = {
    "front": ((0, -1, 0), 0),
    "back": ((0, 1, 0), 0),
    "left": ((1, 0, 0), 0),
    "right": ((-1, 0, 0), 0),
    "top": ((0, 0, 1), 0),
    "bottom": ((0, 0, -1), 0),
    "cut_side": ((1, 0, 0), 0.5),
    "cut_front": ((0, -1, 0), 0.5),
    "cut_top": ((0, 0, 1), 0.4),
}


def flat(name, color):
    material = bpy.data.materials.new(name)
    material.diffuse_color = color
    return material


def step_of(span):
    """A round distance between two lines, so that about 40 fit into `span`."""
    unit = 10 ** math.floor(math.log10(span / 40))
    return next(unit * m for m in (1, 2, 5, 10) if unit * m * 45 >= span)


def rulers(axes, middle, span, colors):
    """Lines and numbers in the picture's plane. `axes` are the directions to
    the right and up in the picture."""
    step, half = step_of(span), span / 2
    points, faces, slots, labels = [], [], [], []
    for way, axis in enumerate(axes):
        index = max(range(3), key=lambda i: abs(axis[i]))
        sign = 1 if axis[index] > 0 else -1
        first = math.ceil((middle[index] - half) / step)
        for number in range(first, math.floor((middle[index] + half) / step) + 1):
            at = (number * step - middle[index]) * sign
            strong = number % 5 == 0
            wide = span / PIXELS * (1.1 if strong else 0.45)
            corners = [(at - wide, -half), (at + wide, -half), (at + wide, half), (at - wide, half)]
            if way == 1:
                corners = [(v, u) for u, v in corners[::-1]]
            faces.append(range(len(points), len(points) + 4))
            points += [(u, v, 0) for u, v in corners]
            slots.append(0 if strong else 1)
            if strong:
                text = f"{'xyz'[index]} {number * step:.4g}"
                labels.append((text, (at + wide * 3, half * 0.965) if way == 0 else (-half * 0.995, at + wide * 3)))
    mesh = bpy.data.meshes.new("rulers")
    mesh.from_pydata(points, [], [list(face) for face in faces])
    for color in colors[:2]:
        mesh.materials.append(color)
    mesh.polygons.foreach_set("material_index", slots)
    made = [bpy.data.objects.new("rulers", mesh)]
    for text, at in labels:
        font = bpy.data.curves.new("label", "FONT")
        font.body, font.size = text, span * 0.016
        font.materials.append(colors[2])
        label = bpy.data.objects.new("label", font)
        label.location = (*at, 0)
        label.parent = made[0]
        made.append(label)
    return made


def measure(job):
    """Writes `rough.glb` and the pictures, and returns the object's size."""
    bpy.ops.wm.read_factory_settings(use_empty=True)
    folder, size = Path(job["folder"]), job["size"]
    obj = import_generated(job["object"], size, job["tilt"])
    if obj is None:
        return None
    obj.data.transform(Matrix.Rotation(math.radians(job["turn"]), 4, "Z"))
    place([obj.data], size)
    activate(obj)
    bpy.ops.export_scene.gltf(filepath=str(folder / "rough.glb"), use_selection=True, export_format="GLB")

    scene = bpy.context.scene
    scene.render.engine = "BLENDER_WORKBENCH"
    scene.display.shading.light = "STUDIO"
    scene.display.shading.color_type = "TEXTURE"
    scene.display.shading.show_cavity = True
    scene.display.shading.show_specular_highlight = False
    scene.display_settings.display_device = "sRGB"
    scene.view_settings.view_transform = "Standard"
    scene.display.shading.background_type = "WORLD"
    scene.world = bpy.data.worlds.new("white")
    scene.world.color = (0.9, 0.9, 0.9)
    scene.render.resolution_x = scene.render.resolution_y = PIXELS
    camera = bpy.data.objects.new("camera", bpy.data.cameras.new("camera"))
    scene.collection.objects.link(camera)
    scene.camera = camera
    colors = [flat("strong", (0.8, 0, 0, 1)), flat("light", (1, 0.35, 0.35, 1)), flat("text", (0, 0, 0.6, 1))]
    co = positions(obj.data)
    low, top = co.min(0), co.max(0)
    middle, sides = Vector(((low + top) / 2).tolist()), top - low
    span = float(sides.max()) * 1.12
    camera.data.type, camera.data.ortho_scale = "ORTHO", span
    camera.data.clip_end = span * 4
    for name, (way, share) in VIEWS.items():
        way = Vector(way)
        index = max(range(3), key=lambda i: abs(way[i]))
        # The rulers are right in front of what is left of the object.
        plane = middle + way * float(sides[index]) * (0.5 - share)
        # From above and below, x still grows to the right.
        level = (math.pi if way.z < 0 else 0, 0, 0)
        turned = (-way).to_track_quat("-Z", "Y").to_euler()
        camera.rotation_euler = level if way.z else turned
        near = span * 0.01
        camera.location = plane + way * near * 2
        camera.data.clip_start = near / 2
        bpy.context.view_layer.update()
        view = camera.matrix_world.to_3x3()
        lines = rulers((view.col[0], view.col[1]), middle, span, colors)
        lines[0].matrix_world = Matrix.Translation(plane + way * near) @ view.to_4x4()
        for line in lines:
            scene.collection.objects.link(line)
        scene.render.filepath = str(folder / f"{name}.png")
        bpy.ops.render.render(write_still=True)
        for line in lines:
            bpy.data.objects.remove(line)
    width, depth, height = obj.dimensions
    return {"size": [width, height, depth]}


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = measure(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished measure", report, flush=True)


main()
