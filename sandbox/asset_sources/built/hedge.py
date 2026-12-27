import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
out=sys.argv[sys.argv.index('--')+1]; reset(); random.seed(11)
G=('g1','g2','g3','g4')
for n,h in zip(G,('#4E8A2C','#5C9A35','#437A27','#6BA83F')): material(n,h)
material('dark','#2C5520'); material('post','#7D5A38')
X,Y,Z=2.15,.64,1.48; r=.2
o=box('dark',(0,0,Z/2),(2*X,2*Y,Z),None,r); o.modifiers['b'].segments=3
V={g:[] for g in G}; FA={g:[] for g in G}
def leaf(p,n,down):
    n=(n+Vector([random.uniform(-.3,.3) for _ in 'xyz'])).normalized(); d=(down-n*down.dot(n)).normalized(); s=n.cross(d); l=random.uniform(.21,.29); w=l*.36
    g=random.choice(G); k=len(V[g]); b=p+n*.015; V[g]+=[b,b+d*l*.42+s*w+n*.03,b+d*l+n*.055,b+d*l*.42-s*w+n*.03,b+d*l*.45+n*.075]
    f=[(k,k+1,k+4),(k+1,k+2,k+4),(k+2,k+3,k+4),(k+3,k,k+4)]; FA[g]+=f
def side(nx,ny,nz,U,W,count):
    n=Vector((nx,ny,nz)); 
    for i in range(count):
        u=((i+.5)*.6180339)%1*2-1; w=((i+.5)*.7548777)%1*2-1
        if nz: p=Vector((u*U,w*W,Z+.02*math.sin(u*9)+.01)); dn=Vector((random.uniform(-1,1),random.uniform(-1,1),0))
        elif ny: p=Vector((u*U,ny*Y,Z/2+w*W)); dn=Vector((random.uniform(-.35,.35),0,-1))
        else: p=Vector((nx*X,u*U,Z/2+w*W)); dn=Vector((0,random.uniform(-.35,.35),-1))
        q=Vector((max(-X+r,min(X-r,p.x)),max(-Y+r,min(Y-r,p.y)),max(0,min(Z-r,p.z)))); m=p-q   # round the edges
        if m.length>1e-4: m.normalize(); p=q+m*(r+.0); n2=m
        else: n2=n
        leaf(p,n2,dn)
side(0,0,1,X,Y,230)
for s in(-1,1): side(0,s,0,X,Z/2-.02,270); side(s,0,0,Y,Z/2-.02,80)
def edge(s,U,along,count):
    for i in range(count):
        u=((i+.5)*.6180339)%1*2-1; a=math.radians(8+74*(((i+.5)*.7548777)%1)); c,z=math.cos(a),math.sin(a)
        if along=='x': n=Vector((0,s*c,z)); p=Vector((u*U,s*(Y-r),Z-r))+n*r
        else: n=Vector((s*c,0,z)); p=Vector((s*(X-r),u*U,Z-r))+n*r
        leaf(p,n,Vector((random.uniform(-.3,.3),random.uniform(-.3,.3),-1)))
for s in(-1,1): edge(s,X-.05,'x',110); edge(s,Y-.05,'y',32)
for g in G: poly(g,V[g],FA[g])
for x in(-X+.12,0,X-.12):
    for s in(-1,1): box('post',(x,s*(Y+.05),.83),(.13,.13,1.66),None,.015)
box('post',(0,0,1.58),(.12,2*Y+.1,.09),None,.012)
for s in(-1,1): box('post',(0,s*(Y+.045),.72),(2*X-.2,.06,.08))
finish('hedgerow',out); render(out+'/hedgerow.png',(4.0,-5.4,4.0),(0,0,.7),lens=52,size=760)
