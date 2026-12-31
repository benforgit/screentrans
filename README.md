# ScreenTrans

Windows x64 便携截图翻译工具。按 **Ctrl + Alt + Q** 框选屏幕上的文字，ScreenTrans 会在本机识别并整理原文。接入自己的大语言模型 API 后，就能在同一个浮窗里上下对照原文和译文，改完原文还可以一键重译。

**[下载 Windows x64 便携版 v0.1.0（ZIP，34.9 MiB）](https://github.com/benforgit/screentrans/releases/download/v0.1.0/ScreenTrans-v0.1.0-Windows-x64.zip)** · [始终查看最新版](https://github.com/benforgit/screentrans/releases/latest)

适用于 Windows 10 22H2 和 Windows 11 x64。压缩包已包含 OCR 模型和运行库，解压即用，无需安装 Python。只想提取文字时，可以完全离线使用，无需配置 API。

## 快速上手

1. 将 ZIP **完整解压到可写目录**，保留 DLL 和 `models` 文件夹。双击 `screentrans.exe` 后，程序会在系统托盘运行。
2. 按 **Ctrl + Alt + Q** 或单击托盘图标，按住鼠标左键拖动框选，松开后自动识别。按 **Esc** 或单击右键取消框选。
3. 在浮窗上栏校对原文。程序会整理多余的空格和换行，点「查看原始 OCR」可以对照逐行识别结果，点「返回编辑」继续修改。
4. 按下方说明[配置翻译 API](#配置翻译-api)。在当前浮窗按 **Ctrl + Enter** 即可翻译，译文显示在下栏。以后截图默认会自动翻译。

## 常用功能

| 想做什么 | 如何操作 |
| --- | --- |
| 修改原文后重译 | 编辑上栏，按 **Ctrl + Enter** 或点「重新翻译」。输入过程中不会发送请求 |
| 调整翻译方向 | 浮窗顶部左侧选源语言，右侧选目标语言，再按 **Ctrl + Enter**。下一张截图恢复自动判断和默认目标语言 |
| 复制内容 | 三击原文、原始 OCR 或译文可全选，也可用复制按钮分别复制原文、译文或截图 |
| 重新识别 | 点「重新识别」对原图再次运行 PP-OCRv6 Small。启用自动翻译时可能再次计费 |
| 更换截图快捷键 | 右键托盘图标，可改为 **Ctrl + Alt + S** 或 **Ctrl + Alt + W** |
| 保留或关闭浮窗 | 可移动、调整大小或置顶。按 **Esc** 关闭浮窗，程序继续在托盘运行 |

如果截图只有网址、版本号等内容，或 OCR 识别置信度偏低，程序会暂停自动发送。确认原文后仍可手动翻译。详见[语言判断与自动翻译规则](docs/phase6.md)。

## 配置翻译 API

右键托盘图标选择「翻译设置」，也可以从浮窗打开。请选择支持 **OpenAI 兼容 Chat Completions** 的服务。以下以 OpenAI 为例，使用其他服务时请同时更换地址、模型和密钥。

| 设置项 | 示例 | 填写说明 |
| --- | --- | --- |
| API 地址 | `https://api.openai.com/v1/chat/completions` | 填服务商提供的完整接口地址，或以 `/v1` 结尾的基址 |
| 模型名称 | `gpt-4o-mini` | 填服务商提供且你的账户有权调用的模型 ID |
| API Token | 个人 API 密钥 | 只粘贴密钥，程序会自动添加 `Bearer` 前缀 |
| 目标语言 | 简体中文 | 作为每次新截图的默认翻译语言 |
| 截图后自动翻译 | 默认勾选 | 想先校对再发送时，取消勾选并手动按 **Ctrl + Enter** |

点「测试连接」会发送固定短句，服务商可能收费。连接成功后，选择一种方式应用设置。

- **仅本次使用 Token** — 点「应用设置」。退出程序后需要重新输入密钥。
- **加密保存 Token** — 使用 HTTPS 地址，点「主密码」，输入两次至少 8 个字符的独立长口令，再点「加密保存并应用」。

### 接口地址与兼容性

- 只填域名（如 `https://api.openai.com`）时，程序会补上 `/v1/chat/completions`。以 `/v1` 结尾时会补上 `/chat/completions`。其他路径按原样请求。
- 本机免密服务可填 `http://127.0.0.1:11434/v1`，Token 留空。远程接口必须使用具有受信任证书的 HTTPS。程序不跟随重定向，地址中不能包含账号、密码、查询参数或片段。
- 接口需支持非流式 POST，并在 `choices[0].message.content` 返回文本。连接超时为 10 秒，整个请求最长 45 秒。失败时会保留原文，方便手动重试。

### 温度、思考强度与提示词

在「翻译设置 → 高级设置」中调整。首次连接建议温度留空、思考选「服务默认」、提示词留空。不同模型支持的参数不同，详见[模型参数对照与推荐配置](docs/llm-settings.md)。

自定义提示词可用 `{source}` 和 `{target}` 引用语言。程序会单独发送原文。例如，翻译技术文档时可以使用以下提示词。

> 将输入从 {source} 翻译成 {target}。保留代码、命令、文件路径和产品名称，只输出译文。

## 主密码与隐私

- **解锁** — 重启或锁定后，首次识别到可翻译的正文时会弹出主密码窗口。核对接口地址，输入密码后按 **Enter** 即可解锁并翻译。暂不发送时点「仅解锁」。按 **Esc** 可继续离线识别，之后按 **Ctrl + Enter** 再次解锁。
- **锁定** — 可在托盘选择「立即锁定」。Windows 锁屏或默认 30 分钟未翻译时也会锁定并清空 API 日志。空闲时间可设为 1–1440 分钟。锁定后浮窗原文仍会保留。
- **凭据** — Token 使用 Argon2id 和 XChaCha20-Poly1305 加密保存，解锁时会核对接口地址。**主密码无法找回**。忘记密码或更换接口时，请先备好密钥，再「重置凭据」并重新配置。重置只删除本地密文，旧备份仍可能用旧密码解锁。
- **发送内容** — OCR 在本机完成。翻译时向指定服务发送当前原文、翻译指令和模型参数，不上传截图或历史记录。服务商可能保存请求，已发送的请求即使取消也可能计费。
- **API 日志** — 可在浮窗或设置中查看请求和响应正文。默认在内存中保留最近 20 条，合计最多 8 MiB。关闭日志窗口后仍会记录，可暂停并清空。暂停日志不会关闭自动翻译。

## 迁移与升级

程序不会自动将截图、原文或译文写入磁盘。设置和凭据保存在 `screentrans.exe` 所在目录。

| 文件 | 内容 |
| --- | --- |
| `hotkey.txt` | 截图快捷键 |
| `translation.json` | 接口地址、模型、语言和高级设置。提示词以明文保存，请勿写入密钥 |
| `secrets.bin` | 用主密码加密的凭据，仅在选择加密保存后生成 |

**换电脑**时，退出程序后将整个目录复制到可信的 Windows x64 电脑。**升级**时，完整解压新版到新目录，退出旧版后只复制上表中已有的文件。保留新版 DLL、模型和校验清单。请勿分享带有个人配置和凭据的目录。

## 构建与验证

手动运行 [Windows 工作流](.github/workflows/windows.yml)，下载 ScreenTrans-Windows-x64 构建产物。取消 benchmark 仍会测试实际截图识别和本机模拟翻译，跳过独立的性能测试。工作流不使用供应商密钥，不自动发布 Release。

本地开发使用 Rust stable MSVC 和 C++ 构建工具。在仓库根目录执行以下命令。

```powershell
cargo test --release --locked
cargo build --release --locked --bin screentrans
```

按[基准复现说明](bench/README.md)在 Linux 导出两份 v6 ONNX 和两份 JSON，放入 Windows 仓库的 bench/work。使用 Python 3.12 x64 运行 `python packaging/windows.py` 生成 dist/ScreenTrans。也可将本地编译的 exe 放在已解压的便携包中测试。

- [第二版设计](docs/design-v2.md)
- [第一阶段 OCR 对照](docs/ocr-benchmark.md)
- [第二阶段截图和内存测试](docs/phase2.md)
- [第三阶段 Windows 完整打包与截图识别测试](https://github.com/benforgit/screentrans/actions/runs/52896580724)
- [第四阶段 Windows 端到端模拟翻译测试](https://github.com/benforgit/screentrans/actions/runs/52899082577)
