# The windmill's sails, a model of their own that turns round its hub. The tower is generated.
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
reset(); random.seed(2); out=sys.argv[sys.argv.index('--')+1]
material('wood','#7A5230'); material('wood_dark','#5E3D24'); material('wood_light','#94683D'); material('canvas','#E6DCC0')
H=7.75; Y=-2.95
def shaft(mat,y0,y1,r,n=14):
    v=[(r*math.cos(2*math.pi*i/n),y,H+r*math.sin(2*math.pi*i/n)) for y in(y0,y1) for i in range(n)]
    poly(mat,v,[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)]+[tuple(range(n)),tuple(range(n,2*n))])
shaft('wood_light',Y+.2,Y-.22,.42); shaft('wood_dark',Y-.2,Y-.32,.2)
for i in range(4):
    a=math.pi/4+i*math.pi/2; u=Vector((math.cos(a),0,math.sin(a))); s=Vector((-math.sin(a),0,math.cos(a))); nn=(0,-1,0); c=Vector((0,Y,H)); d=Vector((0,-1,0))
    LEN=4.1; W0=.95
    beam('wood',c+u*.2+d*.03,c+u*LEN+d*.03,.17,.17,nn,.015)
    for e in(-.17,W0): beam('wood',c+u*1.05+s*e,c+u*LEN+s*e,.09,.09,nn)
    for j in range(8):
        r=1.05+j*(LEN-1.05)/7; beam('wood_light',c+u*r+s*-.24+d*.05,c+u*r+s*(W0+.07)+d*.05,.09,.08,nn)
    beam('canvas',c+u*1.12+s*.5-d*.045,c+u*(LEN-.1)+s*.5-d*.045,W0-.12,.04,nn)
bpy.ops.object.select_all(action='DESELECT')
new=[o for g in GROUPS.values() for o in g[1]]
for o in new: o.select_set(True)
bpy.context.view_layer.objects.active=new[0]; bpy.ops.object.convert(target='MESH'); bpy.ops.object.join(); j=bpy.context.view_layer.objects.active; j.name='windmill_sails'
bpy.ops.object.mode_set(mode='EDIT'); bpy.ops.mesh.select_all(action='SELECT'); bpy.ops.mesh.normals_make_consistent(inside=False); bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.select_all(action='DESELECT'); j.select_set(True)
print('SAIL TRIANGLES',sum(len(p.vertices)-2 for p in j.data.polygons))
bpy.context.scene.cursor.location=(0,Y,H); bpy.ops.object.origin_set(type='ORIGIN_CURSOR'); j.location=(0,0,0)
bpy.ops.export_scene.gltf(filepath=out+'/windmill_sails.glb',use_selection=True); j.location=(0,Y,H)
render(out+'/windmill_sails.png',(-6,-14,11),(0,Y,H),lens=52,size=560)
