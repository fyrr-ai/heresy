# /// script
# dependencies = ["numpy", "pillow"]
# ///
"""The demo: every command is run in a copy of the examples, and its real output is typed into a picture of a terminal.
It writes docs/assets/demo.gif and two portraits of NULL, and needs `sin`, `duckdb`, `z3` and `git` on the path."""
import os, shutil, subprocess, tempfile
from PIL import ImageDraw
from scene import *
from null import null, lamp

EXAMPLES = HERE.parent.parent / "examples"
W, H, CW, LH, X0, Y0 = 1600, 860, 16, 39, 28, 34
BG, TEXT, DIM, SAID, TYPED, PROMPT, PINK, YELLOW, WHITE = (6, 13, 8), (126, 244, 112), (70, 142, 74), (164, 206, 158), (228, 255, 218), (184, 122, 255), (255, 64, 146), (255, 206, 0), (250, 255, 248)
MONO, COMIC = font("VT323", 40, layout_engine=ImageFont.Layout.BASIC), font("Bangers", 74)       # basic: no ligatures, a cell is a letter



def portrait(pose, look, ay, n=96, m=122):
    """NULL down to the bib, cut out, with a black edge."""
    pic = Picture(View(m, n, (0, 3.0, 16), (-.02, 2.95, 0), 3.9)); turn = lambda p: turned(p, (0, 0, 0), ay=ay); shine = lamp((0, 0, 0), lambda q: null(q, pose, look))
    pic.march(lambda p: null(turn(p), pose, look), lambda p, n, ink, ray: shine(turn(p), turn(n), ink, turn(ray)))
    on = np.pad(pic.depth < 1e8, 1); wide = np.max([on[1 + y:n + 1 + y, 1 + x:m + 1 + x] for y in (-1, 0, 1) for x in (-1, 0, 1)], 0)
    a = np.zeros((n, m, 4), np.uint8); a[..., :3] = pic.ink * on[1:-1, 1:-1, None]; a[..., 3] = wide * 255
    return Image.fromarray(a).resize((m * 4, n * 4), Image.NEAREST)


faces = {"nope": portrait("mop", (-.05, .03), .12), "fine": portrait("thumb", (-.05, .02), .2), "proof": portrait("reading", (-.05, 0), .2)}
faces["fine"].save(ASSETS / "null.png", optimize=True); faces["proof"].save(ASSETS / "null-proof.png", optimize=True)

# the place where the commands are run
room = pathlib.Path(tempfile.mkdtemp()); shutil.copytree(EXAMPLES / "sins", room / "sins"); slime = room / "slime"; slime.mkdir()
for f in ("raw.each", "slime.each", "data.sql"): shutil.copy(EXAMPLES / "slime" / f, slime)
env = {k: os.environ[k] for k in ("PATH", "HOME", "TMPDIR", "LANG", "DUCKDB", "CLICKHOUSE", "Z3") if k in os.environ}      # nothing else: duckdb prints other tables for an agent
def run(command):
    r = subprocess.run(["bash", "-c", command], cwd=slime, env=env, capture_output=True, text=True, stdin=subprocess.DEVNULL)
    return (r.stdout + r.stderr).rstrip("\n").split("\n")
run("git init -q . && git add raw.each slime.each && git -c user.name=x -c user.email=x@x commit -qm before && mkdir before && cp raw.each slime.each before && duckdb slime.duckdb < data.sql")

frames, times = [], []
base = Image.new("RGB", (W, H), BG); d = ImageDraw.Draw(base)
for x in range(-20, W + 20, 40): d.polygon([(x, 16), (x + 16, 0), (x + 36, 0), (x + 20, 16)], fill=YELLOW)
lines_ = np.ones((H, W, 1), np.float32); lines_[20::4] = .84
rows, face = [], None                                         # rows: lists of (text, colour)


def paint(out):
    """The colours are ours, the letters are not."""
    if out.startswith("error["): i = out.index("]") + 1; return [(out[:i], PINK), (out[i:], WHITE)]
    if out.startswith("  why:"): return [("  why:", YELLOW), (out[6:], WHITE)]
    if out.startswith("  fix:"): return [("  fix:", TEXT), (out[6:], TEXT)]
    if out.startswith("  |"): return [("  |", DIM), (out[3:], PINK if "^" in out else WHITE)]
    if out.startswith("-"): return [(out, PINK)]
    if out.startswith("+") or out.startswith(("fine", "the same")): return [(out, TEXT)]
    if out[:1] in "┌├└": return [(out, DIM)]
    if out[:1] == "│": return [(c, DIM if c == "│" else TEXT) for c in out]
    return [(out, DIM)]


BOX = {"─": "lr", "│": "ud", "┌": "rd", "┐": "ld", "└": "ru", "┘": "lu", "├": "udr", "┤": "udl", "┬": "lrd", "┴": "lru", "┼": "lrud"}
def letters(d, x, y, text, ink):
    """The font has no lines for tables, so they are drawn."""
    d.text((x, y), "".join(" " if c in BOX else c for c in text), ink, MONO)
    for i, c in enumerate(text):
        cx, cy = x + i * CW + CW // 2, y + 22
        for way in BOX.get(c, ""): d.rectangle({"l": (cx - CW // 2, cy, cx + 1, cy + 1), "r": (cx, cy, cx + CW // 2, cy + 1), "u": (cx, y, cx + 1, cy + 1), "d": (cx, cy, cx + 1, y + LH)}[way], fill=ink)


def snap(ms, cursor=False):
    im = base.copy(); d = ImageDraw.Draw(im)
    for i, row in enumerate(rows):
        x = X0
        for text, ink in row: letters(d, x, Y0 + i * LH, text, ink); x += len(text) * CW
    if cursor: d.rectangle((x + 1, Y0 + (len(rows) - 1) * LH + 6, x + CW - 1, Y0 + len(rows) * LH - 2), fill=TEXT)
    im = Image.fromarray((np.asarray(im) * lines_).astype(np.uint8))
    if face:
        name, words, up = face; f = faces[name]; y = H - round(f.height * up); im.paste(f, (W - f.width, y), f)
        if words and up == 1:
            d = ImageDraw.Draw(im); w = COMIC.getlength(words); x1, y1 = W - f.width + 74, H - 250; x0 = x1 - w - 56
            d.rounded_rectangle((x0, y1, x1, y1 + 104), 26, fill=WHITE); d.polygon([(x1 - 8, y1 + 34), (x1 - 8, y1 + 76), (x1 + 58, y1 + 82)], fill=WHITE)
            d.text(((x0 + x1) / 2, y1 + 53), words, (0, 0, 0), COMIC, anchor="mm")
    frames.append(im); times.append(ms)


def type_(text, pace=3, first="slime $ "):
    for n, line in enumerate(text.split("\n")):
        rows.append([(first if n == 0 else " " * (len(first) - 2) + "> ", PROMPT), ("", SAID if text.startswith("#") else TYPED)])
        for i in range(0, len(line) + pace, pace):
            rows[-1][1] = (line[:i], rows[-1][1][1]); snap(40, True)


def do(command, show=None, hold=900, first="slime $ "):
    type_(show or command, first=first); out = run(command)
    snap(160); rows.extend(paint(o) for o in out); snap(hold)
def null(name, words, hold):
    global face
    for up in (.25, .6, .9): face = (name, words, up); snap(50)
    face = (name, words, 1); snap(hold)
def clear():
    global rows, face
    rows, face = [], None


do('duckdb slime.duckdb "select sum(amount) as revenue\n  from raw.orders join raw.barrels using (order_id) where order_id = 1"', hold=1100)
type_("# there is one order 1. it was 100 euros."); snap(1900, True); clear()
do("cd ../sins && sin check gluttony.each", "sin check gluttony.each", hold=500, first="sins $ "); null("nope", "NOPE.", 4200); clear()
do("sin check *.each", hold=700); do("sin sql *.each | duckdb slime.duckdb", hold=500); null("fine", None, 1500)
type_("# 100 euros. and one order waits for its dollar rate."); snap(2900, True); clear()
s = slime / "slime.each"; t = s.read_text(); a = "measure revenue = sum(eur)"; assert t.count(a) == 1
s.write_text(t.replace(a, a + " where not (status = 'cancelled')"))
do("git diff -U0 | tail -2", hold=1000); do("sin same before/*.each to *.each", hold=700); null("proof", "Q.E.D.", 1300)
type_("# not tested. proven."); snap(3600, True)

# one palette for all of them
look = [frames[i] for i in np.linspace(0, len(frames) - 1, 24).astype(int)] + [f for f, t in zip(frames, times) if t > 450]
sheet = Image.new("RGB", (W, H * len(look)));
for i, f in enumerate(look): sheet.paste(f, (0, i * H))
palette = sheet.quantize(128, method=Image.MEDIANCUT, dither=0)
small = [f.quantize(palette=palette, dither=0) for f in frames]
small[0].save(ASSETS / "demo.gif", save_all=True, append_images=small[1:], duration=times, loop=0, optimize=False, disposal=1)
