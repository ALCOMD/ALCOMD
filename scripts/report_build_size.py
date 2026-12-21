"""Compare the four shipped programs and one native package. No size gates."""
import argparse
import json
import os
import platform
import re
import sys
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ROLES = ("daemon", "cli", "gui", "updater")
FIXTURES = {"win32": "MSIX", "linux": "DEB", "darwin": "DMG"}
TOTAL = "Four programs"
MIB = 1024 * 1024


def file_size(path):
    if path.is_symlink() or not path.is_file() or (size := path.stat().st_size) == 0:
        raise ValueError(f"Missing or invalid file {path.name}")
    return size


def measure(directory, package=None):
    with (ROOT / "alcomd.product.toml").open("rb") as file:
        names = tomllib.load(file)["binaries"]
    suffix = ".exe" if sys.platform == "win32" else ""
    files = [names[role] + suffix for role in ROLES]
    if len(set(files)) != len(ROLES):
        raise ValueError("Product binary names must be distinct")
    report = {
        "platform": f"{sys.platform}-{platform.machine().lower()}",
        "commit": os.getenv("GITHUB_SHA", "local"),
        "programs": {name: file_size(directory / name) for name in files},
    }
    if package is not None:
        report["package"] = {f"{package.suffix.upper()} package": file_size(package)}
    elif re.fullmatch(r"[1-9][0-9]{0,18}", raw := os.getenv("FIXTURE_BYTES", "")):
        report["package"] = {f"{FIXTURES[sys.platform]} fixture": int(raw)}
    return report


def reference(path, current):
    if not path:
        return None
    try:
        if path.stat().st_size > 8192:
            return None
        previous = json.loads(path.read_text(encoding="utf-8"))
        if not isinstance(previous, dict) or previous.get("platform") != current["platform"]:
            return None
        if not re.fullmatch(r"local|[0-9a-f]{40}", previous.get("commit", "")):
            return None
        sizes = previous.get("programs")
        if not isinstance(sizes, dict) or sizes.keys() != current["programs"].keys():
            return None
        if not all(valid_size(value) for value in sizes.values()):
            return None
        package = previous.get("package")
        if (not isinstance(package, dict) or package.keys() != current.get("package", {}).keys()
                or not all(valid_size(v) for v in package.values())):
            previous.pop("package", None)
        return previous
    except (OSError, ValueError, TypeError, RecursionError):
        return None


def valid_size(value):
    return type(value) is int and 0 < value < 2**63


def rows(report):
    programs = report["programs"]
    return {**programs, TOTAL: sum(programs.values()), **report.get("package", {})}


def summarize(current, previous):
    baseline = (f"Compared with `{previous['commit'][:12]}`." if previous
                else "No matching baseline available.")
    lines = [
        f"### Product size on {current['platform']}",
        "",
        f"{baseline} Package size is separate from the program total.",
        "",
        "| File | Bytes | MiB | Change (KiB) | Change (%) |",
        "| --- | ---: | ---: | ---: | ---: |",
    ]
    increases = []
    prior = rows(previous) if previous else {}
    for name, size in rows(current).items():
        changes = "- | -"
        if name in prior:
            before = prior[name]
            delta = size - before
            changes = f"{delta / 1024:+,.2f} | {delta / before:+.2%}"
            if delta >= 512 * 1024 or delta * 20 >= before:
                increases.append(f"{name} (+{delta / 1024:,.1f} KiB)")
        lines.append(f"| {name} | {size:,} | {size / MIB:.3f} | {changes} |")
    if increases:
        lines.extend(["", "**Size increase** " + ", ".join(increases)])
    return "\n".join(lines) + "\n", increases


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--release-dir", type=Path, default=ROOT / "target/release")
    parser.add_argument("--package", type=Path, help="Locally assembled package to measure")
    parser.add_argument("--baseline", type=Path, help="Prior JSON report from the same build method")
    parser.add_argument("--output", type=Path, help="Save the current JSON report")
    args = parser.parse_args()
    current = measure(args.release_dir, args.package)
    previous = reference(args.baseline, current)
    markdown, increases = summarize(current, previous)
    complete = "package" in current
    if not complete:
        markdown += "\nPackage measurement unavailable. This report cannot update the baseline.\n"
    print(markdown)
    if args.output and complete:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
    if summary := os.getenv("GITHUB_STEP_SUMMARY"):
        with Path(summary).open("a", encoding="utf-8") as file:
            file.write(markdown)
        if increases:
            print("::notice title=Product size increase::" + ", ".join(increases))
    if complete and args.output and (outputs := os.getenv("GITHUB_OUTPUT")):
        with Path(outputs).open("a", encoding="utf-8") as file:
            file.write("complete=true\n")


if __name__ == "__main__":
    main()
