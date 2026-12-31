"""Supplement: one fixed ten-line crop, isolated from the short-image suite."""
import json
import os
from pathlib import Path
import subprocess
from statistics import median
import time
import psutil
from playwright.sync_api import sync_playwright
from rapidfuzz.distance.Levenshtein import distance

work = Path("bench/work")
cases = json.loads((work / "cases.json").read_text(encoding="utf8"))
text = "\n".join(c["text"] for c in cases if c["group"]=="en").splitlines()[:10]
reference = "\n".join(text)
image = work/"dense.png"
with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM", "/usr/bin/chromium"))
    page = browser.new_page()
    page.set_content('<body style="margin:0"><div style="white-space:pre;box-sizing:border-box;width:480px;padding:15px;font:20px/30px Arial,sans-serif"></div>')
    page.locator("div").evaluate("(el,t)=>el.textContent=t",reference)
    page.locator("div").screenshot(path=image)
    browser.close()
exe = Path("target/release/screentrans-ocr"+(".exe" if os.name=="nt" else ""))
results = {"reference":reference}
for model in ["PP-OCRv5_mobile","PP-OCRv6_small"]:
    path = work / "dense.jsonl"
    with path.open("wb") as output:
        with subprocess.Popen([exe, work/model, *([image]*13)], stdout=output) as proc:
            child = psutil.Process(proc.pid)
            peak = 0
            while proc.poll() is None:
                try:
                    peak = max(peak,child.memory_info().rss)
                except psutil.NoSuchProcess:
                    break
                time.sleep(.005)
            if proc.returncode:
                raise RuntimeError(proc.returncode)
    rows = [json.loads(s) for s in path.read_text(encoding="utf8").splitlines()][4:]
    assert len(rows)==10 and all(r["lines"]==rows[0]["lines"] for r in rows)
    actual = "\n".join(rows[0]["lines"])
    times = [round(r["ms"],3) for r in rows]
    results[model] = dict(actual=actual,edits=distance(reference,actual),ms=times,
                          median_ms=median(times),peak_mib=peak/2**20)
    print(model,results[model])
Path("bench/results").mkdir(exist_ok=True)
Path("bench/results/dense.json").write_text(json.dumps(results,ensure_ascii=False,indent=2)+"\n",encoding="utf8")
