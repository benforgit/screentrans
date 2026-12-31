import hashlib
import json
import subprocess
import tarfile
import sys
import urllib.request
from pathlib import Path

import onnx
import yaml

base = "https://paddle-model-ecology.bj.bcebos.com/paddlex/official_inference_model/paddle3.0.0/"
work = Path("bench/work")
work.mkdir(exist_ok=True)
for row in Path("bench/models.sha256").read_text().splitlines():
    digest, name = row.split()
    if "--v6-only" in sys.argv and not name.startswith("PP-OCRv6_small_"):
        continue
    archive = work / name
    model = archive.stem
    if not archive.exists():
        urllib.request.urlretrieve(base + model + "_infer.tar", archive)
    if hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
        raise ValueError(f"Check download: {archive}")
    with tarfile.open(archive) as tar:
        tar.extractall(work, filter="data")
    root = work / (model + "_infer")
    output = work / (model + "_cpu.onnx")
    subprocess.run(["paddle2onnx", "--model_dir", str(root), "--model_filename", "inference.json",
                    "--params_filename", "inference.pdiparams", "--save_file", str(output),
                    "--opset_version", "17", "--optimize_tool", "None"], check=True)
    onnx.checker.check_model(str(output))
    cfg = yaml.safe_load((root / "inference.yml").read_text(encoding="utf8"))
    post = cfg["PostProcess"]
    if model.endswith("rec"):
        post = [""] + post["character_dict"] + [" "]
        assert all(isinstance(c, str) for c in post)
        print(model, len(post), flush=True)
    (work / (model + ".json")).write_text(json.dumps(post, ensure_ascii=False), encoding="utf8")
