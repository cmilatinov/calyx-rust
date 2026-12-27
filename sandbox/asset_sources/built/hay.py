import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
reset(); random.seed(7); out=sys.argv[sys.argv.index('--')+1]
tones=['s1','s2','s3','s4']
for n,h in zip(tones,('#D2A94E','#C1963F','#DDB960','#AE8436')): material(n,h)
material('core','#B08A3E'); material('twine','#7A5A34')
R,L=.60,1.2; N=28; C=Vector((0,0,R+.01))
def pt(a,x,r): return C+Vector((x,r*math.cos(a),r*math.sin(a)))
# rounded core
prof=[(-L/2,.02),(-L/2,R*.88),(-L/2+.05,R*.97),(L/2-.05,R*.97),(L/2,R*.88),(L/2,.02)]
v=[pt(2*math.pi*i/N,x,r) for x,r in prof for i in range(N)]
poly('core',v,[(j*N+i,j*N+(i+1)%N,(j+1)*N+(i+1)%N,(j+1)*N+i) for j in range(len(prof)-1) for i in range(N)])
V={t:[] for t in tones}; FA={t:[] for t in tones}
def straw(a,b,n,w,h):
    """A ridge from a to b that stands h out along n."""
    d=(b-a).normalized(); s=d.cross(n).normalized()*w/2; t=random.choice(tones); k=len(V[t]); V[t]+=[a-s,b-s*.6,b+s*.6,a+s,a+n*h,b+n*h]; FA[t]+=[(k,k+1,k+5,k+4),(k+4,k+5,k+2,k+3)]
# straw wound round the side, a little crossed
for i in range(330):
    a=2*math.pi*((i*.7549)%1)+random.uniform(-.1,.1); x=-L/2+.02+(L-.04)*((i*.618)%1); da=random.uniform(.45,.75); dx=random.uniform(-.07,.07); x2=max(-L/2+.01,min(L/2-.01,x+dx))
    r=R*.975+random.uniform(0,.018)
    for j in range(2):
        p,q=pt(a+da*j/2,x+(x2-x)*j/2,r),pt(a+da*(j+1)/2,x+(x2-x)*(j+1)/2,r); m=a+da*(j+.5)/2
        straw(p,q,Vector((0,math.cos(m),math.sin(m))),random.uniform(.05,.075),.026)
# the rolled ends: a spiral of straw, each end the other way round
for e in(-1,1):
    turns=6.5; n=int(turns*13)
    for i in range(n):
        for k in range(2 if i>n*.3 else 1):
            t=(i+random.random())/n; r=.03+(R*.93-.03)*t**.75; a=2*math.pi*turns*t**.75; da=min(.9,.21/max(r,.06))
            rr=r+random.uniform(-.012,.012); X=e*(L/2+random.uniform(0,.012)+.03*(1-r/R)); straw(pt(a,X,rr),pt(a+da,X,rr+.008),Vector((e,0,0)),.05,.026)
# tufts that stick out, mostly at the edges
for i in range(70):
    a=random.uniform(0,2*math.pi)
    if math.sin(a)<-.8: continue
    x=random.choice((-1,1))*(L/2-random.uniform(0,.06)) if i%3 else random.uniform(-L/2,L/2)
    o=Vector((0,math.cos(a),math.sin(a))); tng=Vector((0,-math.sin(a),math.cos(a))); d=(o*random.uniform(.35,.8)+tng*random.uniform(.4,1)+Vector((random.uniform(-.5,.5)+(.4 if x>0 else -.4),0,0))).normalized()
    p=pt(a,x,R*.95); straw(p,p+d*random.uniform(.12,.2),o,.03,.018)
for t in tones: poly(t,V[t],FA[t])
for x in(-.12,):
    v=[pt(2*math.pi*i/N,x+u,r) for u,r in((-.02,R+.012),(-.012,R+.036),(.012,R+.036),(.02,R+.012)) for i in range(N)]
    poly('twine',v,[(j*N+i,j*N+(i+1)%N,(j+1)*N+(i+1)%N,(j+1)*N+i) for j in range(3) for i in range(N)])
finish('hay_bale',out)
render(out+'/hay_bale.png',(2.6,-2.5,1.9),(0,0,.58),lens=60,size=800)
