"""Build the shop with dbt-clickhouse, then replay sin's findings in ClickHouse."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

import replay


def compile_shop():
    dbt = Path(sys.executable).with_name("dbt")
    for args in (["build"], ["docs", "generate"], ["compile", "--full-refresh", "--target-path", "target/full"]):
        subprocess.run([dbt, "--no-use-colors", *args], check=True)


def check(project):
    sin = os.environ.get("SIN", "sin")
    result = subprocess.check_output([sin, "sql", "--target", project / "target", "--json"])
    models = {m["model"]: m for m in json.loads(result)["models"]}
    skipped = {k: m["not_checked"] for k, m in models.items() if m["not_checked"]}
    assert set(skipped) == {"buckets"} and "cityHash64" in skipped["buckets"], skipped
    assert models["buckets"]["sql"] is None
    strategies = {k: m["later"]["strategy"] for k, m in models.items() if m["later"]}
    assert strategies == {
        "inc_append": "append", "inc_default": "legacy", "inc_delete_insert": "delete+insert",
        "inc_overwrite": "insert_overwrite", "inc_replacing": "append",
    }, strategies
    counts, wrong = replay.main(project, samples=3, jobs=2)
    print(dict(counts), flush=True)
    assert not wrong, json.dumps(wrong[:3], indent=2)
    assert counts["models"] == len(models) - 1 and counts["not checked by sin"] == 1
    assert counts["databases"] and counts["tests"] and counts["runs"] and counts["of the runs leave a wrong table"]


def main():
    here = Path(__file__).resolve().parent
    with tempfile.TemporaryDirectory() as folder:
        project = shutil.copytree(here / "shop", Path(folder) / "shop")
        env = dict(os.environ, DBT_PROJECT_DIR=str(project), DBT_PROFILES_DIR=str(project), DBT_SEND_ANONYMOUS_USAGE_STATS="false")
        subprocess.run(
            [sys.executable, here / "serve.py", Path(folder) / "data", sys.executable, __file__, "compile"],
            cwd=project, env=env, check=True,
        )
        check(project)


if __name__ == "__main__":
    if sys.argv[1:] == ["compile"]:
        compile_shop()
    else:
        main()
