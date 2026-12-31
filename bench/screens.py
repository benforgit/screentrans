"""Render fixed local browser fixtures. Run from the repository root."""
import json
import os
from pathlib import Path
from playwright.sync_api import sync_playwright

data = {
"zh-CN": """修改设置后请重新启动应用|未保存的内容将会丢失。
今天下午三点举行项目会议|请提前准备演示材料。
下载已经完成，点击查看文件。|默认路径可在设置中修改。
这项功能需要网络连接。|请稍后重试或联系管理员。
选择要翻译的屏幕区域|按下快捷键即可开始截图。
系统检测到新的安全更新|安装过程大约需要五分钟。
读取本地配置时出现错误。|请检查文件是否存在。
注册成功，欢迎使用！|首次登录需要验证邮箱。
数据分析的结果显示|平均响应时间缩短了一半。
夜间模式可以降低屏幕亮度|字体大小也可以单独调整。""",
"zh-TW": """請選擇要儲存的資料夾|您可以稍後變更此設定。
連線已中斷，正在重新連線。|請檢查網路狀態。
應用程式更新完成|重新啟動即可套用變更。
這份文件包含重要資訊|請勿轉寄給其他使用者。
搜尋結果依相關程度排序|按一下標題即可閱讀全文。
視窗大小會自動調整|也可以使用滑鼠拖曳邊框。
輸入密碼以解鎖帳戶|連續輸入錯誤將暫停登入。
請確認收件地址與電話號碼|訂單成立後將無法修改。
會議紀錄已同步至雲端|所有成員皆可檢視。
目前沒有可用的裝置|請確認藍牙功能已開啟。""",
"en": """Choose a destination folder.|Your files will be saved here.
The connection timed out.|Try again in a few minutes.
Press Enter to confirm your choice.|Press Escape to cancel.
A new version is available.|Restart to apply the update.
Memory usage depends on image size.|Larger images take longer to process.
The quick brown fox jumps|over the lazy dog.
Your subscription expires tomorrow.|Review your payment details.
Keep this window open while|the application downloads updates.
We could not verify your email.|Check the address and try again.
Select the text you want to translate.|You can edit it before sending.""",
"ja": """設定を変更しました。|アプリを再起動してください。
ファイルが見つかりません。|保存先を確認してください。
次の駅で乗り換えてください。|出口は右側にあります。
更新プログラムを確認中です。|しばらくお待ちください。
この操作は取り消せません。|本当に削除しますか？
画面の明るさを調整するには|スライダーを動かします。
明日の会議は午前十時からです。|資料を忘れずにお持ちください。
選択した範囲を翻訳します。|文字を編集することもできます。
パスワードを入力してください。|大文字と小文字を区別します。
新しいメッセージが届きました。|通知を確認しましょう。""",
"mixed": """Rust 的所有权系统|The compiler checks these rules.
按 Ctrl + Enter 重新翻译|修改 API Token 后请保存。
Windows 11 系统设置|Display resolution: 1920 x 1080
バージョン 2.4 の変更点|Bug fixes and improvements
使用 Python 读取 JSON 文件|Run the script again.
HTTP 429 请求过于频繁|Please wait 30 seconds.
選擇 USB 裝置|Device not found
下载速度 12.5 MB/s|Remaining time: 2 minutes
选择 CPU 或 GPU 模式|Default: Auto
メールの送信に失敗しました。|Error code: 503""",
"short": """東京
OK
Settings
保存
v2.0.1
https://example.org/docs
1234567890
キャンセル
Ctrl+Shift+S
<blank>"""
}
out = Path("bench/work")
out.mkdir(exist_ok=True)
cases = []
with sync_playwright() as pw:
    browser = pw.chromium.launch(executable_path=os.getenv("CHROMIUM", "/usr/bin/chromium"))
    for dark in (False, True):
        for group, lines in data.items():
            for i, line in enumerate(lines.splitlines()):
                size = [16, 12, 14, 18, 13][i % 5]
                scale = 1.5 if (i + int(dark)) % 2 else 1
                text = "" if line == "<blank>" else line.replace("|", "\n")
                page = browser.new_page(device_scale_factor=scale)
                bg, fg = ("#20242b", "#d9dee6") if dark else ("#ffffff", "#212529")
                page.set_content(f'<body style="margin:0;background:{bg};color:{fg}"><div lang="{group}" style="display:inline-block;white-space:pre;padding:14px;min-width:90px;min-height:24px;font:{size}px/1.65 Arial,sans-serif"></div>')
                page.locator("div").evaluate("(el,t)=>el.textContent=t", text)
                name = f"{group}-{i}-{'dark' if dark else 'light'}.png"
                page.locator("div").screenshot(path=out / name)
                page.close()
                cases.append(dict(file=name, group=group, text=text, size=size, scale=scale))
    print(browser.version, len(cases))
    browser.close()
(out / "cases.json").write_text(json.dumps(cases, ensure_ascii=False), encoding="utf8")
