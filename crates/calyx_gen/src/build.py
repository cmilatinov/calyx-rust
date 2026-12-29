"""Builds an object from an asset's own script: `calyx_gen` runs this in Blender.

It runs the script, takes away what no one can see, puts all parts on one
texture and measures the result. Everything runs on the CPU.
"""

# Part of the light that a corner of the darkest crease keeps in the color.
DARKEST = 0.45
# The four corners, and below them the front, back, left side and top.
VIEWS = [(1, -1.3, 0.5), (-1, -1.3, 0.5), (1, 1.3, 0.5), (-1, 1.3, 0.5), (0, -1, 0.1), (0, 1, 0.1), (1, 0, 0.1), (0, -0.01, 1)]
PIXELS = 900


def directions(count):
    """`count` directions, spread evenly."""
    found = []
    for i in range(count):
        z, a = 1 - 2 * (i + 0.5) / count, i * 2.39996
        side = math.sqrt(1 - z * z)
        found.append(Vector((side * math.cos(a), side * math.sin(a), z)))
    return found


def open_parts(parts):
    """The parts with a hole, which would be seen through."""
    found = []
    for part in parts:
        count = open_edges(part.data)
        if count:
            found.append(f"{part['line']} ({count} edges)")
    return sorted(set(found))


def take_away_hidden(made, everything):
    """Removes the triangles of `made` that cannot be seen from outside. Returns
    how many, and the parts whose inside can be seen."""
    whole = bmesh.new()
    for part in everything:
        whole.from_mesh(part.data)
    tree = BVHTree.FromBMesh(whole)
    whole.free()
    ways = directions(90)
    room = 4e-4

    def seen(points, normal):
        return any(
            way.dot(normal) > 0.05 and tree.ray_cast(point + normal * room, way)[0] is None
            for point in points
            for way in ways
        )

    few = [(1 / 3, 1 / 3), (0.9, 0.05), (0.05, 0.9), (0.05, 0.05)]
    many = few + [(0.45, 0.45), (0.1, 0.45), (0.45, 0.1), (0.7, 0.15), (0.15, 0.7), (0.15, 0.15)]
    hidden, inside_out = 0, set()
    for part in made:
        edit = bmesh.new()
        edit.from_mesh(part.data)
        gone, wrong, whole_area = [], 0, sum(face.calc_area() for face in edit.faces)
        for face in edit.faces:
            a, b, c = (v.co for v in face.verts)
            big = max((a - b).length, (b - c).length, (c - a).length) > 0.12
            points = [a * u + b * v + c * (1 - u - v) for u, v in (many if big else few)]
            if not seen(points, face.normal):
                gone.append(face)
                if seen(points, -face.normal):
                    wrong += face.calc_area()
        # The tip of a cone is thinner than the test's distance from the face.
        if wrong > 0.05 * whole_area:
            inside_out.add(part["line"])
        hidden += len(gone)
        bmesh.ops.delete(edit, geom=gone, context="FACES")
        edit.to_mesh(part.data)
        edit.free()
    return hidden, sorted(inside_out)


def triangulate(mesh):
    edit = bmesh.new()
    edit.from_mesh(mesh)
    bmesh.ops.triangulate(edit, faces=edit.faces, quad_method="BEAUTY")
    edit.to_mesh(mesh)
    edit.free()


def join(parts, name):
    activate(*parts)
    whole = parts[-1]
    bpy.ops.object.join()
    whole.name = whole.data.name = name
    return whole


def shade(part):
    """Smooth across gentle edges and sharp across the others, with the light of
    a bevel on the bevel and not on the faces beside it."""
    mesh = part.data
    mesh.shade_smooth()
    mesh.set_sharp_from_angle(angle=math.radians(part["crease"]))
    activate(part)
    modifier = part.modifiers.new("light", "WEIGHTED_NORMAL")
    modifier.keep_sharp = True
    bpy.ops.object.modifier_apply(modifier=modifier.name)


def unwrap_onto(low, texture):
    """Gives `low` a new layout for all its parts. The bake reads the old ones."""
    layer = low.data.uv_layers.get("baked") or low.data.uv_layers.new(name="baked", do_init=False)
    low.data.uv_layers.active = layer
    activate(low)
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(60), island_margin=3 / texture)
    bpy.ops.object.mode_set(mode="OBJECT")


def bake_paint(low, name, texture, size):
    """Bakes the paint of all parts onto one texture each for color, normal, and
    roughness with metalness, and leaves `low` with one material."""
    images = {
        kind: bpy.data.images.new(f"{name}_{kind}", texture, texture, is_data=kind != "color")
        for kind in ("color", "normal", "roughness_metalness")
    }
    scene = bpy.context.scene
    # The ground darkens what is close to it.
    bpy.ops.mesh.primitive_plane_add(size=size * 8)
    ground = bpy.context.object
    targets, outputs = [], []
    for material in low.data.materials:
        tree = material.node_tree
        nodes, links = tree.nodes, tree.links
        shader = next(n for n in nodes if n.type == "BSDF_PRINCIPLED")
        output = next(n for n in nodes if n.type == "OUTPUT_MATERIAL")

        def socket(input_name, kind):
            found = shader.inputs[input_name]
            if found.is_linked:
                return found.links[0].from_socket
            node = nodes.new(kind)
            node.outputs[0].default_value = found.default_value
            return node.outputs[0]

        color = socket("Base Color", "ShaderNodeRGB")
        if material.get("made"):
            crease = nodes.new("ShaderNodeAmbientOcclusion")
            crease.samples = 16
            crease.inputs["Distance"].default_value = 0.11 * size
            light = nodes.new("ShaderNodeMapRange")
            light.inputs["To Min"].default_value = DARKEST
            links.new(crease.outputs["AO"], light.inputs["Value"])
            shaded = nodes.new("ShaderNodeVectorMath")
            shaded.operation = "SCALE"
            links.new(color, shaded.inputs[0])
            links.new(light.outputs[0], shaded.inputs["Scale"])
            color = shaded.outputs[0]
        combine = nodes.new("ShaderNodeCombineColor")
        combine.inputs[0].default_value = 1
        links.new(socket("Roughness", "ShaderNodeValue"), combine.inputs[1])
        links.new(socket("Metallic", "ShaderNodeValue"), combine.inputs[2])
        emission = nodes.new("ShaderNodeEmission")
        target = nodes.new("ShaderNodeTexImage")
        targets.append((nodes, target))
        outputs.append((links, output, emission, {"color": color, "roughness_metalness": combine.outputs[0]}))

    settings = scene.render.bake
    settings.use_selected_to_active = False
    settings.margin = 6

    def bake(pass_type, kind, samples):
        scene.cycles.samples = samples
        for nodes, target in targets:
            target.image = images[kind]
            nodes.active = target
        activate(low)
        bpy.ops.object.bake(type=pass_type)
        images[kind].pack()

    bake("NORMAL", "normal", 1)
    for kind, samples in (("color", 24), ("roughness_metalness", 1)):
        for links, output, emission, feeds in outputs:
            links.new(feeds[kind], emission.inputs[0])
            links.new(emission.outputs[0], output.inputs[0])
        bake("EMIT", kind, samples)
    bpy.data.objects.remove(ground)

    for layer in [layer.name for layer in low.data.uv_layers if layer.name != "baked"]:
        low.data.uv_layers.remove(low.data.uv_layers[layer])
    low.data.uv_layers[0].name = "UVMap"
    low.data.materials.clear()
    material = bpy.data.materials.new(name)
    material.use_nodes = True
    shown = {kind: material.node_tree.nodes.new("ShaderNodeTexImage") for kind in images}
    for kind, node in shown.items():
        node.image = images[kind]
    show_textures(material, shown)
    low.data.materials.append(material)
    low.data.polygons.foreach_set("material_index", [0] * len(low.data.polygons))


def build_object(job):
    """Writes `prop.glb` and `review.png`, and returns the measurements."""
    global SCRIPT, ROUGH
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    folder, name, size = Path(job["folder"]), job["name"], job["size"]
    SCRIPT, ROUGH = Path(job["script"]), job["rough"] and Path(job["rough"])
    source = SCRIPT.read_text(encoding="utf-8")
    exec(compile(source, str(SCRIPT), "exec"), {"__file__": str(SCRIPT), **{s.__name__: s for s in SHAPES}})
    if not PARTS:
        raise SystemExit(f"{SCRIPT.name} made no part")

    for part in PARTS:
        triangulate(part.data)
    # A loaded part keeps its hidden faces: it may be a character, whose armpit
    # shows when the arm goes up.
    made = [part for part in PARTS if not part["loaded"]]
    loaded = [part for part in PARTS if part["loaded"]]
    open_ = open_parts(made)
    hidden, inside_out = take_away_hidden(made, PARTS)
    made = [part for part in made if part.data.polygons]
    for part in made:
        shade(part)
    low = join(loaded + made, f"{name}_LOD0")
    co = positions(low.data)
    base = np.append((co.min(0) + co.max(0))[:2] / 2, co[:, 2].min())
    set_positions(low.data, (co - base).astype(np.float32))

    density = job["texture_density"]
    texture = job["texture"] or 1024
    unwrap_onto(low, texture)
    if density and not job["texture"]:
        texture = texture_size(low.data, density)
        unwrap_onto(low, texture)
    bake_paint(low, name, texture, size)

    levels = [low]
    for level in range(1, job["lods"]):
        simpler = low.copy()
        simpler.data = low.data.copy()
        simpler.name = simpler.data.name = f"{name}_LOD{level}"
        scene.collection.objects.link(simpler)
        simplify(simpler, job["triangles"] // 2**level)
        levels.append(simpler)
    render_review(low, folder / "review.png", VIEWS, PIXELS)
    for level in levels:
        mirror(level.data)
    export(levels, folder / "prop.glb")
    width, depth, height = low.dimensions
    return {
        "size": [width, height, depth],
        "triangles": [len(triangles(level.data)) for level in levels],
        "hidden": hidden,
        "open": open_,
        "inside_out": inside_out,
        "texture_density": texture_density(low.data, texture),
    }


def main():
    job = json.loads(Path(sys.argv[sys.argv.index("--") + 1]).read_text(encoding="utf-8"))
    report = build_object(job)
    Path(job["folder"], "report.json").write_text(json.dumps(report), encoding="utf-8")
    print("finished build", report, flush=True)


main()
