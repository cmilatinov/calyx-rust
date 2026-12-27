# Helpers for round things, on top of kit.py
from kit import *
import kit
C=lambda r,a,z: Vector((r*math.cos(a),r*math.sin(a),z))
def lathe(mat,prof,n=32,m=None):
    """Turns a line of (radius, height) round the z axis; ends at radius 0 close it."""
    v=[];f=[];rows=[]
    for r,z in prof:
        if r<1e-4: rows.append([len(v)]); v.append(Vector((0,0,z)))
        else: rows.append(list(range(len(v),len(v)+n))); v+=[C(r,2*math.pi*i/n,z) for i in range(n)]
    for a,b in zip(rows,rows[1:]):
        for i in range(n):
            j=(i+1)%n
            if len(a)==1: f.append((a[0],b[j],b[i]))
            elif len(b)==1: f.append((a[i],a[j],b[0]))
            else: f.append((a[i],a[j],b[j],b[i]))
    if m: v=[m@p for p in v]
    return poly(mat,v,f)
def disc(mat,r0,z0,r1,z1,n=32,b=.03,m=None):
    return lathe(mat,[(0,z0),(r0-b,z0),(r0,z0+b),(r1,z1-b),(r1-b,z1),(0,z1)],n,m)
def hoop(mat,r,z,h=.12,t=.07,n=32,m=None):
    return lathe(mat,[(r-.05,z-h/2),(r+t*.6,z-h/2),(r+t,z-h/4),(r+t,z+h/4),(r+t*.6,z+h/2),(r-.05,z+h/2)],n,m)
def block(mat,r0,r1,z0,z1,a0,a1,k=2,bev=0,taper=0):
    v=[C(r,a0+(a1-a0)*i/k,z) for i in range(k+1) for r,z in((r0,z0),(r1,z0),(r1-taper,z1),(r0,z1))]
    f=[(4*i+j,4*i+(j+1)%4,4*i+4+(j+1)%4,4*i+4+j) for i in range(k) for j in range(4)]+[(3,2,1,0),(4*k,4*k+1,4*k+2,4*k+3)]
    return poly(mat,v,f,bev)
def ladder(rail,rung,x,y,z0,z1,w=.56,out=(0,-1,0),step=.36,t=.09):
    o=Vector(out); s=Vector((0,0,1)).cross(o)
    for k in(-1,1): beam(rail,Vector((x,y,z0))+s*k*w/2,Vector((x,y,z1))+s*k*w/2,t,t,o,.012)
    z=z0+step*.8
    while z<z1-.1: beam(rung,Vector((x,y,z))-s*w/2,Vector((x,y,z))+s*w/2,.07,.07,o); z+=step
def done(name,out,angle=32):
    objs=finish(name,out)
    for o in objs:
        bpy.ops.object.select_all(action='DESELECT'); o.select_set(True); bpy.context.view_layer.objects.active=o
        bpy.ops.object.shade_smooth_by_angle(angle=math.radians(angle)); bpy.ops.object.convert(target='MESH')
    bpy.ops.object.select_all(action='SELECT'); bpy.ops.export_scene.gltf(filepath=f'{out}/{name}.glb',use_selection=True)
