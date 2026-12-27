import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
import bmesh
reset(); random.seed(2); out=sys.argv[sys.argv.index('--')+1]
from round import block,lathe,disc
for _n,_h in(('s1',STONE[0]),('s2',STONE[1]),('s3',STONE[2]),('mortar',MORTAR),('cap',STONE_CAP),('iron','#4A4D50')): material(_n,_h)
_r=lambda z:3.0-.17*z
lathe('mortar',[(_r(0)-.12,0),(_r(4.6)-.12,4.6)]); _z=0
for _row in range(8):
    _k=13; _hh=.575; _w=[random.uniform(.8,1.25) for _ in range(_k)]; _t=sum(_w); _a=2*math.pi*((_row%2)*.5)/_k
    for _i in range(_k):
        _b=_a+2*math.pi*_w[_i]/_t; _m=((_a+_b)/2+math.pi/2)%(2*math.pi); _m=min(_m,2*math.pi-_m)
        if not(_row<4 and _m<.2): block(random.choice(('s1','s2','s3')),_r(_z)-.4,_r(_z)+random.uniform(-.03,.04),_z+.02,_z+_hh-.02,_a+.014,_b-.014,2,.045,.09)
        _a=_b
    _z+=_hh
material('wood','#7A5230'); material('wood_dark','#5E3D24'); material('wood_light','#94683D'); material('red','#A93226'); material('red_dark','#8C281F'); material('canvas','#E6DCC0')
def ring(mat,z0,r0,z1,r1,n=24,cap=True,twist=0):
    v=[(r*math.cos(2*math.pi*i/n+twist),r*math.sin(2*math.pi*i/n+twist),z) for z,r in((z0,r0),(z1,r1)) for i in range(n)]
    f=[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)]
    if cap: f+=[tuple(range(n))[::-1],tuple(range(n,2*n))]
    return poly(mat,v,f)
_y=-3.0+.06
for _i in range(4): box('wood',(-.45+.3*_i,_y+.05,1.1),(.28,.25,2.0-(.25 if _i in(0,3) else 0)),None,.012)
for _s in(-1,1):
    for _q in range(3): box(('s3','s1','cap')[_q],(_s*.76,_y+.05,.34+.67*_q),(.3,.55,.64),None,.04)
_arc=[(-.76,2.02),(-.62,2.42),(-.24,2.7),(.24,2.7),(.62,2.42),(.76,2.02)]
for _i,((_a0,_b0),(_a1,_b1)) in enumerate(zip(_arc,_arc[1:])): beam(('s1','cap','s3','cap','s1')[_i],(_a0,_y+.05+.004*_i,_b0),(_a1,_y+.05+.004*_i,_b1),.3,.55,(0,1,0),.04)
box('wood_dark',(0,_y+.17,2.25),(1.3,.2,.8)); box('iron',(.35,_y-.1,1.05),(.09,.1,.09),None,.02); box('cap',(0,_y-.35,.1),(1.9,.7,.2),None,.04)
# balcony: brackets, a deck of boards, posts and two rails
ring('wood_dark',4.5,2.2,4.72,2.62,28)
nb=28
for i in range(nb):
    a=2*math.pi*i/nb; box(random.choice(('wood','wood_light','wood')),(2.08*math.cos(a),2.08*math.sin(a),4.79),(1.3,.44,.12),Matrix.Rotation(a,3,'Z'))
ring('wood_dark',4.70,2.55,4.80,2.55,28)
np=14
for i in range(np):
    a,b=2*math.pi*i/np,2*math.pi*(i+1)/np; pt=lambda q,z,r=2.52: Vector((r*math.cos(q),r*math.sin(q),z))
    box('wood',pt(a,5.28),(.15,.15,.95),Matrix.Rotation(a,3,'Z'),.015)
    mid=(a+b)/2; nn=(math.cos(mid),math.sin(mid),0)
    beam('wood_light',pt(a,5.78),pt(b,5.78),.12,.2,nn,.015); beam('wood',pt(a,5.3),pt(b,5.3),.09,.08,nn)
    c=Vector((2.02*math.cos(a),2.02*math.sin(a),4.0)); beam('wood_dark',c+Vector((.18*math.cos(a),.18*math.sin(a),0)),pt(a,4.62,2.5),.14,.14,(-math.sin(a),math.cos(a),0))
# cabin: boards round a dark core
ring('wood_dark',4.9,1.5,7.7,1.5)
n=22
for i in range(n):
    a=2*math.pi*i/n; box(random.choice(('wood','wood','wood_light')),(1.55*math.cos(a),1.55*math.sin(a),6.3),(.09,2*math.pi*1.55/n-.03,2.8),Matrix.Rotation(a,3,'Z'))
ring('wood_dark',7.35,1.72,7.55,1.72)
# pointed roof with a turned out edge, in eight-sided steps of red
m=24
ring('red_dark',7.5,2.42,7.62,2.42,m)
pr=[(7.62,2.42),(8.05,1.95),(9.3,1.18),(10.6,.52),(11.75,.05)]
for (z0,r0),(z1,r1) in zip(pr,pr[1:]): ring('red',z0,r0,z1,r1,m,cap=False)
ring('red_dark',11.62,.13,11.9,.06,10)
# shaft that carries the sails
H=7.75; Y=-2.95
def shaft(mat,y0,y1,r,n=14):
    v=[(r*math.cos(2*math.pi*i/n),y,H+r*math.sin(2*math.pi*i/n)) for y in(y0,y1) for i in range(n)]
    poly(mat,v,[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)]+[tuple(range(n)),tuple(range(n,2*n))])
shaft('wood_dark',-1.2,Y+.1,.2)
stone=finish('windmill_tower',out)
tower=list(bpy.context.scene.objects)
# sails, a model of their own that turns round its hub
for k in list(GROUPS): GROUPS[k]=(GROUPS[k][0],[])
def shaft0(mat,y0,y1,r,n=14): shaft(mat,y0,y1,r,n)
shaft0('wood_light',Y+.2,Y-.22,.42); shaft0('wood_dark',Y-.2,Y-.32,.2)
for i in range(4):
    a=math.pi/4+i*math.pi/2; u=Vector((math.cos(a),0,math.sin(a))); s=Vector((-math.sin(a),0,math.cos(a))); nn=(0,-1,0); c=Vector((0,Y,H)); d=Vector((0,-1,0))
    LEN=4.1; W0=.95
    beam('wood',c+u*.2+d*.03,c+u*LEN+d*.03,.17,.17,nn,.015)
    for e in(-.17,W0): beam('wood',c+u*1.05+s*e,c+u*LEN+s*e,.09,.09,nn)
    for j in range(8):
        r=1.05+j*(LEN-1.05)/7; beam('wood_light',c+u*r+s*-.24+d*.05,c+u*r+s*(W0+.07)+d*.05,.09,.08,nn)
    beam('canvas',c+u*1.12+s*.5-d*.045,c+u*(LEN-.1)+s*.5-d*.045,W0-.12,.04,nn)
for o in tower: o.select_set(False)
objs=[]
bpy.ops.object.select_all(action='DESELECT')
new=[o for g in GROUPS.values() for o in g[1]]
for o in new: o.select_set(True)
bpy.context.view_layer.objects.active=new[0]; bpy.ops.object.convert(target='MESH'); bpy.ops.object.join(); j=bpy.context.view_layer.objects.active; j.name='windmill_sails'
bpy.ops.object.mode_set(mode='EDIT'); bpy.ops.mesh.select_all(action='SELECT'); bpy.ops.mesh.normals_make_consistent(inside=False); bpy.ops.object.mode_set(mode='OBJECT')
bpy.ops.object.select_all(action='DESELECT'); j.select_set(True)
print('SAIL TRIANGLES',sum(len(p.vertices)-2 for p in j.data.polygons))
bpy.context.scene.cursor.location=(0,Y,H); bpy.ops.object.origin_set(type='ORIGIN_CURSOR'); j.location=(0,0,0)
bpy.ops.export_scene.gltf(filepath=out+'/windmill_sails.glb',use_selection=True); j.location=(0,Y,H)
render(out+'/windmill_a.png',(-9,-17,13),(0,0,5.7),lens=52); render(out+'/windmill_b.png',(12,14,15),(0,0,5.4),lens=52,size=700)
