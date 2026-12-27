# /// script
# dependencies = ["numpy", "pillow"]
# ///
"""Everybody else who lives at the lake: the small pictures of the README.

    python3 docs/art/friends.py              all of them, into docs/assets
    python3 docs/art/friends.py duck rat     only these
"""
import sys
from PIL import ImageDraw
from scene import *
from null import lamp, mop_head, portrait

add = np.minimum.reduce                                            # several things at once


def gaze(p, eyes, look=(0, 0)):
    """White balls, and where they look."""
    to = unit(v(*look, 1)[None])[0]
    return {"eye": add([ball(p, c, r) for c, r in eyes]), "pupil": add([ball(p, v(*c) + to * F(r * .74), r * .42) for c, r in eyes])}


def teeth(p, at, size=(.05, .06, .03)):
    return add([slab(p, c, size, .02) for c in at])


def tube(p, points, r):
    return add([limb(p, a, b, r) for a, b in zip(points, points[1:])])


def bend(points, n=6):
    """A smooth way through the points."""
    p = [np.array(q, float) for q in (points[0], *points, points[-1])]
    return [tuple(.5 * (2 * b + (c - a) * t + (2 * a - 5 * b + 4 * c - d) * t * t + (3 * b - a - 3 * c + d) * t ** 3)) for a, b, c, d in zip(p, p[1:], p[2:], p[3:]) for t in np.arange(n) / n] + [points[-1]]


def arm(p, points, a, b, n=6):
    way = bend(points, n); r = np.linspace(a, b, len(way))
    return add([limb(p, way[i], way[i + 1], r[i], r[i + 1]) for i in range(len(way) - 1)])


def can(p, at, ax=0, ay=0, az=0, s=1):
    """A barrel without anybody's name on it: the can and its two hoops."""
    q = turned(p, at, ax=ax, ay=ay, az=az) / F(s)
    r, y = np.hypot(q[..., 0], q[..., 2]), np.abs(q[..., 1])
    return np.maximum(r - F(.3), y - F(.42)) * F(.9 * s), np.maximum(r - F(.345), np.minimum(np.abs(y - F(.15)), np.abs(y - F(.38))) - F(.035)) * F(.9 * s)


# --- the agent, the duck and the others -------------------------------------------------------------------------------

def pencil(p, c, to):
    c, to = np.array(c, float), np.array(to, float) / np.linalg.norm(to); at = lambda k: tuple(c + to * k)
    return {"can": limb(p, at(-.3), at(.24), .075), "pink/end": limb(p, at(-.4), at(-.34), .08), "bone": limb(p, at(.26), at(.42), .07, .035), "print": limb(p, at(.42), at(.5), .035, .012)}


def agent(p):
    """Writes forty queries before lunch and is sure about every one of them."""
    skin = melt(egg(p, (.04, 2.4, -.05), (.98, .98, .86)), egg(p, (0, 1.5, .12), (.78, .6, .68)), .3)
    for c, r in (((-.5, 3.05, .2), .3), ((.42, 3.2, .1), .34), ((.86, 2.6, .1), .24), ((-.85, 2.4, .2), .2), ((.1, 3.0, .7), .13), ((-.3, 2.75, .75), .1), ((.55, 2.65, .68), .12)): skin = melt(skin, ball(p, c, r), .14)
    grin = np.minimum(limb(p, (-.42, 1.36, .68), (0, 1.24, .8), .13), limb(p, (0, 1.24, .8), (.42, 1.36, .68), .13)); skin = carve(skin, grin, .04)
    ground = [arm(p, w, .2, .06) for w in ([(-.4, 1.0, .1), (-.95, .5, .3), (-1.4, .14, .4), (-1.8, .3, .4), (-1.66, .56, .4)], [(-.2, 1.0, .4), (-.45, .4, .8), (-.75, .12, 1.0), (-1.05, .2, 1.1), (-.98, .42, 1.05)],
                                           [(.2, 1.0, .4), (.4, .4, .8), (.62, .12, 1.0), (.95, .18, 1.1), (.92, .42, 1.05)], [(.4, 1.0, .1), (.9, .5, .2), (1.4, .14, .2), (1.8, .26, .2), (1.72, .52, .2)])]
    up = [arm(p, w, .19, .07) for w in ([(-.5, 1.4, .1), (-1.1, 1.2, .3), (-1.6, 1.5, .4), (-1.55, 1.95, .5)], [(-.6, 1.7, -.1), (-1.25, 1.95, -.2), (-1.65, 2.55, -.1), (-1.4, 3.0, 0)],
                                       [(.6, 1.7, -.1), (1.25, 2.0, -.2), (1.65, 2.6, -.1), (1.4, 3.05, 0)], [(.5, 1.3, .2), (.95, 1.05, .55), (1.3, .95, .95), (1.2, .85, 1.02)])]
    skin = melt(skin, melt(add(ground), add(up), .06), .14)
    parts = {"violet/skin": skin, "mouth": egg(p, (0, 1.32, .58), (.5, .17, .16)), "bone/teeth": teeth(p, [(x, 1.37 - .1 * (1 - abs(x) / .4), .8 - abs(x) * .25) for x in (-.3, -.1, .1, .3)], (.07, .055, .02)),
             "bone/paper": slab(turned(p, PAGE, az=-.08), (0, 0, 0), (.6, .52, .01), .03)}
    for c, to in (((-1.5, 2.1, .56), (-.3, 1, .2)), ((-1.32, 3.12, .06), (.5, 1, .1)), ((1.32, 3.17, .06), (-.5, 1, .1))):
        for k, d in pencil(p, c, to).items(): parts[k] = np.minimum(parts[k], d) if k in parts else d
    a, b = gaze(p, [((-.36, 1.98, .7), .32)], (.35, -.3)), gaze(p, [((.36, 1.92, .74), .24)], (-.2, .45))
    return parts | {k: np.minimum(a[k], b[k]) for k in a}


PAGE = (1.46, 1.3, .9)


def authors(p):
    """One task, two makers and a wall."""
    one, two = agent(p + v(APART, 0, 0)), agent((p - v(APART, 0, 0)) * v(-1, 1, 1))
    two["orange/skin"] = two.pop("violet/skin")
    return {k: add([a[k] for a in (one, two) if k in a]) for k in one | two} | {"steel": slab(p, (0, 1.75, .3), (.05, 1.75, 1.1), .04)}


APART = 2.4


def duck(p):
    """It had two eyes before the join."""
    q = p / F(.8) * v(-1, 1, 1)
    body = melt(melt(egg(q, (0, .12, 0), (.62, .36, .42)), egg(q, (.5, .3, 0), (.26, .2, .16)), .14), ball(q, (-.34, .62, 0), .3), .1)
    parts = {"can": np.minimum(body, egg(q, (.12, .22, .34), (.32, .17, .14))), "wood": np.minimum(egg(q, (-.66, .6, 0), (.17, .05, .13)), egg(q, (-.63, .52, 0), (.13, .035, .1))),
             "eye": add([ball(q, (-.5, .7, .2), .085), ball(q, (-.33, .7, .27), .075), ball(q, (-.42, .85, .17), .06)]),
             "pupil": add([ball(q, (-.545, .705, .262), .04), ball(q, (-.36, .705, .33), .036), ball(q, (-.45, .87, .22), .028)])}
    return {k: d * F(.8) for k, d in parts.items()}


def swims(p):
    """The duck at home, with what the compiler prints in its beak."""
    x, y, z = p[..., 0], p[..., 1], p[..., 2]
    parts = {k: np.maximum(d * F(1.9), -y) for k, d in duck(turned(p, (-.3, .08, 0), ay=.3) / F(1.9)).items()}
    parts["slime"] = np.minimum(egg(p, (-.15, 0, .1), (1.78, .1, 1.2)), np.hypot(np.hypot((x + F(.3)) / F(1.3), z) - F(1.0), y - F(.06)) - F(.05))
    parts["bone/teeth"] = slab(turned(p, SHEET, ay=-.1, az=-.1), (0, 0, 0), (.46, .56, .012), .03)
    return parts


SHEET = (1.34, .74, -.2)


def rat(p):
    """It ate the `ON`."""
    body = melt(egg(p, (0, .8, -.05), (.76, .84, .62)), egg(p, (0, 1.4, .02), (.5, .55, .44)), .3)
    for s in (-1, 1):
        body = melt(body, egg(p, (s * .5, .44, .2), (.36, .44, .44)), .12)
    head = melt(egg(p, (0, 2.0, .2), (.52, .46, .48)), np.minimum(ball(p, (-.25, 1.84, .5), .2), ball(p, (.25, 1.84, .5), .2)), .15)
    head = melt(head, limb(p, (0, 1.92, .5), (0, 1.8, 1.14), .27, .13), .14)
    head = melt(head, egg(p, (0, 1.6, .72), (.19, .1, .26)), .06)
    ears = np.minimum(egg(p, (-.56, 2.5, .02), (.4, .42, .1)), carve(egg(p, (.56, 2.46, .02), (.4, .42, .1)), ball(p, (.92, 2.66, .02), .17), .03))
    head = melt(head, ears, .08)
    pink = add([egg(p, (-.56, 2.48, .1), (.29, .31, .07)), carve(egg(p, (.56, 2.44, .1), (.29, .31, .07)), ball(p, (.92, 2.66, .02), .2), .03), egg(p, (0, 1.86, 1.25), (.12, .1, .1))])
    arms, hands = [], []
    for s in (-1, 1):
        arms += [limb(p, (s * .48, 1.42, .2), (s * .72, 1.08, .55), .15, .12), limb(p, (s * .72, 1.08, .55), (s * .6, .86, .92), .12, .09)]
        hands += [ball(p, (s * .6, .82, .98), .1)] + [limb(p, (s * .6, .82 + .07 * k, 1.0), (s * .43, .8 + .085 * k, 1.22), .045) for k in (-1, 0, 1)]
        hands += [egg(p, (s * .44, .09, .62), (.2, .1, .4))] + [limb(p, (s * .44 + .1 * k, .08, .86), (s * .44 + .16 * k, .05, 1.1), .065, .05) for k in (-1, 0, 1)]
    tail = arm(p, [(.2, .22, -.5), (.95, .1, -.35), (1.45, .14, .1), (1.42, .5, .35), (1.62, .95, .3), (1.42, 1.25, .3)], .13, .035)
    tuft = add([limb(p, (.0 + .06 * k, 2.42, .2), (.0 + .17 * k, 2.72 - .05 * abs(k), .25), .06, .015) for k in (-1, 0, 1)])
    parts = {"fur/hide": melt(np.minimum(body, add(arms)), head, .1), "belly": egg(p, (0, .86, .26), (.52, .64, .42)), "pink/skin": np.minimum(np.minimum(pink, add(hands)), tail), "fur": tuft,
             "bone/teeth": teeth(p, [(-.06, 1.52, 1.06), (.065, 1.54, 1.06)], (.04, .12, .02)),
             "bone/hair": add([limb(p, (s * .1, 1.8 + .02 * k, 1.12), (s * .82, 1.84 + .2 * k, .95), .02, .012) for s in (-1, 1) for k in (-1, 0, 1)])}
    parts["slime"] = egg(p, (.3, -.03, .15), (1.5, .11, 1.0))
    parts |= gaze(p, [((-.25, 2.12, .58), .22), ((.24, 2.1, .6), .15)], (-.1, -.05))
    q = turned(p, (0, .94, 1.12), ax=-.12, az=.05); paper = slab(q, (0, 0, 0), (.5, .4, .01), .03)
    parts["bone/paper"] = np.maximum(paper, -add([ball(q, c, r) for c, r in (((.52, .42, 0), .2), ((.27, .46, 0), .13), ((.56, .17, 0), .12), ((.1, .5, 0), .09))]))
    return parts


def source(p):
    """The data, as delivered."""
    q = turned(p, (.2, 1.5, 0), ay=.5)
    x, y, z = q[..., 0], q[..., 1], q[..., 2]
    r = np.hypot(x, y)
    wall = np.maximum(r - F(.86), np.abs(z + F(1.25)) - F(1.65))
    rim = np.maximum(r - F(1.06), np.abs(z - F(.28)) - F(.13)) - F(.03)
    hole = np.maximum(r - F(.72), -(z + F(1.6)))
    pipe = np.maximum(np.minimum(wall, rim), -hole)
    bolts = add([ball(q, (.95 * np.sin(a), .95 * np.cos(a), .44), .07) for a in np.arange(8) * np.pi / 4 + .2])
    flow = melt(egg(q, (0, -.62, -.3), (.5, .16, .95)), egg(q, (0, -.72, .5), (.42, .16, .16)), .1)
    for dx, low, thick in ((-.3, -1.0, .1), (-.08, -1.5, .15), (.16, -1.5, .13), (.36, -1.15, .09)):
        flow = melt(flow, limb(q, (dx, -.7, .55), (dx, low, .62), thick * .9, thick), .1)
    pool = egg(p, (.45, 0, .5), (1.35, .14, .9))
    return {"rust": pipe, "can/metal": bolts, "dark": np.maximum(r - F(.74), np.abs(z + F(1.2)) - F(.02)), "slime": melt(flow, pool, .12)} | gaze(q, [((-.26, .1, -.2), .22), ((.2, .24, -.25), .15)], (.3, -.12))


def floor(p):
    """What NULL did not read."""
    parts = {}
    front = turned(p, (0, 0, .42), ax=-.2); back = turned(p, (0, 0, -.42), ax=.2)
    for name, q in (("front", front), ("back", back)):
        x, y, z = q[..., 0], q[..., 1], q[..., 2]
        board = np.maximum(np.maximum(np.abs(x) - (F(.86) - F(.13) * y), np.abs(y - F(1.2)) - F(1.2)), np.abs(z) - F(.04)) * F(.9)
        parts[name] = np.maximum(board, -np.maximum(np.maximum(np.abs(x) - F(.24), np.abs(y - F(2.16)) - F(.07)), -F(9)))
    x, y = front[..., 0], front[..., 1]
    u, w = ((x / F(1.3) + F(.5)) * SLIPS.shape[1]).astype(int), ((F(1.98) - y) / F(1.3) * SLIPS.shape[0]).astype(int)
    ok = (u >= 0) & (u < SLIPS.shape[1]) & (w >= 0) & (w < SLIPS.shape[0]) & (front[..., 2] > 0)
    printed = np.zeros(len(x), bool); printed[ok] = SLIPS[w[ok], u[ok]]
    return {"can": np.minimum(parts["front"], parts["back"]) + F(.002) * printed, "print": parts["front"] + F(.002) * ~printed, "slime": egg(p, (.05, -.02, .3), (1.4, .12, .95))}


def slips():
    """Somebody on a wet floor, as everybody knows them from the sign."""
    im = Image.new("L", (260, 260)); d = ImageDraw.Draw(im)
    d.ellipse((38, 22, 88, 72), fill=255)                                                                     # the head
    d.line([(84, 92), (134, 150)], fill=255, width=40)                                                       # the back
    for bones in ([(88, 96), (142, 88), (176, 48)], [(82, 100), (40, 130), (22, 176)], [(134, 150), (196, 130), (240, 92)], [(134, 152), (176, 186), (222, 194)]):
        d.line(bones, fill=255, width=22, joint="curve")
        for x, y in bones: d.ellipse((x - 11, y - 11, x + 11, y + 11), fill=255)
    for x in (24, 92, 160): d.arc((x, 214, x + 68, 246), 200, 340, fill=255, width=12)                        # the wet
    return np.asarray(im) > 127


SLIPS = slips()


def bucket(p):
    """There is a second mop."""
    x, y, z = p[..., 0], p[..., 1], p[..., 2]
    r = np.hypot(x, z); wide = F(.6) + F(.16) * y
    wall = np.maximum(np.maximum(r - wide, np.abs(y - F(.62)) - F(.62)), -np.maximum(r - wide + F(.08), F(.15) - y)) * F(.9)
    rim = np.hypot(r - F(.8), y - F(1.24)) - F(.06)
    q = turned(p, (0, 1.24, 0), ax=.5); handle = np.maximum(np.hypot(np.hypot(q[..., 0], q[..., 1]) - F(.84), q[..., 2]) - F(.035), -q[..., 1])
    goo = egg(p, (0, 1.16, 0), (.72, .13, .72))
    for a, low in ((.5, .55), (.1, .8), (-.7, .35), (-1.05, .75)):
        goo = melt(goo, limb(p, (np.sin(a) * .78, 1.24, np.cos(a) * .78), (np.sin(a) * .74, low, np.cos(a) * .74), .08, .1), .1)
    goo = np.minimum(goo, egg(p, (.1, -.02, .1), (1.15, .1, .8)))
    h = turned(p, (.72, 3.55, -.3), az=.2) / F(.72); mop, ooze = mop_head(h)
    return {"steel": np.minimum(wall, rim), "can/metal": handle, "slime": goo, "slime/ooze": ooze * F(.72), "bone/mop": mop * F(.72), "wood": np.minimum(limb(p, (.12, .9, 0), (.72, 3.6, -.3), .05), slab(h, (0, 0, 0), (.2, .07, .08), .06) * F(.72))}


# --- the seven sins ---------------------------------------------------------------------------------------------------

def gluttony(p):
    body = melt(egg(p, (0, .88, 0), (1.02, .86, .8)), egg(p, (0, .12, 0), (1.12, .2, .9)), .25)
    body = melt(body, np.minimum(ball(p, (-.36, 1.62, .3), .22), ball(p, (.34, 1.66, .3), .24)), .15)
    body = carve(body, egg(p, (0, .82, .8), (.6, .5, .42)), .06)
    paws = np.minimum(limb(p, (-.92, .75, .3), (-.5, .5, 1.02), .17, .14), limb(p, (.92, .75, .3), (.5, .5, 1.02), .17, .14))
    food, hoops = can(p, (.12, .86, 1.0), ax=.55, az=-.95, s=1.05)
    return {"orange/skin": melt(body, paws, .1), "mouth": egg(p, (0, .82, .5), (.62, .52, .3)), "blue": food, "blue/metal": hoops, "bone/teeth": teeth(p, [(-.4, 1.16, .72), (-.14, 1.27, .78), (.14, 1.27, .78), (-.3, .46, .82), (0, .4, .88)], (.055, .075, .03))} | gaze(p, [((-.36, 1.7, .42), .19), ((.34, 1.74, .42), .21)], (.12, -.32))


def heart(p, c, s):
    q = (p - v(*c)) / F(s)
    return melt(np.minimum(limb(q, (-.36, .3, 0), (0, -.55, 0), .4, .06), limb(q, (.36, .3, 0), (0, -.55, 0), .4, .06)), F(9), .01) * F(s)


def lust(p):
    body = melt(egg(p, (0, .95, 0), (.8, .95, .66)), egg(p, (0, .12, 0), (1.05, .2, .85)), .3)
    grin = np.minimum(limb(p, (-.34, .86, .7), (0, .76, .78), .1), limb(p, (0, .76, .78), (.34, .86, .7), .1)); body = carve(body, grin, .05)
    arms = np.minimum(limb(p, (-.72, .7, .2), (-.14, .3, .86), .12, .13), limb(p, (.72, .7, .2), (.14, .3, .86), .12, .13))
    return {"pink/skin": melt(body, arms, .1), "eye": np.minimum(ball(p, (-.32, 1.32, .42), .3), ball(p, (.32, 1.32, .42), .3)), "red/ooze": np.minimum(heart(p, (-.32, 1.32, .7), .24), heart(p, (.32, 1.32, .7), .24)),
            "mouth": egg(p, (0, .8, .54), (.42, .16, .16)), "red/skin": np.minimum(heart(p, (.86, 1.75, .2), .2), heart(p, (-.98, 1.5, .1), .15)), "mouth/tongue": limb(p, (.08, .74, .7), (.12, .6, .8), .1)}


def greed(p):
    body = melt(egg(p, (0, .8, 0), (.86, .84, .68)), egg(p, (0, .12, 0), (1.1, .2, .9)), .28)
    grin = limb(p, (-.36, .72, .66), (.36, .72, .66), .15); body = carve(body, grin, .04)
    arms = np.minimum(tube(p, [(-.7, .8, .1), (-1.12, .95, .3), (-1.0, 1.3, .45)], .13), tube(p, [(.7, .8, .1), (1.12, .95, .3), (1.0, 1.3, .45)], .13))
    a, b = can(p, (-1.0, 1.66, .45), az=.2, s=.72), can(p, (1.0, 1.66, .45), az=-.2, s=.72)                    # the same barrel, today and yesterday
    return {"can/skin": melt(body, arms, .1), "blue": np.minimum(a[0], b[0]), "blue/metal": np.minimum(a[1], b[1]), "mouth": egg(p, (0, .72, .5), (.46, .17, .16)),
            "bone/teeth": teeth(p, [(x, .79, .7 - abs(x) * .2) for x in (-.33, -.11, .11, .33)] + [(x, .65, .7 - abs(x) * .2) for x in (-.22, 0, .22)], (.075, .045, .02))} | gaze(p, [((-.26, 1.24, .5), .22), ((.26, 1.24, .5), .22)], (.75, .3))


def sloth(p):
    body = melt(egg(p, (0, .38, 0), (.98, .46, .72)), egg(p, (0, .06, 0), (1.26, .16, .95)), .25)
    lids = np.minimum(ball(p, (-.3, .72, .42), .26), ball(p, (.3, .7, .42), .26)); half = p[..., 1] - F(.68)
    eyes = gaze(p, [((-.3, .72, .44), .25), ((.3, .7, .44), .25)], (.1, -.55))
    zed = lambda x, y, s: tube(p, [(x - s, y + s, .3), (x + s, y + s, .3), (x - s, y - s, .3), (x + s, y - s, .3)], .05)
    return {"blue/skin": np.minimum(melt(body, np.maximum(lids, -half), .06), limb(p, (-.12, .4, .74), (.16, .38, .74), .035)), "eye": np.maximum(eyes["eye"], half), "pupil": np.maximum(eyes["pupil"], half),
            "bone/teeth": np.minimum(zed(.72, 1.25, .13), zed(1.02, 1.72, .19)), "slime/ooze": limb(p, (.16, .36, .76), (.2, .16, .86), .05, .08)}


def wrath(p):
    body = melt(egg(p, (0, .85, 0), (.85, .9, .68)), egg(p, (0, .12, 0), (1.1, .2, .9)), .28)
    body = carve(body, slab(p, (0, .6, .72), (.36, .13, .14), .05), .04)
    brow = np.minimum(limb(p, (-.62, 1.5, .46), (-.06, 1.2, .72), .12), limb(p, (.62, 1.5, .46), (.06, 1.2, .72), .12))
    fists = np.minimum(melt(limb(p, (-.75, .8, .1), (-1.08, 1.12, .4), .13), ball(p, (-1.08, 1.3, .45), .23), .1), melt(limb(p, (.75, .8, .1), (1.08, 1.12, .4), .13), ball(p, (1.08, 1.3, .45), .23), .1))
    horn = add([melt(limb(p, (s * .4, 1.62, .1), (s * .68, 1.86, .1), .16, .11), limb(p, (s * .68, 1.86, .1), (s * .62, 2.16, .1), .11, .02), .06) for s in (-1, 1)])
    return {"red/skin": melt(melt(body, brow, .06), fists, .08), "bone": horn, "mouth": slab(p, (0, .6, .5), (.36, .14, .05), .04), "bone/teeth": teeth(p, [(x, y, .67) for x in (-.3, -.1, .1, .3) for y in (.69, .51)], (.05, .045, .02))} | gaze(p, [((-.29, 1.18, .54), .2), ((.29, 1.18, .54), .2)], (0, -.1))


def envy(p):
    body = melt(egg(p, (-.1, .55, 0), (.72, .6, .6)), egg(p, (0, .12, 0), (1.05, .2, .85)), .28)
    stalks = np.minimum(tube(p, [(-.4, .9, .1), (-.5, 1.35, .15), (-.3, 1.62, .2)], .12), tube(p, [(.15, .9, .1), (.3, 1.2, .15), (.52, 1.42, .2)], .12))
    body = melt(body, stalks, .12); mouth = limb(p, (-.3, .5, .6), (.0, .58, .64), .05), limb(p, (.0, .58, .64), (.26, .46, .6), .05)
    return {"skin": carve(body, np.minimum(*mouth), .03), "mouth": np.minimum(*mouth) + F(.03), "slime/ooze": np.minimum(limb(p, (.62, .5, .3), (.66, .2, .4), .06, .09), limb(p, (-.72, .5, .3), (-.76, .3, .35), .05, .07))} | gaze(p, [((-.28, 1.74, .3), .3), ((.56, 1.56, .3), .24)], (.95, -.2))


def pride(p):
    body = melt(egg(p, (0, .85, 0), (.8, .88, .66)), egg(p, (0, .12, 0), (1.08, .2, .88)), .28)
    body = melt(body, ball(p, (0, 1.12, .7), .12), .08)
    q = turned(p, (.04, 1.62, .0), az=-.1, ax=.1); r = np.hypot(q[..., 0], q[..., 2]); around = np.arange(8) * np.pi / 4
    crown = np.maximum(np.abs(r - F(.44)) - F(.05), np.abs(q[..., 1] - F(.08)) - F(.12)) * F(.9)
    crown = np.minimum(crown, add([limb(q, (.44 * np.sin(b), .1, .44 * np.cos(b)), (.52 * np.sin(b), .42, .52 * np.cos(b)), .13, .03) for b in around]))
    gems = add([ball(q, (.54 * np.sin(b), .47, .54 * np.cos(b)), .06) for b in around[:3]] + [ball(q, (.54 * np.sin(b), .47, .54 * np.cos(b)), .06) for b in around[-2:]])
    lashes = add([tube(p, [(s * .5, 1.24, .5), (s * .3, 1.16, .62), (s * .13, 1.26, .62)], .045) for s in (-1, 1)])
    smile = np.minimum(limb(p, (-.26, .74, .66), (.06, .66, .7), .05), limb(p, (.06, .66, .7), (.36, .84, .6), .05))
    arms = np.minimum(tube(p, [(-.72, .85, .1), (-1.08, .62, .3), (-.68, .42, .6)], .13), tube(p, [(.72, .85, .1), (1.08, .62, .3), (.68, .42, .6)], .13))
    return {"violet/skin": carve(melt(body, arms, .1), smile, .03), "can/metal": crown, "red/ooze": gems, "print": lashes, "mouth": smile + F(.03)}


# --- the pictures: what, how many cells, where it is looked at, how high the view is, and what is written on it -------

def note(im, view, at, text, size, turn, ink=K, frame=0):
    """Letters are not made of cells: they are printed on top."""
    f = font("Anton", size); box = f.getbbox(text); tag = Image.new("RGBA", (box[2] - box[0] + 24, box[3] - box[1] + 22)); d = ImageDraw.Draw(tag)
    d.text((12 - box[0], 11 - box[1]), text, ink, f)
    if frame: d.rectangle((0, 0, tag.width - 1, tag.height - 1), outline=ink, width=frame)
    tag = tag.rotate(turn, Image.BICUBIC, expand=True)
    x, y = view.cell(at); im.alpha_composite(tag, (round(x * 4 - tag.width / 2), round(y * 4 - tag.height / 2)))


def picture(name, thing, w, h, at, tall, turn=0, write=None):
    view = View(w, h, (at[0], at[1] + 1.6, 16), at, tall); pic = Picture(view)
    spin = lambda p: turned(p, (0, 0, 0), ay=turn); shine = lamp((0, 0, 0), thing)
    pic.march(lambda p: thing(spin(p)), lambda p, n, ink, ray: shine(spin(p), spin(n), ink, spin(ray)))
    save(name, pic.cut(), view, write)


def save(name, im, view, write=None):
    for one in write or (): note(im, view, *one)
    file = ASSETS / f"{name}.png"; file.parent.mkdir(exist_ok=True); im.quantize(64, method=Image.FASTOCTREE, dither=0).save(file, optimize=True)


PICTURES = {
    "agent": (agent, 122, 100, (.06, 1.7, 0), 3.86, 0, [((1.46, 1.3, .95), ".each", 48, -5)]),
    "authors": (authors, 168, 80, (0, 1.72, 0), 4.3, 0, [((s * (APART - 1.46), 1.3, .95), ".each", 34, 5 * s) for s in (-1, 1)]),
    "duck": (swims, 112, 96, (.02, 1.12, 0), 3.55, 0, [((1.36, .75, -.14), "SQL", 60, -6)]), "rat": (rat, 112, 100, (.28, 1.36, 0), 3.3, .28, [((-.42, .86, 1.1), "ON", 56, -1)]),
    "source": (source, 96, 92, (.15, 1.25, 0), 3.5), "floor": (floor, 84, 84, (-.05, 1.12, 0), 3.0, .28, [((-.06, .5, .85), "WET FLOOR", 33, 0)]),
    "bucket": (bucket, 72, 104, (.2, 1.95, 0), 4.5),
    **{f"sins/{f.__name__}": (f, 56, 50, (0, 1.02, 0), 2.6) for f in (gluttony, lust, greed, sloth, wrath, envy, pride)},
}
NULLS = {"null": ("thumb",), "null-proof": ("reading", (-.05, 0)), "null-nope": ("nope", (-.09, -.03), .16)}
STAMP = [((-1.55, 2.2, 1.95), "NOPE", 52, 14, (226, 0, 40), 6)]

if __name__ == "__main__":
    for name in sys.argv[1:] or PICTURES:
        for one in PICTURES:
            if one == name or one.startswith(name + "/"): picture(one, *PICTURES[one])
    for name in sys.argv[1:] or NULLS:
        if name in NULLS: save(name, *portrait(*NULLS[name]), STAMP if name == "null-nope" else None)
