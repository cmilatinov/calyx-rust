import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from round import *
out,which=sys.argv[sys.argv.index('--')+1:]; reset(); random.seed(4)
WOOD=(('w1','#94683D'),('w2','#875D35'),('dark','#64432A'),('red','#A93226'),('red_dark','#8C281F'),('iron','#4A4D50'))
def mats(*m):
    for a,b in m: material(a,b)
def roll(x,y,z,axis='X'): return Matrix.Translation((x,y,z))@Matrix.Rotation(math.pi/2,4,'Y' if axis=='X' else 'X')
def greenhouse():
    mats(('white','#E3DFD4'),('glass','#BFDDE6'),('green','#74875F'),('door','#8A5E36'),('door2','#74492A'),('iron','#4A4D50'),('soil','#5B4230'),('w1','#94683D'),('leaf','#5C8A3A'),('leaf2','#6F9E45'),('tomato','#C23B2C'),('pot','#B0623C'),('floor','#A9A08E'))
    gm=GROUPS['glass'][0]; gm.node_tree.nodes['Principled BSDF'].inputs['Alpha'].default_value=.3; gm.surface_render_method='BLENDED'
    X=1.5; E=2.6; T=4.0; c=Vector((0,0,T-.06)); K=[Vector((-X,-X,0)),Vector((X,-X,0)),Vector((X,X,0)),Vector((-X,X,0))]; up=lambda v,z:Vector((v.x,v.y,z))
    def pane(vs,t=.025):
        vs=[Vector(v) for v in vs]; n=(vs[1]-vs[0]).cross(vs[2]-vs[0]).normalized()*t/2; k=len(vs)
        poly('glass',[v-n for v in vs]+[v+n for v in vs],[tuple(range(k))[::-1],tuple(range(k,2*k))]+[(i,(i+1)%k,k+(i+1)%k,k+i) for i in range(k)])
    box('floor',(0,0,.06),(2*X,2*X,.12)); 
    for k in range(4): a,b=K[k],K[(k+1)%4]; m=(a+b)/2; s=(b-a).normalized(); n=m.normalized(); beam('white',up(a,.09)-s*.1+n*.02,up(b,.09)+s*.1+n*.02,.2,.18,(0,0,1),.015)
    for k in range(4):
        a,b=K[k],K[(k+1)%4]; m=(a+b)/2; n=m.normalized(); s=(b-a).normalized(); A=up(m,T); P=lambda u,z,o=0:m+s*u+n*o+Vector((0,0,z))
        beam('white',up(a,0),up(a,E+.06),.2,.2,n,.02); beam('white',P(-X,E),P(X,E),.15,.15,n,.015)
        pane([up(a,E),up(b,E),A-Vector((0,0,.05))]); 
        for p in(a,b): pane([up(p,E),A-Vector((0,0,.03)),c])
        for j,p in enumerate((a,b)): beam('white',up(p,E-.05)+n*(.03+.004*j),A+n*(.03+.004*j)+Vector((0,0,.03)),.16,.17,n,.015)
        beam('white',A+Vector((0,0,.03)),c+Vector((0,0,.07)),.13,.12,(0,0,1),.012); beam('white',up(a,E+.02),c+Vector((0,0,.02)),.1,.09,(0,0,1)); beam('white',P(0,E),A-Vector((0,0,.1)),.08,.08,n)
        R=Matrix((s,n,(0,0,1))).transposed()
        if k==0:
            for x in(-1,1): box('green',P(x*.98,.5,-.02),(.86,.1,.76)); box('white',P(x*.98,.92),(.9,.15,.1),None,.012); box('white',P(x*.98,1.76),(.9,.1,.07)); box('white',P(x*.56,1.3),(.11,.15,2.5),None,.012); pane([P(x*.98-.42,.95),P(x*.98+.42,.95),P(x*.98+.42,E),P(x*.98-.42,E)])
            for x in(-.44,.44): box('door',P(x,1.25,.02),(.13,.12,2.25),None,.012)
            for z,h in((.24,.24),(1.05,.14),(2.3,.16)): box('door',P(0,z,.02),(.8,.12,h),None,.012)
            box('door2',P(0,.66,.02),(.78,.07,.72)); pane([P(-.38,1.1),P(.38,1.1),P(.38,2.25),P(-.38,2.25)]); box('white',P(0,2.44),(1.2,.15,.12),None,.012); box('iron',P(.4,1.2,.12),(.08,.1,.08),None,.02)
        else:
            box('green',P(0,.5,-.02),(2*X-.2,.1,.76),R); box('white',P(0,.92),(2*X-.2,.15,.1),R,.012); box('white',P(0,1.76),(2*X-.2,.1,.07),R)
            for x in(-.75,0,.75): box('white',P(x,1.76),(.08,.11,1.62),R)
            pane([P(-X+.08,.95),P(X-.08,.95),P(X-.08,E),P(-X+.08,E)])
    # raised beds with tomato plants on both sides, pots at the back
    for s in(-1,1):
        box('w1',(s*.98,.05,.45),(.66,2.4,.66),None,.02); box('soil',(s*.98,.05,.78),(.56,2.3,.06))
        for i in range(4):
            y=-.85+.6*i; h=random.uniform(1.0,1.3); box('w1',(s*.98,y,.8+h/2),(.05,.05,h))
            for j in range(4):
                r=.3-.045*j; z=1.0+.27*j; q=random.uniform(0,3); lathe(('leaf','leaf2')[(i+j)%2],[(0,z-r*.7),(r*.8,z-r*.35),(r,z),(r*.65,z+r*.45),(0,z+r*.6)],7,Matrix.Translation((s*.98+random.uniform(-.05,.05),y,0))@Matrix.Rotation(q,4,'Z'))
                if j<3: w=random.uniform(0,6.28); box('tomato',(s*.98+math.cos(w)*r*.95,y+math.sin(w)*r*.95,z),(.11,.11,.11),None,.035)
    for x in(-.3,.3): m=Matrix.Translation((x,1.05,.12)); lathe('pot',[(0,0),(.15,0),(.21,.32),(0,.32)],10,m); lathe('leaf2',[(0,.3),(.26,.45),(.3,.65),(.18,.9),(0,1.0)],7,m)
    disc('white',.15,T-.04,.09,T+.22,10); done('greenhouse',out); return (4.6,-6.4,5),(0,0,1.9)
def crane():
    mats(('concrete',CONCRETE),('yellow','#D9A62E'),('yellow2','#C08E25'),('dark','#4A4D50'),('glass','#7FA3B0'),('red','#A93226'))
    Vv=Vector; w=.42; Z0,Z1=.45,7.2
    box('concrete',(0,0,.2),(2.6,2.6,.4),None,.06); box('dark',(0,0,.44),(1.15,1.15,.12),None,.02)
    def lattice(A,B,sec,n,mat,t=.13,d=.075):
        """A lattice arm from A to B with corner posts at the offsets in sec."""
        A,B=Vv(A),Vv(B); D=(B-A).normalized(); k=len(sec); up=Vv(sec[0]).normalized()
        for q in sec: beam(mat,A+Vv(q),B+Vv(q),t,t,up)
        for i in range(n+1):
            p=A+(B-A)*i/n
            for j in range(k):
                a,b=Vv(sec[j]),Vv(sec[(j+1)%k]); side=(b-a).cross(D); beam(mat,p+a,p+b,d,d,D)
                if i<n: q=A+(B-A)*(i+1)/n; beam(mat,(p+a) if (i+j)%2 else (p+b),(q+b) if (i+j)%2 else (q+a),d,d,side)
    lattice((0,0,Z0),(0,0,Z1),[(-w,-w,0),(w,-w,0),(w,w,0),(-w,w,0)],7,'yellow')
    disc('dark',.72,Z1,.72,Z1+.2,20); box('yellow2',(0,0,Z1+.33),(1.1,1.1,.26),None,.03)
    # the cab hangs at the front, under the arm
    box('yellow',(-.95,-.62,Z1-.02),(1.05,.85,1.1),None,.05); box('glass',(-1.46,-.62,Z1+.1),(.08,.66,.62),None,.015); box('glass',(-1.05,-1.045,Z1+.1),(.62,.06,.62),None,.015); box('glass',(-1.05,-.195,Z1+.1),(.62,.06,.62),None,.015)
    J=Z1+.62; tri=[(0,-.32,0),(0,.32,0),(0,0,.58)]
    lattice((-.35,0,J),(-6.8,0,J),tri,8,'yellow',.11,.065); lattice((.35,0,J),(2.9,0,J),tri,3,'yellow',.11,.065)
    # counterweight: a row of slabs hung on bars under the back arm
    for i in range(3):
        x=1.86+.36*i; box('concrete',(x,0,J-.68),(.3,.86,.98),None,.035); box('dark',(x,0,J-.1),(.1,.8,.1))
        for s in(-1,1): box('dark',(x,s*.26,J-.16),(.07,.07,.14))
    box('yellow2',(2.92,0,J+.2),(.1,.76,.68),None,.02); box('yellow2',(-6.85,0,J+.2),(.12,.8,.75),None,.02)
    top=Z1+2.6
    for x,y in((-.35,-.35),(.35,-.35),(.35,.35),(-.35,.35)): beam('yellow',(x,y,Z1+.4),(x*.15,y*.15,top),.12,.12,(1,0,0))
    for z,q in((Z1+1.3,.24),(Z1+1.9,.15)): box('yellow2',(0,0,z),(q*2+.1,q*2+.1,.08))
    box('red',(0,0,top+.05),(.24,.24,.22),None,.03); box('red',(-6.85,0,J+.68),(.16,.16,.2),None,.03)
    for e in((-3.4,0,J+.6),(-6.3,0,J+.6),(2.6,0,J+.6)): beam('dark',(0,0,top-.05),e,.05,.05,(0,1,0))
    # trolley, rope and hook
    x=-4.9; box('dark',(x,0,J-.1),(.6,.72,.16),None,.02)
    for s in(-1,1): box('dark',(x+s*.1,0,J-1.55),(.04,.04,2.8))
    box('red',(x,0,J-3.05),(.42,.24,.46),None,.05); hk=[(0,-3.25),(0,-3.5),(.2,-3.66),(.22,-3.88),(.06,-4.04),(-.16,-3.99),(-.23,-3.82)]
    for (x0,z0),(x1,z1) in zip(hk,hk[1:]): d=Vv((x1-x0,0,z1-z0)).normalized()*.03; beam('dark',Vv((x+x0,0,J+z0))-d,Vv((x+x1,0,J+z1))+d,.12,.12,(0,1,0),.012)
    done('depot_crane',out); render(f'{out}/p_crane_b.png',(7,-9,9.5),(1.2,0,7.4),lens=52,size=560); return (-9,-15,10),(-1.6,0,4.8)
def rock(which,parts):
    """Plain rocks: a few points round an egg shape, wrapped tight."""
    import bmesh
    mats(('r1',STONE[1]),('r2',STONE[0]))
    for i,(seed,at,size,k) in enumerate(parts):
        rnd=random.Random(seed); bm=bmesh.new()
        for j in range(k):
            z=1-2*(j+.5)/k; a=j*2.39996+rnd.uniform(-.25,.25); r=math.sqrt(1-z*z); f=rnd.uniform(.86,1.05); bm.verts.new((r*math.cos(a)*size[0]*f+at[0],r*math.sin(a)*size[1]*f+at[1],max(0,z*size[2]*f+size[2]*.3+at[2])))
        bmesh.ops.convex_hull(bm,input=bm.verts[:]); bmesh.ops.dissolve_limit(bm,angle_limit=math.radians(14),verts=bm.verts[:],edges=bm.edges[:]); bm.verts.index_update(); loose=[v for v in bm.verts if not v.link_faces]; bmesh.ops.delete(bm,geom=loose,context='VERTS'); bm.verts.index_update()
        poly(('r1','r2')[i%2],[v.co.copy() for v in bm.verts],[tuple(v.index for v in f.verts) for f in bm.faces],.045); bm.free()
    finish(which,out); return (3.2,-4.6,3.2),(0,0,.6)
def rock_large(): return rock('rock_large',((3,(0,0,0),(1.25,1.0,1.05),15),))
def rock_medium(): return rock('rock_medium',((8,(-.25,.1,0),(.72,.62,.68),13),(5,(.62,-.25,0),(.42,.4,.36),11)))
eye,at=globals()[which](); render(f'{out}/p_{which}.png',eye,at,lens=52,size=560)
