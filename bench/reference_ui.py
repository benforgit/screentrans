"""Extract only the verified baseline executable and OCR assets for Windows CI."""
from pathlib import Path
import hashlib
import io
import urllib.request
import zipfile

url = ("https://github.com/benforgit/screentrans/releases/download/"
       "v0.1.0/ScreenTrans-v0.1.0-Windows-x64.zip")
with urllib.request.urlopen(url, timeout=60) as source:
    data = source.read()
if hashlib.sha256(data).hexdigest() != "55ac4c43120460e336cadc87773702852cb2b851006e1e795421f9667e4bb60b":
    raise ValueError("Unexpected reference package")
work = Path("bench/work")
work.mkdir(exist_ok=True)
with zipfile.ZipFile(io.BytesIO(data)) as package:
    (work / "reference.exe").write_bytes(package.read("screentrans.exe"))
    for suffix in ("det_cpu.onnx", "rec_cpu.onnx", "det.json", "rec.json"):
        name = "PP-OCRv6_small_" + suffix
        (work / name).write_bytes(package.read("models/" + name))
