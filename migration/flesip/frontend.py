"""Isolated Next.js workspace and loopback route probes for Flesip."""
import contextlib
import fcntl
import http.client
import json
import re
import shutil
import subprocess
import sys
import urllib.parse


@contextlib.contextmanager
def frontend_slot(root):
    # One Next.js server per checkout, including across independent invocations.
    directory = root / "local-results/browser"
    directory.mkdir(parents=True, exist_ok=True)
    with (directory / "frontend.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        yield


def copy_tree(source, target):
    if sys.platform == "darwin" and subprocess.run(["cp", "-cR", source, target]).returncode == 0:
        return
    shutil.copytree(source, target, symlinks=True, dirs_exist_ok=True)


def copy_dependencies(source, project):
    # Turbopack resolves pnpm links relative to the monorepo root. Clone
    # their targets too, preserving the workspace's relative layout.
    for name in ("packages", "node_modules", "frontend/node_modules"):
        copy_tree(source / name, project / name)
    for name in ("frontend/node_modules/next/dist/bin/next", "frontend/node_modules/@flesip/shared"):
        if not (project / name).resolve(strict=True).is_relative_to(project.resolve()):
            raise RuntimeError(f"Dependency outside disposable workspace: {name}")


def build_frontend(frontend, env):
    # The backend port is baked into the production rewrite. A new lab
    # must build once with its own URL, before starting any test worker.
    # Invoke installed tools directly. Running pnpm scripts can trigger
    # installation for unrelated workspaces outside this partial copy.
    commands = []
    # The footer activates a second catalog lazily after a language change.
    for language in ("es", "en"):
        catalog = frontend / "src/locales" / language / "messages.ts"
        source = catalog.with_suffix(".po")
        if not catalog.is_file() or (source.is_file() and source.stat().st_mtime_ns > catalog.stat().st_mtime_ns):
            commands.append(["node", "node_modules/@lingui/cli/dist/lingui.js", "compile", "--typescript", "--workers", "1"])
            break
    commands.extend([
        ["node", "node_modules/postcss-cli/index.js", "src/theme/styles/index.css",
         "-o", "public/styles/globals.css", "--config", "postcss.build"],
        ["node", "scripts/copy-pdfjs-assets.mjs"],
        ["node", "node_modules/next/dist/bin/next", "build", "--turbopack"],
    ])
    for command in commands:
        subprocess.run(command, cwd=frontend, env=env, check=True, timeout=1200)
    check_build(frontend, env["NEXT_BACKEND_URL"])


def check_build(frontend, backend):
    output = frontend / ".next"
    routes = json.loads((output / "routes-manifest.json").read_text())
    rewrites = routes["rewrites"]
    rules = rewrites if isinstance(rewrites, list) else [rule for group in rewrites.values() for rule in group]
    i18n = routes.get("i18n") or {}
    locales = i18n.get("locales", [])
    sources = {"/flesip/api/:path*"}
    if locales:
        sources.add("/:nextInternalLocale(" + "|".join(locales) + ")/flesip/api/:path*")
    targets = [rule["destination"] for rule in rules if rule["source"] in sources]
    if targets != [backend + "/api/:path*"]:
        raise RuntimeError("Next.js build does not target the disposable Laravel server")
    pages = json.loads((output / "server/pages-manifest.json").read_text())
    for route in ("/auth/login", "/dashboard", "/api/auth/[...nextauth]"):
        # Static pages are emitted per locale. API and server-rendered
        # pages keep their unprefixed keys in the same manifest.
        key = route
        if key not in pages and i18n.get("defaultLocale") and not route.startswith("/api/"):
            key = "/" + i18n["defaultLocale"] + route
        if key not in pages or not (output / "server" / pages[key]).is_file():
            raise RuntimeError(f"Missing compiled Next.js route: {route}")
    print("Verified production pages and isolated Laravel rewrite", flush=True)


def start_command(port):
    return ["node", "node_modules/next/dist/bin/next", "start", "-H", "localhost", "-p", port]


def page_routes(lab, case):
    pages = lab / "project/frontend/src/pages"
    for route in case.get("frontend_routes", []):
        if not re.fullmatch(r"/(?!api(?:/|$))[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)*", route):
            continue
        for suffix in (".tsx", "/index.tsx"):
            path = pages / (route[1:] + suffix)
            if path.is_file() and path.resolve().is_relative_to(pages.resolve()):
                yield route
                break


def warm_route(origin, path):
    # No cookies or redirect following. Protected pages can redirect to login.
    url = urllib.parse.urlsplit(origin)
    if url.scheme != "http" or url.hostname not in ("localhost", "127.0.0.1") or not url.port:
        raise ValueError("Expected disposable frontend origin")
    with contextlib.closing(http.client.HTTPConnection(url.hostname, url.port, timeout=90)) as connection:
        connection.request("GET", path)
        with connection.getresponse() as response:
            if response.status == 200:
                response.read()
            elif path in ("/api/auth/csrf", "/auth/login") or response.status not in (301, 302, 303, 307, 308):
                raise RuntimeError(f"Frontend returned {response.status} for {path}")
            return response.status


def warm_frontend(origin, group, routes=()):
    paths = ["/api/auth/csrf", "/auth/login"]
    if group == "Auth":
        paths.append("/dashboard")
    for path in dict.fromkeys([*paths, *routes]):
        warm_route(origin, path)
