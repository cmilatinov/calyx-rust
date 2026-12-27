# pieces.py <models> <out> [name]...: cuts the props that break into the pieces they fall apart into.
# Each piece is one object of <out>/<name>.glb, in the prop's own place and size. The object `stays` is what is left
# standing. The pieces keep the prop's materials: publish.py gives them the ones the whole prop has.
import bpy,bmesh,sys,os,json,random,math
from mathutils import Vector,Matrix
HERE=os.path.dirname(os.path.abspath(__file__)); SCALES=json.load(open(HERE+'/scales.json'))
# name: (pieces, how high what stays is)
T={'crate_large':(9,0),'crate_framed':(7,0),'hay_bale':(8,0),'fence':(8,0),'feed_trough':(6,0),'barrier_hazard':(6,0),'sandbag_stack':(8,0),
'chicken_coop':(10,0),'hand_cart':(8,0),'woodpile':(10,0),'hay_cart':(11,0),'market_stall':(11,0),'hedgerow':(9,0),'well':(11,.2),'drain_pipe':(7,0),
'greenhouse':(12,.18),'tool_shed':(12,0),'tractor':(9,0),'shipping_container':(9,0),'lamp':(5,.18),'tree':(8,.22),'tree_large':(10,.28),'orchard_tree':(8,.2)}
# the pile of crates is three crates: (model, place, turn), as the map's builder stands them
PILE=[('crate_large',(0,0,0),0),('crate_framed',(0,0,1.58),12),('crate_framed',(1.36,-.1,0),6)]
def load(name):
    """The prop as one mesh, at the size it has on the map."""
    old=set(bpy.data.objects); bpy.ops.import_scene.gltf(filepath=f'{SRC}/{name}.glb'); bm=bmesh.new(); mats=[]
    for o in [o for o in bpy.data.objects if o not in old]:
        if o.type=='MESH':
            me=o.data; me.transform(o.matrix_world); first=len(bm.faces); slots=[]
            for m in me.materials:
                if m.name not in [x.name for x in mats]: mats.append(m)
                slots.append([x.name for x in mats].index(m.name))
            if not me.uv_layers: me.uv_layers.new(name='UVMap')
            me.uv_layers[0].name='UVMap'; bm.from_mesh(me); bm.faces.ensure_lookup_table()
            for f in bm.faces[first:]: f.material_index=slots[f.material_index]
        bpy.data.objects.remove(o)
    s=SCALES[name]; s=s if isinstance(s,list) else [s]*3   # glTF's y is Blender's z
    bmesh.ops.transform(bm,matrix=Matrix.Diagonal((s[0],s[2],s[1],1)),verts=bm.verts)
    bmesh.ops.remove_doubles(bm,verts=bm.verts,dist=1e-4)
    return bm,mats
def cut(bm,at,normal):
    """Drops what lies on the normal's side and closes the cut, in the colours beside it."""
    r=bmesh.ops.bisect_plane(bm,geom=bm.verts[:]+bm.edges[:]+bm.faces[:],plane_co=at,plane_no=normal,clear_outer=True,dist=1e-5)
    edges=[e for e in r['geom_cut'] if isinstance(e,bmesh.types.BMEdge) and e.is_valid and e.is_boundary]
    if not edges: return
    uv=bm.loops.layers.uv.active; beside={v:(l[uv].uv.copy(),e.link_faces[0].material_index) for e in edges for l in e.link_loops for v in e.verts}
    new=[g for g in bmesh.ops.triangle_fill(bm,use_beauty=True,use_dissolve=False,edges=edges,normal=normal)['geom'] if isinstance(g,bmesh.types.BMFace)]
    for f in new:
        c,m=beside.get(f.verts[0],next(iter(beside.values()))); f.material_index=m; f.smooth=False
        x=normal.orthogonal(); y=normal.cross(x)
        for l in f.loops: d=l.vert.co-f.verts[0].co; l[uv].uv=c+Vector((d.dot(x),d.dot(y)))*.002
def cells(bm,n,rng):
    """Cuts the mesh into about n cells round points on it, spread out."""
    faces=[f for f in bm.faces if f.calc_area()>0]; area=[f.calc_area() for f in faces]
    lo=Vector([min(v.co[i] for v in bm.verts) for i in range(3)]); hi=Vector([max(v.co[i] for v in bm.verts) for i in range(3)]); mid=(lo+hi)/2
    pool=[f.calc_center_median().lerp(mid,rng.uniform(.1,.45)) for f in rng.choices(faces,area,k=n*40)]; seeds=[pool[0]]
    while len(seeds)<n: seeds.append(max(pool,key=lambda p:min((p-s).length for s in seeds)*rng.uniform(.75,1)))
    out=[]
    for a in seeds:
        c=bm.copy()
        for b in seeds:
            if b is a or not c.faces: continue
            cut(c,(a+b)/2,(b-a).normalized())
        if len(c.faces)>3: out.append(c)
    return out
def broken(name):
    bpy.ops.wm.read_factory_settings(use_empty=True); rng=random.Random(name)
    parts=[]; whole=PILE if name=='crate_pile' else [(name,(0,0,0),0)]
    for model,at,turn in whole:
        bm,mats=load(model); n,stays=T[model]; n=n if name!='crate_pile' else n-2
        if stays:
            low=bm.copy(); cut(low,Vector((0,0,stays)),Vector((0,0,1))); parts.append(('stays',low,mats)); cut(bm,Vector((0,0,stays)),Vector((0,0,-1)))
        for c in cells(bm,n,rng):
            c.transform(Matrix.Translation(at)@Matrix.Rotation(math.radians(turn),4,'Z')); parts.append(('piece',c,mats))
    for i,(label,bm,mats) in enumerate(parts):
        me=bpy.data.meshes.new(f'{label}_{i:02}'); used=sorted({f.material_index for f in bm.faces})
        for f in bm.faces: f.material_index=used.index(f.material_index)
        bm.to_mesh(me); [me.materials.append(mats[u]) for u in used]; me.update(); o=bpy.data.objects.new(me.name,me); bpy.context.collection.objects.link(o)
        if label=='piece':   # round its own middle, so that it tumbles round it
            lo=Vector([min(v.co[k] for v in me.vertices) for k in range(3)]); hi=Vector([max(v.co[k] for v in me.vertices) for k in range(3)]); m=(lo+hi)/2; me.transform(Matrix.Translation(-m)); o.location=m
    bpy.ops.object.select_all(action='SELECT')
    # without the pictures: the whole prop has them
    for m in bpy.data.materials:
        for k in [n for n in (m.node_tree.nodes if m.node_tree else []) if n.type=='TEX_IMAGE']: m.node_tree.nodes.remove(k)
    bpy.ops.export_scene.gltf(filepath=f'{OUT}/{name}.glb',use_selection=True)
    tris=sum(len(o.data.polygons) for o in bpy.data.objects); print('DONE',name,len(parts),'pieces',tris,'faces',os.path.getsize(f'{OUT}/{name}.glb')//1024,'KB',flush=True)
SRC,OUT,*names=sys.argv[sys.argv.index('--')+1:]
for n in names or [*T,'crate_pile']: broken(n)
