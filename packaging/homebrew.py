#!/usr/bin/env python3
"""Build an Apple Silicon archive and a tap formula without publishing anything."""
import argparse
import gzip
import hashlib
from pathlib import Path
import platform
import subprocess
import tarfile

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "target/homebrew"


def normalize_license(info):
    info.uid = info.gid = info.mtime = 0
    info.uname = info.gname = ""
    info.mode = 0o644
    return info


def package(homepage=None, asset_base=None):
    if (platform.system(), platform.machine()) != ("Darwin", "arm64"):
        raise SystemExit("Build on an Apple Silicon Mac.")
    subprocess.run(["cargo", "build", "--locked", "--release", "--offline",
                    "--target", "aarch64-apple-darwin"], cwd=ROOT, check=True)
    binary = ROOT / "target/aarch64-apple-darwin/release/mdev"
    version = subprocess.check_output([binary, "--version"], text=True).strip().split()[1]
    OUT.mkdir(parents=True, exist_ok=True)
    archive = OUT / f"mdev-{version}-arm64-macos.tar.gz"
    with archive.open("wb") as out, gzip.GzipFile(filename="", fileobj=out, mode="wb", mtime=0) as gz:
        with tarfile.open(fileobj=gz, mode="w") as tar, binary.open("rb") as src:
            info = tarfile.TarInfo("mdev")
            info.size = binary.stat().st_size
            info.mode = 0o755
            tar.addfile(info, src)
            tar.add(ROOT / "LICENSE", arcname="LICENSE", filter=normalize_license)
    checksum = hashlib.sha256(archive.read_bytes()).hexdigest()
    formula = (ROOT / "packaging/mdev.rb.in").read_text()
    url = f"{asset_base.rstrip('/')}/{archive.name}" if asset_base else archive.as_uri()
    for key, value in {"VERSION": version, "SHA256": checksum, "URL": url,
                       "HOMEPAGE": homepage or (ROOT / "README.md").as_uri()}.items():
        if any(c in value for c in ('"', '\\', '#', '\n', '\r')):
            raise SystemExit("Invalid formula URL")
        formula = formula.replace(f"@{key}@", value)
    dest = OUT / ("release" if asset_base else "local") / "Formula/mdev.rb"
    dest.parent.mkdir(parents=True, exist_ok=True)
    dest.write_text(formula)
    subprocess.run(["ruby", "-c", dest], check=True)
    print(f"{archive}\nSHA256 {checksum}\n{dest}")
    return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--homepage")
    parser.add_argument("--asset-base", help="HTTPS release download directory")
    args = parser.parse_args()
    if args.homepage or args.asset_base:
        if not all(url and url.startswith("https://") for url in (args.homepage, args.asset_base)):
            parser.error("Supply both --homepage and --asset-base as HTTPS URLs")
    package(args.homepage, args.asset_base)
