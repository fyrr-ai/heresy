# /// script
# dependencies = ["numpy", "pillow"]
# ///
"""The banner: the logo, NULL and a lake of slime at night. It writes docs/assets/banner.png in five seconds."""
from PIL import ImageDraw, ImageFilter
from scene import *
from null import null, lamp

W, H, S = 640, 260, 4                                             # cells, and pixels per cell
BARRELS = [((1.95, .46, 1.3), .1, .12, -.32), ((.5, .36, 3.0), .3, -.2, .46)]      # where, and how it is turned
NULL_AT, NULL_TURN = (4.75, 0, 0), .3
DUCK = (-1.5, .02, 4.0)
rng = np.random.default_rng(7)
view = View(W, H, (0, 2.6, 16), (0, 2.15, 0), 6.5); pic = Picture(view)
yy, xx = np.mgrid[0:H, 0:W].astype(F)
shore = view.cell((0, 0, -6))[1]

# the logo, and how near to it every cell is: the scene is darker there
mark = Image.open(HERE / "logo.png"); mark = mark.resize((1600, round(1600 * mark.height / mark.width)), Image.LANCZOS); mark_at = (34, 44)
ink = Image.new("L", (W * S, H * S)); ink.paste(mark.getchannel("A"), mark_at)
near = np.clip(np.asarray(ink.filter(ImageFilter.GaussianBlur(46)).resize((W, H), Image.BOX)).astype(F) / 255 * 2.2, 0, 1)

# the sky and the moon
mx, my, mr = 498, 92, 78
far = np.hypot(xx - mx, yy - my)
sky = .08 + .34 * np.clip(yy / shore, 0, 1) ** 2.4 + .42 * np.exp(-np.maximum(far - mr, 0) / 50)
pic.paint(np.ones((H, W), bool), [K, V1, V2, V3], sky * (1 - .5 * near))
for x, y in zip(rng.integers(0, W, 46), rng.integers(0, int(shore * .62), 46)):
    if far[y, x] > mr + 20 and near[y, x] < .3: pic.ink[y, x] = W2 if rng.random() < .5 else V3
face = .84 - .34 * np.clip((xx - mx + (yy - my) * .5) / mr, -1, 1)
for cx, cy, cr in ((-34, -26, 15), (-46, 14, 8), (-14, 40, 11)):
    d = np.hypot(xx - mx - cx, yy - my - cy) / cr
    face = face - .3 * (d < 1) + .2 * ((d >= 1) & (d < 1.18))
pic.paint(far < mr, [V2, V3, (214, 170, 255), (250, 240, 255)], face)

# the lake: `x` and `z` of the world under every cell
down = np.minimum(view.rays[..., 1], -1e-4); t = -view.eye[1] / down
x, z = view.eye[0] + view.rays[..., 0] * t, view.eye[2] + view.rays[..., 2] * t
lake = (z > -6) & (view.rays[..., 1] < 0)

# the skull of the barrels is the one in the R of the logo
alpha = np.asarray(Image.open(HERE / "logo.png").getchannel("A")) < 128
todo, seen = [(850, 345)], np.zeros_like(alpha)
while todo:
    i, j = todo.pop()
    if 770 <= i < 930 and 300 <= j < 490 and alpha[j, i] and not seen[j, i]:
        seen[j, i] = True; todo += [(i + 1, j), (i - 1, j), (i, j + 1), (i, j - 1)]
ys, xs = np.where(seen); SKULL = seen[ys.min():ys.max() + 1, xs.min():xs.max() + 1]


def barrel(where, ax, ay, az):
    def thing(p):
        q = turned(p, where, ax=ax, ay=ay, az=az)
        x, y, z = q[..., 0], q[..., 1], q[..., 2]
        r = F(.6) + F(.035) * np.exp(-((np.abs(y) - F(.33)) / F(.07)) ** 2) + F(.04) * np.exp(-((np.abs(y) - F(.93)) / F(.05)) ** 2)
        side = np.hypot(x, z) - r
        d = np.maximum(np.maximum(side, np.abs(y) - F(.95)) * F(.8), -np.maximum(np.hypot(x, z) - F(.52), F(.86) - y))
        u, w = ((np.arctan2(x, z) * F(.6 / .86) + F(.5)) * SKULL.shape[1]).astype(int), ((F(.5) - y / F(.98)) * SKULL.shape[0]).astype(int)
        ok = (u >= 0) & (u < SKULL.shape[1]) & (w >= 0) & (w < SKULL.shape[0]) & (side > -F(.05))
        printed = np.zeros(len(x), bool); printed[ok] = SKULL[w[ok], u[ok]]
        goo = egg(q, (0, .9, 0), (.53, .12, .53))
        for a, low, thick in ((.98, -.3, .12), (.62, .5, .07), (-.12, .62, .07), (-.86, .1, .11), (-1.3, -.4, .1)):
            goo = melt(goo, limb(q, (np.sin(a) * .6, .95, np.cos(a) * .6), (np.sin(a) * .64, low, np.cos(a) * .64), thick * .8, thick), .12)
        return {"can": d + F(.001) * printed, "print": d + F(.001) * ~printed, "slime": goo}
    return thing


def duck(p):
    q = turned(p, DUCK, ay=.42, az=-.05) / F(.8) * v(-1, 1, 1)
    body = melt(melt(egg(q, (0, .12, 0), (.62, .36, .42)), egg(q, (.5, .3, 0), (.26, .2, .16)), .14), ball(q, (-.34, .62, 0), .3), .1)
    parts = {"can": np.minimum(body, egg(q, (.12, .22, .34), (.32, .17, .14))), "wood": np.minimum(egg(q, (-.66, .6, 0), (.17, .05, .13)), egg(q, (-.63, .52, 0), (.13, .035, .1))),
             "eye": np.minimum.reduce([ball(q, (-.5, .7, .2), .085), ball(q, (-.33, .7, .27), .075), ball(q, (-.42, .85, .17), .06)]),        # it swims here every day
             "pupil": np.minimum.reduce([ball(q, (-.545, .705, .262), .04), ball(q, (-.36, .705, .33), .036), ball(q, (-.45, .87, .22), .028)])}
    return {k: d * F(.8) for k, d in parts.items()}


turn = lambda p: turned(p, NULL_AT, ay=NULL_TURN)
things = [(barrel(*b), b[0], 90) for b in BARRELS] + [(lambda p: null(turn(p)), (NULL_AT[0], 2.2, 0), 150), (duck, DUCK, 60)]

# the slime is brighter where something stands in it, and it carries rings around it
spot = np.stack([x, np.zeros_like(x), z], -1)[lake]
gap = np.min([np.min(list(f(spot).values()), 0) for f, *_ in things], 0)
high = lambda x, z: np.sin(x * 2.1 + z * 1.1) * .5 + np.sin(x * 1.1 - z * 2.7 + 1) * .4 + np.sin(x * 5.3 + z * 3.1) * .22 + np.sin(gap * 13) * np.exp(-gap * 1.5) * 1.1
slope = high(x[lake], z[lake] + .05) - high(x[lake], z[lake] - .05)
glade = np.exp(-((x[lake] - 4.6) / 1.9) ** 2)                     # what the moon does on water
light = np.zeros((H, W), F)
light[lake] = .27 + 1.5 * slope * (.35 + .5 * glade) + .22 * glade + .5 * np.exp(-gap / .13) + .12 * np.clip((z[lake] + 6) / 14, 0, 1)
pic.paint(lake, [(5, 28, 8), D1, D2, G, L], light * (1 - .45 * near)); pic.depth[lake] = t[lake]

for f, where, wide in things:
    cx, cy = view.cell(where)
    if wide == 150:
        shine = lamp((0, 0, 0), null); f_lamp = lambda p, n, ink, ray: shine(turn(p), turned(n, (0, 0, 0), ay=NULL_TURN), ink, turned(ray, (0, 0, 0), ay=NULL_TURN))
    else: f_lamp = lamp((0, 0, 0), f)
    pic.march(f, f_lamp, (cx - wide, cy - wide, cx + wide, cy + wide))
for bx, bz, r in ((-3.9, 3.6, .12), (-.55, .2, .13), (2.9, 4.0, .14)):
    cx, cy = view.cell((bx, 0, bz)); pic.march(lambda p: {"slime": ball(p, (bx, 0, bz), r)}, lamp((bx, -.4, bz), lambda q: {"slime": ball(q, (0, .4, 0), r)}), (cx - 12, cy - 12, cx + 12, cy + 12))

big = Image.fromarray(pic.ink.astype(np.uint8)).resize((W * S, H * S), Image.NEAREST)
# the name on the bib
tag = Image.new("RGBA", (104, 62), (*W2, 255)); d = ImageDraw.Draw(tag)
d.rectangle((3, 3, 100, 58), outline=K, width=3); d.text((52, 30), "NULL", K, font("Anton", 46), anchor="mm"); tag = tag.rotate(3, Image.BICUBIC, expand=True)
cx, cy = view.cell((NULL_AT[0] - .27, 1.45, .95)); big.paste(tag, (round(cx * S - tag.width / 2), round(cy * S - tag.height / 2)), tag)
# the logo, on its own black edge
big.paste(K, (0, 0), ink.filter(ImageFilter.MaxFilter(15)).filter(ImageFilter.MaxFilter(9)).filter(ImageFilter.GaussianBlur(1.2))); big.paste(mark, mark_at, mark)
big.convert("P", palette=Image.ADAPTIVE, colors=96).save(ASSETS / "banner.png", optimize=True)
