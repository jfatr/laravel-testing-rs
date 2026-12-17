"""Run a translated Browser case in a disposable copy of a local Flesip checkout."""

import base64
import contextlib
import json
import os
from pathlib import Path
import secrets
import shutil
import signal
import socket
import subprocess
import tempfile
import time

from frontend import copy_dependencies, copy_tree, build_frontend, start_command, frontend_slot, warm_route

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[1]

# A diagnosis may change a Page Object in the temporary tree only.
# Keep the test sources intact so report.py can pair the exact rows.
PAGE_FIXES = {
    "desk-heading": "tests/Browser/Desk/DeskHomeTest.php",
    "provider-menu": "tests/Browser/Advisor/Contacts/CreateContactTest.php",
    "notice-search": "tests/Browser/Advisor/Notifications/ListNotificationMessagesTest.php",
}


NOTIFICATION_FILES = {
    "tests/Browser/Advisor/Notifications/" + name + "NotificationMessageTest.php"
    for name in ("Create", "Delete", "Edit", "View")
} | {"tests/Browser/Desk/DeskNotificationAudienceFiltersTest.php"}


def page_fix_files(fixes, group):
    files = {PAGE_FIXES[name] for name in fixes}
    if group and any(Path(path).parts[2] != group for path in files):
        raise ValueError("Selected Page Object is outside the batch group")
    return files


def ports():
    with contextlib.ExitStack() as stack:
        sockets = [stack.enter_context(socket.socket()) for _ in range(4)]
        for sock in sockets:
            sock.bind(("127.0.0.1", 0))
        return [str(sock.getsockname()[1]) for sock in sockets]


@contextlib.contextmanager
def serve(command, cwd, env, log):
    with log.open("ab") as stream:
        process = subprocess.Popen(command, cwd=cwd, env=env, stdout=stream,
                                   stderr=subprocess.STDOUT, start_new_session=True)
        try:
            yield process
        finally:
            if process.poll() is None:
                os.killpg(process.pid, signal.SIGTERM)
                try:
                    process.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    os.killpg(process.pid, signal.SIGKILL)
                    process.wait()


def ready(process, check, timeout=120):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise RuntimeError(f"{process.args[0]} stopped during setup")
        try:
            if check():
                return
        except OSError:
            pass
        time.sleep(0.25)
    raise RuntimeError(f"{process.args[0]} did not become ready")


def prepare_upload_fixture(backend, lab):
    source = (backend / "tests/Support/Fakes/Expense/FakeVaporUploads.php").read_text()
    reset = "Storage::fake('s3');"
    if source.count(reset) != 1:
        raise RuntimeError("Unexpected Flesip upload fixture")
    # Keep the original CLI reset. Each HTTP request mounts the same local disk.
    (lab / "http-uploads.php").write_text(source.replace(reset, "Storage::persistentFake('s3');"))


def copy_project(source, project, *, browser=True):
    project.mkdir()
    for name in ("package.json", "pnpm-workspace.yaml", "pnpm-lock.yaml"):
        shutil.copyfile(source / name, project / name)
    for name in ("backend", "frontend"):
        excludes = [".env*", "node_modules", ".next", ".next-webpack", ".turbo", ".git", "coverage", "*.tsbuildinfo",
                    "vendor", "bootstrap/cache/*.php", "storage/*", "*.sqlite*", "*.rdb"]
        subprocess.run(["rsync", "-a", *("--exclude=" + e for e in excludes),
                        f"{source / name}/", f"{project / name}/"], check=True)
    if browser:
        copy_dependencies(source, project)
    for name in ("app", "logs", "framework/testing", "framework/sessions", "framework/views", "framework/cache/data"):
        (project / "backend/storage" / name).mkdir(parents=True, exist_ok=True)
    copy_tree(source / "backend/vendor", project / "backend/vendor")


def verify(source, lab, stack, mode, group=None, previous=None, retry=None,
           task_fix=False, face_module=False, employees_empty=False,
           payroll_actions=False, pos_open_till=False, only=None, entity_assignments=False, item_rows=False,
           remittance_payrolls=False, page_fixes=(), notification_module=False):
    project = lab / "project"
    browser = mode not in ("--numbering", "--user-features")
    if browser:
        stack.enter_context(frontend_slot(ROOT))
    copy_project(source, project, browser=browser)
    backend = project / "backend"
    for enabled, filename in (*((True, name + ".patch") for name in page_fixes),
                              (notification_module, "notification-module.patch"),
                              (remittance_payrolls, "remittance-payrolls.patch"),
                              (task_fix, "task-filter.patch"), (employees_empty, "employees-empty.patch"),
                              (payroll_actions, "payroll-actions.patch"), (pos_open_till, "pos-open-till.patch"),
                              (entity_assignments, "entity-assignments.patch"), (item_rows, "item-rows.patch")):
        if enabled:
            print(f"Applying isolated {filename}", flush=True)
            subprocess.run(["patch", "-F", "0", "-p1", "-i", HERE / filename],
                           cwd=backend, check=True, stdin=subprocess.DEVNULL)
    frontend = project / "frontend"
    pg, redis, web, api = ports()
    origin = f"http://localhost:{web}"
    url = f"http://127.0.0.1:{api}"
    tools = os.environ["PATH"]
    if not shutil.which("initdb") and shutil.which("psql"):
        tools = f"{Path(shutil.which('psql')).resolve().parent}:{tools}"
    base = {"HOME": str(Path.home()), "PATH": tools, "LANG": "en_US.UTF-8"}
    helpers = str(backend / "tests/Pest.php")
    if mode == "--batch":
        prepare_upload_fixture(backend, lab)
        helpers += os.pathsep + str(backend / "tests/Support/Fakes/NumberingSequence/FakeNumberingSequenceCounterService.php")
        helpers += os.pathsep + str(backend / "tests/Support/Fakes/AeatBatch/FakeAeatNotifyService.php")
        from batch import compile_cases, restrict_sources, select_cases
        files = NOTIFICATION_FILES if notification_module else page_fix_files(page_fixes, group) or None
        if face_module or payroll_actions:
            files = {"tests/Browser/Invoices/FacturaeFaceTest.php"} if face_module else {
                "tests/Browser/Payrolls/" + name + "Test.php" for name in (
                    "CreatePayslipRemittance", "EditPayslip", "MarkPayslipPaid", "ViewPayslipDocument"
                )
            }
        if remittance_payrolls:
            files = {"tests/Browser/Remittances/" + name + "Test.php" for name in (
                "CreateRemittance", "CreateRemittanceHeader", "DuplicatePeriodRemittance", "EditRemittance"
            )}
        if entity_assignments:
            files = {"tests/Browser/Entities/EntityPeopleTest.php"}
        if pos_open_till:
            # Restrict the setup change to sales that select products immediately.
            files = {"tests/Browser/Pos/" + name + "Test.php" for name in (
                "EmitPosSale", "PosCart", "PosItemStock", "PosSalesHistory", "PosSimplifiedLimit", "PosVariantPicker"
            )}
        compiled = compile_cases(ROOT, backend, dict(base, LARAVEL_TEST_BROWSER_HELPERS=helpers,
                                                      LARAVEL_TEST_BROWSER_ROLES=str(HERE / "browser_roles.rs"),
                                                      LARAVEL_TEST_ROLE_MODELS="before", CARGO_PROFILE_DEV_DEBUG="0",
                                                      CARGO_INCREMENTAL="0", PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD="1",
                                                      LARAVEL_TEST_PAGES=str(backend / "tests/Browser/Support")), group,
                                 retry=retry if not previous else None, files=restrict_sources(files, only))
        compiled = select_cases(compiled, previous, retry)
    pgdata = lab / "pg"
    run = lambda command: subprocess.run(command, env=base, cwd=lab, check=True, stdout=subprocess.DEVNULL)
    password = secrets.token_hex(24)
    pwfile = lab / "pg-password"
    pwfile.write_text(password + "\n")
    run(["initdb", "-D", pgdata, "-U", "tester", "--auth-host=scram-sha-256", "--auth-local=trust", f"--pwfile={pwfile}", "--no-locale", "-E", "UTF8"])
    run(["pg_ctl", "-D", pgdata, "-l", lab / "postgres.log", "-o",
         f"-h 127.0.0.1 -k '' -p {pg}", "-w", "start"])
    stack.callback(run, ["pg_ctl", "-D", pgdata, "-m", "fast", "-w", "stop"])
    base["PGPASSWORD"] = password
    run(["createdb", "-h", "127.0.0.1", "-U", "tester", "-p", pg, "flesip_testing"])
    del base["PGPASSWORD"]
    cache = serve(["redis-server", "--bind", "127.0.0.1", "--port", redis, "--save", ""],
                  lab, base, lab / "redis.log")
    ready(stack.enter_context(cache), lambda: subprocess.run(
        ["redis-cli", "-p", redis, "ping"], capture_output=True).stdout.strip() == b"PONG")
    env = dict(base, APP_ENV="testing", APP_URL=url,
               APP_KEY="base64:" + base64.b64encode(secrets.token_bytes(32)).decode(),
               APP_DEBUG="false", APP_BASE_PATH=str(backend), PGPORT=pg, DB_CONNECTION="pgsql",
               DB_HOST="127.0.0.1", DB_PORT=pg, DB_DATABASE="flesip_testing", DB_USERNAME="tester",
               DB_PASSWORD=password, REDIS_HOST="127.0.0.1", REDIS_PORT=redis, REDIS_DB="2", REDIS_CACHE_DB="3",
               BCRYPT_ROUNDS="4", CACHE_STORE="redis", QUEUE_CONNECTION="redis", MAIL_MAILER="array",
               FILESYSTEM_DISK="local", PENNANT_STORE="array", SESSION_DRIVER="cookie",
               SANCTUM_STATEFUL_DOMAINS=f"127.0.0.1:{web},127.0.0.1:{api},localhost:{web}",
               APP_FAKER_LOCALE="es_ES", LOG_CHANNEL="single", FRONTEND_URL=origin,
               FLESIP_TEST_BACKEND=str(backend), FLESIP_TEST_PGDATA=str(pgdata),
               FLESIP_FIXTURE_PASSWORD="Aa1!" + secrets.token_hex(20))
    subprocess.run(["php", "-d", "memory_limit=2G", HERE / "prepare.php"], cwd=backend, env=env, check=True)
    if not browser:
        script = "test-numbering.php" if mode == "--numbering" else "test-user-features.php"
        subprocess.run(["php", HERE / script], cwd=backend, env=env, check=True)
        return
    # Project tests change the catalog through the Pest.php group hook.
    # Clone the seeded database before the first case to isolate those writes.
    subprocess.run(["createdb", "-h", "127.0.0.1", "-U", "tester", "-p", pg,
                    "-T", "flesip_testing", "flesip_projects_testing"],
                   env=dict(base, PGPASSWORD=password), cwd=lab, check=True)
    web_env = dict(base, NEXT_BACKEND_URL=url, NEXTAUTH_URL=origin, NEXTAUTH_SECRET=secrets.token_hex(32),
                   NEXT_PUBLIC_API_VERSION="v2", NEXT_TELEMETRY_DISABLED="1", INVOICE_HOST=origin)
    build_frontend(frontend, web_env)
    frontend_stack = stack.enter_context(contextlib.ExitStack())
    paths = ["/api/auth/csrf", "/auth/login"]
    if mode == "--batch":
        paths.append("/dashboard")

    def start_frontend():
        frontend_stack.close()
        server = serve(start_command(web), frontend, web_env, lab / "next.log")
        process = frontend_stack.enter_context(server)
        for path in paths:
            def check_route(path=path):
                status = warm_route(origin, path)
                print(f"Next.js production readiness {path} HTTP {status}", flush=True)
                return True
            ready(process, check_route)

    def select_host(platform):
        if platform:
            web_env["SUPER_ADMIN_HOST"] = "localhost"
        else:
            web_env.pop("SUPER_ADMIN_HOST", None)
        start_frontend()

    start_frontend()
    driver = lab / "driver"
    driver.mkdir()
    (driver / "node").symlink_to(shutil.which("node"))
    (driver / "package").symlink_to(ROOT / "baseline/node_modules/playwright-core", target_is_directory=True)
    config = lab / "config.toml"
    config.write_text('[testing]\nbackend="php"\nworkers=1\n[php]\npath=' + json.dumps(str(backend)) +
                      '\nrouter=' + json.dumps(str(HERE / 'router.php')) + '\n')
    env.update(LARAVEL_TEST_BROWSER_HELPERS=helpers, UNIT_BOOTSTRAP=str(HERE / "bootstrap.php"), PEST_PHP_PORT=api, PEST_FRONTEND_URL=origin,
               PEST_SCREENSHOTS_DIR=str(lab / "screenshots"), PLAYWRIGHT_DRIVER_PATH=str(driver),
               PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD="1", LARAVEL_TEST_CONFIG=str(config),
               LARAVEL_TEST_BROWSER_ROLES=str(HERE / "browser_roles.rs"), LARAVEL_TEST_ROLE_MODELS="before",
               LARAVEL_TEST_PAGES=str(backend / "tests/Browser/Support"), CARGO_PROFILE_DEV_DEBUG="0")
    if mode == "--batch":
        # The original Account tests check the known synthetic initial
        # password produced by Flesip's testing factory before opening the form.
        env["FLESIP_FIXTURE_PASSWORD"] = subprocess.check_output(
            ["php", "-r", r'require "vendor/autoload.php"; echo \App\Services\General\Fabrication\User\UserFabricationService::DEFAULT_PASSWORD;'],
            cwd=backend, env=env, text=True)
        from run_cases import run_cases
        if face_module:
            print("Testing the FACe file with the optional submission module enabled", flush=True)
            env["FLESIP_TEST_FACE_MODULE"] = "1"
        patched = any((page_fixes, notification_module, task_fix, face_module, employees_empty, payroll_actions, pos_open_till,
                       entity_assignments, item_rows, remittance_payrolls))
        return run_cases(ROOT, lab, env, compiled, patched=patched,
                         restart_frontend=start_frontend, select_host=select_host)
    cases = [backend / "tests/Browser/Contacts/EmptyContactsListTest.php", HERE / "Roles.php"]
    if mode == "--models":
        cases = [HERE / "ModelRoles.php"]
    elif mode:
        vocabulary = backend / "tests/Browser/Projects/ProjectVocabularyTest.php"
        if mode == "--projects-with-fix":
            # This seeder assigns the legal activity even for a non-legal
            # company. Only change the fixture in the disposable test copy.
            print("Applying isolated ProjectVocabulary fixture patch", flush=True)
            subprocess.run(["patch", "-F", "0", "-p1", "-i", HERE / "project-vocabulary.patch"],
                           cwd=backend, check=True, stdin=subprocess.DEVNULL)
        cases = [vocabulary]
    for case in cases:
        group = case.parent.name
        env.update(FLESIP_TEST_GROUP=group, CACHE_PREFIX=f"fixture-{group}-",
                   DB_DATABASE="flesip_projects_testing" if group == "Projects" else "flesip_testing")
        print(f"Verifying {case.name}", flush=True)
        suite = "flesip_" + secrets.token_hex(6)
        output = ROOT / "tests" / (suite + ".rs")
        stack.callback(output.unlink, missing_ok=True)
        stack.callback(Path(str(output) + ".json").unlink, missing_ok=True)
        subprocess.run(["php", "-d", "memory_limit=1G", "migration/migrate.php", case, output],
                       cwd=ROOT, env=env, check=True, stdout=subprocess.DEVNULL)
        subprocess.run(["cargo", "test", "--locked", "--test", suite, "--", "--test-threads=1"],
                       cwd=ROOT, env=env, check=True, timeout=360)


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("checkout", type=Path)
    options = parser.add_mutually_exclusive_group()
    for flag in ("--projects", "--projects-with-fix", "--models", "--numbering", "--user-features"):
        options.add_argument(flag, dest="mode", action="store_const", const=flag)
    options.add_argument("--batch", metavar="GROUP", nargs="?", const="", help="Run generated rows, optionally in one Browser directory")
    parser.add_argument("--only-file", action="append", metavar="FILE", help="Limit a batch to a backend-relative test path, repeatable")
    parser.add_argument("--new-since", type=Path, help="Include rows absent from a previous combined .rs.json manifest")
    parser.add_argument("--retry", type=Path, help="Include failures from a previous JSONL report")
    parser.add_argument("--task-filter-fix", action="store_true", help="Patch only the disposable Advisor backend")
    parser.add_argument("--face-module", action="store_true", help="Run the FACe file with the test module available")
    parser.add_argument("--employees-empty", action="store_true", help="Update the empty Employees table label in the disposable Page Object")
    parser.add_argument("--payroll-actions", action="store_true", help="Test the current payroll row actions in a disposable copy")
    parser.add_argument("--pos-open-till", action="store_true", help="Open the till and use invoice cancellation fields in the disposable sales fixture")
    parser.add_argument("--entity-assignments", action="store_true", help="Wait for branch assignments in the disposable people list")
    parser.add_argument("--item-rows", action="store_true", help="Exclude detail rows in the disposable invoice, quote and delivery note Page Objects")
    parser.add_argument("--remittance-payrolls", action="store_true",
                        help="Use the payrolls fixture before opening the disposable remittance form")
    parser.add_argument("--notification-module", action="store_true",
                        help="Contract the notification module for the disposable advisor fixture")
    parser.add_argument("--page-fix", choices=PAGE_FIXES, action="append", default=[],
                        help="Test an updated Page Object in the disposable tree only, repeatable")
    args = parser.parse_args()
    if args.notification_module and (args.batch != "" or args.item_rows or args.page_fix):
        parser.error("--notification-module requires --batch without a group or other fixture changes")
    if args.page_fix:
        if args.batch is None or any((args.task_filter_fix, args.face_module, args.employees_empty,
                args.payroll_actions, args.pos_open_till, args.entity_assignments, args.item_rows,
                args.remittance_payrolls)):
            parser.error("--page-fix requires --batch without other fixture changes")
        args.page_fix = sorted(set(args.page_fix))
        try:
            page_fix_files(args.page_fix, args.batch)
        except ValueError as error:
            parser.error(str(error))
    if args.remittance_payrolls and args.batch != "Remittances":
        parser.error("--remittance-payrolls requires --batch Remittances")
    if args.item_rows and args.batch not in ("", "DeliveryNotes", "Invoices", "Quotes", "RecurringInvoices", "SimplifiedInvoices"):
        parser.error("--item-rows requires --batch for invoices, quotes or delivery notes")
    if args.entity_assignments and args.batch != "Entities":
        parser.error("--entity-assignments requires --batch Entities")
    if args.only_file and args.batch is None:
        parser.error("--only-file requires --batch")
    if args.pos_open_till and args.batch != "Pos":
        parser.error("--pos-open-till requires --batch Pos")
    if args.payroll_actions and args.batch != "Payrolls":
        parser.error("--payroll-actions requires --batch Payrolls")
    if args.employees_empty and args.batch != "Hr":
        parser.error("--employees-empty requires --batch Hr")
    if args.face_module and args.batch != "Invoices":
        parser.error("--face-module requires --batch Invoices")
    if args.task_filter_fix and args.batch != "Advisor":
        parser.error("--task-filter-fix requires --batch Advisor")
    if (args.new_since or args.retry) and args.batch is None:
        parser.error("--new-since and --retry require --batch")
    with tempfile.TemporaryDirectory(prefix="flesip-") as directory, contextlib.ExitStack() as cleanup:
        verify(args.checkout.resolve(strict=True), Path(directory).resolve(), cleanup,
               "--batch" if args.batch is not None else args.mode,
               group=args.batch, previous=args.new_since, retry=args.retry, only=args.only_file,
               task_fix=args.task_filter_fix, face_module=args.face_module,
               employees_empty=args.employees_empty, payroll_actions=args.payroll_actions,
               pos_open_till=args.pos_open_till, entity_assignments=args.entity_assignments, item_rows=args.item_rows,
               remittance_payrolls=args.remittance_payrolls, page_fixes=args.page_fix,
               notification_module=args.notification_module)
