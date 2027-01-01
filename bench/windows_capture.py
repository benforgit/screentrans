"""GUI smoke test for a dedicated Windows CI desktop. Never export screenshots."""
import ctypes as ct
from ctypes import wintypes as wt
import os
import subprocess
import time
import zipfile
from pathlib import Path
from PIL import Image
from io import BytesIO

if os.getenv("GITHUB_ACTIONS") != "true" or os.name != "nt":
    raise SystemExit("Run only on the isolated Windows CI desktop")

user = ct.WinDLL("user32", use_last_error=True)
user.FindWindowW.argtypes = [wt.LPCWSTR, wt.LPCWSTR]
user.FindWindowW.restype = wt.HWND
user.GetWindowThreadProcessId.argtypes = [wt.HWND, ct.POINTER(wt.DWORD)]
user.IsWindowVisible.argtypes = [wt.HWND]
user.PostMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user.SendMessageW.argtypes = [wt.HWND, wt.UINT, wt.WPARAM, wt.LPARAM]
user.SendMessageW.restype = ct.c_ssize_t
user.UpdateWindow.argtypes = [wt.HWND]
user.keybd_event.argtypes = [wt.BYTE, wt.BYTE, wt.DWORD, ct.c_size_t]


def wait_for(name, visible):
    for _ in range(100):
        hwnd = user.FindWindowW("ScreenTrans." + name, None)
        pid = wt.DWORD()
        if hwnd:
            user.GetWindowThreadProcessId(hwnd, ct.byref(pid))
            if pid.value == app.pid and bool(user.IsWindowVisible(hwnd)) == visible:
                return hwnd
        time.sleep(.05)
    raise RuntimeError(f"{name} visibility did not reach {visible}, handle={hwnd}, exit={app.poll()}")


def ready_preview():
    # A top-level HWND is discoverable before its WM_CREATE has built the
    # child buttons. Wait for the launcher's message loop on both starts.
    user.WaitForInputIdle.argtypes = [wt.HANDLE, wt.DWORD]
    assert user.WaitForInputIdle(int(app._handle), 15000) == 0
    view = wait_for("Preview", False)
    for _ in range(100):
        if user.GetDlgItem(view, 112) and user.GetDlgItem(view, 107):
            return view
        time.sleep(.05)
    raise RuntimeError("Preview controls not initialized")


def post(hwnd, msg, w=0, l=0):
    if not user.PostMessageW(hwnd, msg, w, l):
        raise ct.WinError(ct.get_last_error())


user.GetDlgItem.argtypes = [wt.HWND, ct.c_int]
user.GetDlgItem.restype = wt.HWND
user.CreateWindowExW.argtypes = [wt.DWORD, wt.LPCWSTR, wt.LPCWSTR, wt.DWORD,
    ct.c_int, ct.c_int, ct.c_int, ct.c_int, wt.HWND, wt.HMENU, wt.HINSTANCE, wt.LPVOID]
user.CreateWindowExW.restype = wt.HWND
user.LoadImageW.argtypes = [wt.HINSTANCE, wt.LPCWSTR, wt.UINT, ct.c_int, ct.c_int, wt.UINT]
user.LoadImageW.restype = wt.HANDLE
user.DestroyWindow.argtypes = [wt.HWND]
user.SetProcessDPIAware()


def text(view, control):
    buf = ct.create_unicode_buffer(32768)
    user.SendMessageW(user.GetDlgItem(view, control), 0x000D, len(buf), ct.addressof(buf))
    return buf.value


def show_fixture(name="en-0-light.png"):
    # Only this known synthetic fixture is cropped for OCR assertions.
    with zipfile.ZipFile("bench/fixtures/short.zip") as z:
        image = Image.open(BytesIO(z.read(name))).convert("RGB")
    path = Path("bench/work/fixture.bmp").resolve()
    image.save(path)
    bitmap = user.LoadImageW(None, str(path), 0, 0, 0, 0x2010)
    assert bitmap
    window = user.CreateWindowExW(0x08000008, "STATIC", None, 0x9000000E,
        40, 30, image.width, image.height, None, None, None, None)
    assert window
    user.SendMessageW(window, 0x0172, 0, bitmap)
    user.UpdateWindow(window)
    ct.windll.dwmapi.DwmFlush()
    return window, image.size


def verify_editor(view):
    expected = "Choose a destination folder. Your files will be saved here."
    for _ in range(300):
        if text(view, 101) == expected:
            break
        time.sleep(.05)
    else:
        raise RuntimeError("Unexpected OCR result. Status: " + text(view, 103) +
                           " (length " + str(len(text(view, 101))) + ")")
    assert text(view, 102).splitlines() == expected.split(" Your ")[:1] + ["Your files will be saved here."]
    edit = user.GetDlgItem(view, 101)
    replacement = ct.create_unicode_buffer("已校对 · edited")
    user.SendMessageW(edit, 0x00B1, 0, -1)
    user.SendMessageW(edit, 0x00C2, 1, ct.addressof(replacement))
    assert text(view, 101) == replacement.value
    for control in (102, 101):
        user.SendMessageW(user.GetDlgItem(view, 104), 0xF5, 0, 0)
        assert user.IsWindowVisible(user.GetDlgItem(view, control))
    assert text(view, 101) == replacement.value
    print("PP-OCRv6 Small: captured two lines, cleaned, edited, toggled raw and restored edit")


import json
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

received = []
instructions = []
slow = threading.Event()
release = threading.Event()
expected = "Choose a destination folder. Your files will be saved here."


class MockChat(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def do_POST(self):
        payload = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        assert self.path == "/v1/chat/completions"
        assert not self.headers.get("Authorization")
        if payload["messages"][0]["content"] == "CI 翻译到简体中文":
            assert payload.pop("temperature") == 0.2
            assert payload.pop("reasoning_effort") == "low"
        else:
            assert "CI" not in payload["messages"][0]["content"]
        assert set(payload) == {"model", "messages", "stream"}
        assert payload["model"] == "mock-v4" and payload["stream"] is False
        system, message = payload["messages"]
        assert system["role"] == "system"
        assert "简体中文" in system["content"] or "翻译成英语" in system["content"]
        instructions.append(system["content"])
        assert message["role"] == "user"
        source = message["content"]
        received.append(source)
        if source == "delayed":
            slow.set()
            release.wait(8)
        if source == "limited":
            self.send_error(429)
            return
        reply = json.dumps({"choices":[{"message":{"content":"模拟翻译 " + source}}]})
        try:
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.end_headers()
            self.wfile.write(reply.encode())
        except (BrokenPipeError, ConnectionResetError, ConnectionAbortedError):
            pass


def await_field(view, control, part):
    for _ in range(160):
        if part in text(view, control):
            return
        time.sleep(.05)
    raise AssertionError(f"Missing result in {control}: " + text(view, 113))


def set_field(view, control, value):
    buf = ct.create_unicode_buffer(value)
    user.SendMessageW(user.GetDlgItem(view, control), 0x000C, 0, ct.addressof(buf))


def click(view, control):
    button = user.GetDlgItem(view, control)
    assert button, f"Missing button {control}"
    user.SendMessageW(button, 0xF5, 0, 0)


def verify_layout(hwnd, ids):
    """Check actual native control bounds, without collecting desktop images."""
    user.GetWindowRect.argtypes = [wt.HWND, ct.POINTER(wt.RECT)]
    outer = wt.RECT()
    assert user.GetWindowRect(hwnd, ct.byref(outer))
    seen = {}
    for control in ids:
        c = user.GetDlgItem(hwnd, control)
        assert c and user.IsWindowVisible(c), control
        r = wt.RECT()
        assert user.GetWindowRect(c, ct.byref(r))
        assert outer.left <= r.left < r.right <= outer.right, control
        assert outer.top <= r.top < r.bottom <= outer.bottom, control
        for other, a in seen.items():
            assert (r.left >= a.right or r.right <= a.left or r.top >= a.bottom or
                    r.bottom <= a.top), (control, other)
        seen[control] = r


def menu_command(view, command):
    # Verify popup creation, then use its native WM_COMMAND route. The CI
    # desktop may redirect injected keystrokes to a different foreground HWND.
    post(user.GetDlgItem(view, 118), 0xF5)
    for _ in range(150):
        popup = user.FindWindowW("#32768", None)
        pid = wt.DWORD()
        if popup and user.IsWindowVisible(popup):
            user.GetWindowThreadProcessId(popup, ct.byref(pid))
            if pid.value == app.pid:
                break
        time.sleep(.02)
    else:
        raise AssertionError("More menu did not open")
    user.SendMessageW(view, 0x001F, 0, 0)  # WM_CANCELMODE
    for _ in range(100):
        if not user.IsWindowVisible(popup):
            break
        time.sleep(.02)
    assert not user.IsWindowVisible(popup)
    user.SendMessageW(view, 0x0111, command, 0)


def configure(view):
    form = wait_for("Settings", True)
    assert user.IsWindowVisible(user.GetDlgItem(form, 248))
    verify_layout(form, [246, 248, 249, 250])
    click(form, 249)
    click(form, 240)
    verify_layout(form, [240, 241, 216, 225, 224, 242, 204, 205, 206, 208])
    assert not user.IsWindowVisible(user.GetDlgItem(form, 203))
    click(form, 241)
    verify_layout(form, [201, 202, 203, 206, 207, 208, 209, 244, 246])
    print("First-run guide and settings navigation passed")
    options = wait_for("Settings", True)
    set_field(options, 201, "https://example.org/v1")
    set_field(options, 202, "mock-v4")
    set_field(options, 203, "test-only-not-a-real-token")
    click(options, 206)
    wait_for("Settings", False)
    assert set(json.loads(config.read_text(encoding="utf8"))) == {"model","target","automatic","endpoint"}
    assert "test-only" not in config.read_text(encoding="utf8")
    click(view, 112)
    options = wait_for("Settings", True)
    click(options, 209)
    wait_for("Settings", False)
    click(view, 112)
    options = wait_for("Settings", True)
    set_field(options, 201, f"http://127.0.0.1:{server.server_port}/v1")
    click(options, 207)
    await_field(options, 210, "连接成功")
    click(options, 206)
    wait_for("Settings", False)
    assert received == ["Hello, ScreenTrans!"]
    print("Configuration, session-only token, disable and connection test passed")


def triple_click(view, control):
    edit = user.GetDlgItem(view, control)
    size = len(text(view, control).encode("utf-16-le")) // 2
    assert size > 10
    user.SendMessageW(edit, 0xB1, 0, 0)
    for msg in (0x201, 0x202, 0x203, 0x202, 0x201, 0x202):
        post(edit, msg, int(msg != 0x202), (10 << 16) | 14)
    for _ in range(100):
        time.sleep(.02)
        if user.SendMessageW(edit, 0xB0, 0, 0) == size << 16:
            return
    raise AssertionError(f"Triple-click failed for edit {control}")


def verify_options(view):
    menu_command(view, 114)
    log = wait_for("Log", True)
    verify_layout(log, range(301, 311))
    await_field(log, 301, "HTTP 429")
    history = text(log, 301)
    assert expected in history and "模拟翻译" in history and "已取消" in history
    assert "test-only" not in history and "Authorization" not in history
    click(log, 307)
    assert "HTTP 429" not in text(log, 301) and expected in text(log, 301)
    click(log, 308)
    assert "HTTP 429" in text(log, 301) and "  POST " not in text(log, 301)
    click(log, 306)
    listing = user.GetDlgItem(log, 305)
    assert user.SendMessageW(listing, 0x18B, 0, 0) > 2
    user.SendMessageW(listing, 0x186, 1, 0)
    user.SendMessageW(log, 0x111, (1 << 16) | 305, listing)
    assert text(log, 301).count("  POST ") == 1
    click(log, 309)
    assert text(log, 301).count("  POST ") == 1
    click(log, 309)
    click(log, 302)
    assert expected not in text(log, 301)
    click(log, 304)
    wait_for("Log", False)
    click(view, 112)
    options = wait_for("Settings", True)
    click(options, 216)
    verify_layout(options, [216,217,218,219,220,221,222,223,253,254,255,207,206])
    set_field(options, 217, "3")
    click(options, 207)
    await_field(options, 210, "温度")
    set_field(options, 217, "0.2")
    user.SendMessageW(user.GetDlgItem(options, 218), 0x14E, 3, 0)
    set_field(options, 219, "CI 翻译到{target}")
    click(options, 224)
    log = wait_for("Log", True)
    click(options, 207)
    await_field(options, 210, "连接成功")
    await_field(log, 301, "HTTP 200")
    assert "CI 翻译到简体中文" in text(log, 301) and "reasoning_effort" in text(log, 301)
    click(log, 303)
    click(options, 206)
    wait_for("Settings", False)
    assert json.loads(config.read_text(encoding="utf8"))["advanced"]["temperature"] == 0.2
    click(view, 110)
    await_field(view, 109, "模拟翻译 已校对 · edited")
    assert text(log, 301) == "已暂停记录"
    click(log, 304)
    wait_for("Log", False)
    print("Triple-click, advanced settings, prompt, diagnostics, clear and pause passed")


def verify_no_body(window):
    fixture, (width, height) = show_fixture("short-5-light.png")
    post(window, 0x8001, 1, 0x202)
    wait_for("Select", True)
    user.DestroyWindow(fixture)
    user.SendMessageW(window, 0x201, 1, ((29 + height) << 16) | (39 + width))
    post(window, 0x202, 0, (30 << 16) | 40)
    view = wait_for("Preview", True)
    await_field(view, 101, "https://example.org/docs")
    await_field(view, 113, "跳过自动翻译")
    assert received == ["Hello, ScreenTrans!"]
    post(view, 0x10)
    wait_for("Preview", False)
    print("URL-only capture preserved OCR without a request")


def verify_languages(view):
    def choose(control, index):
        combo = user.GetDlgItem(view, control)
        assert user.SendMessageW(combo, 0x14E, index, 0) == index
        user.SendMessageW(view, 0x111, (1 << 16) | control, combo)
    count = len(received)
    choose(115, 2)  # Japanese
    choose(116, 3)  # English
    time.sleep(.3)
    assert len(received) == count and not text(view, 109)
    assert text(view, 101) == "已校对 · edited"
    click(view, 110)
    await_field(view, 109, "模拟翻译 已校对 · edited")
    assert len(received) == count + 1
    assert "指定源语言为日语" in instructions[-1] and "翻译成英语" in instructions[-1]
    assert json.loads(config.read_bytes())["target"] == "简体中文"
    choose(115, 0)
    choose(116, 0)
    print("Manual language choices preserved edits, avoided extra requests and changed only the prompt")


def verify_translation(view):
    await_field(view, 109, "模拟翻译 " + expected)
    assert received == ["Hello, ScreenTrans!", expected]
    assert "可能是英语" in instructions[-1]
    verify_layout(view, [101,103,104,105,107,109,110,111,112,113,115,116,117,118,121,122])
    triple_click(view, 101)
    triple_click(view, 109)
    verify_editor(view)
    assert not text(view, 109) and len(received) == 2
    click(view, 110)
    await_field(view, 109, "模拟翻译 已校对 · edited")
    assert received[-1] == "已校对 · edited"
    set_field(view, 101, "limited")
    click(view, 110)
    await_field(view, 113, "额度不足")
    verify_layout(view,[123,124,125])
    assert text(view, 101) == "limited" and received.count("limited") == 1
    set_field(view, 101, "delayed")
    click(view, 110)
    assert slow.wait(5)
    click(view, 110)  # Identical in-flight request must not be sent twice.
    # WM_SETTEXT does not raise EN_CHANGE in multiline controls.
    set_field(view, 101, "已校对 · edited")
    click(view, 110)
    await_field(view, 109, "模拟翻译 已校对 · edited")
    release.set()
    time.sleep(.25)
    assert text(view, 109) == "模拟翻译 已校对 · edited"
    assert len(received)==6
    print("Auto-translate, edited retranslation, 429, stale reply and request counts passed")


def verify_vault(view, window):
    password = "长口令 · fixture only"
    token = "sk-vault-test-only-abcdef"
    next_password = "new fixture password"
    count = len(received)
    click(view, 112)
    form = wait_for("Settings", True)
    set_field(form, 201, "https://127.0.0.1:1/v1")
    set_field(form, 203, token)
    click(form, 225)
    set_field(form, 229, "1")
    click(form, 241)
    storage = user.GetDlgItem(form, 244)
    user.SendMessageW(storage, 0x14E, 1, 0)
    user.SendMessageW(form, 0x111, (1 << 16) | 244, storage)
    click(form, 206)
    assert user.IsWindowVisible(user.GetDlgItem(form, 227))
    set_field(form, 227, password)
    set_field(form, 228, "different")
    click(form, 231)
    await_field(form, 210, "不一致")
    assert not vault.exists()
    set_field(form, 227, password)
    set_field(form, 228, password)
    click(form, 231)
    wait_for("Settings", False)
    original = vault.read_bytes()
    assert original.startswith(b"STVAULT\x01")
    assert json.loads(config.read_bytes())["idle_minutes"] == 1
    assert not (Path("bench/work") / "secrets.bin").exists()
    assert not list(config.parent.glob("*.tmp"))
    assert b"127.0.0.1:1" not in original
    user.SendMessageW(window, 0x02B1, 7, 0)  # WM_WTSSESSION_CHANGE / WTS_SESSION_LOCK
    await_field(view, 113, "已锁定")
    click(view, 110)
    form = wait_for("Settings", True)
    click(form, 208)
    wait_for("Settings", False)
    assert text(view, 101) == "已校对 · edited"
    click(view, 110)
    form = wait_for("Settings", True)
    verify_layout(form, [208,210,226,230,233,234,239])
    set_field(form, 226, "wrong password")
    click(form, 230)
    await_field(form, 210, "无法解锁")
    assert vault.read_bytes() == original
    set_field(form, 226, password)
    click(form, 230)
    wait_for("Settings", False)
    assert "已锁定" not in text(view, 113)
    assert len(received) == count
    click(view, 112)
    form = wait_for("Settings", True)
    click(form, 225)
    verify_layout(form, [225,226,229,230,232,233,234,237,238,251,252])
    click(form, 251)
    verify_layout(form, [226,227,228,231,233,234,235,236,238,256])
    def rotate():
        set_field(form, 226, password)
        set_field(form, 227, next_password)
        set_field(form, 228, next_password)
        click(form, 231)
    import stat
    vault.chmod(stat.S_IREAD)
    try:
        rotate()
        await_field(form, 210, "未保存")
        assert vault.read_bytes() == original and not list(config.parent.glob("*.tmp"))
    finally:
        vault.chmod(stat.S_IWRITE)
    rotate()
    wait_for("Settings", False)
    assert vault.read_bytes() != original
    for file in (config, vault):
        for secret in (password, next_password, token):
            for encoding in ("utf8", "utf-16-le"):
                assert secret.encode(encoding) not in file.read_bytes()
    print("Encrypted save, lock notification, cancellation, wrong password, read-only rollback and password change passed")
    for _ in range(340):
        if "已锁定" in text(view, 113):
            break
        time.sleep(.2)
    assert "已锁定" in text(view, 113)
    print("One-minute idle lock passed")


def verify_move():
    import tempfile
    import shutil
    global app
    with tempfile.TemporaryDirectory() as temp:
        moved = Path(temp) / "portable 迁移"
        shutil.copytree(config.parent, moved)
        prefs = moved / "translation.json"
        original = prefs.read_bytes()
        prefs.write_bytes(original.replace(b"127.0.0.1:1", b"127.0.0.1:2"))
        app = subprocess.Popen([str(moved / "screentrans.exe")], cwd="bench/work")
        try:
            view = ready_preview()
            # No interaction with settings: the first successful OCR should
            # itself present a focused password prompt after a restart.
            window = wait_for("Select", False)
            assert not user.FindWindowW("ScreenTrans.Settings", None)
            fixture, (width, height) = show_fixture()
            post(window, 0x8001, 1, 0x202)
            wait_for("Select", True)
            user.DestroyWindow(fixture)
            user.SendMessageW(window, 0x201, 1, ((29 + height) << 16) | (39 + width))
            post(window, 0x202, 0, (30 << 16) | 40)
            wait_for("Preview", True)
            await_field(view, 101, expected)
            form = wait_for("Settings", True)
            assert user.IsWindowVisible(user.GetDlgItem(form, 226))
            assert user.IsWindowVisible(user.GetDlgItem(form, 239))
            assert not user.IsWindowVisible(user.GetDlgItem(form, 227))
            assert "127.0.0.1:2" in text(form, 233)
            set_field(form, 226, "new fixture password")
            post(user.GetDlgItem(form, 226), 0x100, 13)
            await_field(form, 210, "地址与加密凭据不符")
            post(form, 0x100, 27)
            wait_for("Settings", False)
            assert text(view, 101) == expected
            prefs.write_bytes(original)
            menu_command(view, 108)
            await_field(view, 101, expected)
            assert not user.IsWindowVisible(form)
            click(view, 110)
            form = wait_for("Settings", True)
            assert "127.0.0.1:1" in text(form, 233)
            set_field(form, 226, "new fixture password")
            edit = user.GetDlgItem(form, 226)
            post(edit, 0x100, 13)
            post(edit, 0x100, 13, 1 << 30)  # held Enter
            wait_for("Settings", False)
            # Use an unavailable loopback HTTPS endpoint. Inspect the actual
            # outgoing payload without sending credentials to a third party.
            menu_command(view, 114)
            log = wait_for("Log", True)
            await_field(log, 301, expected)
            history = text(log, 301)
            assert history.count("  POST ") == 1
            assert "https://127.0.0.1:1/v1/chat/completions" in history
            assert "sk-vault-test-only" not in history
            click(log, 304)
            wait_for("Log", False)
            print("First-use prompt, Escape, no repeated prompt and Enter to unlock and translate once passed")
            click(view, 112)
            form = wait_for("Settings", True)
            assert "沿用" in text(form, 211)
            print("Restart locked, address mismatch rejected and portable folder migration passed")
        finally:
            app.terminate()
            app.wait(timeout=5)



def compare_ui():
    """Time from mouse release until a complete, editable OCR result."""
    import hashlib
    import psutil
    import shutil
    import statistics
    import tempfile

    global app
    ref = Path("bench/work/reference.exe")
    assert hashlib.sha256(ref.read_bytes()).hexdigest() == "b08907bd8be2e3f257235ec3a2a137bfb63cfce2a6ad9c03ea395432bd2b31c6"
    samples = {"v0.1.0": [], "candidate": []}
    rss = {name: [] for name in samples}
    with tempfile.TemporaryDirectory() as temp:
        folder = Path(temp) / "portable"
        shutil.copytree("dist/ScreenTrans", folder)
        (folder / "hotkey.txt").write_text("Q")
        for name in ["v0.1.0", "candidate", "candidate", "v0.1.0"]:
            exe = folder / "screentrans.exe"
            shutil.copyfile(ref if name == "v0.1.0" else Path("dist/ScreenTrans/screentrans.exe"), exe)
            app = subprocess.Popen([str(exe)], cwd="bench/work")
            try:
                view = ready_preview()
                window = wait_for("Select", False)
                for iteration in range(12):
                    fixture, (width, height) = show_fixture()
                    post(window, 0x8001, 1, 0x202)
                    wait_for("Select", True)
                    user.DestroyWindow(fixture)
                    user.SendMessageW(window, 0x201, 1, ((29 + height) << 16) | (39 + width))
                    start = time.perf_counter()
                    user.SendMessageW(window, 0x202, 0, (30 << 16) | 40)
                    while text(view, 101) != expected:
                        if time.perf_counter() - start > 15:
                            raise RuntimeError("Unexpected OCR output: " + text(view, 103))
                        time.sleep(.001)
                    elapsed = (time.perf_counter() - start) * 1000
                    if iteration >= 2:
                        samples[name].append(elapsed)
                        rss[name].append(psutil.Process(app.pid).memory_info().rss / 2**20)
                    user.SendMessageW(view, 0x10, 0, 0)
                    wait_for("Preview", False)
            finally:
                app.terminate()
                app.wait(timeout=5)
    for name, times in samples.items():
        print(name, "samples", len(times), "median ms", round(statistics.median(times), 2),
              "p95 ms", round(sorted(times)[18], 2), "median working set MiB",
              round(statistics.median(rss[name]), 2))


if "--compare" in os.sys.argv:
    compare_ui()
    raise SystemExit(0)


server = ThreadingHTTPServer(("127.0.0.1", 0), MockChat)
threading.Thread(target=server.serve_forever, daemon=True).start()
config = Path("dist/ScreenTrans/translation.json")
vault = config.with_name("secrets.bin")
assert not config.exists() and not vault.exists()

app = subprocess.Popen([str(Path("dist/ScreenTrans/screentrans.exe").resolve())],
                       cwd="bench/work")
try:
    window = wait_for("Select", False)
    configure(ready_preview())
    if not user.FindWindowW("Shell_TrayWnd", None):
        raise RuntimeError("The CI session has no Explorer notification area")
    time.sleep(.5)
    keys = [0x11, 0x12, ord("Q")]
    for key in keys:
        user.keybd_event(key, 0, 0, 0)
    for key in reversed(keys):
        user.keybd_event(key, 0, 2, 0)
    wait_for("Select", True)
    print("Global hotkey opened overlay")
    post(window, 0x100, 27)
    wait_for("Select", False)
    print("Escape cancelled")
    verify_no_body(window)
    # Simulate the shell callback without moving the physical pointer.
    fixture, (width, height) = show_fixture()
    post(window, 0x8001, 1, 0x202)
    wait_for("Select", True)
    # Synchronous messages plus UpdateWindow prevent coalescing the entire
    # drag into one frame. Cross the anchor, shrink, and reverse repeatedly.
    user.DestroyWindow(fixture)
    user.SendMessageW(window, 0x201, 1, ((29 + height) << 16) | (39 + width))
    for i in range(240):
        x, y = 5 + (i * 7) % 510, 5 + (i * 3) % 270
        user.SendMessageW(window, 0x200, 1, (y << 16) | x)
        if not user.UpdateWindow(window) or not user.IsWindowVisible(window):
            raise RuntimeError(f"Overlay lost during drag at step {i}")
    print("Continuous drag completed: 240 forced update steps")
    post(window, 0x202, 0, (30 << 16) | 40)
    view = wait_for("Preview", True)
    wait_for("Select", False)
    print("Tray callback and reverse drag opened preview")
    verify_translation(view)
    post(window, 0x8001, 1, 0x202)
    wait_for("Select", True)
    post(window, 0x100, 27)
    wait_for("Preview", True)
    assert text(view, 101) == "已校对 · edited"
    print("Cancelling capture kept the previous edit")
    verify_languages(view)
    verify_options(view)
    verify_vault(view, window)
    post(view, 0x10)
    wait_for("Preview", False)
    app.terminate()
    app.wait(timeout=5)
    verify_move()
finally:
    app.terminate()
    app.wait(timeout=5)
    server.shutdown()
    config.unlink(missing_ok=True)
    vault.unlink(missing_ok=True)
    config.with_name("hotkey.txt").unlink(missing_ok=True)
