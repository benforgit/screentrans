# Rust OCR 对照实验

从仓库根目录执行。此处复现实测用的 Linux x64 环境，使用 Python 3.12、Rust 1.101、系统 Chromium 和中日韩字体。Python 仅用于模型转换、生成带答案的本地页面、采集和汇总结果。Rust 进程只需 ONNX Runtime 动态库、转换后的模型和配套 JSON 文件即可推理。模型和截图都在被 Git 忽略的 bench/work 中。

```bash
python3.12 -m venv bench/work/venv
source bench/work/venv/bin/activate
python -m pip install -r bench/requirements.txt
export CHROMIUM=/usr/bin/chromium
export ORT_DYLIB_PATH=$(realpath bench/work/venv/lib/python*/site-packages/onnxruntime/capi/libonnxruntime.so.*)
python bench/prepare.py
python bench/screens.py
cargo test --locked --release
cargo build --locked --release
python bench/run.py
python bench/report.py
python bench/dense.py
```

首次准备需要访问 Paddle 官方下载站。下载后按 models.sha256 校验本次锁定的归档，导出 opset 17 并执行 ONNX 结构检查。若校验失败请核实上游版本。切换环境时重新生成截图会受浏览器与字体影响。运行报告会覆盖 bench/results 中的结果。逐图对照页生成在 bench/work/comparison.html。

也可直接运行单张 PNG，第一行输出载入耗时，之后每行是一张图的识别文本与毫秒耗时。

```bash
target/release/screentrans-ocr bench/work/PP-OCRv6_small bench/work/en-0-light.png
```

两套模型共用相同几何处理。检测时长边上限 960、最多放大两倍、按 32 取整。按模型自带阈值取连通域，近似为横排矩形，用面积与周长扩框，按中心高度排序。识别行高 48，最小填充宽度 320，BGR 归一化，按配套字典贪心解码 CTC。该原型不支持倾斜校正、分栏、整页排版或同一行碎框合并。与 Paddle 官方完整管线可能不同。

模型来源见 [PaddleOCR 检测](https://www.paddleocr.ai/latest/en/version3.x/module_usage/text_detection.html)与[识别](https://www.paddleocr.ai/latest/en/version3.x/module_usage/text_recognition.html)。没有将模型或运行库提交到仓库。

## 第二阶段 PP-OCRv6 Small 内存对照

Windows 使用 Python 3.12 x64，以下命令在 PowerShell 中从仓库根目录运行。固定的十行长图和 120 张短图已放在 fixtures 目录，无需重装浏览器或重新生成字体样本。

在 Linux 上按前文准备虚拟环境并执行 `python bench/prepare.py --v6-only`。复制 bench/work 下的 PP-OCRv6_small_{det,rec}_cpu.onnx 和 PP-OCRv6_small_{det,rec}.json 共四个文件到 Windows 对应目录。已验证的 Linux 导出路径避免 Windows 上 paddle2onnx 扩展的 DLL 加载错误。手动运行仓库的 Windows capture and OCR 工作流时，这些步骤会自动完成。

```powershell
cargo build --release --locked --bin screentrans-ocr
py -3.12 -m venv bench/work/venv
$python = ".\bench\work\venv\Scripts\python.exe"
& $python -m pip install onnxruntime==1.32.0 psutil==7.2.2 rapidfuzz==4.0.1
$env:ORT_DYLIB_PATH = (Resolve-Path "bench/work/venv/Lib/site-packages/onnxruntime/capi/onnxruntime.dll").Path
& $python bench/allocator.py
```

Linux 可沿用上面的环境、运行库路径和准备步骤，执行 `python bench/allocator.py`。每次运行写入对应平台的 bench/results/allocator-系统名.json。仅短图的单轮对照不足以评估细微速度差异。

该脚本以独立进程分别运行默认设置和设置了 SCREENTRANS_NO_ARENA 的实验配置，后者关闭检测和识别会话的 CPU 内存池。每个进程预热三次，主计时不含读取 PNG。峰值包括启动及预热。changed 为与同组首轮默认策略逐张对比的不同输出数，edits 为相对标注的编辑距离总和。仅使用可信来源的 ONNX 动态库和模型。
