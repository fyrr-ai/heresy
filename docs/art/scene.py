"""How the pictures are made: blobs, lit from below and printed in dots. No photo, no model, no brush. Only the logo is a picture.

A thing is a distance function; rays are marched into it, the light gives one number per cell, and an ordered dither turns the
number into two neighbouring inks. One cell of the grid is 4 pixels of the picture.
"""
import pathlib
import urllib.request

import numpy as np
from PIL import Image, ImageFont

F = np.float32
HERE = pathlib.Path(__file__).resolve().parent
ASSETS = HERE.parent / "assets"


def font(name, size, **how):
    """A free font, fetched once from github.com/google/fonts."""
    file = HERE / "fonts" / f"{name}-Regular.ttf"
    if not file.exists():
        file.parent.mkdir(exist_ok=True)
        urllib.request.urlretrieve(f"https://raw.githubusercontent.com/google/fonts/main/ofl/{name.lower()}/{file.name}", file)
    return ImageFont.truetype(file, size, **how)


# inks
K, D1, D2, G, L = (0, 0, 0), (10, 52, 14), (22, 122, 24), (61, 255, 20), (206, 255, 160)
V1, V2, V3 = (34, 8, 66), (84, 24, 158), (158, 76, 255)
Y1, Y2, Y3 = (92, 58, 0), (255, 206, 0), (255, 246, 176)
W0, W1, W2 = (54, 62, 66), (160, 176, 172), (250, 255, 248)
R1, R2 = (150, 0, 70), (255, 46, 136)
RAMPS = {
    "skin": [K, D1, D2, G, L], "slime": [D1, D2, G, L], "cloth": [K, V1, V2, V3], "can": [K, Y1, Y2, Y3], "bone": [K, W0, W1, W2],
    "wood": [K, Y1, (178, 112, 20), Y2], "eye": [W0, W1, W2, W2], "pupil": [K, K, K, W2], "mouth": [K, (60, 0, 34), R1, R2], "print": [K, K, K, (70, 70, 60)], "dark": [K, K], "label": [W0, W1, W2, W2],
    "orange": [K, (128, 48, 0), (255, 138, 22), (255, 222, 160)], "pink": [K, R1, R2, (255, 196, 222)], "red": [K, (120, 14, 8), (255, 54, 33), (255, 170, 140)], "blue": [K, (8, 70, 104), (41, 181, 232), (178, 236, 255)],
    "violet": [K, V2, V3, (222, 186, 255)], "steel": [K, (44, 52, 64), (124, 140, 154), (230, 240, 244)], "fur": [K, (58, 48, 66), (134, 118, 140), (216, 206, 220)], "rust": [K, (78, 32, 10), (168, 84, 28), (236, 164, 84)], "belly": [K, (112, 98, 104), (190, 176, 178), (248, 238, 232)],
}
BAYER = np.array([[0, 32, 8, 40, 2, 34, 10, 42], [48, 16, 56, 24, 50, 18, 58, 26], [12, 44, 4, 36, 14, 46, 6, 38], [60, 28, 52, 20, 62, 30, 54, 22],
                  [3, 35, 11, 43, 1, 33, 9, 41], [51, 19, 59, 27, 49, 17, 57, 25], [15, 47, 7, 39, 13, 45, 5, 37], [63, 31, 55, 23, 61, 29, 53, 21]], F) / 64 + F(1 / 128)


def v(*a): return np.array(a, F)
def norm(p): return np.sqrt((p * p).sum(-1))
def unit(p): return p / np.maximum(norm(p), 1e-6)[..., None]
def ball(p, c, r): return norm(p - v(*c)) - F(r)


def egg(p, c, r):
    q, r = p - v(*c), v(*r)
    a, b = norm(q / r), norm(q / (r * r))
    return a * (a - 1) / np.maximum(b, 1e-5)


def limb(p, a, b, ra, rb=None):
    a, b = v(*a), v(*b)
    pa, ba = p - a, b - a
    h = np.clip((pa @ ba) / (ba @ ba), 0, 1)
    return norm(pa - h[..., None] * ba) - (F(ra) + F((ra if rb is None else rb) - ra) * h)


def slab(p, c, half, r):
    q = np.abs(p - v(*c)) - v(*half)
    return norm(np.maximum(q, 0)) + np.minimum(q.max(-1), 0) - F(r)


def melt(a, b, k):
    h = np.clip(F(.5) + F(.5) * (b - a) / F(k), 0, 1)
    return b + (a - b) * h - F(k) * h * (1 - h)


def carve(a, b, k):
    return -melt(-a, b, k)


def turned(p, c, ax=0, ay=0, az=0):
    """The point as the thing sees it: moved to its middle and turned back."""
    q = p - v(*c)
    for i, j, t in ((0, 1, az), (0, 2, ay), (1, 2, ax)):
        s, k = F(np.sin(t)), F(np.cos(t))
        q = q.copy(); a, b = q[..., i].copy(), q[..., j].copy()
        q[..., i], q[..., j] = k * a + s * b, -s * a + k * b
    return q


class View:
    def __init__(self, w, h, eye, at, tall):
        """`tall`: how many units the picture is high where it looks at."""
        self.w, self.h, self.eye = w, h, v(*eye)
        f = unit((v(*at) - self.eye)[None])[0]
        r = unit(np.cross(f, v(0, 1, 0))[None])[0]
        u = np.cross(r, f)
        far = norm((v(*at) - self.eye)[None])[0]
        y, x = np.mgrid[0:h, 0:w].astype(F)
        sx, sy = (x - w / 2 + .5) * tall / h, -(y - h / 2 + .5) * tall / h
        self.rays = unit(f * far + sx[..., None] * r + sy[..., None] * u)
        self.f, self.r, self.u, self.far, self.tall = f, r, u, far, tall

    def cell(self, p):
        """Where a point of the world stands in the picture."""
        q = v(*p) - self.eye
        d = q @ self.f
        return (q @ self.r) / d * self.far * self.h / self.tall + self.w / 2, self.h / 2 - (q @ self.u) / d * self.far * self.h / self.tall


class Picture:
    def __init__(self, view):
        self.view = view
        self.ink = np.zeros((view.h, view.w, 3), F)
        self.depth = np.full((view.h, view.w), 1e9, F)
        self.dots = np.tile(BAYER, (view.h // 8 + 1, view.w // 8 + 1))[:view.h, :view.w]

    def paint(self, mask, ramp, light):
        steps = np.array(RAMPS[ramp] if isinstance(ramp, str) else ramp, F)
        x = np.clip(light, 0, 1) * (len(steps) - 1)
        i = np.floor(x)
        i = np.minimum(i + (x - i > self.dots), len(steps) - 1).astype(int)
        self.ink[mask] = steps[i[mask]]

    def march(self, thing, lamp, box=None, near=6, far=34, steps=90):
        """`thing(p)` gives the distance to every part as {ink: distance}; `lamp(p, n, ink)` the light on it."""
        v0 = self.view
        x0, y0, x1, y1 = box or (0, 0, v0.w, v0.h)
        x0, y0, x1, y1 = max(0, int(x0)), max(0, int(y0)), min(v0.w, int(x1)), min(v0.h, int(y1))
        rays = v0.rays[y0:y1, x0:x1].reshape(-1, 3)
        t = np.full(len(rays), near, F)
        alive = np.arange(len(rays))
        hit = np.zeros(len(rays), bool)
        for _ in range(steps):
            p = v0.eye + rays[alive] * t[alive, None]
            d = np.min(np.stack(list(thing(p).values())), axis=0)
            done = d < .004
            hit[alive[done]] = True
            t[alive] += d * F(.86)
            alive = alive[~done & (t[alive] < far)]
            if not len(alive): break
        idx = np.where(hit)[0]
        if not len(idx): return
        p = v0.eye + rays[idx] * t[idx, None]
        parts = thing(p)
        names = list(parts)
        which = np.argmin(np.stack(list(parts.values())), axis=0)
        n = np.zeros_like(p)
        e = F(.012)
        whole = lambda q: np.min(np.stack(list(thing(q).values())), axis=0)
        for i in range(3):
            step = np.zeros(3, F); step[i] = e
            n[:, i] = whole(p + step) - whole(p - step)
        n = unit(n)
        gy, gx = np.divmod(idx, x1 - x0)
        gy, gx = gy + y0, gx + x0
        front = t[idx] < self.depth[gy, gx]
        for i, name in enumerate(names):
            m = front & (which == i)
            if not m.any(): continue
            light = np.zeros((v0.h, v0.w), F); mask = np.zeros((v0.h, v0.w), bool)
            light[gy[m], gx[m]] = lamp(p[m], n[m], name, rays[idx][m]); mask[gy[m], gx[m]] = True
            self.paint(mask, name.split("/")[0], light)
        self.depth[gy[front], gx[front]] = t[idx][front]

    def cut(self):
        """What was marched, without the rest, on a black edge of one cell."""
        h, w = self.depth.shape
        on = np.pad(self.depth < 1e8, 1); wide = np.max([on[1 + y:h + 1 + y, 1 + x:w + 1 + x] for y in (-1, 0, 1) for x in (-1, 0, 1)], 0)
        a = np.zeros((h, w, 4), np.uint8); a[..., :3] = self.ink * on[1:-1, 1:-1, None]; a[..., 3] = wide * 255
        return Image.fromarray(a).resize((w * 4, h * 4), Image.NEAREST)
