# regen.py <calyx_gen folder> <out> <name>...: repaints generated models in the map's colours.
# Each part of the texture takes the colour of its nearest anchor, and keeps a little of its shading.
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
import numpy as np
hx=lambda h:np.array([int(h[i:i+2],16)/255 for i in(1,3,5)])
W1,W2,W3='#94683D','#7A5637','#64432A'; HAY='#CFAE5C'; ST=STONE[0]; RED='#A93226'
# name: (turn, (width, depth) to fit or None, [(source colour, colour, where)])
# where, if given, tells from the place (x, y, z as shares of the box) and the normal's z.
ROOF=lambda x,y,z,n:((n>.35)&(z>.4))|((abs(y-.5)<.07)&(z>.66)&(z<.86)&(x>.06)&(x<.94))|((z>.46)&(z<.9)&(x>.03)&(x<.97)&((z<.8)|(abs(x-.5)>.1)))|((z>.36)&(abs(y-.5)>.43))
WHEEL=lambda x,y,z:(np.hypot((x-.755)*3.6,(z-.275)*2.85)<.86)&(abs(y-.5)>.24)
RAIL=lambda x,y,z:(z>.6)&(z<.84)&(np.hypot(x-.5,y-.5)>.27)
STONES=(ST,'#B2A995','#A39A86')
T={
'barn':(0,(9.8,8.2),[('#481609','#A5302B',lambda x,y,z,n:~ROOF(x,y,z,n)),('#4c2211','#75603F',lambda x,y,z,n:ROOF(x,y,z,n)),('#cbba7e','#E6DCC0',None),('#745b3d','#D6CBAA',None)]),
'lamp':(0,None,[('#464845','#3A4146',None),('#221913','#2E3438',None),('#8e9f97','#4A5359',None),('#696b66','#FFE3A0',lambda x,y,z,n:(z>.8)&(z<.95))]),
'silo':(0,(5.2,5.24),[('#e6dac0','#DDD3BC',lambda x,y,z,n:z<.8),('#706e6d','#8D979D',None),('#59514d','#7D868C',None),('#5f662e','#6E8450',lambda x,y,z,n:z<.2),('#a2733c','#A87B45',None)]),
'water_tower':(0,(4.5,4.5),[('#613826','#9A7143',lambda x,y,z,n:z>.42),('#512c1d','#8C6439',lambda x,y,z,n:z>.42),('#613826','#7F5A35',lambda x,y,z,n:z<=.42),('#3f1f13','#6B4A2B',None),('#a93e27','#B03A30',lambda x,y,z,n:z>.7),('#544e4b','#838B8F',None)]),
'drain_pipe':(0,None,[('#a4a29a',CONCRETE,None),('#362821','#6F6E68',None)]),
'tool_shed':(0,(3.1,2.8),[('#854f2d','#A9452F',lambda x,y,z,n:(z>.52)&(n>.2)),('#854f2d','#8A5E36',lambda x,y,z,n:(z<=.52)|(n<=.2)),('#3a1f11','#6E4828',lambda x,y,z,n:(z<=.52)|(n<=.2)),('#6c4122','#935F33',lambda x,y,z,n:(z<=.52)|(n<=.2)),('#917140','#A87B4C',lambda x,y,z,n:(z<=.62)&(n<=.2))]),
'fuel_tank':(90,(5.2,2.9),[('#453b37','#A2AAAC',lambda x,y,z,n:z>.36),('#2b2220','#5C666B',lambda x,y,z,n:z<.5),('#50190b','#B03A30',None)]),
'sandbag_stack':(0,(1.88,.8),[('#87633a','#B9A57F',None),('#5a3920','#97825E',None)]),
'tree_large':(130,(5.9,5.9),[('#687f2f','#648F38',None),('#3d4419','#567D30',None),('#572613','#7A5637',lambda x,y,z,n:z<.5)]),
'tree':(0,(2.94,3.06),[('#687f2f','#739F3E',None),('#3d4419','#64903A',None),('#572613','#7A5637',lambda x,y,z,n:z<.5)]),
'orchard_tree':(0,(2.4,2.4),[('#687f2f','#7CA843',None),('#3d4419','#6C983E',None),('#572613','#7A5637',lambda x,y,z,n:z<.5)]),
'hay_cart':(0,(3.3,2.64),[('#a38f3c',HAY,None),('#866b34','#B9974A',None),('#3b2113',W3,None),('#573620',W2,None)]),
'shipping_container':(0,(2.5,5.1),[('#241e1e','#5B7C90',None)]),
'fence':(0,(4.0,.6),[('#7d6845','#94683D',None),('#452f1c','#7A5637',None)]),
'chicken_coop':(0,(1.6,2.2),[('#6c4c22','#94683D',None),('#40260f','#7A5637',None),('#752616',RED,lambda x,y,z,n:z>.6),('#3e1207','#8C281F',lambda x,y,z,n:z>.6),('#bb9a4d','#C2A472',lambda x,y,z,n:z<.45)]),
'hand_cart':(0,(1.3,2.02),[('#602811',W1,None),('#471e0c',W2,None),('#cdb999','#CDBF9F',None),('#0a0201','#3E3F41',lambda x,y,z,n:z<.45),('#947644','#D9A62E',lambda x,y,z,n:z<.4)]),
'woodpile':(0,(2.5,2.22),[('#3f1b09','#7A5233',None),('#c07d3b','#D3B882',None)]),
'barrier_hazard':(0,(2.0,.8),[('#8f8b82','#A9A8A0',None),('#5a5046','#98978F',None),('#a99629','#D9AE2B',None),('#29210e','#2B2C2D',None)]),
'feed_trough':(0,(1.64,.9),[('#6e3c1e',W1,None),('#4a2612',W2,None),('#d2a746',HAY,lambda x,y,z,n:z>.6)]),
'lighthouse':(0,(6.3,6.4),[('#3e382f',ST,lambda x,y,z,n:z<.24),('#190d05','#A39A86',lambda x,y,z,n:z<.24),('#682b16','#B03A30',lambda x,y,z,n:(z>.2)&~RAIL(x,y,z)),('#c5c1ae','#E4DFD3',lambda x,y,z,n:z>.18),('#341b0d','#7D5636',None),('#b19951','#FFE7A8',lambda x,y,z,n:z>.75)]),
'tractor':(0,(3.6,2.02),[('#81431f','#D6A83A',None),('#302414','#5B7F40',lambda x,y,z,n:(z<.6)&~WHEEL(x,y,z)),('#302414','#6F787C',lambda x,y,z,n:z>=.6),('#090200','#3E3F41',lambda x,y,z,n:z<.5),('#1e120c','#7C868A',lambda x,y,z,n:z>=.45)]),
'windmill':(0,None,[('#d9c8a1',ST,lambda x,y,z,n:z<.42),('#a3937d','#B2A995',lambda x,y,z,n:z<.42),('#532f1a','#7A5230',lambda x,y,z,n:z<.68),('#351a0c','#5E3D24',lambda x,y,z,n:z<.68),('#9f4b2e',RED,lambda x,y,z,n:z>.56)]),
'market_stall':(0,(3.06,2.12),[('#7e5938',W1,None),('#903222','#B03A30',lambda x,y,z,n:z>.55),('#e8b740','#DDB040',None)]),
'well':(0,None,[('#96938b',ST,lambda x,y,z,n:z<.62),('#5b5452','#8E8676',lambda x,y,z,n:z<.62),('#ad4029',RED,lambda x,y,z,n:z>.6),('#6e2615','#8C281F',lambda x,y,z,n:z>.6),('#6d4b2e','#7D5636',None),('#411e0d',W3,None)]),
}
def run(G,out,name):
    turn,fit,anchors=T[name]; src='tree' if name in('orchard_tree','tree_large') else 'windmill_tower' if name=='windmill' else name
    d='destructibles' if os.path.exists(f'{G}/destructibles/{src}/{src}_mesh.glb') else 'arena'
    reset(); GROUPS.clear(); bpy.ops.import_scene.gltf(filepath=f'{G}/{d}/{src}/{src}_mesh.glb')
    for q in list(bpy.data.objects):
        if q.type=='MESH' and 'LOD' in q.name and 'LOD0' not in q.name: bpy.data.objects.remove(q)
    o=[q for q in bpy.data.objects if q.type=='MESH'][0]; me=o.data; me.transform(Matrix.Rotation(math.radians(turn),4,'Z')@o.matrix_world); o.parent=None; o.matrix_world=Matrix()
    P=np.array([v.co[:] for v in me.vertices]); lo,hi=P.min(0),P.max(0); size=hi-lo
    me.calc_loop_triangles(); col=[i for i in bpy.data.images if 'color' in i.name][0]; w,h=col.size
    a=np.empty(w*h*4,np.float32); col.pixels.foreach_get(a); a=a.reshape(h,w,4)[...,:3].astype(np.float64)
    # where each texel lies on the model
    uv=np.array([q.uv[:] for q in me.uv_layers[0].data])*[w,h]; at=np.zeros((h,w,4),np.float32); hit=np.zeros((h,w),bool)
    for t in me.loop_triangles:
        q=uv[list(t.loops)]; p=(P[list(t.vertices)]-lo)/size; n=t.normal.z; x0,y0=np.maximum(np.floor(q.min(0)-2).astype(int),0); x1,y1=np.minimum(np.ceil(q.max(0)+3).astype(int),[w,h])
        if x1<=x0 or y1<=y0: continue
        X,Y=np.meshgrid(np.arange(x0,x1),np.arange(y0,y1)); D=(q[1,1]-q[2,1])*(q[0,0]-q[2,0])+(q[2,0]-q[1,0])*(q[0,1]-q[2,1])
        if abs(D)<1e-6: continue
        u=((q[1,1]-q[2,1])*(X+.5-q[2,0])+(q[2,0]-q[1,0])*(Y+.5-q[2,1]))/D; v=((q[2,1]-q[0,1])*(X+.5-q[2,0])+(q[0,0]-q[2,0])*(Y+.5-q[2,1]))/D; g=1-u-v
        m=(u>=-1e-3)&(v>=-1e-3)&(g>=-1e-3); near=(np.minimum(np.minimum(u,v),g)*math.sqrt(abs(D))>-2.5)&~hit[y0:y1,x0:x1]; m2=m|near
        val=np.stack([u*p[0,k]+v*p[1,k]+g*p[2,k] for k in range(3)]+[np.full(u.shape,n)],-1); at[y0:y1,x0:x1][m2]=val[m2]; hit[y0:y1,x0:x1]|=m
    def blur(x,r):
        k=np.exp(-np.linspace(-2,2,2*r+1)**2)
        for ax in(0,1): x=np.apply_along_axis(lambda c:np.convolve(c,k,'same'),ax,x)
        return x
    lab=np.cbrt(np.clip(a,0,1)); cost=[]
    for s,_,where in anchors:
        z=np.cbrt(hx(s)); dl=lab.mean(2)-z.mean(); dc=(lab-lab.mean(2,keepdims=True))-(z-z.mean()); e=.5*dl**2+3*(dc**2).sum(2)
        if where is not None: e=e+np.where(where(at[...,0],at[...,1],at[...,2],at[...,3]),0,9)
        cost.append(e)
    soft=np.exp(-np.array(cost)/.004-0); soft/=np.maximum(soft.sum(0),1e-12); one=np.argmin(cost,0)
    ok=blur(hit.astype(float),3)+1e-6; vote=np.array([blur((one==i)&hit,3)/ok for i in range(len(anchors))]); lab_i=np.argmax(vote,0)
    if name=='barrier_hazard':   # straight stripes on the panel
        stripe=np.floor((at[...,0]*2+at[...,2]*.82)/.2)%2; m=lab_i>=2; lab_i[m]=np.where(stripe[m]>0,2,3)
    lum=a@[.3,.59,.11]; new=np.zeros_like(a)
    for i,(s,t,_) in enumerate(anchors):
        m=lab_i==i
        if not (m&hit).any(): continue
        mid=np.median(lum[m&hit]); f=np.clip((lum+.06)/(mid+.06),.4,1.5)**(.95 if t in STONES else .45); f=np.ones_like(f) if name=='barrier_hazard' and i>=2 else f; new[m]=(hx(t)*f[...,None])[m]
    im=bpy.data.images.new(name+'_color',w,h); im.pixels.foreach_set(np.concatenate([np.clip(new,0,1),np.ones((h,w,1))],2).astype(np.float32).ravel()); im.filepath_raw=f'{out}/{name}_color.png'; im.file_format='PNG'; im.save()
    # one material with the new paint and the normal map
    mat=me.materials[0]; nt=mat.node_tree; b=nt.nodes['Principled BSDF']; nrm=[n for n in nt.nodes if n.type=='NORMAL_MAP']
    for k in('Metallic','Roughness','Base Color'):
        for l in list(b.inputs[k].links): nt.links.remove(l)
    b.inputs['Metallic'].default_value=0; b.inputs['Roughness'].default_value=.95; tx=nt.nodes.new('ShaderNodeTexImage'); tx.image=bpy.data.images.load(f'{out}/{name}_color.png'); nt.links.new(tx.outputs[0],b.inputs['Base Color']); tx.image.name=name+'_color'
    mat.name=name; me.name=o.name=name
    c=(lo+hi)/2; s=min(fit[0]/size[0],fit[1]/size[1]) if fit else 1
    Q=(P-[c[0],c[1],lo[2]])*s; o['fixed']=1
    if name=='well':   # a lower wall under the same roof
        r=np.linalg.norm(Q[:,:2],axis=1); ring=(r<.86*s)&(Q[:,2]<1.5*s); Q[ring,2]*=.68; Q*=.85
    if name=='drain_pipe': Q*=.6
    if name=='silo': Q[:,2]*=1.25
    if name=='fence': Q[:,2]*=.8
    if name=='tree_large': Q[:,2]*=.84
    if name=='chicken_coop': Q[:,1]-=.36
    me.vertices.foreach_set('co',Q.ravel().astype(np.float32)); me.update(); objs=[o]
    if name=='well':
        from round import disc
        material('water','#3E7F96'); disc('water',.66*s*.85,.3,.66*s*.85,.42,20).name='well_water'
    if name=='orchard_tree':
        random.seed(3); reds=[]; top=[(f.center.copy(),f.normal.copy()) for f in me.polygons if f.center.z>.42*size[2]*s]; random.shuffle(top)
        from round import lathe
        material('apple','#C0352A'); got=[]
        for p,n in top:
            if n.z<-.2 or p.xy.length<.55 or any((p-g).length<.62 for g in got): continue
            got.append(p); q=.115; lathe('apple',[(0,-q*.85),(q*.65,-q*.75),(q,0),(q*.75,q*.72),(0,q*.6)],9,Matrix.Translation(p+n*.04))
            if len(got)==18: break
        for x in GROUPS['apple'][1]: x.select_set(True)
        bpy.ops.object.select_all(action='DESELECT'); [x.select_set(True) for x in GROUPS['apple'][1]]; bpy.context.view_layer.objects.active=GROUPS['apple'][1][0]; bpy.ops.object.join(); bpy.context.object.name=name+'_apple'
    bpy.ops.object.select_all(action='DESELECT'); [q.select_set(True) for q in bpy.data.objects if q.type=='MESH']
    bpy.ops.export_scene.gltf(filepath=f'{out}/{name}.glb',use_selection=True,export_image_format='JPEG',export_jpeg_quality=88)
    lo,hi=Q.min(0),Q.max(0); print('DONE',name,'box',[round(float(v),2) for v in lo],[round(float(v),2) for v in hi],os.path.getsize(f'{out}/{name}.glb')//1024,'KB'); c=Vector((lo+hi)/2); r=float(np.linalg.norm(hi-lo))
    render(f'{out}/{name}.png',c+Vector((.75,-1.25,.75))*r*.95,c,lens=50,size=440)
G,out=sys.argv[sys.argv.index('--')+1:][:2]
for n in sys.argv[sys.argv.index('--')+3:]:
    try: run(G,out,n)
    except Exception as e: import traceback; traceback.print_exc()
