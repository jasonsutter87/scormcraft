"""Draws the pictures of the built-in skin Pocket: python3 pocket_skin.py ../skins/pocket/media

An original design: a wide teal shell with a coral edge."""
import os,sys
out=sys.argv[1]
W,H=1600,860
def dpad(cx,cy,press=None):
    a,l=42,106 # half width of an arm, its length
    body=f'M{cx-a} {cy-l}h{2*a}v{l-a}h{l-a}v{2*a}h-{l-a}v{l-a}h-{2*a}v-{l-a}h-{l-a}v-{2*a}h{l-a}z'
    return f'''<circle cx="{cx}" cy="{cy}" r="140" fill="url(#well)"/>
<path d="{body}" fill="#0d2226" stroke="#0d2226" stroke-width="22" stroke-linejoin="round" transform="translate(0 7)" opacity=".55"/>
<path d="{body}" fill="url(#pad)" stroke="url(#pad)" stroke-width="16" stroke-linejoin="round"/>
<circle cx="{cx}" cy="{cy}" r="26" fill="#13262b"/>
<path d="M{cx-88} {cy}l26 -18v36z M{cx+88} {cy}l-26 -18v36z" fill="#ffd9a0"/>
<path d="M{cx} {cy-88}l-18 26h36z M{cx} {cy+88}l-18 -26h36z" fill="#3d5a61"/>'''
def button(cx,cy,r,letter,g='coral'):
    return f'''<circle cx="{cx}" cy="{cy+8}" r="{r+4}" fill="#0d2226" opacity=".45"/><circle cx="{cx}" cy="{cy}" r="{r}" fill="url(#{g})"/><ellipse cx="{cx-r*.25:.0f}" cy="{cy-r*.42:.0f}" rx="{r*.5:.0f}" ry="{r*.24:.0f}" fill="#fff" opacity=".28"/>'''+letter
# Letters are drawn, so the picture needs no font.
def A(x,y,c): return f'<path d="M{x-17} {y+22}L{x} {y-22}L{x+17} {y+22}M{x-11} {y+8}H{x+11}" fill="none" stroke="{c}" stroke-width="7" stroke-linecap="round" stroke-linejoin="round"/>'
def B(x,y,c): return f'<path d="M{x-13} {y-22}V{y+22}H{x+3}a12.5 12.5 0 0 0 0 -24H{x-13}H{x+1}a10 10 0 0 0 0 -20z" fill="none" stroke="{c}" stroke-width="7" stroke-linejoin="round"/>'
defs='''<defs>
<linearGradient id="shell" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3fa7a3"/><stop offset=".55" stop-color="#2c8583"/><stop offset="1" stop-color="#1f6668"/></linearGradient>
<linearGradient id="edge" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff9a76"/><stop offset="1" stop-color="#c94f3d"/></linearGradient>
<linearGradient id="bezel" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1b2a30"/><stop offset="1" stop-color="#2c4048"/></linearGradient>
<radialGradient id="well"><stop offset=".6" stop-color="#1d5f61"/><stop offset="1" stop-color="#1d5f61" stop-opacity="0"/></radialGradient>
<linearGradient id="pad" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#2d444b"/><stop offset="1" stop-color="#17292e"/></linearGradient>
<linearGradient id="coral" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#ff8f6b"/><stop offset="1" stop-color="#d9553f"/></linearGradient>
<linearGradient id="pressed" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#b94431"/><stop offset="1" stop-color="#e0674d"/></linearGradient>
</defs>'''
svg=lambda w,h,b:f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" width="{w}" height="{h}">{b}</svg>\n'
def shell(i): # wide body, the lower corners rounder than the upper
    x,y,X,Y=20+i,20+i,1580-i,840-i
    r,R=110-i*.8,210-i*.8
    return f'M{x+r} {y}H{X-r}Q{X} {y} {X} {y+r}V{Y-R}Q{X} {Y} {X-R} {Y}H{x+R}Q{x} {Y} {x} {Y-R}V{y+r}Q{x} {y} {x+r} {y}Z'
slots=''.join(f'<rect x="{1330+i*30}" y="690" width="12" height="78" rx="6" transform="rotate(24 {1336+i*30} 729)" fill="#174e50"/>' for i in range(5))
screws=''.join(f'<circle cx="{x}" cy="{y}" r="11" fill="#1f6668"/><path d="M{x-6} {y-6}l12 12" stroke="#123f41" stroke-width="4"/>' for x,y in((118,96),(1482,96)))
start=lambda x,y,f='#17292e':f'<rect x="{x-62}" y="{y-20}" width="124" height="40" rx="20" fill="{f}"/><path d="M{x-16} {y-8}h32M{x-16} {y}h32M{x-16} {y+8}h32" stroke="#ffd9a0" stroke-width="4" stroke-linecap="round"/>'
art=defs+f'''<path d="{shell(0)}" fill="url(#edge)"/><path d="{shell(16)}" fill="url(#shell)"/>
<path d="{shell(26)}" fill="none" stroke="#fff" stroke-opacity=".16" stroke-width="4"/>
{screws}
<rect x="322" y="62" width="956" height="640" rx="44" fill="#1a5658"/><rect x="330" y="66" width="940" height="628" rx="40" fill="url(#bezel)"/>
<rect x="354" y="122" width="892" height="510" rx="10" fill="#0a1215"/>
<circle cx="376" cy="95" r="9" fill="#ff6b52"/><circle cx="373" cy="92" r="3" fill="#ffd2c7"/>
<path d="M400 95h470" stroke="#ff8f6b" stroke-width="4" stroke-linecap="round" opacity=".7"/><path d="M400 104h470" stroke="#3fa7a3" stroke-width="4" stroke-linecap="round" opacity=".7"/>
{dpad(184,372)}
{button(1452,316,62,A(1452,316,"#5c1b12"))}{button(1370,452,62,B(1370,452,"#5c1b12"))}
{start(800,768)}
{slots}'''
os.makedirs(out,exist_ok=True)
open(f'{out}/shell.svg','w').write(svg(W,H,art))
for n,l in(('a',A),('b',B)):
    open(f'{out}/{n}-pressed.svg','w').write(svg(140,140,defs+f'<circle cx="70" cy="70" r="66" fill="#143f41"/><circle cx="70" cy="74" r="62" fill="url(#pressed)"/>'+l(70,74,"#4a130b")))
    open(f'{out}/{n}-lit.svg','w').write(svg(140,140,f'<circle cx="70" cy="70" r="65" fill="none" stroke="#fff3d6" stroke-width="6"/>'))
for n,d in(('left','M14 48l30 -21v42z'),('right','M82 48l-30 -21v42z')):
    for s,c,b in(('lit','#fff3d6','none'),('pressed','#ff8f6b','#0b181b')):
        open(f'{out}/{n}-{s}.svg','w').write(svg(96,96,(f'<rect x="2" y="2" width="92" height="92" rx="10" fill="{b}"/>' if b!='none' else '')+f'<path d="{d}" fill="{c}"/>'))
open(f'{out}/start-pressed.svg','w').write(svg(140,56,start(70,28,'#0b181b').replace('#ffd9a0','#ff8f6b')))
