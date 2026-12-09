"""Generates the NSIS installer artwork (sidebar 164x314, header 150x57) at 2x and downsamples."""
import sys, math, random
from PIL import Image, ImageDraw, ImageFont, ImageFilter

out = sys.argv[1]
icon = Image.open(sys.argv[2]).convert("RGBA")
F = "C:/Windows/Fonts/"
TOP, BOT = (8, 22, 48), (14, 84, 170)   # navy -> brand blue
ACCENT = (96, 205, 255)

def gradient(w, h, angle=True):
    img = Image.new("RGB", (w, h))
    px = img.load()
    for y in range(h):
        for x in range(w):
            t = (y / h * 0.8 + x / w * 0.2) if angle else y / h
            t = max(0, min(1, t))
            px[x, y] = tuple(int(TOP[i] + (BOT[i] - TOP[i]) * t) for i in range(3))
    return img

def stars(img, n, seed, max_r, max_y=1.0):
    rnd = random.Random(seed)
    layer = Image.new("RGBA", img.size, (0, 0, 0, 0))
    d = ImageDraw.Draw(layer)
    for _ in range(n):
        x, y = rnd.uniform(0, img.width), rnd.uniform(0, img.height * max_y)
        r = rnd.uniform(0.6, max_r)
        a = int(rnd.uniform(60, 200))
        d.ellipse([x - r, y - r, x + r, y + r], fill=(255, 255, 255, a))
    return layer

def star4(d, cx, cy, r, fill):
    pts = []
    for i in range(8):
        ang = math.pi / 4 * i - math.pi / 2
        rr = r if i % 2 == 0 else r * 0.22
        pts.append((cx + rr * math.cos(ang), cy + rr * math.sin(ang)))
    d.polygon(pts, fill=fill)

def glow(size, center, radius, color, alpha):
    g = Image.new("RGBA", size, (0, 0, 0, 0))
    ImageDraw.Draw(g).ellipse([center[0]-radius, center[1]-radius, center[0]+radius, center[1]+radius], fill=color + (alpha,))
    return g.filter(ImageFilter.GaussianBlur(radius * 0.6))

# ---------- sidebar (welcome / finish page) ----------
S = 4
W, H = 164 * S, 314 * S
img = gradient(W, H).convert("RGBA")
img.alpha_composite(glow(img.size, (W * 0.5, H * 0.33), 70 * S, ACCENT, 90))
img.alpha_composite(stars(img, 45, 7, 1.6 * S, 0.5))
d = ImageDraw.Draw(img)
# diagonal light streak
streak = Image.new("RGBA", img.size, (0, 0, 0, 0))
ImageDraw.Draw(streak).polygon([(W*0.55, 0), (W*0.75, 0), (W*0.15, H), (W*-0.05, H)], fill=(255, 255, 255, 14))
img.alpha_composite(streak)
# icon
ic = icon.resize((84 * S, 84 * S), Image.LANCZOS)
shadow = Image.new("RGBA", img.size, (0, 0, 0, 0))
shadow.paste((0, 0, 0, 120), (int(W/2 - 40*S), int(70*S)), ic.split()[3].resize((80*S, 84*S)))
img.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(6 * S)))
img.alpha_composite(ic, (int(W / 2 - 42 * S), int(62 * S)))
d = ImageDraw.Draw(img)
star4(d, W/2 + 46*S, 58*S, 9*S, (255, 255, 255, 235))
star4(d, W/2 - 50*S, 150*S, 5*S, ACCENT + (220,))
# text
f_big = ImageFont.truetype(F + "segoeuib.ttf", 30 * S)
f_mid = ImageFont.truetype(F + "segoeuisl.ttf", 15 * S)
f_small = ImageFont.truetype(F + "segoeuib.ttf", 10 * S)
def center(text, y, font, fill):
    w = d.textlength(text, font=font)
    d.text(((W - w) / 2, y), text, font=font, fill=fill)
center("STAR", 172 * S, f_big, (255, 255, 255, 255))
center("Clothing Manager", 210 * S, f_mid, (220, 236, 255, 255))
d.rounded_rectangle([W/2 - 18*S, 236*S, W/2 + 18*S, 238*S], radius=S, fill=ACCENT + (255,))
center("GTA V  ·  FiveM", 254 * S, f_small, (190, 215, 245, 255))
img.convert("RGB").resize((164, 314), Image.LANCZOS).save(out + "/sidebar.bmp")

# ---------- header (inner pages, top right) ----------
W, H = 150 * S, 57 * S
img = gradient(W, H, angle=False).convert("RGBA")
img.alpha_composite(glow(img.size, (W * 0.25, H * 0.5), 30 * S, ACCENT, 80))
img.alpha_composite(stars(img, 25, 3, 1.2 * S))
ic = icon.resize((40 * S, 40 * S), Image.LANCZOS)
img.alpha_composite(ic, (int(10 * S), int(8.5 * S)))
d = ImageDraw.Draw(img)
star4(d, 47*S, 10*S, 4.5*S, (255, 255, 255, 230))
d.text((58 * S, 11 * S), "STAR", font=ImageFont.truetype(F + "segoeuib.ttf", 16 * S), fill=(255, 255, 255))
d.text((58 * S, 31 * S), "Clothing Manager", font=ImageFont.truetype(F + "segoeuisl.ttf", 10 * S), fill=(210, 230, 255))
img.convert("RGB").resize((150, 57), Image.LANCZOS).save(out + "/header.bmp")
print("ok")
