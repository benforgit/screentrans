"""Produce raw paired evidence and an offline screenshot viewer."""
import base64
import csv
from html import escape
import json
import math
from pathlib import Path
from statistics import median

from rapidfuzz.distance.Levenshtein import distance

work = Path("bench/work")
results = Path("bench/results")
results.mkdir(exist_ok=True)
cases = json.loads((work / "cases.json").read_text(encoding="utf8"))
models = ["PP-OCRv5_mobile", "PP-OCRv6_small"]
trials = []
for model in models:
    runs = [json.loads((work / f"{model}-{n}.json").read_text(encoding="utf8")) for n in range(3)]
    meta = [r["meta"] for r in runs]
    trials.extend(meta)
    tag = model[6:8]
    for i, case in enumerate(cases):
        rows = [r["rows"][i] for r in runs]
        assert all(r["file"] == case["file"] and r["lines"] == rows[0]["lines"] for r in rows)
        actual = "\n".join(rows[0]["lines"])
        case[tag] = actual
        case[tag+"_edits"] = distance(case["text"], actual)
        for j, row in enumerate(rows):
            case[f"{tag}_ms{j}"] = round(row["ms"], 3)
    times = sorted(row["ms"] for r in runs for row in r["rows"])
    print(model, "cold", median(r["load_ms"]+r["first_ms"] for r in meta),
          "p50", median(times), "p95", times[math.ceil(.95*len(times))-1],
          "peak", max(r["peak_mib"] for r in meta))
    for group in ["all"]+sorted({c["group"] for c in cases}):
        subset = [c for c in cases if group in ("all", c["group"])]
        edits = sum(c[tag+"_edits"] for c in subset)
        size = sum(len(c["text"]) for c in subset)
        print(group, sum(c[tag]==c["text"] for c in subset), edits, size, round(100*edits/size,3),
              "wrong line count",sum(len(c[tag].splitlines())!=len(c["text"].splitlines()) for c in subset))
    print("no whitespace edits",sum(distance(''.join(c["text"].split()),''.join(c[tag].split())) for c in cases))
for name, data in [("cases", cases), ("trials", trials)]:
    with (results / (name+".csv")).open("w", newline="", encoding="utf-8-sig") as f:
        writer = csv.DictWriter(f, fieldnames=list(data[0]),lineterminator="\n")
        writer.writeheader()
        writer.writerows(data)

with (work/"comparison.html").open("w",encoding="utf8") as f:
    f.write("""<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>ScreenTrans · 逐图对照</title>
<style>body{max-width:960px;margin:auto;padding:24px;background:#f1f5f8;color:#153147;font:16px/1.6 system-ui}
article{padding:20px;background:white;margin:20px 0;border-radius:12px}img{max-width:100%;border:1px solid #ccc}
pre{white-space:pre-wrap;overflow-wrap:anywhere;font:16px/1.5 monospace;padding:10px;background:#eef9f5}
.bad{background:#fff1dc}label{padding:10px;position:sticky;top:0;background:#153147;color:white;border-radius:6px}
body:has(input:checked) .ok{display:none}</style>
<h1>ScreenTrans · 逐图对照</h1><p>120 张 Chromium 渲染截图，60 组内容。橙色表示与标准答案存在差异，含空格和换行。耗时为三轮中位数。</p>
<label><input type="checkbox" checked>只看有差异的样本</label>""")
    for c in cases:
        img = base64.b64encode((work/c["file"]).read_bytes()).decode()
        css = 'ok' if c['v5']==c['v6']==c['text'] else ''
        f.write(f'<article class="{css}"><b>{c["file"]} · {c["size"]}px × {c["scale"]}</b><p><img alt="原始截图" src="data:image/png;base64,{img}"></p>')
        f.write(f'标准答案<pre>{escape(c["text"])}</pre>')
        for tag, title in [("v5","v5 Mobile"),("v6","v6 Small")]:
            ms = median(c[f"{tag}_ms{n}"] for n in range(3))
            edits = c[tag+"_edits"]
            css = "bad" if edits else ""
            f.write(f'{title} · {edits} 处编辑 · {ms:.1f} ms<pre class="{css}">{escape(c[tag])}</pre>')
        f.write('</article>')
    f.write('</html>')
