# Helpers to build farm buildings from solid parts, joined by material.
import bpy, math, random
from mathutils import Vector, Matrix
def reset():
    bpy.ops.wm.read_factory_settings(use_empty=True)
GROUPS={}
def lin(h):
    c=[int(h[i:i+2],16)/255 for i in (1,3,5)]
    return [x/12.92 if x<=.04045 else ((x+.055)/1.055)**2.4 for x in c]+[1]
def material(name,hexc):
    m=bpy.data.materials.new(name); m.use_nodes=True
    b=m.node_tree.nodes['Principled BSDF']; b.inputs['Base Color'].default_value=lin(hexc)
    b.inputs['Roughness'].default_value=.95; b.inputs['Metallic'].default_value=0
    m.diffuse_color=lin(hexc); GROUPS[name]=(m,[]); return name
def poly(mat,verts,faces,bevel=0):
    me=bpy.data.meshes.new('p'); me.from_pydata([tuple(v) for v in verts],[],faces); me.update()
    o=bpy.data.objects.new('p',me); bpy.context.collection.objects.link(o); me.materials.append(GROUPS[mat][0])
    if bevel:
        b=o.modifiers.new('b','BEVEL'); b.width=bevel; b.segments=1; b.limit_method='ANGLE'
    GROUPS[mat][1].append(o); return o
F=[(0,3,2,1),(4,5,6,7),(0,1,5,4),(1,2,6,5),(2,3,7,6),(3,0,4,7)]
_own=random.Random(7)
def box(mat,c,s,m=None,bevel=0):
    s=[q+_own.uniform(0,.009) for q in s]   # no two faces in exactly one plane
    v=[Vector((x*s[0]/2,y*s[1]/2,z*s[2]/2)) for z in(-1,1) for x,y in((-1,-1),(1,-1),(1,1),(-1,1))]
    m=m or Matrix(); return poly(mat,[Vector(c)+m.to_3x3()@p for p in v],F,bevel)
def beam(mat,a,b,w,t,n,bevel=0):
    """A board from a to b, w wide across, t thick along the normal n."""
    a,b,n=Vector(a),Vector(b),Vector(n).normalized(); d=(b-a); l=d.length; d.normalize(); s=n.cross(d)
    return box(mat,(a+b)/2,(l,w,t),Matrix((d,s,n)).transposed(),bevel)
def finish(name,out):
    objs=[]
    for g,(m,os) in GROUPS.items():
        if not os: continue
        bpy.ops.object.select_all(action='DESELECT')
        for o in os: o.select_set(True)
        bpy.context.view_layer.objects.active=os[0]
        bpy.ops.object.convert(target='MESH')
        if len(os)>1: bpy.ops.object.join()
        o=bpy.context.view_layer.objects.active; o.name=name+'_'+g; objs.append(o)
        bpy.ops.object.mode_set(mode='EDIT'); bpy.ops.mesh.select_all(action='SELECT'); bpy.ops.mesh.normals_make_consistent(inside=False); bpy.ops.object.mode_set(mode='OBJECT')
        bpy.ops.object.shade_flat()
    tris=sum(sum(len(p.vertices)-2 for p in o.data.polygons) for o in objs)
    print('TRIANGLES',tris,'PARTS',len(objs))
    bpy.ops.object.select_all(action='SELECT'); bpy.ops.export_scene.gltf(filepath=f'{out}/{name}.glb',use_selection=True)
    return objs
def render(path,eye,at,ortho=None,lens=50,size=900):
    sc=bpy.context.scene; sc.render.engine='CYCLES'; sc.cycles.device='CPU'; sc.cycles.samples=24; sc.cycles.use_denoising=True
    sc.view_settings.view_transform='Standard'; sc.render.resolution_x=sc.render.resolution_y=size
    if not sc.world:
        w=bpy.data.worlds.new('w'); sc.world=w; w.use_nodes=True; w.node_tree.nodes['Background'].inputs[0].default_value=(.75,.8,.88,1); w.node_tree.nodes['Background'].inputs[1].default_value=.75
        l=bpy.data.lights.new('s','SUN'); l.energy=2.6; l.angle=.15; lo=bpy.data.objects.new('s',l); sc.collection.objects.link(lo); lo.rotation_euler=(math.radians(42),0,math.radians(-28))
        me=bpy.data.meshes.new('g'); me.from_pydata([(-60,-60,0),(60,-60,0),(60,60,0),(-60,60,0)],[],[(0,1,2,3)]); g=bpy.data.objects.new('g',me); sc.collection.objects.link(g)
        m=bpy.data.materials.new('g'); m.use_nodes=True; m.node_tree.nodes['Principled BSDF'].inputs['Base Color'].default_value=lin('#C9CBCF'); me.materials.append(m)
    c=bpy.data.cameras.new('c'); c.lens=lens; co=bpy.data.objects.new('c',c); sc.collection.objects.link(co)
    co.location=eye; co.rotation_euler=(Vector(at)-Vector(eye)).to_track_quat('-Z','Y').to_euler(); sc.camera=co
    sc.render.filepath=path; bpy.ops.render.render(write_still=True)
# The one stone, mortar and concrete of the whole map
STONE=('#BEB5A2','#B2A995','#C8C0AE'); STONE_CAP='#CDC6B5'; MORTAR='#7C7465'; CONCRETE='#A9A8A0'
