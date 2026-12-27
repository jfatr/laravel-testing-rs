"""One fresh test process for a Browser row."""

import os
import re
import signal
import subprocess


def run_one(executable, name, root, env):
    command = [executable, "--exact", name, "--test-threads=1"]
    with subprocess.Popen(command, cwd=root, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, start_new_session=True) as test:
        try:
            output, _ = test.communicate(timeout=240)
        except subprocess.TimeoutExpired:
            os.killpg(test.pid, signal.SIGKILL)
            test.communicate()
            return "timeout", ""
        except BaseException:
            if test.poll() is None:
                os.killpg(test.pid, signal.SIGKILL)
            raise
        if test.returncode == 0:
            if b"test result: ok. 1 passed;" not in output:
                raise RuntimeError(f"No passing test for {name}")
            return "passed", ""
        # Retain short diagnostics without copying app output, HTML or login data.
        lines = output.decode(errors="replace").splitlines()
        # libtest has no runtime ignore. The generated wrapper's expect()
        # prints the concrete Rust Skipped error in Debug format. A normal
        # service error is quoted, even if its message contains "Skipped".
        if (test.returncode == 101 and sum("panicked at " in line for line in lines) == 1
                and "test result: FAILED. 0 passed; 1 failed;" in output.decode(errors="replace")):
            for header, reason in zip(lines, lines[1:]):
                if "panicked at " in header and re.fullmatch(r'Pest case: Skipped\("(?:[^"\\]|\\.)*"\)', reason):
                    return "skipped", reason[:220]
        for i, line in enumerate(lines):
            if "panicked at " in line:
                where = line.split("panicked at ", 1)[1][:150]
                reason = lines[i + 1] if i + 1 < len(lines) else ""
                return "failed", where + " " + reason.splitlines()[0][:220] if reason else where
        return "failed", f"exit {test.returncode}"
