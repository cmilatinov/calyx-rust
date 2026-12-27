import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from round import *
out,which=sys.argv[sys.argv.index('--')+1:]; reset(); random.seed(6)
for a,b in (('s1',STONE[0]),('s2',STONE[1]),('s3',STONE[2]),('cap',STONE_CAP),('mortar',MORTAR),('concrete',CONCRETE),('w1','#94683D'),('w2','#875D35'),('w3','#9E7244'),('dark','#64432A'),('t1','#A9452F'),('t2','#9A3C2A'),('t3','#B5523A'),('slate','#6C7880'),('slate2','#616D75'),('glass','#3F5058'),('iron','#4A4D50'),('hole','#33291F')): material(a,b)
ST=('s1','s2','s3'); TL=('t1','t2','t3')
def frame(o,s,n): return Matrix((s,n,(0,0,1))).transposed(),(lambda u,z,k=0:Vector(o)+Vector(s)*u+Vector(n)*k+Vector((0,0,z)))
def stones(o,s,n,L,H,holes=(),rows=6,thick=.34,top=None):
    """A stone wall along s from the middle o, with holes (u0,u1,z0,z1); top(z) gives half its length in a gable."""
    s,n=Vector(s),Vector(n); R,P=frame(o,s,n); h=H/rows
    for r in range(rows):
        z0,z1=r*h,(r+1)*h; half=top((z0+z1)/2) if top else L/2
        if half<.15: continue
        cut=[(a,b) for a,b,c,d in holes if c<z1-.05 and d>z0+.05]; spans=[(-half,half)]
        for a,b in cut: spans=[q for x,y in spans for q in((x,min(y,a)),(max(x,b),y)) if q[1]-q[0]>.06]
        for x,y in spans:
            box('mortar',P((x+y)/2,(z0+z1)/2,-.02),(y-x-.04,thick-.12,h+.02),R); k=max(1,round((y-x)/.85+random.uniform(-.3,.3))); w=[random.uniform(.75,1.3) for _ in range(k)]; t=sum(w); u=x
            for q in w: e=u+(y-x)*q/t; box(random.choice(ST),P((u+e)/2,(z0+z1)/2,random.uniform(-.02,.02)),(e-u-.03,thick,h-.03),R,.04); u=e
def gable_back(axis,at,half,z0,z1):
    q=[(-half,z0),(half,z0),(0,z1)]; v=[((a,at+d,z) if axis=='y' else (at+d,a,z)) for d in(-.09,.09) for a,z in q]
    poly('s2',v,[(0,1,2),(5,4,3),(0,3,4,1),(1,4,5,2),(2,5,3,0)])
def window(o,s,n,u,z,w=.8,h=.85):
    s,n=Vector(s),Vector(n); R,P=frame(o,s,n); box('glass',P(u,z),(w,.12,h),R)
    for q in(-1,1): box('dark',P(u+q*w/2,z,.08),(.12,.3,h+.1),R,.012)
    box('dark',P(u,z+h/2+.06,.1),(w+.4,.34,.16),R,.02); box('dark',P(u,z-h/2-.05,.12),(w+.3,.36,.12),R,.02); box('dark',P(u,z,.09),(.06,.08,h),R); box('dark',P(u,z,.09),(w,.08,.06),R)
def door(o,s,n,u,w=1.1,h=2.1):
    s,n=Vector(s),Vector(n); R,P=frame(o,s,n)
    for i in range(4): box(('w1','w2')[i%2],P(u-w/2+w*(i+.5)/4,h/2+.05,.04),(w/4-.02,.14,h-.1),R,.012)
    for q in(-1,1): box('dark',P(u+q*(w/2+.06),h/2,.08),(.15,.32,h),R,.015)
    box('dark',P(u,h+.08,.1),(w+.5,.36,.2),R,.02); box('iron',P(u+.32,1.05,.15),(.08,.1,.08),R,.02); box('cap',P(u,.07,.4),(w+.4,.6,.15),R,.03)
    for z in(.5,1.6): box('dark',P(u,z,.13),(w-.1,.06,.13),R,.01)
def slope(axis,side,ridge,run,drop,half,rows,cols,colors,gone=lambda r,c:False,t=.09,lift=.1):
    """Tiles down one side of a roof whose ridge runs along axis."""
    along=Vector((1,0,0)) if axis=='x' else Vector((0,1,0)); outw=Vector((0,side,0)) if axis=='x' else Vector((side,0,0)); a=Vector((0,0,ridge)); d=outw*run-Vector((0,0,drop)); n=(outw*drop+Vector((0,0,run))).normalized(); w=2*half/cols; f=d.normalized()
    for r in range(rows):
        for c in range(cols):
            if gone(r,c): continue
            u=along*(-half+w*(c+.5)); beam(random.choice(colors),a+d*(r/rows)+u+n*lift,a+d*((r+1)/rows+.05+random.uniform(0,.02))+u+n*(lift+.05),w-.025,t,n+f*.1,.015)
def stack(x,y,w,z0,z1,rows):
    h=(z1-z0)/rows; box('mortar',(x,y,(z0+z1)/2),(w-.16,w-.16,z1-z0))
    for r in range(rows):
        z=z0+h*(r+.5); f=(.56,.44)[r%2]
        for s in(-1,1): box(random.choice(ST),(x+(s*w/2+(-w/2 if s>0 else w/2)*(f if s>0 else 1-f)),y,z),(w*(f if s>0 else 1-f)-.025,w,h-.03),None,.035)
    box('cap',(x,y,z1+.1),(w+.24,w+.24,.2),None,.04); box('hole',(x,y,z1+.2),(w-.35,w-.35,.03))
def farmhouse():
    X,Y,H,T=4.0,3.2,2.9,5.5; g=lambda z:(Y-.12)*(1-(z+.12)/(T-H-.05))
    stones((0,-Y,0),(1,0,0),(0,-1,0),2*X+.3,H,((-.62,.62,0,2.2),(-2.9,-1.9,1.0,2.1),(1.9,2.9,1.0,2.1))); door((0,-Y,0),(1,0,0),(0,-1,0),0); window((0,-Y,0),(1,0,0),(0,-1,0),-2.4,1.55); window((0,-Y,0),(1,0,0),(0,-1,0),2.4,1.55)
    stones((0,Y,0),(-1,0,0),(0,1,0),2*X+.3,H,((-2.5,-1.5,1.0,2.1),(1.5,2.5,1.0,2.1))); window((0,Y,0),(-1,0,0),(0,1,0),-2,1.55); window((0,Y,0),(-1,0,0),(0,1,0),2,1.55)
    for s in(-1,1):
        o=(s*X,0,0); stones(o,(0,s,0),(s,0,0),2*Y-.3,H,((-.5,.5,1.0,2.1),) if s>0 else ()); stones((s*X,0,H),(0,s,0),(s,0,0),0,T-H-.35,(),5,top=g)
        if s>0: window(o,(0,s,0),(s,0,0),0,1.55)
    for q in(-1,1): gable_back('x',q*X,Y+.1,H-.05,T-.05)
    box('w2',(0,0,.06),(2*X-.2,2*Y-.2,.12)); stack(-X-.1,.9,1.15,0,6.3,13)
    for y in(-1,1): box('dark',(0,y*(Y-.08),H-.06),(2*X+.5,.2,.18),None,.02)
    box('w1',(0,0,T-.04),(2*X+.5,.2,.26),None,.02); D=Vector((0,Y+.45,-(T-H)*(Y+.45)/Y))
    for i in range(9):
        x=-X-.05+(2*X+.1)*i/8
        for s in(-1,1): d=Vector((0,s*D.y,D.z)); beam(('w1','w2')[i%2],Vector((x,0,T+.004*s)),Vector((x,0,T))+d*(1 if (i,s) not in((4,-1),(5,1)) else .55),.15,.2,(1,0,0),.015)
    for x in(-2,0,2): box('w2',(x,0,H+.12),(.2,2*Y-.3,.2),None,.015)
    hole=lambda s:(lambda r,c:((c-(6.2 if s<0 else 8))/3.4)**2+((r-1.0)/3.3)**2<1+.25*math.sin(c*2.3+r*1.7+s) or (r==0 and c%3==1 and 3<c<11))
    for s in(-1,1): slope('x',s,T,D.y,-D.z,X+.35,6,13,TL,hole(s))
    for i in(0,1,2,3,10,11,12): box(TL[i%3],(-X-.05+.68*i-.05,0,T+.26),(.62,.34,.14),None,.04)
    done('farmhouse',out); return (10,-13,10.5),(0,0,2.5)
def chimney():
    X=1.55; H=2.1; T=3.5; g=lambda z:(X-.12)*(1-(z+.12)/(T-H-.05))
    stones((0,-X,0),(1,0,0),(0,-1,0),2*X+.3,H,((-.5,.5,0,1.7),),5); door((0,-X,0),(1,0,0),(0,-1,0),0,.85,1.65); stones((0,X,0),(-1,0,0),(0,1,0),2*X+.3,H,(),5)
    for s in(-1,1): stones((s*X,0,0),(0,s,0),(s,0,0),2*X-.3,H,((-.38,.38,.85,1.55),) if s<0 else (),5); s<0 and window((s*X,0,0),(0,s,0),(s,0,0),0,1.2,.65,.6)
    for s in(-1,1): stones((0,s*X,H),(s*-1,0,0),(0,s,0),0,T-H-.2,(),3,top=g)
    box('hole',(0,0,1.1),(2*X-.3,2*X-.3,2.1))
    for q in(-1,1): gable_back('y',q*X,X+.1,H-.05,T-.02)
    for s in(-1,1): slope('y',s,T,X+.35,(T-H)*(X+.35)/X,X+.35,4,6,('slate','slate2'),lift=.08)
    box('slate2',(0,0,T+.12),(.3,2*X+.8,.16),None,.04)
    for s in(-1,1):
        for y in(-1,1): a=Vector((0,y*(X+.33+.004*s),T-.04)); beam('dark',a,a+Vector((s*(X+.35),0,-(T-H)*(X+.35)/X)),.12,.2,(-s*0+s*(T-H),0,X),.015)
    stack(X+.42,.25,.62,0,3.75,9); done('chimney',out); return (6,-8,6.5),(0,0,2.3)
def depot_shed():
    X,Y,H,T=3.1,2.2,2.7,4.2
    box('concrete',(0,0,.13),(2*X+.8,2*Y+.8,.26),None,.04); box('dark',(0,0,H/2+.1),(2*X-.1,2*Y-.1,H-.3)); n=22
    for i in range(n):
        for s in(-1,1): box(('w1','w2','w3')[random.randrange(3)],(-X+2*X*(i+.5)/n,s*Y,.26+(H-.26)/2),(2*X/n-.02,.1,H-.26),None,.01)
    for i in range(16):
        y=-Y+2*Y*(i+.5)/16; top=H+(T-H)*(1-abs(y)/Y)-.05
        for s in(-1,1): box(('w1','w2','w3')[random.randrange(3)],(s*X,y,(.26+top)/2),(.1,2*Y/16-.02,top-.26),None,.01)
    for x in(-1,1):
        for y in(-1,1): box('dark',(x*X,y*Y,.26+(H-.26)/2),(.22,.22,H-.26),None,.02)
    y=-Y-.09
    for s in(-1,1):
        for i in range(4): box(('w2','w1')[i%2],(s*(.17+.31*i),y,1.35),(.29,.09,2.1),None,.01)
        c=s*.635
        for z in(.38,2.32): box('dark',(c,y-.06,z),(1.24,.06,.16),None,.01)
        for x in(.08,1.19): box('dark',(s*x,y-.063,1.35),(.13,.06,2.1),None,.01)
        beam('dark',(c-.5,y-.055,.45),(c+.5,y-.055,2.25),.13,.05,(0,1,0)); beam('dark',(c+.5,y-.045,.45),(c-.5,y-.045,2.25),.13,.05,(0,1,0)); box('iron',(s*.2,y-.12,1.3),(.06,.08,.34),None,.015)
    box('dark',(0,y,2.5),(2.8,.14,.16),None,.015)
    for s in(-1,1): window((s*X,0,0),(0,s,0),(s,0,0),0,1.65,1.1,.95)
    d=Vector((0,Y+.4,-(T-H)*(Y+.4)/Y)); k=26; w=(2*X+.8)/k
    for s in(-1,1):
        e=Vector((0,s*d.y,d.z)); nn=Vector((0,s*-d.z,d.y)); 
        for i in range(k): x=-X-.4+w*(i+.5); a=Vector((x,0,T+(.03 if i%2 else .1))); beam(('slate2','slate')[i%2==0],a,a+e,w*(1.05 if i%2 else .8),.09,nn,.02)
        for x in(-1,1): a=Vector((x*(X+.36),0,T-.08+.004*s)); beam('dark',a,a+e,.1,.2,nn,.012)
    box('slate',(0,0,T+.16),(2*X+.86,.34,.1),None,.03); done('depot_shed',out); return (8,-10,7.5),(0,0,1.8)
def bridge():
    W,L=2.5,7.2
    for x in(-1,0,1): box('dark',(x*1.9,0,-.14),(.3,2*L,.32),None,.02)
    n=40
    for i in range(n): box(('w1','w2','w3')[random.randrange(3)],(random.uniform(-.04,.04),-L+2*L*(i+.5)/n,.08),(2*W,2*L/n-.03,.14),None,.015)
    for s in(-1,1):
        for i in range(8): box('dark',(s*(W-.12),-L+.3+(2*L-.6)*i/7,.6),(.24,.24,1.1),None,.025)
        for z,h in((1.02,.16),(.6,.12)): box('w1',(s*(W-.12),0,z),(.12,2*L-.5,h),None,.015)
        for y in(-1,1):
            for q,(dx,dy,z,w) in enumerate(((0,0,-.35,1.3),(.05,.02,.12,1.05))): box(ST[(q+(y>0))%3],(s*(W+.35+dx),y*(L-.25+dy),z),(w,w,.5),Matrix.Rotation(.12*s*y+.1*q,3,'Z'),.08)
            box('cap',(s*(W+.38),y*(L-.23),.42),(.95,.95,.14),None,.04)
    done('bridge',out); return (8.5,-11,8),(0,0,0)
eye,at=globals()[which](); render(f'{out}/q_{which}.png',eye,at,lens=52,size=560)
