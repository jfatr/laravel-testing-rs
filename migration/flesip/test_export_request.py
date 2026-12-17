"""Check the visibility of in-flight sync exports across fixture processes."""

from pathlib import Path
import select
import subprocess
import tempfile
import unittest


class ExportRequestTest(unittest.TestCase):
    def test_synchronous_export(self):
        with tempfile.TemporaryDirectory() as work:
            base = ["php", "-r"]
            setup = "require $argv[1]; $export=new ExportRequest($argv[2]);"
            args = [Path(__file__).with_name("ExportRequest.php").resolve(), work]
            writer = setup + """
                try {
                    $export->dispatch('POST', '/api/v2/bulk-exports', function () {
                        echo 'started', PHP_EOL;
                        fgets(STDIN);
                        throw new RuntimeException('fixture failure');
                    });
                } catch (RuntimeException $error) {
                    if ($error->getMessage()!=='fixture failure') throw $error;
                }
                echo 'released', PHP_EOL;
                fgets(STDIN);
            """
            reader = setup + """
                $export->beforeQuery('select * from "other_table"');
                $export->dispatch('GET', 'api/v2/bulk-exports', static fn () => null);
                $export->dispatch('POST', 'api/v2/bulk-exports/-actions/record-count', static fn () => null);
                echo 'unrelated', PHP_EOL;
                $export->beforeQuery('select exists(select * from "bulk_exports")');
                echo 'observed', PHP_EOL;
            """

            def line(process):
                self.assertTrue(select.select([process.stdout], [], [], 5)[0])
                return process.stdout.readline().strip()

            with subprocess.Popen([*base, writer, *args], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  bufsize=0) as post:
                try:
                    self.assertEqual(line(post), b"started")
                    with subprocess.Popen([*base, reader, *args], stdout=subprocess.PIPE, bufsize=0) as query:
                        try:
                            self.assertEqual(line(query), b"unrelated")
                            self.assertFalse(select.select([query.stdout], [], [], 0.1)[0])
                            post.stdin.write(b"finish\n")
                            self.assertEqual(line(post), b"released")
                            self.assertEqual(line(query), b"observed")
                            self.assertEqual(query.wait(timeout=5), 0)
                        finally:
                            if query.poll() is None:
                                query.kill()
                    post.stdin.close()
                    self.assertEqual(post.wait(timeout=5), 0)
                finally:
                    if post.poll() is None:
                        post.kill()
