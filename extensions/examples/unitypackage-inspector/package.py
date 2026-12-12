"""Package the local cargo example for this platform, optionally emitting disposable test inputs."""
import argparse
import io
import json
from pathlib import Path
import platform
import tarfile
import zipfile

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
ENTRY = {
    "name": "inspect",
    "title": "Inspect Unity package",
    "description": "Read up to 25 paths, GUIDs and asset sizes at a time from an absolute local path.",
    "inputSchema": {
        "type": "object",
        "properties": {
            "path": {"type": "string", "minLength": 1},
            "offset": {"type": "integer", "minimum": 0, "maximum": 200000},
        },
        "required": ["path"],
        "additionalProperties": False,
    },
    "outputSchema": {
        "type": "object",
        "properties": {
            "assets": {"type": "array", "maxItems": 25, "items": {
                "type": "object",
                "properties": {"path": {"type": "string"}, "guid": {"type": "string"}, "bytes": {"type": "integer"}},
                "required": ["path", "guid", "bytes"],
                "additionalProperties": False,
            }},
            "total": {"type": "integer"},
            "offset": {"type": "integer"},
            "hasMore": {"type": "boolean"},
        },
        "required": ["assets", "total", "offset", "hasMore"],
        "additionalProperties": False,
    },
}


def build(binary, output, samples=False):
    target = {
        ("Windows", "amd64"): "windows-x86_64",
        ("Windows", "x86_64"): "windows-x86_64",
        ("Linux", "x86_64"): "linux-x86_64",
        ("Darwin", "arm64"): "macos-aarch64",
    }[platform.system(), platform.machine().lower()]
    executable = "bin/" + target + "/inspector" + binary.suffix
    manifest = {
        "schema": 1, "api": 1, "version": "1.0.0",
        "id": "dev.alcomd.unitypackage-inspector", "displayName": "Unity Package Inspector",
        "description": "Browse asset paths, GUIDs and sizes without importing the package.",
        "localizations": {
            "zh-CN": {"displayName": "Unity 资源包查看器", "description": "只读查看资源路径、标识符和大小。"},
            "ja-JP": {"displayName": "Unity パッケージビューアー"},
        },
        "author": {"name": "ALCOMD", "email": "example@example.test"},
        "license": "AGPL-3.0-only",
        "backend": {"mode": "on_demand", "targets": {target: executable}},
        "ui": {"pages": "ui/pages.json"}, "cli": {"commands": "cli/commands.json"}, "mcp": {"tools": "mcp/tools.json"},
    }
    files = {
        "package.json": manifest,
        "ui/pages.json": {"version": 1, "pages": [
            {"id": "inspect", "title": "Inspect", "components": ["form", "file", "button", "detail", "table", "error"]},
            {"id": "about", "title": "About", "components": ["text"]},
        ]},
        "cli/commands.json": {"version": 1, "commands": [ENTRY]},
        "mcp/tools.json": {"version": 1, "tools": [ENTRY]},
    }
    output.parent.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(output, "w") as archive:
        for name, data in files.items():
            archive.writestr(zipfile.ZipInfo(name), json.dumps(data, ensure_ascii=False).encode())
        archive.writestr(zipfile.ZipInfo(executable), binary.read_bytes())
    if samples:
        with tarfile.open(output.parent / "assets.unitypackage", "w:gz") as package:
            for i in range(28):
                guid = f"{i + 1:032x}"
                for part, data in [("pathname", f"Assets/示例/File-{i:02}.txt".encode()), ("asset", b"x" * (i+1)), ("asset.meta", f"guid: {guid}\n".encode())]:
                    entry = tarfile.TarInfo(guid + "/" + part)
                    entry.size = len(data)
                    package.addfile(entry, io.BytesIO(data))
        (output.parent / "broken.unitypackage").write_bytes(b"invalid gzip")
    print(output)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    parser.add_argument("--binary", type=Path, default=ROOT / "target/debug/examples" / ("unitypackage-inspector.exe" if platform.system()=="Windows" else "unitypackage-inspector"))
    parser.add_argument("--output", type=Path, default=ROOT / "target/unitypackage-inspector.alcomdextension")
    parser.add_argument("--samples", action="store_true")
    args = parser.parse_args()
    build(args.binary, args.output, args.samples)
