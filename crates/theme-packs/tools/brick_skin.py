"""Draws the pictures of the built-in skin Brick: python3 brick_skin.py ../skins/brick/media

An original design: an upright grey handheld with a green screen, squarer than
a real one so that a 16:9 slide gets most of it. No name or logo on it."""
import os,sys
out=sys.argv[1]
W,H=1400,1440
PAD=(230,1110)       # centre of the pad
A_,B_=(1196,1040),(1040,1120)  # centres of A and B
R=62                 # their radius
PILLS=((600,1296),(790,1296))  # Select and Start
svg=lambda w,h,b:f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{b}</svg>\n'
defs='''<defs>
<linearGradient id="shell" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#dcdad3"/><stop offset=".6" stop-color="#cbc9c1"/><stop offset="1" stop-color="#b6b4ac"/></linearGradient>
<linearGradient id="edge" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#a9a79f"/><stop offset="1" stop-color="#85837c"/></linearGradient>
<linearGradient id="bezel" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#5c606c"/><stop offset="1" stop-color="#474a55"/></linearGradient>
<linearGradient id="pad" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3a3c42"/><stop offset="1" stop-color="#22232a"/></linearGradient>
<linearGradient id="berry" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#b43a6a"/><stop offset="1" stop-color="#85244c"/></linearGradient>
<linearGradient id="pressed" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#6e1c3e"/><stop offset="1" stop-color="#9a2c58"/></linearGradient>
<radialGradient id="well"><stop offset=".62" stop-color="#a8a69e"/><stop offset="1" stop-color="#a8a69e" stop-opacity="0"/></radialGradient>
</defs>'''
def body(i): # four rounded corners, the lower right one much rounder
    x,y,X,Y=20+i,20+i,W-20-i,H-20-i
    r,R2=44-i*.6,200-i*.8
    return f'M{x+r} {y}H{X-r}Q{X} {y} {X} {y+r}V{Y-R2}Q{X} {Y} {X-R2} {Y}H{x+r+30}Q{x} {Y} {x} {Y-r-30}V{y+r}Q{x} {y} {x+r} {y}Z'
def dpad(cx,cy):
    a,l=40,108
    arm=f'M{cx-a} {cy-l}h{2*a}v{l-a}h{l-a}v{2*a}h-{l-a}v{l-a}h-{2*a}v-{l-a}h-{l-a}v-{2*a}h{l-a}z'
    return f'''<circle cx="{cx}" cy="{cy}" r="150" fill="url(#well)"/>
<path d="{arm}" fill="#5f5d57" stroke="#5f5d57" stroke-width="20" stroke-linejoin="round" transform="translate(0 8)" opacity=".5"/>
<path d="{arm}" fill="url(#pad)" stroke="url(#pad)" stroke-width="14" stroke-linejoin="round"/>
<circle cx="{cx}" cy="{cy}" r="24" fill="#2b2c32"/><circle cx="{cx}" cy="{cy}" r="16" fill="none" stroke="#45474e" stroke-width="3"/>'''
# Letters are drawn, so the picture needs no font.
def A(x,y,c): return f'<path d="M{x-13} {y+17}L{x} {y-17}L{x+13} {y+17}M{x-8} {y+6}H{x+8}" fill="none" stroke="{c}" stroke-width="6" stroke-linecap="round" stroke-linejoin="round"/>'
def B(x,y,c): return f'<path d="M{x-10} {y-17}V{y+17}H{x+2}a9.5 9.5 0 0 0 0 -19H{x-10}H{x+1}a7.5 7.5 0 0 0 0 -15z" fill="none" stroke="{c}" stroke-width="6" stroke-linejoin="round"/>'
def button(cx,cy,letter):
    return f'''<circle cx="{cx}" cy="{cy+9}" r="{R+3}" fill="#6f6d66" opacity=".45"/><circle cx="{cx}" cy="{cy}" r="{R}" fill="url(#berry)"/>
<ellipse cx="{cx-R*.22:.0f}" cy="{cy-R*.42:.0f}" rx="{R*.48:.0f}" ry="{R*.22:.0f}" fill="#fff" opacity=".22"/>{letter(cx,cy+R+34,"#6a2444")}'''
def pill(cx,cy,fill='#6b6a66',ridge=True):
    return f'<g transform="rotate(-25 {cx} {cy})"><rect x="{cx-52}" y="{cy-15}" width="104" height="30" rx="15" fill="{fill}"/>'+(f'<rect x="{cx-44}" y="{cy-10}" width="88" height="6" rx="3" fill="#fff" opacity=".18"/>' if ridge else '')+'</g>'
# A triangle for Start and a square for Select, under them, drawn as shapes.
marks=(f'<rect x="{PILLS[0][0]-9}" y="{PILLS[0][1]+44}" width="18" height="18" rx="3" fill="#6a68a0"/>'
       f'<path d="M{PILLS[1][0]-9} {PILLS[1][1]+42}l20 11l-20 11z" fill="#6a68a0"/>')
slots=''.join(f'<rect x="{1110+i*32}" y="1240" width="14" height="120" rx="7" transform="rotate(-28 {1117+i*32} 1300)" fill="#9a988f"/>' for i in range(6))
ridges=''.join(f'<rect x="{80+i*40}" y="34" width="22" height="8" rx="4" fill="#b3b1a9"/>' for i in range(4))+''.join(f'<rect x="{W-102-i*40}" y="34" width="22" height="8" rx="4" fill="#b3b1a9"/>' for i in range(4))
art=defs+f'''<path d="{body(0)}" fill="url(#edge)"/><path d="{body(10)}" fill="url(#shell)"/>
<path d="{body(18)}" fill="none" stroke="#fff" stroke-opacity=".35" stroke-width="3"/>
{ridges}<path d="M60 58H{W-60}" stroke="#a9a79f" stroke-width="3"/>
<path d="M40 72H{W-40}V850Q{W-40} 906 {W-96} 906H40Z" fill="#8f8d86" transform="translate(0 4)" opacity=".5"/>
<path d="M60 72H{W-60}Q{W-40} 72 {W-40} 92V850Q{W-40} 906 {W-96} 906H60Q40 906 40 886V92Q40 72 60 72Z" fill="url(#bezel)"/>
<rect x="64" y="106" width="1272" height="719" rx="6" fill="#151a12"/>
<circle cx="88" cy="90" r="8" fill="#e0465a"/><circle cx="86" cy="88" r="3" fill="#ffc9cf"/>
<path d="M112 90H660" stroke="#8a87c8" stroke-width="4" stroke-linecap="round" opacity=".8"/>
{dpad(*PAD)}
{button(*A_,A)}{button(*B_,B)}
{pill(*PILLS[0])}{pill(*PILLS[1])}{marks}
{slots}'''
os.makedirs(out,exist_ok=True)
open(f'{out}/shell.svg','w').write(svg(W,H,art))
s=2*R+16
for n,l in(('a',A),('b',B)):
    c=s/2
    open(f'{out}/{n}-pressed.svg','w').write(svg(s,s,defs+f'<circle cx="{c}" cy="{c}" r="{R+4}" fill="#8f8d86"/><circle cx="{c}" cy="{c+5}" r="{R}" fill="url(#pressed)"/>'))
    open(f'{out}/{n}-lit.svg','w').write(svg(s,s,f'<circle cx="{c}" cy="{c}" r="{R+3}" fill="none" stroke="#fff7e0" stroke-width="6"/>'))
# The pad's arms, 96 px square zones either side of its centre: pressed, the arm sinks in.
for n,flip in(('left',False),('right',True)):
    arrow='M22 48l22 -15v30z' if not flip else 'M74 48l-22 -15v30z'
    arm='<rect x="6" y="8" width="90" height="80" rx="8" fill="#15161a"/>' if not flip else '<rect x="0" y="8" width="90" height="80" rx="8" fill="#15161a"/>'
    open(f'{out}/{n}-pressed.svg','w').write(svg(96,96,arm+f'<path d="{arrow}" fill="#8a87c8"/>'))
    open(f'{out}/{n}-lit.svg','w').write(svg(96,96,f'<path d="{arrow}" fill="#fff7e0"/>'))
for n,(x,y) in(('select',PILLS[0]),('start',PILLS[1])):
    open(f'{out}/{n}-pressed.svg','w').write(svg(140,80,pill(70,40,'#3f3e3b',False)))
