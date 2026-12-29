"""Do TLC and sin say the same about the ten models of tests/kiosk?

    python evidence/tla/kiosk.py tla2tools.jar

TLC reads Kiosk.tla, where the models are written by hand. sin runs their SQL. Both are asked what can happen between two runs without
spoiling the table. TLC also checks that one run is enough: after any number of harmless events and runs the table is still right.

It needs Java, https://github.com/tlaplus/tlaplus/releases for tla2tools.jar, tests/kiosk ready for sin, and sin on the PATH or in SIN.
"""

import json, os, pathlib, re, subprocess, sys, tempfile

HERE = pathlib.Path(__file__).resolve().parent
EVENTS = ["nothing", "first", "newer", "same", "late", "changed", "silent", "behind", "beside", "gone"]


def tlc(jar):
    """What TLC says, and {model: {event: right, wrong or -}}."""
    with tempfile.TemporaryDirectory() as room:
        java = [os.environ.get("JAVA", "java"), "-Xss64m", "-XX:+UseParallelGC", "-cp", str(pathlib.Path(jar).resolve()), "tlc2.TLC"]
        run = [*java, "-workers", "auto", "-metadir", room, "-config", str(HERE / "Kiosk.cfg"), str(HERE / "Kiosk.tla")]
        said = subprocess.run(run, capture_output=True, text=True, cwd=room).stdout
    signs = {model: dict(re.findall(r'(\w+) \|-> "([^"]+)"', body)) for model, body in re.findall(r'"SIGNS",\s*"(\w+)",\s*\[([^\]]*)\]', said)}
    return said, signs


def sin():
    """The same from sin. Whether something is wrong or only a question does not matter here."""
    run = [os.environ.get("SIN", "sin"), "check", "--json", "--target", str(HERE.parents[1] / "tests/kiosk/target")]
    found = {}
    for model in json.loads(subprocess.run(run, capture_output=True, text=True).stdout)["models"]:
        signs = found[model["model"]] = dict.fromkeys(EVENTS, "-")
        for event in (e for e in model["runs"]["events"] if not e["and"]):
            right = event["level"] == "survives" and signs[event["event"]] != "wrong"
            signs[event["event"]] = "right" if right else "wrong"
        if not any(table["new_rows_by"] for table in model["runs"]["tables"]):
            # a model that reads everything again does not know which rows are late
            signs |= {"same": signs["newer"], "late": signs["newer"], "silent": signs["changed"]}
            found[model["model"]] = signs
    return found


if __name__ == "__main__":
    (said, theirs), ours = tlc(sys.argv[1]), sin()
    print(f"{'':14}", *(f"{e:7}" for e in EVENTS))
    for model in sorted(ours):
        both = [(theirs.get(model, {}).get(e), ours[model][e]) for e in EVENTS]
        print(f"{model:14}", *(f"{a if a == b else f'{a}/{b}':7}" for a, b in both))
    print(*re.findall(r"^(?:Model checking completed.*|\d+ states generated.*|Error:.*)$", said, re.M), sep="\n")
    different = sum(theirs.get(m, {}).get(e) != ours[m][e] for m in ours for e in EVENTS)
    print(f"TLC and sin differ {different} times")
    sys.exit(bool(different) or "No error has been found" not in said)
