import sys,os; sys.path.insert(0,os.path.dirname(os.path.abspath(__file__)))
from kit import *
out=sys.argv[sys.argv.index('--')+1]
def crate(name,s,boards):
    reset(); GROUPS.clear(); random.seed(3)
    material('frame','#93633A'); material('brace','#A06D41'); material('board','#7E5430'); material('board_b','#75502F'); material('gap','#3E2A1A'); material('metal','#7C828A'); material('bolt','#5B6068')
    h=s/2; f=s*.13; b=s*.012
    box('gap',(0,0,h),(s-f*1.05,s-f*1.05,s-f*1.05))
    # one side is made facing -Y and turned to the others; the lid has boards only
    faces=[Matrix.Rotation(i*math.pi/2,3,'Z') for i in range(4)]+[Matrix.Rotation(-math.pi/2,3,'X'),Matrix.Rotation(math.pi/2,3,'X')]
    c=Vector((0,0,h)); inner=s-2*f
    for k,m in enumerate(faces):
        at=lambda x,y,z: c+m@Vector((x,y,z))
        w=inner/boards
        for i in range(boards):
            box(random.choice(('board','board_b')),at(0,-h+f*.50,-inner/2+w*(i+.5)),(inner+f*.3,f*.3,w-s*.014),m,0)
        if k<4:
            l=inner*math.sqrt(2)-f*.15
            for a,y in((math.pi/4,.24),(-math.pi/4,.27)): box('brace',at(0,-h+f*y,0),(l,f*.30,f*.72),m@Matrix.Rotation(a,3,'Y'),b*.6)
    for i in range(4):
        r=Matrix.Rotation(i*math.pi/2,3,'Z')
        box('frame',c+r@Vector((h-f/2,h-f/2,0)),(f,f,s-.002),r,b)
        for z in(-1,1): box('frame',c+r@Vector((0,h-f/2-.001*s,z*(h-f/2-.001*s))),(s-2*f+.01,f,f),r,b)
    g=f*1.32
    for x in(-1,1):
        for y in(-1,1):
            for z in(0,1):
                p=Vector((x*(h-g/2+s*.012),y*(h-g/2+s*.012),z*(s-g+s*.012)+g/2)); 
                box('metal',p,(g,g,g),None,b*1.3)
                o=g/2+s*.004
                for d in((x*o,0,0),(0,y*o,0))+(((0,0,o),) if z else ()): box('bolt',p+Vector(d),(s*.028,)*3,Matrix.Rotation(math.pi/4,3,'Z' if d[2] else 'X' if d[0] else 'Y'))
    finish(name,out)
    render(f'{out}/{name}.png',(s*2.0,-s*2.3,s*2.2),(0,0,s*.47),lens=60,size=640)
crate('crate_framed',1.1,4); crate('crate_large',1.7,5)
