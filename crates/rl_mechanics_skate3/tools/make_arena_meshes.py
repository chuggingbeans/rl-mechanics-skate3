# -*- coding: utf-8 -*-
"""Generate arena + boost pad + boost flame meshes (.s3mesh) for the Rocket League plugin.

Pure Python + Pillow. Run: python make_arena_meshes.py --out D:\\...\\converted
"""
import argparse, struct, io, math, os
from pathlib import Path
try:
    from PIL import Image, ImageDraw
except Exception as e:
    raise SystemExit("Pillow required: %s" % e)

MAGIC = b"S3MSH1\0\0"

def write_png(img):
    buf = io.BytesIO()
    img.save(buf, format="PNG")
    return buf.getvalue()

def write_s3mesh(path, meshes, textures, materials):
    # meshes: list of (verts list of (pos tuple3, normal tuple3, uv tuple2))
    # textures: list of (name, png_bytes)
    # materials: list of (name, tex_index, list of triangle vertex-index ranges?) 
    # We'll instead accept materials as list of (name, tex_index, tris) where tris is list of vertex indices triples? 
    # Simpler: build vertex list globally and material ranges.
    pass

# We'll implement a MeshBuilder
class MeshBuilder:
    def __init__(self):
        self.verts = []  # (pos, normal, uv)
        self.materials = []  # (name, tex_index, first, count)
        self.textures = []  # (name, png_bytes)
        self._tex_index = {}
    def texture(self, name, png_bytes):
        if name not in self._tex_index:
            self._tex_index[name] = len(self.textures)
            self.textures.append((name, png_bytes))
        return self._tex_index[name]
    def add_material_tris(self, name, tex_index, tris):
        # tris: list of 3-tuples of (pos,normal,uv)
        first = len(self.verts)
        for t in tris:
            for v in t:
                self.verts.append(v)
        count = len(self.verts) - first
        self.materials.append((name, tex_index, first, count))
    def dump(self, path):
        # flatten
        vc = len(self.verts)
        ic = vc  # non-indexed: one index per vertex
        mc = len(self.materials)
        tc = len(self.textures)
        payload = bytearray()
        payload += MAGIC
        payload += struct.pack("<4I", vc, ic, mc, tc)
        for name, png in self.textures:
            nb = name.encode("utf-8")
            payload += struct.pack("<I", len(nb)) + nb + struct.pack("<I", len(png)) + png
        for name, ti, first, count in self.materials:
            nb = name.encode("utf-8")
            payload += struct.pack("<I", len(nb)) + nb + struct.pack("<3I", ti, first, count)
        vertices = bytearray()
        for pos, n, uv in self.verts:
            vertices += struct.pack("<8f", pos[0], pos[1], pos[2], n[0], n[1], n[2], uv[0], uv[1])
        indices = bytearray()
        for i in range(vc):
            indices += struct.pack("<I", i)
        payload += vertices + indices
        Path(path).write_bytes(payload)
        print("wrote", path, len(payload), "bytes,", vc, "verts,", mc, "mats")

def quad(p0,p1,p2,p3, n, uv0,uv1,uv2,uv3):
    return [(p0,n,uv0),(p1,n,uv1),(p2,n,uv2),(p0,n,uv0),(p2,n,uv2),(p3,n,uv3)]

def make_textures(out):
    # turf
    img = Image.new("RGB", (512,512), (34,110,50))
    d = ImageDraw.Draw(img)
    for i in range(0,512,16):
        shade = 28 if (i//16)%2==0 else 40
        d.rectangle([0,i,511,i+15], fill=(34+shade,110+shade,50+shade))
    # white lines
    def line(x1,y1,x2,y2,w=3):
        d.line([x1,y1,x2,y2], fill=(240,240,240), width=w)
    # scale: 512 px = 102.4 m => 5 px/m. field half 51.2 -> 256
    cx,cy=256,256
    # halfway line vertical
    line(cx,0,cx,511,4)
    # centre circle
    r=45  # 9m
    d.ellipse([cx-r,cy-r,cx+r,cy+r], outline=(240,240,240), width=3)
    # centre spot
    d.ellipse([cx-3,cy-3,cx+3,cy+3], fill=(240,240,240))
    # goal boxes at ends: x near 0 and 511, width ~ 18m=90px, depth 5.5m=27px
    for sx in [0,511]:
        x = 27 if sx==0 else 511-27
        d.rectangle([min(x,27) if False else (0 if sx==0 else 511-27), cy-45, (27 if sx==0 else 511), cy+45], outline=(240,240,240), width=3)
    turf_png = write_png(img)

    # wall texture
    wimg = Image.new("RGB", (256,128), (40,50,70))
    wd = ImageDraw.Draw(wimg)
    for y in range(128):
        for x in range(256):
            pass
    wd.rectangle([0,90,255,127], fill=(60,90,140))
    wd.rectangle([0,0,255,8], fill=(80,120,180))
    wall_png = write_png(wimg)

    # net texture
    nimg = Image.new("RGB", (128,128), (20,25,35))
    nd = ImageDraw.Draw(nimg)
    for i in range(0,128,8):
        nd.line([i,0,i,127], fill=(60,70,90), width=1)
        nd.line([0,i,127,i], fill=(60,70,90), width=1)
    net_png = write_png(nimg)

    # ceiling texture
    cimg = Image.new("RGB", (64,64), (25,30,45))
    ceiling_png = write_png(cimg)

    # boost big texture (bright, opaque, glowing orange/yellow)
    bimg = Image.new("RGB", (256,256), (255,120,0))
    bd = ImageDraw.Draw(bimg)
    cx=cy=128
    # outer yellow ring
    bd.ellipse([cx-120,cy-120,cx+120,cy+120], fill=(255,200,0))
    bd.ellipse([cx-95,cy-95,cx+95,cy+95], fill=(255,130,0))
    # inner bright core
    bd.ellipse([cx-70,cy-70,cx+70,cy+70], fill=(255,180,0))
    bd.ellipse([cx-40,cy-40,cx+40,cy+40], fill=(255,230,80))
    # star emblem
    for i in range(5):
        a = (i*72-90)*3.14159/180.0
        x = int(cx + 28*math.cos(a)); y = int(cy + 28*math.sin(a))
        bd.ellipse([x-6,y-6,x+6,y+6], fill=(255,255,180))
    boost_big_png = write_png(bimg)

    # boost small texture (bright, opaque)
    simg = Image.new("RGB", (128,128), (255,120,0))
    sd = ImageDraw.Draw(simg)
    cx=cy=64
    sd.ellipse([cx-58,cy-58,cx+58,cy+58], fill=(255,200,0))
    sd.ellipse([cx-42,cy-42,cx+42,cy+42], fill=(255,130,0))
    sd.ellipse([cx-24,cy-24,cx+24,cy+24], fill=(255,220,60))
    sd.ellipse([cx-10,cy-10,cx+10,cy+10], fill=(255,255,180))
    boost_small_png = write_png(simg)

    # flame texture
    fimg = Image.new("RGBA", (64,128), (0,0,0,0))
    fd = ImageDraw.Draw(fimg)
    for y in range(128):
        for x in range(64):
            # cone from bottom (wide) to top (point)
            half = (128-y)/128.0*28 + 2
            if abs(x-32) <= half:
                t = y/128.0
                r = int(255)
                g = int(220 - 120*t)
                b = int(40)
                a = int(230*(1-t*0.3))
                fimg.putpixel((x,y),(r,g,b,a))
    flame_png = write_png(fimg)

    return {
        "turf": turf_png, "wall": wall_png, "net": net_png, "ceiling": ceiling_png,
        "boost_big": boost_big_png, "boost_small": boost_small_png, "flame": flame_png,
    }

def min(a,b): return a if a<b else b

def build_arena(tex):
    mb = MeshBuilder()
    ti_turf = mb.texture("turf", tex["turf"])
    ti_wall = mb.texture("wall", tex["wall"])
    ti_net = mb.texture("net", tex["net"])
    ti_ceiling = mb.texture("ceiling", tex["ceiling"])

    hl = 51.2; hw = 40.96; h = 20.44
    ghw = 8.93; gh = 6.42775; goal_depth = 8.0  # visual depth

    # floor (2 tris) normal +Y
    # vertices in engine frame: x=forward, y=up, z=lateral
    floor = [
        ((-hl,0.0,-hw),(0,1,0),(0,0)), ((hl,0.0,-hw),(0,1,0),(1,0)),
        ((hl,0.0,hw),(0,1,0),(1,1)), ((-hl,0.0,hw),(0,1,0),(0,1)),
    ]
    # two tris
    tris = []
    tris.append((floor[0],floor[1],floor[2]))
    tris.append((floor[0],floor[2],floor[3]))
    mb.add_material_tris("turf", ti_turf, tris)

    # ceiling
    ceil = [
        ((-hl,h,-hw),(0,-1,0),(0,0)), ((hl,h,-hw),(0,-1,0),(1,0)),
        ((hl,h,hw),(0,-1,0),(1,1)), ((-hl,h,hw),(0,-1,0),(0,1)),
    ]
    tris = []
    tris.append((ceil[0],ceil[2],ceil[1]))
    tris.append((ceil[0],ceil[3],ceil[2]))
    mb.add_material_tris("ceiling", ti_ceiling, tris)

    # side walls: z=+hw and z=-hw, from y=0..h, x=-hl..hl. Inset 0.02 toward center (z)
    inset = 0.02
    for sign in (-1,1):
        z = sign*hw - sign*inset  # toward center
        n = (0,0,sign*-1)  # normal pointing inward: for z=+hw wall, inward -Z
        # actually if wall at +hw, inward normal -Z
        nn = (0.0,0.0,-1.0) if sign>0 else (0.0,0.0,1.0)
        # build quads along x
        segs = 8
        tris=[]
        for i in range(segs):
            x0 = -hl + (2*hl)*i/segs
            x1 = -hl + (2*hl)*(i+1)/segs
            # quad: (x0,0,z)-(x1,0,z)-(x1,h,z)-(x0,h,z)
            a=((x0,0.0,z),nn,(i/segs,0.0))
            b=((x1,0.0,z),nn,((i+1)/segs,0.0))
            c=((x1,h,z),nn,((i+1)/segs,1.0))
            d=((x0,h,z),nn,(i/segs,1.0))
            tris.append((a,b,c)); tris.append((a,c,d))
        mb.add_material_tris("wall", ti_wall, tris)

    # end walls with goal opening: x=+hl and x=-hl, y 0..h, z -hw..hw, opening |z|<=ghw, y<=gh
    for sign in (-1,1):
        x = sign*hl - sign*inset
        nn = (-1.0,0.0,0.0) if sign>0 else (1.0,0.0,0.0)
        tris=[]
        # We'll create wall quads excluding opening region. Simpler: iterate z segments and y segments.
        nseg=12
        yseg=6
        for iy in range(yseg):
            y0 = h*iy/yseg
            y1 = h*(iy+1)/yseg
            for iz in range(nseg):
                z0 = -hw + (2*hw)*iz/nseg
                z1 = -hw + (2*hw)*(iz+1)/nseg
                zm = (z0+z1)/2
                ym = (y0+y1)/2
                # skip opening
                if abs(zm) <= ghw and ym <= gh:
                    continue
                a=((x,y0,z0),nn,(iz/nseg, iy/yseg))
                b=((x,y0,z1),nn,((iz+1)/nseg, iy/yseg))
                c=((x,y1,z1),nn,((iz+1)/nseg, (iy+1)/yseg))
                d=((x,y1,z0),nn,(iz/nseg, (iy+1)/yseg))
                tris.append((a,b,c)); tris.append((a,c,d))
        mb.add_material_tris("wall", ti_wall, tris)

    # goal frame: posts at z=±ghw from y=0..gh, crossbar at y=gh from z=-ghw..ghw (white using wall texture? use net? use wall with bright). We'll use wall texture but a separate material name "frame" with turf? Just use wall.
    frame_tris=[]
    thick=0.15
    for zs in (-ghw, ghw):
        # post: x near end, z center zs, y 0..gh
        x0 = sign*hl - sign*0.3  # slightly inside
        # Actually for both ends, x at ±(hl-0.3)
        for sign2 in (-1,1):
            x = sign2*(hl-0.3)
            nn = (0,0,1) if zs<0 else (0,0,-1)
            # post as thin box in z
            a=((x,0.0,zs-thick),nn,(0,0)); b=((x,0.0,zs+thick),nn,(1,0))
            c=((x,gh,zs+thick),nn,(1,1)); d=((x,gh,zs-thick),nn,(0,1))
            frame_tris.append((a,b,c)); frame_tris.append((a,c,d))
    # crossbar
    for sign2 in (-1,1):
        x = sign2*(hl-0.3)
        nn = (0,-1,0) if False else (0,1,0)
        # horizontal bar at y=gh
        for i in range(8):
            z0 = -ghw + (2*ghw)*i/8
            z1 = -ghw + (2*ghw)*(i+1)/8
            a=((x,gh-thick,z0),(0,0,1),(i/8,0)); b=((x,gh-thick,z1),(0,0,1),((i+1)/8,0))
            c=((x,gh+thick,z1),(0,0,1),((i+1)/8,1)); d=((x,gh+thick,z0),(0,0,1),(i/8,1))
            frame_tris.append((a,b,c)); frame_tris.append((a,c,d))
    mb.add_material_tris("frame", ti_wall, frame_tris)

    # goal net box: back at x=±60? Wait engine field half length 51.2, goal depth? RL goal is just opening; visual net box depth 1.5m behind goal line.
    net_tris=[]
    for sign in (-1,1):
        x_back = sign*60.0
        x_front = sign*hl
        # back wall
        for iz in range(6):
            z0 = -ghw + (2*ghw)*iz/6
            z1 = -ghw + (2*ghw)*(iz+1)/6
            for iy in range(4):
                y0 = gh*iy/4
                y1 = gh*(iy+1)/4
                n = (sign,0,0)  # outward
                a=((x_back,y0,z0),n,(iz/6,iy/4)); b=((x_back,y0,z1),n,((iz+1)/6,iy/4))
                c=((x_back,y1,z1),n,((iz+1)/6,(iy+1)/4)); d=((x_back,y1,z0),n,(iz/6,(iy+1)/4))
                net_tris.append((a,b,c)); net_tris.append((a,c,d))
        # side walls z=±ghw from x_front..x_back, y 0..gh
        for zs in (-ghw, ghw):
            nn = (0,0,1) if zs<0 else (0,0,-1)
            for ix in range(4):
                xa = x_front + (x_back-x_front)*ix/4
                xb = x_front + (x_back-x_front)*(ix+1)/4
                for iy in range(4):
                    y0 = gh*iy/4; y1=gh*(iy+1)/4
                    a=((xa,y0,zs),nn,(ix/4,iy/4)); b=((xb,y0,zs),nn,((ix+1)/4,iy/4))
                    c=((xb,y1,zs),nn,((ix+1)/4,(iy+1)/4)); d=((xa,y1,zs),nn,(ix/4,(iy+1)/4))
                    net_tris.append((a,b,c)); net_tris.append((a,c,d))
        # roof
        for ix in range(4):
            xa = x_front + (x_back-x_front)*ix/4
            xb = x_front + (x_back-x_front)*(ix+1)/4
            for iz in range(6):
                z0 = -ghw + (2*ghw)*iz/6
                z1 = -ghw + (2*ghw)*(iz+1)/6
                n=(0,-1,0)
                a=((xa,gh,z0),n,(ix/4,iz/6)); b=((xb,gh,z0),n,((ix+1)/4,iz/6))
                c=((xb,gh,z1),n,((ix+1)/4,(iz+1)/6)); d=((xa,gh,z1),n,(ix/4,(iz+1)/6))
                net_tris.append((a,b,c)); net_tris.append((a,c,d))
    mb.add_material_tris("net", ti_net, net_tris)

    return mb

def build_boostpad(tex, big):
    mb = MeshBuilder()
    ti = mb.texture("pad", tex["boost_big"] if big else tex["boost_small"])
    r = 1.6 if big else 0.9
    # disc in XZ plane at y=0.03, normal +Y
    segs=24
    tris=[]
    for i in range(segs):
        a1 = 2*math.pi*i/segs
        a2 = 2*math.pi*(i+1)/segs
        p0 = (0,0.03,0)
        p1 = (r*math.cos(a1),0.03,r*math.sin(a1))
        p2 = (r*math.cos(a2),0.03,r*math.sin(a2))
        uv0=(0.5,0.5)
        uv1=(0.5+0.5*math.cos(a1),0.5+0.5*math.sin(a1))
        uv2=(0.5+0.5*math.cos(a2),0.5+0.5*math.sin(a2))
        n=(0,1,0)
        tris.append(((p0,n,uv0),(p1,n,uv1),(p2,n,uv2)))
    mb.add_material_tris("pad", ti, tris)
    return mb

def build_flame(tex):
    mb = MeshBuilder()
    ti = mb.texture("flame", tex["flame"])
    # cone pointing along -X: base at x=0 (wide), tip at x=-1.2
    length=1.2; r=0.25
    segs=16
    tris=[]
    for i in range(segs):
        a1=2*math.pi*i/segs; a2=2*math.pi*(i+1)/segs
        # base ring at x=0
        b1=(0.0, r*math.cos(a1), r*math.sin(a1))
        b2=(0.0, r*math.cos(a2), r*math.sin(a2))
        tip=(-length,0.0,0.0)
        # side triangle
        uvb1=(i/segs,1.0); uvb2=((i+1)/segs,1.0); uvt=(0.5,0.0)
        n=(1,0,0)
        tris.append(((b1,n,uvb1),(b2,n,uvb2),(tip,n,uvt)))
        # base cap
        center=(0.0,0.0,0.0)
        tris.append(((center,n,(0.5,1.0)),(b2,n,uvb2),(b1,n,uvb1)))
    mb.add_material_tris("flame", ti, tris)
    return mb

def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", default=r"D:\streamer-clips-2\rl-assets\converted")
    args = ap.parse_args()
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    tex = make_textures(out)
    # arena
    build_arena(tex).dump(out / "arena.s3mesh")
    build_boostpad(tex, True).dump(out / "boostpad_big.s3mesh")
    build_boostpad(tex, False).dump(out / "boostpad_small.s3mesh")
    build_flame(tex).dump(out / "boostflame.s3mesh")

if __name__ == "__main__":
    main()
