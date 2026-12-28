# publish.py copy|prefabs|pieces <glb folder> <sandbox/assets>: puts the props' models into the project.
# `copy` copies the models and writes one ink material per colour of the hand-built ones. Once the editor has imported the
# models, `prefabs` writes a prefab for each, at the size scales.json gives it. `pieces` does that for the models that
# pieces.py wrote: each piece is a rigid body that only what stands still stops.
import sys,json,struct,glob,os,shutil,uuid
mode,src,A=sys.argv[1:4]; HERE=os.path.dirname(os.path.abspath(__file__))
NS=uuid.UUID('3b0f6f0e-6a0d-4b57-8f0e-51f2a7c1d195'); MODELS='game/models/props'; MATS='game/materials/props'; PREFABS='game/prefabs/props'
PBR='869cbd32-a789-f19d-3e24-5207f558d1c2'; MESH='792d264b-de6f-4431-b59f-76f18fdb3bfe'
ID,TRANSFORM,DRAW='02289c92-3412-406e-a7e5-3bbb15d7041e','c5b3b71f-1f14-4b5b-9881-436118684d29','93fd32b1-7127-4c88-8e89-893512af58de'
scales=json.load(open(HERE+'/scales.json')); uid=lambda n:str(uuid.uuid5(NS,n))
def dump(path,value): os.makedirs(os.path.dirname(path),exist_ok=True); open(path,'w',newline='\n').write(json.dumps(value,indent=2))
def meta(name,kind): dump(f'{A}/{name}.meta',{"main":{"id":uid(name),"name":name,"display_name":name.split('/')[-1],"type_uuid":kind},"inner":[]})
def gltf(path): d=open(path,'rb').read(); return json.loads(d[20:20+struct.unpack('<I',d[12:16])[0]])
srgb=lambda c:round(255*(12.92*c if c<=.0031308 else 1.055*c**(1/2.4)-.055))
def paint(n,m):
    """The name of the material for a colour of model n, and its values. Walls have an outline layer of their own."""
    wall=n.startswith('wall_')
    c=m['pbrMetallicRoughness'].get('baseColorFactor',[1,1,1,1]); glow=m.get('emissiveFactor'); glass=m.get('alphaMode')=='BLEND'
    v=lambda n,o,s,x:{"group":3,"binding":2,"name":n,"offset":o,"span":s,"value":x}
    vs=[v('metallic',0,4,{"Float":0.0}),v('roughness',4,4,{"Float":.95}),v('base_color_factor',32,16,{"Color":c}),v('blend_mode',64,4,{"Uint":1}) if glass else v('outline_style',60,4,{"Uint":1 if wall else 3})]
    if glow: vs+=[v('emission_strength',12,4,{"Float":1.0}),v('emission_color',16,16,{"Color":glow+[1]})]
    return 'ink_'+''.join('%02x'%srgb(x) for x in c[:3])+('_glass' if glass else '')+('_glow' if glow else '')+('_wall' if wall else ''),vs
names=sorted(os.path.basename(g)[:-4] for g in glob.glob(src+'/*.glb'))
if mode=='copy':
    for n in names:
        os.makedirs(f'{A}/{MODELS}',exist_ok=True); shutil.copy(f'{src}/{n}.glb',f'{A}/{MODELS}/{n}.glb')
        for m in gltf(f'{src}/{n}.glb')['materials']:
            if 'baseColorTexture' in m['pbrMetallicRoughness']: continue
            name,vs=paint(n,m); dump(f'{A}/{MATS}/{name}.cxmat',{"shader":PBR,"variables":vs}); meta(f'{MATS}/{name}','f98a7f41-84d4-482d-b7af-a670b07035ae')
    print(len(names),'models',len(glob.glob(f'{A}/{MATS}/*.cxmat')),'materials'); sys.exit()
def place(p=(0,0,0),s=(1,1,1)): return {TRANSFORM:{"transform":{"position":list(map(float,p)),"rotation":[0.0,0.0,0.0,1.0],"scale":list(map(float,s))}}}
def painted(n,j,m):
    """Writes the material of a model that has its own textures, and returns its id."""
    ids={i['name']:i['id'] for i in json.load(open(f'{A}/{MODELS}/{n}.meta'))['inner']}; image=lambda t:ids[j['images'][j['textures'][t['index']]['source']]['name']]
    v=lambda b,name,o,s,x:{"group":3,"binding":b,"name":name,"offset":o,"span":s,"value":x}
    vs=[v(0,'base_color_texture',None,None,{"Texture2D":{"Asset":image(m['pbrMetallicRoughness']['baseColorTexture'])}}),v(2,'metallic',0,4,{"Float":0.0}),v(2,'roughness',4,4,{"Float":.95}),v(2,'outline_style',60,4,{"Uint":3})]
    if 'normalTexture' in m: vs.append(v(5,'normal_texture',None,None,{"Texture2D":{"Asset":image(m['normalTexture'])}}))
    dump(f'{A}/{MATS}/{n}.cxmat',{"shader":PBR,"variables":vs}); meta(f'{MATS}/{n}','f98a7f41-84d4-482d-b7af-a670b07035ae'); return uid(f'{MATS}/{n}')
def parts(n):
    """The model's drawn parts: the name, mesh and material of each."""
    j=gltf(f'{A}/{MODELS}/{n}.glb'); ids={i['name']:i['id'] for i in json.load(open(f'{A}/{MODELS}/{n}.meta'))['inner'] if i['type_uuid']==MESH}
    slots=[(m['name'],i,p) for m in j['meshes'] for i,p in enumerate(m['primitives'])]; assert len(slots)==len(ids),(n,list(ids))
    for (key,mesh),(node,_,p) in zip(ids.items(),slots): m=j['materials'][p['material']]; yield key,mesh,painted(n,j,m) if 'baseColorTexture' in m['pbrMetallicRoughness'] else uid(f'{MATS}/{paint(n,m)[0]}')
def prefab(name,models):
    root=uid('prefab/'+name); comps={root:{ID:{"id":root,"name":name,"visible":True},**place()}}; kids={root:[]}
    for label,n,at in models:
        s=scales.get(n,1); s=s if isinstance(s,list) else [s]*3; holder=uid(f'prefab/{name}/{label}'); kids[root].append(holder); kids[holder]=[]
        comps[holder]={ID:{"id":holder,"name":label,"visible":True},**place(at,s)}
        for key,mesh,mat in parts(n):
            i=uid(f'prefab/{name}/{label}/{key}'); kids[holder].append(i); comps[i]={ID:{"id":i,"name":key,"visible":True},**place(),DRAW:{"mesh":mesh,"material":mat,"cast_shadows":True}}
    dump(f'{A}/{PREFABS}/{name}.cxprefab',{"data":{"components":comps,"hierarchy":kids,"roots":[root]},"root":root}); meta(f'{PREFABS}/{name}','960f1d60-3ad4-4f1d-92d3-cceb0e0623d7')
if mode=='pieces':
    BODY,COLLIDER='8cac1bae-e3c3-4ee6-b672-7689e9c10f7e','53a682cb-a207-4c4c-8795-63f38351c7ef'
    known={os.path.basename(f)[:-6] for f in glob.glob(f'{A}/{MATS}/*.cxmat')}
    for n in names:
        # the same material as on the whole prop: by its name when it has textures, else by its colour
        j=gltf(f'{src}/{n}.glb'); ids=iter(i['id'] for i in json.load(open(f'{src}/{n}.meta'))['inner'] if i['type_uuid']==MESH)
        meshes=[[(next(ids),p) for p in m['primitives']] for m in j['meshes']]; assert next(ids,None) is None,n
        root=uid('broken/'+n); comps={root:{ID:{"id":root,"name":n+' pieces',"visible":True},**place()}}; kids={root:[]}
        for k,node in enumerate(j['nodes']):
            i=uid(f'broken/{n}/{k}'); kids[root].append(i); kids[i]=[]; comps[i]={ID:{"id":i,"name":node['name'],"visible":True},**place(node.get('translation',(0,0,0)))}
            for q,(mesh,p) in enumerate(meshes[node['mesh']]):
                m=j['materials'][p['material']]; label=m['name'].split('.')[0]; mat=uid(f'{MATS}/{label if label in known else paint(n,m)[0]}')
                part=uid(f'broken/{n}/{k}/{q}'); kids[i].append(part); comps[part]={ID:{"id":part,"name":f'{node["name"]} {q}',"visible":True},**place(),DRAW:{"mesh":mesh,"material":mat,"cast_shadows":True}}
            if node['name'].startswith('stays'): continue
            half=[max(.04,.9*max(max(abs(j['accessors'][p['attributes']['POSITION']][e][x]) for e in('min','max')) for _,p in meshes[node['mesh']])) for x in range(3)]
            comps[i][BODY]={"ty":"Dynamic","mass":0.0,"gravity_scale":1.6,"can_sleep":True}
            comps[i][COLLIDER]={"shape":{"Cuboid":{"half_extents":half}},"friction":.8,"density":100.0,"groups":{"memberships":16,"filter":239}}
        dump(f'{A}/{PREFABS}/broken/{n}.cxprefab',{"data":{"components":comps,"hierarchy":kids,"roots":[root]},"root":root}); meta(f'{PREFABS}/broken/{n}','960f1d60-3ad4-4f1d-92d3-cceb0e0623d7')
    print(len(names),'broken prefabs'); sys.exit()
for n in names:
    if not n.startswith('windmill'): prefab(n,[('Model',n,(0,0,0))])
prefab('windmill',[('Tower','windmill',(0,0,0)),('Sails','windmill_sails',(0,7.45,2.75))])
# the sails turn
f=f'{A}/{PREFABS}/windmill.cxprefab'; w=json.load(open(f)); w['data']['components'][uid('prefab/windmill/Sails')]['7d1c52a6-48be-4f0e-9b37-c5e0a2f8d614']={"speed":20.0}; dump(f,w)
print('prefabs written')
