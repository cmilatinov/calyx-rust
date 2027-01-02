# powerups.py <folder>: the four powerups, lying flat to be read from above, and the pad they turn over.
import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
out=sys.argv[sys.argv.index('--')+1]; DARK='#2F3A46'; PALE='#F4EFE2'
def slab(mat,outline,z0,z1,bevel=.05):
    """A plate with the outline, given counterclockwise, from z0 up to z1."""
    n=len(outline); v=[(x,y,z) for z in(z0,z1) for x,y in outline]
    return poly(mat,v,[tuple(range(n))[::-1],tuple(range(n,2*n))]+[(i,(i+1)%n,n+(i+1)%n,n+i) for i in range(n)],bevel)
def circle(r,n,c=(0,0),a0=0,a1=360): return [(c[0]+r*math.cos(math.radians(a0+(a1-a0)*i/n)),c[1]+r*math.sin(math.radians(a0+(a1-a0)*i/n))) for i in range(n+(a1-a0<360))]
def turned(points,degrees): c,s=math.cos(math.radians(degrees)),math.sin(math.radians(degrees)); return [(x*c-y*s,x*s+y*c) for x,y in points]
# Turbo: a bolt
reset(); GROUPS.clear(); material('bolt','#35D07A')
slab('bolt',[(.17,.95),(-.68,-.13),(-.1,-.13),(-.26,-.95),(.68,.22),(.06,.22)],-.16,.16); finish('powerup_turbo',out)
# Heavy hits: a sledgehammer
reset(); GROUPS.clear(); material('head','#F0479F'); material('band','#FFC2E0'); material('handle','#D9A25C')
t=lambda *p:turned(p,-35)
slab('handle',t((-.12,-1.0),(.12,-1.0),(.12,.3),(-.12,.3)),-.12,.12)
slab('head',t((-.5,.2),(.5,.2),(.5,.85),(-.5,.85)),-.24,.24,.06)
for e in(-1,1): slab('band',t(*sorted([(e*.48,.13),(e*.74,.13),(e*.74,.92),(e*.48,.92)],key=lambda p:math.atan2(p[1]-.5,p[0]-e*.61))),-.3,.3,.06)
finish('powerup_heavy_hits',out)
# Rapid fire: three rounds
reset(); GROUPS.clear(); material('case','#FFC21F'); material('tip','#F7863B'); material('base','#B87F14')
for i in(-1,0,1):
    x=i*.5; w=.2; y=.14*(i==0)
    slab('base',[(x-w,-.9+y),(x+w,-.9+y),(x+w,-.72+y),(x-w,-.72+y)],-.17,.17); slab('case',[(x-w,-.68+y),(x+w,-.68+y),(x+w,.12+y),(x-w,.12+y)],-.17,.17)
    slab('tip',[(x-w,.15+y),(x+w,.15+y),(x+w*.9,.42+y),(x+w*.55,.64+y),(x,.76+y),(x-w*.55,.64+y),(x-w*.9,.42+y)],-.17,.17)
finish('powerup_rapid_fire',out)
# Repair: a wrench
reset(); GROUPS.clear(); material('steel','#2FC9D6')
def jaw(y,up): # an open end round (0,y)
    p=circle(.42,14,(0,y),-90,63)+[(.17,y+.02),(-.17,y+.02)]+circle(.42,14,(0,y),117,256)
    return p if up else [(-a,2*y-b) for a,b in p]
for e in(1,-1): slab('steel',turned(jaw(e*.66,e>0),-40),-.17,.17)
slab('steel',turned([(-.17,-.5),(.17,-.5),(.17,.5),(-.17,.5)],-40),-.13,.13); finish('powerup_repair',out)
# The pad
reset(); GROUPS.clear(); material('pad',DARK); material('rim',PALE)
slab('rim',circle(1.45,32),0,.12,.04); slab('pad',circle(1.25,32),.05,.17,.03); finish('powerup_pad',out)
