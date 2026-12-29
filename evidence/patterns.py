"""What do the incremental examples of the dbt documentation survive? Prints the table of patterns.md.

    cd evidence/patterns && dbt build && dbt docs generate && dbt compile --full-refresh --target-path target/full
    python ../patterns.py .

It needs sin on the PATH or in SIN.
"""

import json, os, subprocess, sys

EVENTS = ["nothing", "day", "first", "newer", "same", "late", "changed", "silent", "gone"]
HEAD = ["nothing happens", "a day goes by", "the first rows", "a newer row", "a row of the same date", "a late row", "a row changes and gets a newer date", "a row changes", "a row is deleted"]
SIGNS = {"survives": "✓", "note": "·", "open": "?", "wrong": "✗"}


def late(seconds):
    return f" {seconds / 86400:.0f} days" if seconds else ""


sin = [os.environ.get("SIN", "sin"), "check", "--json", "--target", os.path.join(sys.argv[1], "target")]
report = json.loads(subprocess.run(sin, capture_output=True, text=True).stdout)
print("| Example | " + " | ".join(HEAD) + " |\n| --- |" + " :-: |" * len(HEAD))
for model in sorted(report["models"], key=lambda m: m["model"]):
    alone = {e["event"]: e for e in model["runs"].get("events", []) if not e["and"] and not e["many_rows"]}
    cells = [SIGNS[e["level"]] + late(e["harmless_up_to_seconds"]) if (e := alone.get(name)) else "" for name in EVENTS]
    print(f"| `{model['model']}` | " + (" | ".join(cells) if alone else "not checked" + " |" * (len(EVENTS) - 1)) + " |")
