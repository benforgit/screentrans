# ScreenTrans

Windows x64 便携截图翻译工具，使用 Rust、Win32 和本地 PP-OCRv6 Small。第六阶段支持离线源语言判断、主密码加密保存 Token、OpenAI 兼容的 Chat Completions、自动翻译和校对后重译。未配置服务时仍可离线识别。

## 首次设置

1. 退出旧版，完整解压 ZIP 到可写目录，在 Windows 10 22H2 或 Windows 11 x64 上双击 `screentrans.exe`。保留同目录的 DLL 和 models，不需要 Python。升级时可从旧版复制 hotkey.txt、translation.json 和 secrets.bin。请保留新版 models 目录。
2. 右键托盘图标选择**翻译设置**，也可以在截图浮窗中打开。填写地址、模型名称、Token 和目标语言。目标语言默认为简体中文。
3. 可用**测试连接**发送固定短句，可能产生费用。点击**应用设置**后，新的截图会自动翻译。取消自动翻译可先校对，再按 Ctrl+Enter 发送。已显示的原文不会因应用设置而自动提交。

| 地址示例 | 实际请求路径 |
|---|---|
| https://api.openai.com | /v1/chat/completions |
| https://example.org/api/v1 | /api/v1/chat/completions |
| https://example.org/custom/chat/completions | /custom/chat/completions |
| http://127.0.0.1:11434/v1 | /v1/chat/completions，限本机免 Token 服务 |

请求使用非流式 POST 和 Bearer 鉴权。Token 输入框只填密钥。仅支持返回 choices[0].message.content 文本的接口。远程服务需要受信任的 HTTPS 证书。禁止重定向及 URL 中的用户名、密码、查询串和片段。

## 使用

- 按 **Ctrl+Alt+Q** 或单击托盘图标，拖动框选。Esc 或右键取消并恢复原有编辑。可在托盘菜单切换 Ctrl+Alt+S 或 Ctrl+Alt+W。
- [源语言与目标语言](docs/phase6.md)可在浮窗顶部调整。选择仅对当前截图有效，切换后按 Ctrl+Enter 翻译。无正文或识别分数偏低时暂停自动发送。
- 三击原文、原始 OCR 或译文即可全选。**翻译设置 → 高级设置**可选温度、思考模式和系统提示词。[参数对照及推荐配置](docs/llm-settings.md)。
- **API 日志**显示请求和响应正文。默认在内存中保留最近 20 条，合计最多 8 MiB。关闭窗口后继续记录，可暂停并清空。
- 上栏是可编辑的整理原文，下栏是译文。点击**查看原始 OCR**对照逐行原稿，点击**返回编辑**保留已有修改。原稿只读。修改原文会清除旧译文，按 **Ctrl+Enter** 或点击**重新翻译**提交最新文本。键入过程中不会自动请求。
- 可以分别复制原文、译文和截图。浮窗可移动、调整大小和置顶。**重新识别**会对原图再次执行 OCR，启用自动翻译时可能再次计费。Esc 关闭浮窗。成功框选新区域会替换上一次内容。
- 连接超时为 10 秒，整个请求最长 45 秒。失败时保留原文，请手动重试。取消、编辑或开始新识别会丢弃旧响应，已经发送的请求仍可能被服务商计费。

## 数据与隐私

程序不将截图、原文或译文自动写入磁盘。翻译仅向配置的接口发送当前原文、翻译指令和模型参数，不发送图片或历史。服务商可能保存请求数据。剪贴板历史和同步可能保留手动复制的内容。

## 主密码与便携迁移

1. 先填 HTTPS 地址、模型和 Token。只点击**应用设置**会在本次运行中使用 Token。要长期保存，点**主密码**，输入两次新主密码，再点**加密保存并应用**。至少 8 个字符，建议使用独立长口令。
2. 重启或再次锁定后，首次截图识别出文字时会自动弹出主密码对话框。核对地址，填写密码，按回车**解锁并翻译**当前原文。暂不发送时点**仅解锁**。按 Esc 取消可继续离线识别，不再反复弹窗。需要时点浮窗**解锁并翻译**或按 Ctrl+Enter 重新打开。后续截图按自动翻译偏好执行。
3. 托盘**立即锁定**、设置中的**停用并锁定**、Windows 锁屏或默认 30 分钟未翻译时，释放当前凭据、清空 API 日志并尽力取消请求。已发送的内容无法撤回。空闲时间可设为 1–1440 分钟。锁定仍保留浮窗原文。
4. 改密时输入当前密码和两次新密码。更新 Token 时也要在接口页填入新 Token 并加密保存。**忘记主密码无法找回**，可点**重置凭据**并确认删除本地文件，然后重新配置。重置不会撤销服务商的 Token。
5. 退出后复制整个程序目录到另一台可信 Windows x64 电脑。普通设置仍使用 translation.json 和 hotkey.txt，凭据保存在同目录的 secrets.bin，无需原 Windows 账户。旧版升级可复制普通设置文件。请勿把密钥填入普通配置或提示词。

凭据采用 Argon2id v1.3（64 MiB、3 次、4 路）和 XChaCha20-Poly1305。每次保存使用新的随机盐和 nonce，认证格式头。解锁会核对完整规范化 URL，地址不符时拒绝使用已保存 Token。换接口请先备好新密钥并重置原凭据。保存时仅将密文写入同目录临时文件，刷新并读回核对后替换。旧备份可能仍可用旧密码解锁，怀疑泄露时请在服务商处轮换 Token。

保护范围是静态文件。无法防御受控主机、恶意 DLL、系统转储或弱密码。API 日志沿用第四阶段的内存诊断功能，可能含敏感原文和返回内容，必要时请暂停并清空。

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
