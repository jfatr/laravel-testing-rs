"""Serve versioned bank logos from a disposable Laravel public directory."""

from contextlib import closing
import http.client
import os
from pathlib import Path
import tempfile
import unittest

from verify import ports, ready, serve


class BankLogosTest(unittest.TestCase):
    def test_public_bank_artwork(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work).resolve()
            logos = root / "public/images/banks"
            logos.mkdir(parents=True)
            data = b'<svg xmlns="http://www.w3.org/2000/svg"></svg>'
            (logos / "bank-1.svg").write_bytes(data)
            (logos / "other.svg").symlink_to(logos / "bank-1.svg")
            # Exercise the real router. The miniature application returns 404
            # for any request which reaches the Laravel bootstrap.
            router = Path(__file__).with_name("router.php").resolve()
            (root / "vendor").mkdir()
            (root / "vendor/autoload.php").write_text("<?php http_response_code(404); exit;")
            port = ports()[0]

            def request(path, method="GET"):
                with closing(http.client.HTTPConnection("127.0.0.1", int(port), timeout=4)) as client:
                    client.request(method, path)
                    response = client.getresponse()
                    return response.status, response.getheader("Content-Type"), response.read()

            with serve(["php", "-S", f"127.0.0.1:{port}", router], root,
                       dict(os.environ, APP_ENV="testing"), root / "server.log") as server:
                ready(server, lambda: request("/")[0] == 404)
                logo = "/images/banks/bank-1.svg"
                self.assertEqual(request(logo + "?v=1"), (200, "image/svg+xml", data))
                self.assertEqual(request(logo, "HEAD"), (200, "image/svg+xml", b""))
                self.assertEqual(request(logo, "POST")[0], 404)
                for path in ("/images/banks/other.svg", "/images/banks/absent.svg", "/api/v2/banks"):
                    self.assertEqual(request(path)[0], 404)
