#!/usr/bin/env python3
"""Run against the previously built Nginx image. No changes to the source site."""
import json
import subprocess
import sys
import tempfile
import time
from pathlib import Path

from benchmark import TARGET, ROUNDS, clone, measure, request, run, summary

# Values are the directories on the Mac. The other files live on the guest disk.
LAYOUTS = {
    "shared": ("",),
    "guest PHP": ("",),
    "both shared": ("vendor", "web/core"),
    "shared core": ("web/core",),
    "shared vendor": ("vendor",),
    "guest": (),
}
IMAGE = "mdev-drupal:nginx-v3"
PORT = 18085
CACHE = "web/sites/default/files/php"


def launch(name, seed, case):
    args = ["container", "run", "--detach", "--name", name, "--memory", "2G",
            "--publish", f"127.0.0.1:{PORT}:80"]
    paths = LAYOUTS[case]
    for path in paths:
        source = seed / path
        dest = Path("/app") / path
        args.extend(["--volume", f"{source}:{dest}" + (":ro" if path else "")])
    if "" in paths:
        return [*args, IMAGE]
    # Preserve absolute paths for Composer, Drush and Drupal. No symlinks.
    args.extend(["--volume", f"{seed}:/seed:ro"])
    excludes = " ".join(f"--exclude=./{path}" for path in paths)
    setup = f"""
        mkdir -p /app/web
        chown dev:dev /app /app/web
        tar -C /seed {excludes} -cf - . | runuser -u dev -- tar -C /app -xf -
        exec /bin/bash /usr/local/bin/mdev-boot
    """
    return [*args, IMAGE, "bash", "-euo", "pipefail", "-c", setup]


def bench(base, source, case, index, report):
    seed = base / f"site-{index}"
    clone(source, seed)
    name = f"{base.name.replace('_', '-')}-{index}"
    print(f"Preparing {case} ({name})", flush=True)
    run(*launch(name, seed, case))

    def guest(*args):
        return run("container", "exec", "--user", "dev", "-w", "/app",
                   "--env", "HOME=/home/dev", name, *args)

    def drush(*args):
        return guest("vendor/bin/drush", *args)

    try:
        deadline = time.monotonic() + 120
        while True:
            try:
                guest("bash", "-c", "test -x vendor/bin/drush && echo > /dev/tcp/127.0.0.1/80")
                break
            except RuntimeError:
                if time.monotonic() > deadline:
                    raise RuntimeError(run("container", "logs", name)[-1500:])
                time.sleep(1)
        drush("site:install", "minimal", "--db-url=mysql://db:db@127.0.0.1/db", "-y")
        cache = CACHE
        if case == "guest PHP":
            cache = "/home/dev/compiled"
            guest("bash", "-ec", """f=web/sites/default/settings.php
chmod u+w "$f"
echo '$settings["php_storage"]["default"]["directory"] = "/home/dev/compiled";' >> "$f"
chmod u-w "$f" """)
        drush("cr")
        request(PORT)
        guest("bash", "-ec", f'test -n "$(find {cache} -name \'*.php\' -print -quit)"')
        paths = ["/", "/app", "vendor", "web/core", cache]
        devices = guest("stat", "-c", "%d", *paths).splitlines()
        expected = [False, "" in LAYOUTS[case], case in ("shared", "guest PHP", "both shared", "shared vendor"),
                    case in ("shared", "guest PHP", "both shared", "shared core"), case == "shared"]
        if [d != devices[0] for d in devices] != expected:
            raise RuntimeError(f"Unexpected mounts: {dict(zip(paths, devices))}")
        report["devices"][case] = dict(zip(paths, devices))
        samples = report["samples_ms"][case] = {}
        for i in range(ROUNDS):
            print(f"{case}: {i+1}/{ROUNDS}", flush=True)
            measure(samples, "Drush cr", lambda: drush("cr"))
            measure(samples, "First HTTP after cr", lambda: request(PORT))
            samples.setdefault("Cr + first HTTP", []).append(
                samples["Drush cr"][-1] + samples["First HTTP after cr"][-1])
            for _ in range(10):
                measure(samples, "Repeat HTTP", lambda: request(PORT))
                measure(samples, "Unique URL HTTP", lambda: request(PORT, True))
            for folder in ("vendor", "web/core"):
                measure(samples, f"Scan {folder}", lambda: guest("find", folder, "-type", "f", "-printf", "%s"))
            (base / "results.json").write_text(json.dumps(report, indent=2))
    finally:
        run("container", "stop", name)
        run("container", "delete", name)


def main():
    sources = sorted(TARGET.glob("drupal.*/vendor/bin/drush"), key=lambda p: p.stat().st_mtime)
    if not sources:
        raise RuntimeError("Run tests/smoke.sh first")
    source = sources[-1].parents[2]
    run("container", "system", "start")
    base = Path(tempfile.mkdtemp(prefix="fsbench-", dir=TARGET))
    report = {"source": str(source), "directory": str(base), "image": IMAGE,
              "devices": {}, "samples_ms": {}}
    for i, case in enumerate(LAYOUTS):
        bench(base, source, case, i, report)
    summary(report["samples_ms"])
    (TARGET / "filesystem.json").write_text(json.dumps(report, indent=2))


if __name__ == "__main__":
    try:
        main()
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
