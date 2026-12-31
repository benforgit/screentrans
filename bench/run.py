"""Each trial owns a fresh Rust process. Only its RSS counts toward memory."""
import json
import os
from pathlib import Path
import subprocess
import time
import psutil

work = Path("bench/work")
cases = json.loads((work / "cases.json").read_text(encoding="utf8"))
assert len(cases) == len(set(x["file"] for x in cases)) == 120
models = ["PP-OCRv5_mobile", "PP-OCRv6_small"]
exe = Path("target/release/screentrans-ocr" + (".exe" if os.name == "nt" else ""))
warmup = ["en-0-light.png", "ja-0-light.png", "mixed-0-light.png"]
paths = warmup + [x["file"] for x in cases]
for trial in range(3):
    for model in models[::(-1)**trial]:
        path = work / f"{model}-{trial}.jsonl"
        with path.open("wb") as output:
            with subprocess.Popen([exe, work / model, *(work / p for p in paths)], stdout=output) as proc:
                child = psutil.Process(proc.pid)
                rss = []
                while proc.poll() is None:
                    try:
                        value = child.memory_info().rss
                    except psutil.NoSuchProcess:
                        break
                    if value:
                        rss.append(value)
                    time.sleep(.005)
                if proc.returncode:
                    raise RuntimeError(proc.returncode)
        meta, *rows = map(json.loads, path.read_text(encoding="utf8").splitlines())
        assert [r["file"] for r in rows] == paths
        meta.update(model=model, trial=trial, first_ms=rows[0]["ms"],
                    peak_mib=max(rss)/2**20, samples=len(rss))
        print(meta, flush=True)
        (work / f"{model}-{trial}.json").write_text(json.dumps(
            dict(meta=meta, rows=rows[len(warmup):]), ensure_ascii=False), encoding="utf8")
