# /// script
# dependencies = ["numpy", "pillow"]
# ///
"""The banner: the logo, NULL and a lake of slime at night. It writes docs/assets/banner.png in five seconds."""
from PIL import ImageDraw, ImageFilter
from scene import *
from null import null, lamp
from friends import duck

W, H, S = 640, 260, 4                                             # cells, and pixels per cell
BARRELS = [((2.0, .5, 1.2), .1, .1, -.25, "red", "JOIN", .13), ((.54, .38, 3.0), .22, -.16, .22, "blue", "SQL", .13)]      # where, how it is turned, and what is in it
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



def printed(word):
    """What is in a barrel, in letters as wide as the barrel."""
    size = font("Anton", 60); box = size.getbbox(word)
    label = Image.new("1", (box[2] - box[0], box[3] - box[1])); ImageDraw.Draw(label).text((-box[0], -box[1]), word, 1, size)
    return np.asarray(label)


LABELS = {word: printed(word) for word in ("SQL", "JOIN")}


def barrel(where, ax, ay, az, colour, name, up):
    label = LABELS[name]; tall = label.shape[0] / label.shape[1]
    def thing(p):
        q = turned(p, where, ax=ax, ay=ay, az=az)
        x, y, z = q[..., 0], q[..., 1], q[..., 2]
        r = F(.6) + F(.035) * np.exp(-((np.abs(y) - F(.33)) / F(.07)) ** 2) + F(.04) * np.exp(-((np.abs(y) - F(.93)) / F(.05)) ** 2)
        side = np.hypot(x, z) - r
        d = np.maximum(np.maximum(side, np.abs(y) - F(.95)) * F(.8), -np.maximum(np.hypot(x, z) - F(.52), F(.86) - y))
        u, w = ((x + F(.5)) * label.shape[1]).astype(int), ((F(.5) - (y - F(up)) / F(tall)) * label.shape[0]).astype(int)
        ok = (u >= 0) & (u < label.shape[1]) & (w >= 0) & (w < label.shape[0]) & (side > -F(.05)) & (z > 0)
        printed = np.zeros(len(x), bool); printed[ok] = label[w[ok], u[ok]]
        goo = egg(q, (0, .9, 0), (.53, .12, .53))
        for a, low, thick in ((1.25, -.2, .1), (.62, .76, .06), (-1.15, .3, .1), (-1.5, -.4, .1)):
            goo = melt(goo, limb(q, (np.sin(a) * .6, .95, np.cos(a) * .6), (np.sin(a) * .64, low, np.cos(a) * .64), thick * .8, thick), .12)
        return {colour: d + F(.001) * printed, "label": d + F(.001) * ~printed, "slime": goo}
    return thing


turn = lambda p: turned(p, NULL_AT, ay=NULL_TURN)
things = [(barrel(*b), b[0], 90) for b in BARRELS] + [(lambda p: null(turn(p)), (NULL_AT[0], 2.2, 0), 150), (lambda p: duck(turned(p, DUCK, ay=.42, az=-.05)), DUCK, 60)]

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
big.quantize(256, method=Image.MEDIANCUT, kmeans=2, dither=0).save(ASSETS / "banner.png", optimize=True)
