import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
out=sys.argv[sys.argv.index('--')+1]
TAN=('t1','t2','t3')
def start(seed):
    reset(); GROUPS.clear(); random.seed(seed)
    for n,h in zip(TAN,STONE): material(n,h)
    material('cap',STONE_CAP); material('mortar',MORTAR)
def stone(mat,lo,hi,bev=.045):
    g=.008; o=box(mat,[(a+b)/2 for a,b in zip(lo,hi)],[b-a-2*g for a,b in zip(lo,hi)],None,bev); o.modifiers['b'].segments=2; return o
def course(axis,a,b,half,z0,z1,cuts,mat=None,off=0,jit=.02):
    """Blocks through the whole thickness, from a to b along an axis, cut at these shares."""
    e=[a]+[a+(b-a)*c for c in cuts]+[b]
    for p,q in zip(e,e[1:]):
        h=half+random.uniform(-jit,0); lo,hi=(p,off-h,z0),(q,off+h,z1)
        if axis=='y': lo,hi=(off-h,p,z0),(off+h,q,z1)
        stone(mat or random.choice(TAN),lo,hi)
def core(lo,hi): box('mortar',[(a+b)/2 for a,b in zip(lo,hi)],[b-a for a,b in zip(lo,hi)])
def pillar(x0,x1,split=None,slope=False):
    stone('t2',(x0,-.58,0),(x1,.58,.56)); 
    if split: 
        s=x0+(x1-x0)*split; stone('t1',(x0+.03,-.54,.56),(s,.54,.98)); stone('t3',(s,-.54,.56),(x1-.03,.54,.98)); stone('t3',(x0+.03,-.54,.98),(x1-.03,.54,1.36))
    else: stone('t1',(x0+.03,-.54,.56),(x1-.03,.54,1.36))
    if slope:
        a,b=x0,x1; v=[(a,-.6,1.35),(b,-.6,1.35),(b,.6,1.35),(a,.6,1.35),(a+.09,-.51,1.6),(b-.09,-.51,1.6),(b-.09,.51,1.6),(a+.09,.51,1.6)]; o=poly('cap',v,F,.035); o.modifiers['b'].segments=2
    else: stone('cap',(x0-.0,-.6,1.36),(x1+.0,.6,1.6))
# long wall: two pillars, two courses of big blocks and a flat cap between them
start(1); core((-1.9,-.38,0.02),(1.9,.38,1.1))
pillar(-2,-1.18); pillar(1.18,2)
course('x',-1.18,1.18,.5,0,.56,(.22,.68)); course('x',-1.18,1.18,.44,.56,1.02,(.42,.66)); course('x',-1.18,1.18,.5,1.02,1.22,(.2,.75),'cap')
finish('wall_long',out); render(out+'/wall_long.png',(3.6,-5.2,3.6),(0,0,.7),lens=52,size=640)
# short wall: smaller blocks and pillars with sloped caps
start(5); core((-.9,-.36,.02),(.9,.36,1.1))
pillar(-1,-.4,.45,True); pillar(.4,1,.55,True)
course('x',-.4,.4,.5,0,.42,(.45,)); course('x',-.4,.4,.45,.42,.84,(.62,)); course('x',-.4,.4,.49,.84,1.16,(.4,),'cap')
finish('wall_short',out); render(out+'/wall_short.png',(2.4,-3.6,2.9),(0,0,.72),lens=52,size=640)
