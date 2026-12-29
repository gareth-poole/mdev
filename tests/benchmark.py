#!/usr/bin/env python3
"""Compare isolated Drupal installations on the same Mac."""
import gzip
import hashlib
import http.client
import json
import os
from pathlib import Path
import shutil
import socket
import statistics
import subprocess
import sys
import tempfile
import time

ROOT = Path(__file__).resolve().parents[1]
TARGET = ROOT / "target"
MDEV = TARGET / "release/mdev"
REPORT = TARGET / "benchmark.json"
ROUNDS = 5
STACKS = {"8.4-11.8": ("8.4", "11.8"), "8.5-12.3": ("8.5", "12.3")}


def run(*args, cwd=ROOT, env=None):
    result = subprocess.run(args, cwd=cwd, env=env, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.STDOUT, timeout=900)
    if result.returncode:
        raise RuntimeError(f"{' '.join(map(str, args))} in {cwd}\n{result.stdout[-3000:]}")
    return result.stdout.strip()


def clone(source, dest):
    dest.mkdir()
    for item in ("composer.json", "composer.lock"):
        shutil.copy2(source / item, dest / item)
    for item in ("web", "vendor", "recipes"):
        def exclude(folder, names):
            if Path(folder) == source / "web/sites/default":
                return {"files", "settings.php", "services.yml", "settings.local.php"}
            return set()
        shutil.copytree(source / item, dest / item, ignore=exclude, symlinks=True)
    (dest / "web/sites/default").chmod(0o755)


def fixture(path):
    with gzip.open(path, "wt", compresslevel=1) as f:
        f.write("DROP TABLE IF EXISTS mdev_load;\n"
                "CREATE TABLE mdev_load (id INT PRIMARY KEY, payload TEXT) ENGINE=InnoDB;\n")
        for start in range(0, 50000, 500):
            rows = [f"({i},'{hashlib.shake_256(str(i).encode()).hexdigest(256)}')"
                    for i in range(start, start + 500)]
            f.write("INSERT INTO mdev_load VALUES " + ",".join(rows) + ";\n")


def request(port, unique=False):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=30)
    try:
        suffix = f"?bench={time.monotonic_ns()}" if unique else ""
        conn.request("GET", "/user/login" + suffix)
        response = conn.getresponse()
        body = response.read()
        if response.status != 200 or b"user-login-form" not in body:
            raise RuntimeError(f"Port {port}: expected Drupal login, got HTTP {response.status}")
    finally:
        conn.close()


class Site:
    def __init__(self, name, base, port):
        self.name = name
        self.dir = base / name
        self.port = port
        self.cli = MDEV if name != "ddev" else "ddev"
        self.active = False
        self.cached = False

    def cmd(self, *args):
        return run(self.cli, *args, cwd=self.dir)

    def setup(self, source):
        print(f"Preparing {self.name} in {self.dir}", flush=True)
        clone(source, self.dir)
        shutil.copyfile(self.dir.parent / "load.sql.gz", self.dir / "load.sql.gz")
        if self.name != "ddev":
            if self.name in STACKS:
                php, db = STACKS[self.name]
                self.cmd("init", str(self.port), "nginx", "--performance",
                         "--php", php, "--database", f"mariadb:{db}")
            else:
                self.cmd("init", str(self.port), "apache" if self.name == "mdev" else self.name)
            host = "127.0.0.1"
        else:
            project = self.dir.parent.name.replace("_", "-")
            self.cmd("config", f"--project-name={project}", "--docroot=web",
                     "--project-type=drupal11", "--php-version=8.4", "--database=mariadb:11.8",
                     "--disable-settings-management", "--xdebug-enabled=false")
            host = "db"
        self.start()
        self.cmd("drush", "site:install", "minimal", f"--db-url=mysql://db:db@{host}/db", "-y")
        if self.name in STACKS:
            actual = self.cmd("drush", "php:eval",
                              'echo PHP_VERSION . " " . Drupal::database()->query("SELECT VERSION()")->fetchField();')
            php, db = STACKS[self.name]
            if not any(line.startswith(php + ".") and " " + db + "." in line
                       and "MariaDB" in line for line in actual.splitlines()):
                raise RuntimeError(f"{self.name}: unexpected versions: {actual}")
            self.versions = actual
            print(actual, flush=True)
        self.cmd("drush", "cr")
        request(self.port)
        self.composer()
        self.load()
        self.verify()
        self.stop()

    def start(self):
        if self.cached:
            run(self.cli, "start", cwd=self.dir, env=dict(os.environ, MDEV_BENCH_CACHED="1"))
        else:
            self.cmd("start")
        self.active = True
        if self.name == "ddev":
            # DDEV reserves fixed ports even for stopped projects. Use its
            # automatic mapping, which may change when the project restarts.
            project = self.dir.parent.name.replace("_", "-")
            bindings = run("docker", "port", f"ddev-{project}-web", "80/tcp")
            self.port = int(bindings.splitlines()[0].rsplit(":", 1)[1])

    def stop(self):
        if self.active:
            self.cmd("stop")
            self.active = False

    def ready(self):
        self.start()
        deadline = time.monotonic() + 45
        while True:
            try:
                request(self.port)
                return
            except (OSError, http.client.HTTPException, RuntimeError):
                if time.monotonic() >= deadline:
                    raise
                time.sleep(0.2)

    def composer(self):
        self.cmd("composer", "install", "--no-interaction", "--no-progress")

    def load(self):
        if self.name != "ddev":
            self.cmd("import-db", "load.sql.gz")
        else:
            self.cmd("import-db", "--no-drop", "--file=load.sql.gz")

    def verify(self):
        count = self.cmd("drush", "sql:query", "SELECT COUNT(*) FROM mdev_load")
        if "50000" not in count.split():
            raise RuntimeError(f"{self.name}: import verification failed: {count}")


def measure(samples, key, action):
    start = time.perf_counter()
    action()
    samples.setdefault(key, []).append(1000 * (time.perf_counter() - start))


def trial(site, samples):
    measure(samples, "Start to login", site.ready)
    measure(samples, "Drush cr", lambda: site.cmd("drush", "cr"))
    measure(samples, "First HTTP after cr", lambda: request(site.port))
    samples.setdefault("Cr + first HTTP", []).append(
        samples["Drush cr"][-1] + samples["First HTTP after cr"][-1])
    for _ in range(10):
        measure(samples, "Repeat HTTP", lambda: request(site.port))
        measure(samples, "Unique URL HTTP", lambda: request(site.port, True))
    measure(samples, "Composer no-op", site.composer)
    measure(samples, "Import 50k rows", site.load)
    site.verify()
    site.stop()


def summary(results):
    compare = list(results) == list(STACKS)
    print(f"\n{'Median (ms)':22}" + "".join(f"{name:>16}" for name in results)
          + ("    Time change" if compare else ""))
    for key in next(iter(results.values())):
        times = [statistics.median(v[key]) for v in results.values()]
        delta = f"{times[1] / times[0] - 1:+15.1%}" if compare and times[0] else ""
        print(f"{key:22}" + "".join(f"{ms:16.2f}" for ms in times) + delta)


def main(servers=False, build=True, stacks=False, cached=False):
    names = ["apache", "ddev", "nginx", "frankenphp"] if servers else ["mdev", "ddev"]
    output = TARGET / "servers.json" if servers else REPORT
    if stacks:
        names = list(STACKS)
        output = TARGET / "stacks.json"
    sources = sorted(TARGET.glob("drupal.*/vendor/bin/drush"), key=lambda p: p.stat().st_mtime)
    if not sources:
        raise RuntimeError("Run tests/smoke.sh first.")
    source = sources[-1].parents[2]
    print(f"Using {source}. Checking benchmark prerequisites…", flush=True)
    run("container", "system", "start")
    if "ddev" in names:
        run("orb", "start")
        os.environ.pop("DOCKER_CONTEXT", None)
        os.environ["DOCKER_HOST"] = run("docker", "context", "inspect", "orbstack",
                                        "--format", "{{.Endpoints.docker.Host}}")
        run("docker", "info", "--format", "{{.ServerVersion}}")
    run("cargo", "build", "--release", "--locked")
    for port, name in enumerate(names, 18081):
        if name == "ddev":
            continue
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", port))
    if servers and build:
        for name in ("nginx", "frankenphp", "apache"):
            print(f"Building {name}…", flush=True)
            revision = "v3" if name == "nginx" else "v2"
            subprocess.run(["container", "build", "--target", name, "-t",
                            f"mdev-drupal:{name}-{revision}", "runtime"], cwd=ROOT, check=True)
    base = Path(tempfile.mkdtemp(prefix="mdevbench-", dir=TARGET))
    sites = [Site(name, base, 18081 + i) for i, name in enumerate(names)]
    results = {site.name: {} for site in sites}
    report = {"directory": str(base), "source": str(source), "samples_ms": results,
              "container": run("container", "--version"),
              "lock_sha256": hashlib.sha256((source / "composer.lock").read_bytes()).hexdigest()}
    if "ddev" in names:
        report["ddev"] = run("ddev", "version")
    if stacks:
        report.update(server="nginx", performance=True, versions={}, cached=cached)
        if cached:
            print("Cached images: legacy nginx baseline vs nginx-v3 PHP 8.5", flush=True)
            for site in sites:
                site.cached = True
    fixture(base / "load.sql.gz")
    try:
        for site in sites:
            site.setup(source)
            if stacks:
                report["versions"][site.name] = site.versions
        for i in range(ROUNDS):
            offset = i % len(sites)
            for site in sites[offset:] + sites[:offset]:
                print(f"Round {i+1}/{ROUNDS}: {site.name}", flush=True)
                trial(site, results[site.name])
                (base / "results.json").write_text(json.dumps(report, indent=2))
    finally:
        for site in sites:
            site.stop()
    shutil.copyfile(base / "results.json", output)
    summary(results)
    print(f"Raw samples: {output}")


if __name__ == "__main__":
    try:
        if sys.argv[1:] not in ([], ["--stacks"], ["--stacks", "--cached"], ["--servers"], ["--servers", "--skip-build"]):
            sys.exit("Usage: tests/benchmark.py [--stacks [--cached] | --servers [--skip-build]]")
        main("--servers" in sys.argv, "--skip-build" not in sys.argv, "--stacks" in sys.argv, "--cached" in sys.argv)
    except (OSError, RuntimeError, subprocess.SubprocessError) as error:
        sys.exit(str(error))
