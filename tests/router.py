#!/usr/bin/env python3
"""Exercise the release router against two temporary loopback TLS servers."""
import http.server
import json
import os
from pathlib import Path
import socket
import ssl
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = Path(__file__).resolve().parents[1]
CLI = ROOT / "target/release/mdev"


class Handler(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        self.send_response(200)
        self.end_headers()
        self.wfile.write(self.server.name.encode())

    def log_message(self, *args):
        pass


def backend(home, name):
    key, cert = home / (name + ".key"), home / (name + ".pem")
    subprocess.run(["openssl", "req", "-x509", "-newkey", "ec", "-pkeyopt",
                    "ec_paramgen_curve:prime256v1", "-nodes", "-days", "1",
                    "-subj", "/CN=" + name, "-keyout", key, "-out", cert],
                   check=True, stderr=subprocess.DEVNULL)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.load_cert_chain(cert, key)
    server = http.server.HTTPServer(("127.0.0.1", 0), Handler)
    server.name = name
    server.socket = tls.wrap_socket(server.socket, server_side=True)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    return server, ssl.create_default_context(cafile=str(cert))


def request(port, name, context):
    start = time.perf_counter_ns()
    with socket.create_connection(("127.0.0.1", port), timeout=3) as sock:
        with context.wrap_socket(sock, server_hostname=name) as client:
            client.sendall(f"GET / HTTP/1.1\r\nHost: {name}\r\nConnection: close\r\n\r\n".encode())
            with client.makefile("rb") as f:
                body = f.read()
            assert body.endswith(name.encode())
    return (time.perf_counter_ns() - start) / 1e6


def measure(home, sites, idle=False):
    state = home / "Library/Application Support/mdev/router"
    state.mkdir(parents=True, exist_ok=True)
    for server, _ in sites:
        (state / server.name).write_text(f"mdev-{server.name} {server.server_port}")
    process = subprocess.Popen([CLI, "__router"], env=dict(os.environ, HOME=str(home)))
    try:
        for _ in range(100):
            if (state / "port").exists():
                break
            if process.poll() is not None:
                raise RuntimeError("router failed to bind")
            time.sleep(.02)
        port = int((state / "port").read_text())
        samples = {"direct": [], "router": []}
        if idle:
            time.sleep(30)
        else:
            for server, ctx in sites:
                request(port, server.name, ctx)
            try:
                request(port, "missing.localhost", ctx)
            except (ssl.SSLError, ConnectionResetError):
                pass
            else:
                raise AssertionError("unknown host accepted")
            for i in range(210):
                server, ctx = sites[i % 2]
                for key in (["direct", "router"] if i % 4 < 2 else ["router", "direct"]):
                    elapsed = request(port if key == "router" else server.server_port, server.name, ctx)
                    if i >= 10:
                        samples[key].append(elapsed)
            (state / sites[0][0].name).unlink()
            request(port, sites[1][0].name, sites[1][1])
        for server, _ in sites:
            (state / server.name).unlink(missing_ok=True)
        (state / "empty").touch()
        for _ in range(100):
            pid, status, usage = os.wait4(process.pid, os.WNOHANG)
            if pid:
                break
            time.sleep(.05)
        else:
            raise RuntimeError("Router failed to stop")
        process.returncode = os.waitstatus_to_exitcode(status)
        assert process.returncode == 0 and not (state / "port").exists()
        if idle:
            return 100 * (usage.ru_utime + usage.ru_stime) / 30
        return {"port": port, "samples_ms": samples,
                "peak_mib": usage.ru_maxrss / (1024**2 if sys.platform == "darwin" else 1024)}
    finally:
        if process.poll() is None:
            process.terminate()
            process.wait()


if __name__ == "__main__":
    with tempfile.TemporaryDirectory() as tmp:
        home = Path(tmp)
        sites = [backend(home, n + ".localhost") for n in ("first", "second")]
        try:
            data = measure(home, sites)
            times = {k: statistics.median(v) for k, v in data["samples_ms"].items()}
            print(times, "overhead ms", times["router"] - times["direct"], "peak MiB", data["peak_mib"], flush=True)
            data["idle_cpu_percent_upper"] = measure(home, sites, idle=True)
            print("Idle CPU incl. startup and exit (%)", data["idle_cpu_percent_upper"])
            (ROOT / "target/router.json").write_text(json.dumps(data))
        finally:
            for site, _ in sites:
                site.shutdown()
                site.server_close()
