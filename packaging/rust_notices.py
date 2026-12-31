"""Collect Rust notices without normalizing copyright text or line endings."""
from pathlib import Path


def collect_notices(packages):
    # whatlang's published crate omits its upstream license.
    manual = Path(__file__).with_name("whatlang-LICENSE")
    notices = {manual.name: manual.read_bytes()}
    for package in packages:
        if not package["source"]:
            continue
        folder = Path(package["manifest_path"]).parent
        for item in folder.iterdir():
            if item.is_file() and item.name.upper().startswith(("LICENSE", "COPYING", "NOTICE")):
                name = f"{package['name']}-{package['version']}-{item.name}"
                body = item.read_bytes()
                if notices.setdefault(name, body) != body:
                    raise ValueError(f"Conflicting notices for {name}")
    return notices


def combine_notices(notices):
    groups = {}
    for name, body in sorted(notices.items()):
        groups.setdefault(body, []).append(name)

    result = bytearray(b"\xef\xbb\xbfScreenTrans | Rust third-party licenses and notices\r\n"
                       b"Original file names are listed above each verbatim text.\r\n")
    for index, (body, names) in enumerate(groups.items(), 1):
        header = ["", "=" * 70, f"[{index:03}] {len(body)} bytes", *names, "", ""]
        result.extend("\r\n".join(header).encode("utf-8"))
        result.extend(body)
    return bytes(result)
