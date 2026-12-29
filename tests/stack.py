#!/usr/bin/env python3
"""Run a disposable SQL round trip for a selected PHP and database release."""
import gzip
from pathlib import Path
import subprocess
import sys
import tempfile
from benchmark import ROOT, MDEV, TARGET

php, database = sys.argv[1:] or ("8.5", "mariadb:12.3")
subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, check=True)
subprocess.run(["container", "system", "start"], check=True)
site = Path(tempfile.mkdtemp(prefix="stack-", dir=TARGET))
print(site, flush=True)

def mdev(*args):
    subprocess.run([MDEV, *args], cwd=site, check=True)

mdev("init", "18087", "nginx", "--php", php, "--database", database)
(site / "web").mkdir()
(site / "web/index.php").write_text("<?php echo PHP_MAJOR_VERSION.'.'.PHP_MINOR_VERSION;")
(site / "seed.sql").write_text("CREATE TABLE mdevtest (id INTEGER); INSERT INTO mdevtest VALUES (314159);\n")
(site / "drop.sql").write_text("DROP TABLE mdevtest;\n")
try:
    mdev("start")
    output = subprocess.check_output(["curl","-fsS","--noproxy","*","http://127.0.0.1:18087/"])
    assert output.decode() == php, output
    mdev("import-db", "seed.sql")
    mdev("export-db", "copy.sql.gz")
    with gzip.open(site / "copy.sql.gz") as f:
        assert b"314159" in f.read()
    mdev("import-db", "drop.sql")
    mdev("import-db", "copy.sql.gz")
    mdev("stop")
    mdev("start")
    mdev("export-db", "restored.sql")
    assert "314159" in (site / "restored.sql").read_text()
    (site / "passed.txt").write_text(f"{php} {database}\n")
    print("PASS", php, database)
finally:
    subprocess.run([MDEV, "stop"], cwd=site)
