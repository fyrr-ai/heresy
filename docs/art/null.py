"""NULL, the data janitor. Fell into a barrel of undocumented SQL and climbed out like this."""
from scene import *

STRINGS = [(-.62, -.95, .1), (-.5, -1.25, .3), (-.38, -1.05, .42), (-.22, -1.4, .5), (-.08, -1.15, .56), (.08, -1.45, .55), (.22, -1.2, .5), (.36, -1.38, .4), (.5, -1.05, .28), (.64, -1.2, .08), (-.3, -1.2, -.2), (.3, -1.3, -.2)]


def mop_head(q):
    """The strings, and what hangs on them."""
    mop = np.minimum.reduce([np.minimum(limb(q, (a * .3, .02, c * .3), (a * .9, -.28, c), .07, .075), limb(q, (a * .9, -.28, c), (a, b, c * .9), .075, .06)) for a, b, c in STRINGS])
    ooze = np.minimum.reduce([melt(limb(q, (a * .98, b * .72, c), (a, b, c * .9), .085, .08), ball(q, (a, b - .12 - .05 * (i % 3), c * .9), .095), .1) for i, (a, b, c) in enumerate(STRINGS)])
    return mop, ooze


def null(p, pose="mop", look=(0, 0)):
    """`pose`: with the `mop`, giving a paper back (`nope`), with a `thumb` up, or `reading` a proof with glasses on. `look` moves the pupils."""
    x, y, z = p[..., 0], p[..., 1], p[..., 2]
    body = melt(egg(p, (0, 1.1, 0), (1.1, 1.6, .76)), ball(p, (.05, .7, .32), .84), .5)
    body = melt(body, ball(p, (-.3, 2.3, -.35), .74), .5)
    body = melt(body, ball(p, (-1.02, 2.0, .08), .5), .35)
    body = melt(body, ball(p, (1.12, 1.98, .05), .55), .35)
    body = melt(body, limb(p, (0, 2.2, .1), (.02, 2.85, .35), .44), .25)

    head = melt(egg(p, (.02, 3.18, .42), (.74, .8, .7)), egg(p, (.06, 2.72, .62), (.64, .42, .58)), .25)
    head = melt(head, limb(p, (-.56, 3.58, .9), (.02, 3.4, 1.12), .13), .12)          # the brow: one side is angry, the other one tired
    head = melt(head, limb(p, (.12, 3.32, 1.12), (.62, 3.3, .92), .11), .12)
    for c, r in [((-.42, 3.83, .42), .25), ((.24, 3.98, .3), .3), ((.62, 3.62, .3), .2), ((-.72, 3.3, .35), .17), ((.7, 2.95, .62), .15), ((-.5, 2.62, .85), .12), ((.42, 3.72, .8), .1), ((-.1, 3.75, 1.0), .07), ((-.62, 2.95, .75), .06)]:
        head = melt(head, ball(p, c, r), .13)
    head = melt(head, egg(p, (-.84, 3.08, .2), (.15, .27, .12)), .08)
    head = melt(head, egg(p, (.88, 3.02, .2), (.2, .33, .12)), .08)
    head = carve(head, ball(p, (-.3, 3.2, 1.22), .24), .06)
    head = carve(head, ball(p, (.38, 3.04, 1.24), .17), .06)
    head = melt(head, egg(p, (.06, 2.98, 1.2), (.15, .13, .16)), .08)                 # the nose
    grin = np.minimum(limb(p, (-.42, 2.74, 1.16), (.08, 2.6, 1.34), .12), limb(p, (.08, 2.6, 1.34), (.56, 2.8, 1.08), .12))
    head = carve(head, grin, .04)

    low = 0 if pose != "nope" else .72                              # the left hand is up when it holds a paper
    left = np.minimum(limb(p, (-1.1, 1.95, .1), (-1.75, 1.35, .75), .34, .27), limb(p, (-1.75, 1.35, .75), (-1.5, .85 + low, 1.55), .27, .22))
    right = np.minimum(limb(p, (1.2, 1.95, .1), (1.95, 1.15, .6), .36, .28), limb(p, (1.95, 1.15, .6), (1.78, 2.0, 1.2), .28, .22))
    hand = ball(p, (1.78, 2.12, 1.24), .3)
    for k in range(4):
        hand = melt(hand, limb(p, (1.62, 1.98 + .15 * k, 1.45), (2.0, 1.94 + .15 * k, 1.42), .085), .04)
    paw = ball(p, (-1.46, .82 + low, 1.62), .3)
    for k in range(4):
        paw = melt(paw, limb(p, (-1.66 + .15 * k, .86 + low, 1.8), (-1.7 + .17 * k, .58 + low * 1.45, 1.96), .085), .04)
    skin = np.minimum(np.minimum(melt(body, np.minimum(left, right), .2), melt(head, body, .12)), np.minimum(melt(left, paw, .1), melt(right, hand, .1)))

    bib = np.minimum(y - F(1.12), np.maximum(np.maximum(np.abs(x - .02) - F(.62), y - F(1.86)), -z))
    cloth = np.maximum(body - F(.05), bib)
    for a, b in [((-.5, 1.8, .82), (-.78, 2.42, .42)), ((.54, 1.8, .82), (.86, 2.42, .42))]:
        cloth = np.minimum(cloth, limb(p, a, b, .1))
    metal = np.minimum(ball(p, (-.5, 1.76, .92), .085), ball(p, (.54, 1.76, .92), .085))

    eyes = np.minimum(ball(p, (-.3, 3.2, 1.0), .265), ball(p, (.38, 3.04, 1.06), .18))
    pupils = np.minimum(ball(p, (-.345 + look[0], 3.175 + look[1], 1.2), .105), ball(p, (.35 + look[0] * .7, 3.02 + look[1] * .7, 1.2), .07))
    teeth = np.minimum.reduce([slab(p, c, (.035, h, .02), .025) for c, h in [((-.3, 2.79, 1.12), .05), ((-.1, 2.73, 1.19), .065), ((.24, 2.75, 1.17), .06), ((.44, 2.82, 1.06), .04), ((.04, 2.55, 1.2), .05), ((.33, 2.63, 1.13), .045)]])
    throat = egg(p, (.06, 2.67, 1.0), (.56, .22, .2))
    hair = np.minimum.reduce([limb(p, a, b, .03, .012) for a, b in [((-.3, 4.0, .4), (-.62, 4.36, .4)), ((-.1, 4.05, .4), (-.24, 4.52, .42)), ((.15, 4.2, .35), (.12, 4.64, .4)), ((.36, 4.2, .3), (.56, 4.56, .36))]])

    # the mop, held like a sceptre
    stick = limb(p, (1.86, -.6, 1.3), (1.74, 4.32, 1.05), .06)
    q = p - v(1.74, 4.4, 1.05)
    clamp = slab(q, (0, 0, 0), (.2, .07, .08), .06)
    mop, ooze = mop_head(q)
    q = turned(p, PAPER, ax=-.1, az=.12); paper = slab(q, (0, 0, 0), (.58, .74, .01), .03) if pose == "nope" else np.full(len(p), F(1e3))
    lines = (np.abs(q[..., 0] + F(.08)) < F(.4) + F(.1) * np.sin(np.floor(q[..., 1] / F(.17)) * F(2.4))) & (np.abs(q[..., 1]) < .6) & (q[..., 1] / F(.17) % 1 < .3)
    if pose not in ("mop", "nope"):
        far = np.full(len(p), F(1e3)); stick = clamp = mop = ooze = far
        right = np.minimum(limb(p, (1.2, 1.95, .1), (1.9, 1.2, .7), .36, .28), limb(p, (1.9, 1.2, .7), (1.78, 1.95, 1.3), .27, .22))
        aside = p - v(.36, 0, -.2)
        if pose == "thumb":
            hand = melt(ball(aside, (1.4, 2.12, 1.55), .28), limb(aside, (1.36, 2.2, 1.6), (1.3, 2.78, 1.62), .125, .105), .08)
            for k in range(4):
                hand = melt(hand, limb(aside, (1.12, 1.92 + .14 * k, 1.72), (1.46, 1.92 + .14 * k, 1.82), .08), .03)
        else:
            hand = melt(ball(aside, (1.4, 2.12, 1.55), .27), limb(aside, (1.34, 2.25, 1.6), (1.2, 2.9, 1.66), .1, .085), .08)      # one finger up
            for k in range(3):
                hand = melt(hand, limb(aside, (1.3 + .14 * k, 2.3, 1.75), (1.32 + .14 * k, 2.02, 1.86), .08), .03)
            ring = lambda c, r: np.hypot(np.hypot(p[..., 0] - F(c[0]), p[..., 1] - F(c[1])) - F(r), p[..., 2] - F(c[2])) - F(.034)
            glasses = np.minimum.reduce([ring((-.31, 3.19, 1.3), .33), ring((.39, 3.03, 1.3), .25), limb(p, (.0, 3.15, 1.32), (.15, 3.1, 1.32), .034), limb(p, (-.63, 3.25, 1.27), (-.86, 3.2, .4), .034), limb(p, (.63, 3.06, 1.27), (.9, 3.12, .4), .034)])
            metal = np.minimum(metal, glasses)
        skin = np.minimum(np.minimum(melt(body, np.minimum(left, right), .2), melt(head, body, .12)), np.minimum(melt(left, paw, .1), melt(right, hand, .1)))
    return {"skin": skin, "cloth": cloth, "can/metal": metal, "eye": eyes, "pupil": pupils, "bone/teeth": teeth, "mouth/tongue": egg(p, (.2, 2.55, 1.14), (.24, .075, .16)), "mouth": throat, "bone/hair": hair, "wood": np.minimum(stick, clamp), "bone/mop": mop, "slime/ooze": ooze, "bone/paper": paper + F(.002) * lines, "steel": paper + F(.002) * ~lines}


PAPER = (-1.34, 2.26, 1.72)


def portrait(pose, look=(-.05, .02), ay=.2, n=96, m=122):
    """NULL down to the bib, cut out, and where to look from to write on it."""
    view = View(m, n, (0, 3.0, 16), (-.02, 2.95, 0), 3.9); pic = Picture(view); turn = lambda p: turned(p, (0, 0, 0), ay=ay); shine = lamp((0, 0, 0), lambda q: null(q, pose, look))
    pic.march(lambda p: null(turn(p), pose, look), lambda p, n, ink, ray: shine(turn(p), turn(n), ink, turn(ray)))
    return pic.cut(), view


MOON = unit(v(.55, .5, -.62)[None])[0]
LAMP = unit(v(-.55, .62, .58)[None])[0]
UNDER = unit(v(.1, -.86, .5)[None])[0]


def lamp(at, thing):
    def light(p, n, ink, ray):
        q, kind = p - v(*at), ink.split("/")[-1]
        near = np.min(np.stack(list(thing(q + n * F(.16)).values())), axis=0)
        shade = np.clip(near / F(.16), 0, 1) * F(.6) + F(.4)
        key = np.clip(n @ LAMP, 0, 1) * F(.62)
        under = np.clip(n @ UNDER * F(.8) + F(.2), 0, 1) * np.exp(-np.maximum(q[..., 1], 0) / F(1.9)) * F(.75)
        edge = (1 - np.clip(-(n * ray).sum(-1), 0, 1)) ** F(2.2) * np.clip(n @ MOON + F(.35), 0, 1) * F(1.1)
        base = {"eye": .5, "teeth": .45, "mop": .2, "ooze": .45, "line": .25, "paper": .6, "pupil": 0, "mouth": -.35, "tongue": .55, "cloth": .1}.get(kind, F(.07))
        glint = np.clip((n * unit(LAMP - ray)).sum(-1), 0, 1) ** F(26) * {"skin": .45, "eye": .3, "pupil": 1.4, "ooze": .7, "metal": .8}.get(kind, F(.08))
        return (base + key + under) * shade + edge + glint
    return light
