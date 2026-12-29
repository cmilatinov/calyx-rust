"""Runs behind `prop.py`: an object that is closed keeps its own surface, and one with a hole
does not count as closed."""

bpy.ops.wm.read_factory_settings(use_empty=True)
bpy.ops.mesh.primitive_cube_add(size=2)
cube = bpy.context.object
# Like the seams of a texture.
bpy.ops.object.mode_set(mode="EDIT")
bpy.ops.mesh.select_all(action="SELECT")
bpy.ops.mesh.edge_split()
bpy.ops.object.mode_set(mode="OBJECT")
assert open_edges(cube.data) == 24
cube.data.normals_split_custom_set([(0, 0, 1)] * len(cube.data.loops))
assert cube.data.has_custom_normals
closed = closed_mesh(cube)
assert len(closed.vertices) == 8 and open_edges(closed) == 0
assert not closed.has_custom_normals

bpy.ops.mesh.primitive_grid_add(x_subdivisions=10, y_subdivisions=10)
assert closed_mesh(bpy.context.object) is None
print("only closed objects count")
