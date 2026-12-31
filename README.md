# ScreenTrans

Windows x64 便携截图翻译工具，解压即用。内置 PP-OCRv6 Small，可离线识别并整理文字。接入大语言模型 API 后，浮窗上下显示原文和译文。

**[下载 Windows x64 便携版 v0.1.0](https://github.com/benforgit/screentrans/releases/download/v0.1.0/ScreenTrans-v0.1.0-Windows-x64.zip)** · [查看最新版](https://github.com/benforgit/screentrans/releases/latest)

## 快速上手

1. 完整解压 ZIP 到可写目录，双击 `screentrans.exe`，程序会在系统托盘运行。
2. 按 **Ctrl + Alt + Q** 拖动框选，松开鼠标即可识别。按 **Esc** 取消框选或关闭浮窗。
3. 配置 API 后，截图默认自动翻译。修改浮窗上栏的原文后，按 **Ctrl + Enter** 重新翻译。

## 配置翻译 API

右键托盘图标，打开「翻译设置」，填写兼容 OpenAI Chat Completions 的服务信息。

| 设置项 | 填写内容 |
| --- | --- |
| API 地址 | 服务商提供的 HTTPS 接口，如 `https://api.openai.com/v1/chat/completions` |
| 模型名称 | 你的账户可用的模型 ID |
| API Token | 只填密钥，不含 `Bearer` 前缀 |
| 目标语言 | 默认为简体中文 |

点击「应用设置」仅在本次运行中使用 Token。要长期保存，点击「主密码」，设置至少 8 个字符的密码，再点「加密保存并应用」。

翻译时会将原文发送给所选服务商，不上传截图。若想先校对再发送，请关闭自动翻译。
