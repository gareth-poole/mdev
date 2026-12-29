#!/usr/bin/env python3
"""Compare CLI overhead using an existing baseline executable and a stub runtime."""
import json
import os
from pathlib import Path
import statistics
import subprocess
import sys
import tempfile
import time

target = Path(__file__).resolve().parents[1] / "target"
baseline = Path(sys.argv[1]).resolve()
candidate = target / "release/mdev"
default = "name: example\nport: 8080\nserver: nginx\nperformance: true\nhttps: 8443\n"
explicit = default + 'php_version: "8.4"\ndatabase:\n  type: mariadb\n  version: "11.8"\n'
cases = [(baseline, default), (candidate, default), (candidate, explicit)]
samples = [[], [], []]
with tempfile.TemporaryDirectory() as scratch:
    stub = Path(scratch) / "container"
    stub.symlink_to("/usr/bin/true")
    for i, (_, config) in enumerate(cases):
        site = Path(scratch) / str(i)
        site.mkdir()
        (site / ".mdev.yaml").write_text(config)
    for trial in range(105):
        for j in range(len(cases)):
            i = (trial+j) % len(cases)
            args = [cases[i][0], "composer", "--version"]
            cwd = Path(scratch) / str(i)
            start = time.perf_counter_ns()
            subprocess.run(args, cwd=cwd, env={"PATH":scratch}, check=True)
            if trial >= 5:
                samples[i].append((time.perf_counter_ns()-start)/1e6)
report = dict(zip(["baseline","default","explicit"],samples))
for name, values in report.items():
    print(name, "median ms",round(statistics.median(values),3))
(target / "config-cost.json").write_text(json.dumps(report))
