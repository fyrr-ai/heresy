# /// script
# dependencies = ["numpy", "pillow"]
# ///
"""The charts of the README, drawn from bench/results.json. The slime is art, the lengths are not.

    python3 docs/art/charts.py
"""
import json
from PIL import ImageDraw
from scene import *

RESULTS = json.loads((HERE.parent.parent / "bench/results.json").read_text())
W, LEFT, RIGHT = 420, 90, 390                                    # cells: the picture, where bars begin, where the longest one ends
NIGHT, LINE, MUTED, WHITE = (9, 14, 11), (38, 50, 43), (150, 168, 160), (250, 255, 248)

FREE = """
....#####....
..+#######-..
.+#########-.
.#ooo###ooo#.
.#okk###okk#.
.#okk###okk#.
+####ooo####-
#wwwwwwwwwww-
#mwmwmwmwmwm-
.#mmmmmmmmm-.
.-####--###-.
..##-...##-..
..##-...##-..
""".strip().split("\n")                                           # it grins and leaves
STUCK = """
.............
.............
....#####....
..+#######-..
.+k#k###k#k-.
.##k#####k##.
.#k#k###k#k#.
.####kkk####.
+###k#tt#k##-
######tt####-
#+##########-
-##-####-####
..--.--..---.
""".strip().split("\n")                                           # it does not
AWAKE = """
....#####....
..+#######-..
.+#########-.
.#ooo#ooo##-.
.#okk#okk##-.
.#ooo#ooo##-.
.##########-.
.##wkwkw###-.
..#########..
.##-##-##-##.
.#-.#-.#-.##.
##..#..#...#.
.#..##.##..#.
""".strip().split("\n")                                           # your agent
ASLEEP = """
.............
....#####....
..+#######-..
.+#########-.
.##########-.
.#kkk#kkk##-.
.##########-.
.####kk####-.
..#########..
.##-##-##-##.
.#-.#-.#-.##.
##..#..#...#.
.#..##.##..#.
""".strip().split("\n")                                           # your agent, a build later
PAINT = {"pink": {"+": (255, 196, 222), "#": R2, "-": R1}, "slime": {"+": L, "#": G, "-": D2}, "violet": {"+": (222, 186, 255), "#": V3, "-": V2}}


class Chart:
    def __init__(self, h):
        self.h = h; self.ink = np.zeros((h, W, 3), F) + v(*NIGHT); self.words = []
        self.dots = np.tile(BAYER, (h // 8 + 1, W // 8 + 1))[:h, :W]

    def tone(self, x, y, ramp, light):
        steps = RAMPS[ramp]; k = min(max(light, 0), 1) * (len(steps) - 1); i = int(k)
        self.ink[y, x] = steps[min(i + (k - i > self.dots[y, x]), len(steps) - 1)]

    def blob(self, x, y, art, ramp):
        ink = PAINT[ramp] | {"o": WHITE, "w": WHITE, "k": K, "m": (60, 0, 34), "t": R2}
        for j, line in enumerate(art):
            for i, c in enumerate(line):
                if c in ink: self.ink[y + j, x + i] = ink[c]

    def bar(self, y, length, ramp, h=11):
        """A tube that ends exactly where the number says."""
        end = min(h / 2, length)
        for i in range(round(length)):
            for j in range(h):
                x, z = max(0, i + .5 - (length - end)) / end, (j - h / 2 + .5) / (h / 2)
                if np.hypot(x, z) <= 1.04: self.tone(LEFT + i, y + j, ramp, (.98 if j == 2 else .74 - .5 * max(0, (j - 3) / h)) - .3 * (j in (0, h - 1)))

    def write(self, x, y, text, size, ink=WHITE, anchor="ls", name="VT323"): self.words.append((x, y, text, size, ink, anchor, name))

    def save(self, name):
        im = Image.fromarray(self.ink.astype(np.uint8)).resize((W * 4, self.h * 4), Image.NEAREST); d = ImageDraw.Draw(im)
        for x, y, text, size, ink, anchor, f in self.words: d.text((x * 4, y * 4), text, ink, font(f, size), anchor)
        im.quantize(64, method=Image.MEDIANCUT, dither=0).save(ASSETS / f"{name}.png", optimize=True)


def row(c, y, name, note):
    c.write(6, y + 6.5, name, 72); c.write(6, y + 16, note, 42, MUTED)


def caught():
    """One blob for every mistake, in the same order in every row: first those that dbt sees as well."""
    marks = sorted(RESULTS["mistakes"], key=lambda m: (not m["dbt"], not m["Heresy"])); c = Chart(107); step = (RIGHT - LEFT) // len(marks)
    for i, (tool, note) in enumerate((("SQL", "runs all of it"), ("dbt", "with 43 tests"), ("Heresy", "without a test"))):
        y = 6 + i * 28; row(c, y, tool, note)
        for k, m in enumerate(marks): c.blob(LEFT + k * step, y + 1, *((STUCK, "slime") if m[tool] else (FREE, "pink")))
        c.write(414, y + 13, str(sum(bool(m[tool]) for m in marks)), 104, anchor="rs")
        c.ink[y + 20, 6:414] = LINE
    y = 90; c.blob(LEFT, y, STUCK, "slime"); c.write(LEFT + 16, y + 9.5, "caught", 42, MUTED); c.blob(LEFT + 60, y, FREE, "pink"); c.write(LEFT + 76, y + 9.5, "got away", 42, MUTED)
    c.write(414, y + 9.5, f"of {len(marks)}", 42, MUTED, "rs")
    c.save("caught")


def speed():
    """How long an agent waits after one changed line."""
    took = {tool: s["one line"] for tool, s in RESULTS["speed"].items()}; c = Chart(107); full = max(took.values()); long = 244
    for i, (tool, s) in enumerate(sorted(took.items(), key=lambda x: x[1])):
        y = 6 + i * 28; mine = tool == "Heresy"; row(c, y, ".".join(tool.split(".")[:2]), "sin check" if mine else "dbt build --select")
        length = s / full * long; c.bar(y + 3, length, "slime" if mine else "steel"); x = LEFT + round(length) + 3
        c.blob(x, y + 1, AWAKE if mine else ASLEEP, "violet")
        for k in range(0 if mine else 1 + (s == full)): c.write(x + 13 + 5 * k, y + 5 - 3 * k, "z", 36 + 14 * k, MUTED)
        c.write(x + 28 - 11 * mine, y + 13.5, f"{s:.2f} s" if s < 1 else f"{s:.1f} s", 72)
        c.ink[y + 20, 6:414] = LINE
    c.write(LEFT, 99.5, "one line changed, 900 models: how long until you know?", 42, MUTED)
    c.save("speed")


if __name__ == "__main__":
    caught(); speed()
