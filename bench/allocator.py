"""Compare identical v6 Small runs, varying only ORT's CPU memory arena."""
import csv
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import time
import zipfile

import psutil
from rapidfuzz.distance.Levenshtein import distance

work = Path("bench/work")
work.mkdir(exist_ok=True)
with zipfile.ZipFile("bench/fixtures/short.zip") as fixtures:
    fixtures.extractall(work / "fixed")
exe = Path("target/release/screentrans-ocr" + (".exe" if os.name == "nt" else ""))
reference = json.loads(Path("bench/results/dense.json").read_text(encoding="utf8"))["reference"]
with open("bench/results/cases.csv", encoding="utf-8-sig", newline="") as f:
    cases = list(csv.DictReader(f))
assert len(cases) == 120
# Windows git checkout can expand LF even inside quoted CSV fields.
# Standardize only the line separator, preserving every space and line break.
for case in cases:
    case["text"] = case["text"].replace("\r\n", "\n")
assert sum(len(c["text"]) for c in cases) == 3558


def run(kind, trial, mode):
    env = os.environ.copy()
    env.pop("SCREENTRANS_NO_ARENA", None)
    if mode == "no_arena":
        env["SCREENTRANS_NO_ARENA"] = "1"
    if kind == "dense":
        images = [Path("bench/fixtures/dense.png")] * 10
        truth = [reference] * len(images)
    else:
        images = [work / "fixed" / c["file"] for c in cases]
        truth = [c["text"] for c in cases]
    paths = images[:3] + images
    log = work / f"{kind}-{trial}-{mode}.jsonl"
    with log.open("wb") as output:
        with subprocess.Popen([exe, work/"PP-OCRv6_small", *paths], stdout=output, env=env) as proc:
            child = psutil.Process(proc.pid)
            peak = 0
            while proc.poll() is None:
                try:
                    peak = max(peak, child.memory_info().rss)
                except psutil.NoSuchProcess:
                    break
                time.sleep(.005)
            if proc.returncode or not peak:
                raise RuntimeError("benchmark failed")
    data = [json.loads(line) for line in log.read_text(encoding="utf8").splitlines()][4:]
    assert [r["file"] for r in data] == [p.name for p in images]
    actual = ["\n".join(r["lines"]) for r in data]
    ms = [round(r["ms"], 3) for r in data]
    edits = [distance(a, b) for a, b in zip(actual, truth)]
    print(kind, trial, mode, statistics.median(ms), peak / 2**20, sum(edits), flush=True)
    return dict(mode=mode, trial=trial, peak_mib=round(peak / 2**20, 2),
                edits=sum(edits), exact=edits.count(0), ms=ms), actual


report = dict(system=platform.platform(), cpu=platform.processor(), suites={})
for kind, rounds in [("dense", 4), ("short", 1)]:
    runs = []
    baseline = None
    for trial in range(rounds):
        for mode in ["default", "no_arena"][::(-1)**trial]:
            row, actual = run(kind, trial, mode)
            if baseline is None:
                baseline = actual
            row["changed"] = sum(a != b for a, b in zip(baseline, actual))
            runs.append(row)
    summary = {}
    for mode in ("default", "no_arena"):
        group = [r for r in runs if r["mode"] == mode]
        times = sorted(t for r in group for t in r["ms"])
        summary[mode] = dict(median_ms=statistics.median(times),
                             p95_ms=times[math.ceil(len(times)*.95)-1],
                             peak_mib=max(r["peak_mib"] for r in group))
    print(kind, summary, flush=True)
    report["suites"][kind] = dict(summary=summary, runs=runs)
path = Path("bench/results") / f"allocator-{platform.system()}.json"
path.write_text(json.dumps(report, indent=2)+"\n", encoding="utf8")
