"""Gives a generated object the colors of the picture it was made from. TRELLIS.2 follows
the shapes of a picture closely but not its colors: a yellow tractor comes out orange.

It looks for the side that the picture shows, compares the colors of the object and the
picture there, and changes each color of the whole texture as it changed there.
"""

import math
from pathlib import Path

import bpy
import numpy as np
from mathutils import Vector

# The object has to cover this share of what it and the one in the picture cover together.
LEAST_MATCH = 0.7
# The widths of the images that are compared, to find the side and then for the colors.
SEARCH_PIXELS = 64
COLOR_PIXELS = 512
# Colors count where they are the same around a pixel, so that a small shift between the two
# images does not mix neighbours. In pixels, and as a distance in OKLab.
AROUND = 4
EVEN = 0.05
# Colors this close together in OKLab change together.
NEAR = 0.04

# The picture has light on it, which the engine adds again, so the lightness follows only
# this much.
LIGHTNESS = 0.5

TO_CONES = np.array(
    [
        [0.4122214708, 0.5363325363, 0.0514459929],
        [0.2119034982, 0.6806995451, 0.1073969566],
        [0.0883024619, 0.2817188376, 0.6299787005],
    ]
)
TO_LAB = np.array(
    [
        [0.2104542553, 0.7936177850, -0.0040720468],
        [1.9779984951, -2.4285922050, 0.4505937099],
        [0.0259040371, 0.7827717662, -0.8086757660],
    ]
)


def to_lab(srgb):
    linear = np.where(srgb <= 0.04045, srgb / 12.92, ((srgb + 0.055) / 1.055) ** 2.4)
    return np.cbrt(linear @ TO_CONES.T) @ TO_LAB.T


def to_srgb(lab):
    linear = (lab @ np.linalg.inv(TO_LAB).T) ** 3 @ np.linalg.inv(TO_CONES).T
    linear = linear.clip(0, 1)
    return np.where(linear <= 0.0031308, linear * 12.92, 1.055 * linear ** (1 / 2.4) - 0.055)


def pixels_in(path):
    image = bpy.data.images.load(str(path), check_existing=False)
    width, height = image.size
    pixels = np.empty(width * height * 4, np.float32)
    image.pixels.foreach_get(pixels)
    bpy.data.images.remove(image)
    return pixels.reshape(height, width, 4)


def framed(colors, shown, width):
    """Both cut to the square around what is `shown`, `width` pixels wide."""
    rows, columns = np.nonzero(shown)
    if not len(rows):
        return np.zeros((width, width, 3)), np.zeros((width, width), bool)
    side = max(np.ptp(rows), np.ptp(columns)) + 1
    steps = ((np.arange(width) + 0.5) / width - 0.5) * side
    row = ((rows.min() + rows.max() + 1) / 2 + steps).astype(int)
    column = ((columns.min() + columns.max() + 1) / 2 + steps).astype(int)
    height, across = shown.shape
    inside = (row >= 0) & (row < height)
    beside = (column >= 0) & (column < across)
    at = np.ix_(row.clip(0, height - 1), column.clip(0, across - 1))
    return colors[at][..., :3], shown[at] & inside[:, None] & beside


class Viewer:
    """Pictures of `obj` in the plain colors of its texture."""

    def __init__(self, obj, folder):
        self.scene, self.path = bpy.context.scene, Path(folder) / "side.png"
        render, shading = self.scene.render, self.scene.display.shading
        render.engine, render.film_transparent = "BLENDER_WORKBENCH", True
        shading.light, shading.color_type = "FLAT", "TEXTURE"
        self.scene.view_settings.view_transform = "Standard"
        self.camera = bpy.data.objects.new("side", bpy.data.cameras.new("side"))
        self.scene.collection.objects.link(self.camera)
        self.scene.camera = self.camera
        points = np.array([corner.co for corner in obj.data.vertices])
        self.middle = Vector((points.min(0) + points.max(0)) / 2)
        self.radius = float(np.linalg.norm(np.ptp(points, axis=0))) / 2

    def see(self, side, width):
        """The object from `side`, which is how far around and above the camera is and how
        much it sees, all in degrees."""
        around, above, angle = (math.radians(value) for value in side)
        way = Vector((math.sin(around), -math.cos(around), 0)) * math.cos(above)
        way.z = math.sin(above)
        distance = self.radius / math.sin(angle / 2)
        self.camera.data.angle = angle
        self.camera.data.clip_end = distance + 2 * self.radius
        self.camera.data.clip_start = max(distance - 2 * self.radius, distance / 1000)
        self.camera.location = self.middle + way * distance
        self.camera.rotation_euler = (-way).to_track_quat("-Z", "Y").to_euler()
        render = self.scene.render
        render.resolution_x = render.resolution_y = width
        render.filepath = str(self.path)
        bpy.ops.render.render(write_still=True)
        pixels = pixels_in(self.path)
        return pixels, pixels[..., 3] > 0.5

    def close(self):
        bpy.data.objects.remove(self.camera)
        self.scene.render.film_transparent = False


def find_side(viewer, colors, shown):
    """The side from which the object looks most like the picture, and how much of the two
    covers each other there."""
    colors, shown = framed(colors, shown, SEARCH_PIXELS)

    def compare(side):
        seen, there = framed(*viewer.see(side, 2 * SEARCH_PIXELS), SEARCH_PIXELS)
        both = there & shown
        match = both.sum() / max((there | shown).sum(), 1)
        apart = np.abs(seen - colors)[both].mean() if both.any() else 1
        return match - apart / 2, side, float(match)

    best = max(
        compare((around, above, 30)) for around in range(0, 360, 15) for above in (0, 15, 30, 45)
    )
    step = 8
    while step >= 1:
        around, above, angle = best[1]
        moved = [(around + turn, above, angle) for turn in (-step, step)]
        moved += [(around, above + turn, angle) for turn in (-step, step) if above + turn < 90]
        moved += [(around, above, wide) for wide in (angle * 0.8, angle * 1.25) if 5 < wide < 90]
        better = max(compare(side) for side in moved)
        if better[0] > best[0]:
            best = better
        else:
            step /= 2
    return best[1], best[2]


def blurred(values, reach):
    """The mean of the square that reaches so many pixels to each side."""
    sums = np.pad(values, [(reach + 1, reach), (reach + 1, reach), (0, 0)], mode="edge")
    sums = sums.cumsum(0).cumsum(1)
    wide = 2 * reach + 1
    total = sums[wide:, wide:] - sums[:-wide, wide:] - sums[wide:, :-wide] + sums[:-wide, :-wide]
    return total / wide**2


def color_changes(seen, there, colors, shown):
    """The colors of the object where it and the picture are even, how each differs in the
    picture, and how many pixels say so."""
    seen, colors = to_lab(seen.astype(float)), to_lab(colors.astype(float))

    def even(lab):
        spread = blurred((lab**2).sum(-1, keepdims=True), AROUND)[..., 0]
        return spread - (blurred(lab, AROUND) ** 2).sum(-1) < EVEN**2

    inside = blurred((there & shown)[..., None].astype(float), AROUND)[..., 0] > 1 - 1e-6
    use = inside & even(seen) & even(colors)
    seen, change = seen[use], (colors - seen)[use]
    _, group, count = np.unique(
        np.round(seen / NEAR).astype(int), axis=0, return_inverse=True, return_counts=True
    )
    group = group.ravel()
    kept = [number for number in range(len(count)) if count[number] >= 25]
    at = np.array([seen[group == number].mean(0) for number in kept]).reshape(-1, 3)
    by = np.array([np.median(change[group == number], 0) for number in kept]).reshape(-1, 3)
    return at, by * (LIGHTNESS, 1, 1), count[kept]


def change_colors(image, at, by, count):
    """Changes every color of `image` like the ones near it in `at`. A color that is far from
    all of them stays."""
    pixels = np.empty(len(image.pixels), np.float32)
    image.pixels.foreach_get(pixels)
    pixels = pixels.reshape(-1, 4)
    lab = to_lab(pixels[:, :3].astype(float))
    # The change is the same for colors that look alike.
    alike, which = np.unique(np.round(lab * 100).astype(int), axis=0, return_inverse=True)
    # The lightness counts less, since it is also the shading.
    scale = np.array((0.7, 1, 1)) / NEAR
    apart = ((alike[:, None] / 100 - at[None]) * scale) ** 2
    weight = np.exp(-apart.sum(-1) / 2) * np.minimum(count, 400)
    change = weight @ by / (weight.sum(1, keepdims=True) + 4)
    pixels[:, :3] = to_srgb(lab + change[which.ravel()])
    image.pixels.foreach_set(pixels.ravel())
    image.update()
    image.pack()


def color_image(obj):
    """The image with the colors of `obj`, if there is one."""
    nodes = obj.data.materials[0].node_tree.nodes
    shader = next(node for node in nodes if node.type == "BSDF_PRINCIPLED")
    links = shader.inputs["Base Color"].links
    return links[0].from_node.image if links and links[0].from_node.type == "TEX_IMAGE" else None


def paint_like(obj, picture, folder):
    """Gives `obj` the colors of `picture`, and returns how well it covers the object there.
    `None` when the two do not fit or have no color in common."""
    image = color_image(obj)
    if image is None:
        return None
    colors, outline = pixels_in(picture["image"]), pixels_in(picture["outline"])
    shown = outline[..., 0] > 0.5
    if colors.shape != outline.shape or not shown.any():
        return None
    engine = bpy.context.scene.render.engine
    viewer = Viewer(obj, folder)
    side, match = find_side(viewer, colors, shown)
    seen, there = framed(*viewer.see(side, 2 * COLOR_PIXELS), COLOR_PIXELS)
    viewer.close()
    bpy.context.scene.render.engine = engine
    print("the picture shows it from", side, "and covers", match, flush=True)
    if match < LEAST_MATCH:
        return None
    at, by, count = color_changes(seen, there, *framed(colors, shown, COLOR_PIXELS))
    if not len(at):
        return None
    change_colors(image, at, by, count)
    return match


