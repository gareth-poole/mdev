#!/usr/bin/env python3
"""Exercise opt-in performance mode and HTTPS on a new, disposable project."""
from pathlib import Path
import tempfile
import subprocess
from benchmark import TARGET, MDEV, run, clone, request

def main():
    run("cargo", "build", "--release", "--locked")
    run("container", "system", "start")
    source = max(TARGET.glob("drupal.*/vendor/bin/drush"), key=lambda p: p.stat().st_mtime)
    site = Path(tempfile.mkdtemp(prefix="mdevcheck-", dir=TARGET)) / "site"
    print("Creating test site at", site, flush=True)
    clone(source.parents[2], site)
    (site / ".ddev").mkdir()
    (site / ".ddev/config.yaml").write_text("name: mdevcheck\nwebserver_type: nginx-fpm\ndocroot: web\n")

    def cmd(*args):
        print("mdev", *args, flush=True)
        return run(MDEV, *args, cwd=site)

    cmd("init", "18086", "--performance", "--https", "18443")
    name = cmd("status").split()[0]
    print("Container", name, flush=True)
    try:
        print(cmd("start"))
        cmd("drush", "site:install", "minimal", "--db-url=mysql://db:db@127.0.0.1/db", "-y")
        cmd("drush", "cr")
        request(18086)
        cmd("composer", "install", "--no-interaction", "--no-progress")
        (site / "web/core/mdev-test.txt").write_text("patched")
        cmd("sync")
        assert run("container", "exec", name, "cat", "/app/web/core/mdev-test.txt") == "patched"
        (site / "web/modules/mdev-test.txt").write_text("live")
        assert run("container", "exec", name, "cat", "/app/web/modules/mdev-test.txt") == "live"
        cmd("stop")
        print(cmd("start"))
        ca = Path(run("mkcert", "-CAROOT")) / "rootCA.pem"
        page = run("curl", "-fsS", "--noproxy", "*", "--cacert", ca,
                   "--resolve", "mdevcheck.localhost:18443:127.0.0.1",
                   "https://mdevcheck.localhost:18443/user/login")
        assert "user-login-form" in page
        (site.parent / "passed.txt").write_text("HTTPS and performance checks passed\n")
        print("PASS: guest dependencies, live modules, Composer, patch sync and HTTPS after restart")
    except RuntimeError as exc:
        logs = subprocess.run(["container", "logs", name], capture_output=True, text=True)
        raise SystemExit(f"{logs.stdout[-1200:]}\n{logs.stderr[-600:]}\n{exc}")
    finally:
        if name in run("container", "list", "--quiet").splitlines():
            cmd("stop")

if __name__ == "__main__":
    main()
