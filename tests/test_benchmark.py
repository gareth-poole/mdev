import gzip
import io
import json
import os
from pathlib import Path
import tempfile
import unittest
from contextlib import redirect_stdout
from unittest.mock import MagicMock, patch

import benchmark as bench
import filesystem


class BenchmarkTest(unittest.TestCase):
    def test_cached_start_is_scoped_to_the_child(self):
        site = bench.Site("8.4-11.8", Path("bench"), 18081)
        site.cached = True
        with patch.object(bench, "run") as run, patch.dict(os.environ, clear=True):
            site.start()
            run.assert_called_once_with(bench.MDEV, "start", cwd=site.dir,
                                        env={"MDEV_BENCH_CACHED": "1"})
            self.assertNotIn("MDEV_BENCH_CACHED", os.environ)

    def test_stack_time_change(self):
        output = io.StringIO()
        with redirect_stdout(output):
            bench.summary({"8.4-11.8": {"cr": [100, 150, 100]},
                           "8.5-12.3": {"cr": [80, 80, 200]}})
        self.assertIn("-20.0%", output.getvalue())

    def test_ddev_refreshes_port_after_restart(self):
        site = bench.Site("ddev", Path("mdevbench-a_b"), 18082)
        with patch.object(site, "cmd"), patch.object(bench, "run", side_effect=[
                "127.0.0.1:27174", "127.0.0.1:39181"]) as docker:
            site.start()
            self.assertEqual(site.port, 27174)
            site.stop()
            site.start()
            self.assertEqual(site.port, 39181)
            docker.assert_called_with("docker", "port", "ddev-mdevbench-a-b-web", "80/tcp")

    def test_storage_mounts(self):
        seed = Path("/tmp/site with spaces")
        for case, paths in filesystem.LAYOUTS.items():
            args = filesystem.launch("fixture", seed, case)
            volumes = [args[i+1] for i, arg in enumerate(args) if arg == "--volume"]
            if case in ("shared", "guest PHP"):
                self.assertEqual(volumes, [f"{seed}:/app"])
                continue
            self.assertIn(f"{seed}:/seed:ro", volumes)
            for folder in ("vendor", "web/core"):
                self.assertEqual(f"{seed}/{folder}:/app/{folder}:ro" in volumes,
                                 folder in paths)
                self.assertEqual(f"--exclude=./{folder}" in args[-1], folder in paths)

    def test_invalid_response(self):
        with patch.object(bench.http.client, "HTTPConnection") as conn:
            response = conn.return_value.getresponse.return_value
            response.status = 200
            response.read.return_value = b"installation failed"
            with self.assertRaises(RuntimeError):
                bench.request(18081)

    def test_incomplete_import(self):
        site = bench.Site("mdev", Path("."), 18081)
        with patch.object(site, "cmd", return_value="49999"):
            with self.assertRaises(RuntimeError):
                site.verify()

    def test_comparison(self):
        with tempfile.TemporaryDirectory() as tmp, patch.dict(os.environ):
            target = Path(tmp)
            source = target / "drupal.test"
            for subdir in ("vendor/bin", "web/sites/default/files", "recipes"):
                (source / subdir).mkdir(parents=True)
            for filename in ("composer.json", "composer.lock", "vendor/bin/drush",
                             "web/sites/default/settings.php"):
                (source / filename).touch()
            commands = []

            def fake(*args, cwd=None):
                commands.append((args, cwd))
                if "php:eval" in args:
                    php, db = bench.STACKS[cwd.name]
                    return f"{php}.1 {db}.2-MariaDB"
                if args[:2] == ("docker", "port"):
                    return "127.0.0.1:50555"
                if "import-db" in args:
                    self.assertTrue((cwd / "load.sql.gz").is_file())
                return "50000" if "sql:query" in args else "fake"

            report = target / "benchmark.json"
            with patch.multiple(bench, TARGET=target, REPORT=report, run=fake,
                                request=MagicMock()), patch.object(bench.socket, "socket"), \
                    redirect_stdout(io.StringIO()):
                bench.main()
            data = json.loads(report.read_text())
            base = Path(data["directory"])
            with gzip.open(base / "load.sql.gz", "rt") as sql:
                self.assertEqual(sum(line.count(",'") for line in sql), 50000)
            for name in ("ddev", "mdev"):
                self.assertFalse((base / name / "web/sites/default/settings.php").exists())
                self.assertEqual(len(data["samples_ms"][name]["Repeat HTTP"]), 50)
                self.assertEqual(len(data["samples_ms"][name]["Drush cr"]), 5)
            starts = [cwd.name for args, cwd in commands if cwd and args[1] == "start"]
            self.assertEqual(starts[2:6], ["mdev", "ddev", "ddev", "mdev"])
            self.assertTrue((source / "web/sites/default/settings.php").exists())
            commands.clear()
            with patch.multiple(bench, TARGET=target, run=fake, request=MagicMock()), \
                    patch.object(bench.socket, "socket"), patch.object(bench.subprocess, "run") as build, \
                    redirect_stdout(io.StringIO()):
                bench.main(servers=True)
            self.assertEqual([call.args[0][3] for call in build.call_args_list],
                             ["nginx", "frankenphp", "apache"])
            matrix = json.loads((target / "servers.json").read_text())["samples_ms"]
            self.assertEqual(set(matrix), {"apache", "nginx", "frankenphp", "ddev"})
            for name, metrics in matrix.items():
                self.assertEqual(len(metrics["Cr + first HTTP"]), 5)
                if name != "ddev":
                    self.assertIn(name, [args[-1] for args, _ in commands if args[1] == "init"])

            commands.clear()
            with patch.multiple(bench, TARGET=target, run=fake, request=MagicMock()), \
                    patch.object(bench.socket, "socket"), redirect_stdout(io.StringIO()):
                bench.main(stacks=True)
            data = json.loads((target / "stacks.json").read_text())
            self.assertEqual(set(data["versions"]), set(bench.STACKS))
            self.assertFalse(any(args[0] in ("orb", "docker", "ddev") for args, _ in commands))
            for name, (php, db) in bench.STACKS.items():
                self.assertEqual(len(data["samples_ms"][name]["Import 50k rows"]), 5)
                init = next(args for args, cwd in commands if cwd and cwd.name == name and args[1] == "init")
                self.assertEqual(init[3:], ("nginx", "--performance", "--php", php,
                                            "--database", f"mariadb:{db}"))


if __name__ == "__main__":
    unittest.main()
