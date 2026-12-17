"""Verify the disposable upload fixture with a fresh Laravel app per request."""

from pathlib import Path
import os
import subprocess
import sys
import tempfile

from verify import ports, prepare_upload_fixture, ready, serve


if __name__ == "__main__":
    backend = Path(sys.argv[1]).resolve()
    with tempfile.TemporaryDirectory() as lab:
        prepare_upload_fixture(backend, Path(lab))
        port = ports()[0]
        with serve(["redis-server", "--bind", "127.0.0.1", "--port", port, "--save", ""],
                   Path(lab), os.environ, Path(lab) / "redis.log") as server:
            ready(server, lambda: subprocess.run(
                ["redis-cli", "-p", port, "ping"], capture_output=True).stdout.strip() == b"PONG")
            for phase in ("download-export", "download-cli", "download-http", "cli", "upload", "read", "payroll-cli", "payroll-http"):
                subprocess.run(["php", Path(__file__).with_name("test-uploads.php"), backend, lab, phase, port],
                               check=True)
    print("Verified accounting exports, frontend PDF downloads, fake upload routing, persistence, payroll PDF converter, job filters and isolated Redis queues across Laravel processes")
