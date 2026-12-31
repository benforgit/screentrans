"""Stage the Windows x64 portable folder before testing it on the runner."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import zipfile

from rust_notices import collect_notices, combine_notices

out = Path("dist/ScreenTrans")
licenses = out / "licenses"
models = out / "models"
# Clear only the generated license folder when rebuilding an older package.
if licenses.exists():
    shutil.rmtree(licenses)
licenses.mkdir(parents=True)
models.mkdir(exist_ok=True)
shutil.copy2("target/release/screentrans.exe", out)
shutil.copy2("packaging/使用说明.txt", out)
manifest = {}
for suffix in ("det_cpu.onnx", "rec_cpu.onnx", "det.json", "rec.json"):
    name = "PP-OCRv6_small_" + suffix
    shutil.copy2(Path("bench/work") / name, models)
    manifest[name] = hashlib.sha256((models / name).read_bytes()).hexdigest()
(models / "sha256.json").write_text(json.dumps(manifest, indent=2), encoding="utf8")
shutil.copy2("packaging/Apache-2.0.txt", licenses)
(licenses/"models.txt").write_text(
    "PP-OCRv6 Small, PaddlePaddle Authors, Apache License 2.0.\n"
    "Converted to ONNX opset 17 using Paddle2ONNX. Detection parameters and "
    "CTC dictionary extracted from inference.yml.\n"
    "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_det\n"
    "https://huggingface.co/PaddlePaddle/PP-OCRv6_small_rec\n", encoding="utf8")

# Use only the native runtime and notices from the pinned official Windows wheel.
subprocess.run([sys.executable, "-m", "pip", "download", "--only-binary=:all:",
                "--no-deps", "-d", "bench/work", "onnxruntime==1.32.0"], check=True)
wheel = Path("bench/work/onnxruntime-1.32.0-cp312-cp312-win_amd64.whl")
if hashlib.sha256(wheel.read_bytes()).hexdigest() != "efe7456952c243a05a53d5b8732953625144642c2f3989094277f6217f0c0c40":
    raise ValueError("Unexpected ONNX Runtime wheel")
with zipfile.ZipFile(wheel) as archive:
    for name in ("onnxruntime.dll", "onnxruntime_providers_shared.dll"):
        (out/name).write_bytes(archive.read("onnxruntime/capi/"+name))
    for name in ("LICENSE", "ThirdPartyNotices.txt", "Privacy.md"):
        (licenses/("ORT-"+name)).write_bytes(archive.read("onnxruntime/"+name))

# App-local x64 runtime dependencies of onnxruntime.dll, from the VS Redist tree.
vswhere = Path(os.environ["ProgramFiles(x86)"])/"Microsoft Visual Studio/Installer/vswhere.exe"
vs = subprocess.check_output([vswhere, "-latest", "-products", "*", "-requires",
    "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath",
    "-utf8"], encoding="utf8").strip()
crt = sorted((Path(vs)/"VC/Redist/MSVC").glob("14.*/x64/Microsoft.VC*.CRT"))[-1]
for dll in ("msvcp140.dll","msvcp140_1.dll","vcruntime140.dll","vcruntime140_1.dll"):
    shutil.copy2(crt/dll, out)

metadata = json.loads(subprocess.check_output(["cargo","metadata","--locked","--format-version","1"]))
notices = collect_notices(metadata["packages"])
(licenses / "Rust-NOTICES.txt").write_bytes(combine_notices(notices))
if len(list(licenses.iterdir())) != 6:
    raise ValueError("Expected six portable license files")
print("Staged", sum(f.stat().st_size for f in out.rglob("*") if f.is_file()), "bytes")
