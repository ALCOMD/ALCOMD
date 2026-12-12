"""Rehearse the frozen first-party 0.1.0 replacements offline. Never publishes or runs the old files."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory
from zipfile import ZipFile


ROOT = Path(__file__).resolve().parents[1]
RECEIPT = ROOT / "docs/testing/native-extension-reissue.json"
REPOS = {
    "com.vrclearn.alcomd-vrchat-resources": "ALCOMD-VRChat",
    "com.vrclearn.alcomd-discord-presence": "ALCOMD-Discord-Presence",
}
VERSION = "0.1.0"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def digest(path):
    return sha256(path.read_bytes()).hexdigest()


def names(case):
    stem = case["id"].removeprefix("com.vrclearn.")
    base = f"{stem}-{VERSION}"
    return {"archive": f"{base}.alcomdextension", "manifest": f"{base}.package.json",
            "checksums": "SHA256SUMS.txt"}


def check_set(case, directory, phase):
    assets = names(case)
    expected = case[phase]
    require({path.name for path in directory.iterdir()} == set(assets.values()), "unexpected asset set")
    for field, name in assets.items():
        path = directory / name
        require(path.is_file() and not path.is_symlink() and digest(path) == expected[field],
                f"incorrect {phase} digest for {name}")
    lines = (directory / assets["checksums"]).read_text(encoding="ascii").splitlines()
    wanted = [f"{expected[key]}  {assets[key]}" for key in ("archive", "manifest")]
    require(sorted(lines) == sorted(wanted), "checksums do not cover the exact two files")
    raw = (directory / assets["manifest"]).read_bytes()
    metadata = json.loads(raw)
    require(metadata["id"] == case["id"] and metadata["version"] == VERSION, "incorrect package identity")
    # The historical attachment remains opaque. Only the common root manifest and raw byte tree
    # are inspected after all three GitHub asset hashes have matched.
    with ZipFile(directory / assets["archive"]) as archive:
        entries = {item.filename: item for item in archive.infolist() if not item.is_dir()}
        require(len(entries) == len(archive.infolist()), "unexpected ZIP entries")
        require(archive.read("package.json") == raw, "archive and standalone manifests differ")
        content = sha256(b"ALCOMD-EXT-CONTENT-SHA256-V1\0")
        for name, entry in sorted(entries.items()):
            encoded = name.encode("utf-8")
            content.update(len(encoded).to_bytes(4, "little"))
            content.update(encoded)
            content.update(entry.file_size.to_bytes(8, "little"))
            with archive.open(entry) as source:
                while chunk := source.read(1024 * 1024):
                    content.update(chunk)
    require(content.hexdigest() == expected["content"], "content digest mismatch")


def reject_mixed(case, directory):
    try:
        check_set(case, directory, "candidate")
    except ValueError:
        return
    raise ValueError("accepted incomplete or stale attachments")


def rehearse(case, previous, candidates, repositories, work):
    identity = case["id"]
    stem = identity.removeprefix("com.vrclearn.")
    require(case["version"] == VERSION, "unexpected reissue version")
    expected_release = f"https://github.com/ALCOMD/{stem}/releases/tag/v{VERSION}"
    require(case["release"] == expected_release, "unexpected release URL")
    assets = names(case)
    url = expected_release.replace("/tag/", "/download/") + "/" + assets["archive"]
    project = repositories / REPOS[identity]
    source = project / "source.json"
    config = json.loads(source.read_text(encoding="utf-8"))
    require(config["siteUrl"] + identity + "/index.json" == case["source"], "unexpected source URL")
    require(config["extensions"] == [{"id": identity, "releases": [url]}], "unexpected release pointer")
    original = previous / identity
    candidate = candidates / identity
    check_set(case, original, "before")
    check_set(case, candidate, "candidate")
    require(case["before"]["archive"] != case["candidate"]["archive"], "not a replacement")
    require(case["before"]["content"] != case["candidate"]["content"], "unchanged package tree")

    # A directory models the release page. The install source is withdrawn throughout replacement.
    workspace = work / identity
    workspace.mkdir()
    snapshot = workspace / "snapshot"
    attachments = workspace / "attachments"
    source_index = workspace / "index.json"
    shutil.copytree(original, snapshot)
    shutil.copytree(snapshot, attachments)
    source_index.write_text(json.dumps({"url": url, "zipSHA256": case["before"]["archive"]}), encoding="utf-8")
    source_index.rename(workspace / "withdrawn.json")
    for name in (assets["archive"], assets["manifest"]):
        shutil.copyfile(candidate / name, attachments / name)
        reject_mixed(case, attachments)
        require(not source_index.exists(), "source exposed while replacement was incomplete")
    # Recover the exact prior snapshot after interruption. A rollback never merges two releases.
    for name in assets.values():
        shutil.copyfile(snapshot / name, attachments / name)
    check_set(case, attachments, "before")
    reject_mixed(case, attachments)
    for name in assets.values():
        shutil.copyfile(candidate / name, attachments / name)
    check_set(case, attachments, "candidate")
    subprocess.run([sys.executable, "-B", project / "tools/publish_release.py", "verify",
                    "--tag", f"v{VERSION}", "--assets", attachments], check=True, cwd=project)
    catalog = workspace / "assets.json"
    catalog.write_text(json.dumps([{"extension_id": identity, "tag": f"v{VERSION}",
                                    "path": f"attachments/{assets['archive']}", "url": url}]), encoding="utf-8")
    site = workspace / "site"
    listing = repositories / "Template-Extension-Listing-Rebuild"
    subprocess.run([sys.executable, "-B", listing / "tools/build_listing.py", "--config", source,
                    "--catalog", catalog, "--output", site], check=True, cwd=listing)
    index = site / identity / "index.json"
    require(digest(index) == case["candidateIndex"], "source index differs from the reviewed candidate")
    document = json.loads(index.read_bytes())
    require(document["format"] == "alcomd-extension-source-v1", "unexpected source format")
    require(list(document["packages"]) == [identity], "unexpected source membership")
    versions = document["packages"][identity]["versions"]
    require(list(versions) == [VERSION], "unexpected source version")
    item = versions[VERSION]
    require(item["url"] == url and item["zipSHA256"] == digest(attachments / assets["archive"]),
            "generated source differs from the frozen replacement")
    require(item["zipSHA256"] != digest(snapshot / assets["archive"]), "stale cache still matches")
    page = json.loads((site / "index.json").read_bytes())["extensions"][0]
    require(page["sourceUrl"] == case["source"] and page["downloadUrl"] == url, "install page URL drift")
    check_set(case, snapshot, "before")
    check_set(case, attachments, "candidate")
    index.rename(source_index)
    require(source_index.is_file(), "verified install source unavailable")
    print(f"{identity} passed interruption, restore, cache and listing checks. Index SHA-256 {digest(source_index)}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--repos", required=True, type=Path, help="parent of the three reviewed local checkouts")
    parser.add_argument("--previous", type=Path, default=ROOT / "target/extension-release-evidence")
    parser.add_argument("--candidates", type=Path, default=ROOT / "target/extension-release-verify")
    args = parser.parse_args()
    cases = json.loads(RECEIPT.read_text(encoding="utf-8"))
    require(len(cases) == len(REPOS) and {c["id"] for c in cases} == REPOS.keys(), "unexpected reissue set")
    with TemporaryDirectory(prefix="alcomd-reissue-") as tmp:
        work = Path(tmp)
        for case in cases:
            rehearse(case, args.previous.resolve(), args.candidates.resolve(), args.repos.resolve(), work)
        environment = dict(os.environ, ALCOMD_REISSUE_CANDIDATES=str(args.candidates.resolve()),
                           ALCOMD_REISSUE_SCRATCH=str(work / "extracted"))
        (work / "extracted").mkdir()
        subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "alcomd-extensions",
                        "--test", "reissue", "--", "--ignored", "check_paired_release_assets"],
                       cwd=ROOT, check=True, env=environment)
        subprocess.run(["cargo", "test", "--offline", "--locked", "-p", "alcomd-store",
                        "--test", "m6_runtime", "--", "reissue_digests"],
                       cwd=ROOT, check=True, env=environment)


if __name__ == "__main__":
    main()
