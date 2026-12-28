"""Runs behind `picture_colors.py`: an orange and black object gets the yellow and grey of
its picture, on every side."""

import sys

folder = Path(sys.argv[-1])
bpy.ops.wm.read_factory_settings(use_empty=True)

# Two boxes that look different from every side, the left half of the image on the large one.
for where, size, half in (((0, 0, 1), (2, 1, 1), 0.25), ((0.7, 0.2, 1.8), (0.5, 0.4, 0.8), 0.75)):
    bpy.ops.mesh.primitive_cube_add(size=1, location=where, scale=size)
    for corner in bpy.context.object.data.uv_layers[0].uv:
        corner.vector = (half, 0.5)
bpy.ops.object.select_all(action="SELECT")
bpy.ops.object.join()
bpy.ops.object.transform_apply()
obj = bpy.context.object


def fill(image, left, right):
    pixels = np.ones((32, 32, 4), np.float32)
    pixels[:, :16, :3], pixels[:, 16:, :3] = left, right
    image.pixels.foreach_set(pixels.ravel())
    image.update()
    image.pack()


def save(pixels, name):
    image = bpy.data.images.new(name, pixels.shape[1], pixels.shape[0])
    image.pixels.foreach_set(pixels.astype(np.float32).ravel())
    image.filepath_raw, image.file_format = str(folder / name), "PNG"
    image.save()
    return str(folder / name)


image = bpy.data.images.new("color", 32, 32)
material = bpy.data.materials.new("painted")
material.use_nodes = True
nodes = material.node_tree.nodes
texture = nodes.new("ShaderNodeTexImage")
texture.image = image
nodes.active = texture
shader = next(node for node in nodes if node.type == "BSDF_PRINCIPLED")
material.node_tree.links.new(texture.outputs[0], shader.inputs["Base Color"])
obj.data.materials.append(material)

yellow, grey = (0.85, 0.75, 0.3), (0.2, 0.2, 0.2)
fill(image, yellow, grey)
viewer = Viewer(obj, folder)
seen, there = viewer.see((50, 20, 35), 512)
viewer.close()
outline = np.ones_like(seen)
outline[..., :3] = there[..., None]
seen[~there] = (0.8, 0.8, 0.8, 1)
picture = {"image": save(seen, "image.png"), "outline": save(outline, "outline.png")}

fill(image, (0.85, 0.55, 0.2), (0.05, 0.05, 0.05))
match = paint_like(obj, picture, folder)
assert match > 0.9, match
pixels = np.array(image.pixels).reshape(32, 32, 4)
left, right = to_lab(pixels[16, 4, :3]), to_lab(pixels[16, 28, :3])
# The hue and strength are the picture's.
assert np.abs(left - to_lab(np.array(yellow)))[1:].max() < 0.02, pixels[16, 4]
assert np.abs(right - to_lab(np.array(grey)))[1:].max() < 0.02, pixels[16, 28]

# An outline of something else changes nothing.
other = np.ones_like(outline)
other[..., :3] = 0
other[250:260, :, :3] = 1
picture["outline"] = save(other, "other.png")
before = np.array(image.pixels)
assert paint_like(obj, picture, folder) is None
assert (np.array(image.pixels) == before).all()
print("the colors are right")
