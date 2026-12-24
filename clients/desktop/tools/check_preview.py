#!/usr/bin/env python3
"""Live Desktop proof for inline HTML previews (Feature Batch Phase 3).

Builds the desktop shell, seeds a real workspace with a multi-file local site
(HTML + external CSS + JS DOM update + PNG image + second HTML page + external
link), opens it inside the Files panel selftest, checks the sandbox/loopback
security checks, exercises relative links and Back/Forward/Source, and edits
HTML/CSS/JS on disk to prove debounced live refresh through the watcher.
"""

from __future__ import annotations

import argparse
import json
import os
import struct
import subprocess
import sys
import time
import zlib
from pathlib import Path

from shell_harness import ROOT, SHELL, fresh_dir, hardware, write_evidence

FILE_ID = "att-preview-fixture"
MARKER = "preview-live-edit"

APP_JS = r"""(function () {
  var isSecond = /second\.html$/.test(location.pathname);
  var page = isSecond ? "second" : "index";
  function parentAccess() {
    var dom = "allowed";
    var origin = "allowed";
    try { void parent.document.title; } catch (error) { dom = "blocked"; }
    try { void parent.location.href; } catch (error) { origin = "blocked"; }
    return { dom: dom, origin: origin };
  }
  function report(checks) {
    parent.postMessage({ __hutchPreviewSelftest: 1, page: page, checks: checks }, "*");
  }
  async function collect() {
    var response = await fetch("./index.html");
    var csp = response.headers.get("content-security-policy") || "";
    var localFetch = "blocked";
    try { var data = await fetch("./data.json"); if (data.ok) localFetch = "ok"; } catch (error) {}
    var externalFetch = "blocked";
    try {
      var outcome = await Promise.race([
        fetch("https://example.invalid/leak", { mode: "no-cors" }).then(function () { return "allowed"; }),
        new Promise(function (resolve) { setTimeout(function () { resolve("blocked"); }, 400); })
      ]);
      externalFetch = outcome === "allowed" ? "allowed" : "blocked";
    } catch (error) { externalFetch = "blocked"; }
    var parentChecks = parentAccess();
    var title = document.getElementById("title");
    var target = document.getElementById("js-target");
    var image = document.getElementById("desk");
    var next = document.querySelector("[data-next]");
    report({
      tauri: typeof window.__TAURI__,
      tauriInternals: typeof window.__TAURI_INTERNALS__,
      tauriInvoke: typeof (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke),
      parentAccess: parentChecks.dom,
      parentOrigin: parentChecks.origin,
      csp: csp,
      localFetch: localFetch,
      externalFetch: externalFetch,
      color: getComputedStyle(document.body).color,
      heading: title ? title.textContent : "",
      appText: target ? target.textContent : "",
      imageWidth: image ? image.naturalWidth : 0,
      nextHref: next ? next.getAttribute("href") || "" : ""
    });
  }
  var target = document.getElementById("js-target");
  if (target) target.textContent = "Updated by app.js";
  window.addEventListener("message", function (event) {
    var command = event.data && event.data.__hutchPreviewSelftestCmd;
    if (command === "click-next") {
      var link = document.querySelector("[data-next]");
      if (link) link.click();
    }
    if (command === "click-external") {
      var ext = document.querySelector("[data-external]");
      if (ext) ext.click();
    }
  });
  window.addEventListener("load", function () {
    window.setTimeout(function () { collect(); }, 50);
  });
})();
"""

INDEX_HTML = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Preview fixture</title>
  <link rel="stylesheet" href="style.css">
  <script src="app.js" defer></script>
</head>
<body>
  <h1 id="title">Local fixture</h1>
  <p id="js-target">before script</p>
  <img id="desk" src="desk.png" alt="Desk">
  <a id="next" data-next href="second.html">Second page</a>
  <a id="external" data-external href="https://example.invalid/leak">External</a>
</body>
</html>
"""

SECOND_HTML = """<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <title>Second page</title>
  <link rel="stylesheet" href="style.css">
  <script src="app.js" defer></script>
</head>
<body>
  <h1 id="title">Second page</h1>
  <p id="js-target">before script</p>
  <img id="desk" src="desk.png" alt="Desk">
  <a id="next" data-next href="index.html">First page</a>
  <a id="external" data-external href="https://example.invalid/leak">External</a>
</body>
</html>
"""

STYLE_CSS = "body { color: rgb(15, 23, 42); font-family: sans-serif; }\n#title { color: rgb(37, 99, 235); }\n"


def build() -> None:
    subprocess.run(["cargo", "build", "-p", "hutch-desktop"], cwd=ROOT, check=True)


def make_png(path: Path) -> None:
    width = height = 2
    row = b"\x00" + b"\x22\x5f\xa0" * width
    raw = row * height

    def chunk(tag: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    png = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw))
        + chunk(b"IEND", b"")
    )
    path.write_bytes(png)


def prepare() -> dict:
    root = fresh_dir("hutch-preview-gui")
    app_data = root / "app-data"
    workspace = root / "workspace"
    markers = root / "markers"
    for directory in (app_data, workspace, markers):
        directory.mkdir(parents=True, exist_ok=True)
    (workspace / "index.html").write_text(INDEX_HTML, encoding="utf-8")
    (workspace / "second.html").write_text(SECOND_HTML, encoding="utf-8")
    (workspace / "style.css").write_text(STYLE_CSS, encoding="utf-8")
    (workspace / "app.js").write_text(APP_JS, encoding="utf-8")
    (workspace / "data.json").write_text('{"ok":true}\n', encoding="utf-8")
    make_png(workspace / "desk.png")
    policy = app_data / "policy"
    policy.mkdir(parents=True, exist_ok=True)
    (policy / "policy.json").write_text(
        json.dumps(
            {
                "policy_version": "1.1.0",
                "workspace": str(workspace.resolve()),
                "park_ttl_seconds": 120,
                "barred_classes": ["sign"],
                "allowlists": {"paths": [], "commands": [], "domains": []},
                "caps": {},
                "profile_by_bot": {},
            },
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    attachments = app_data / "attachments"
    attachments.mkdir(parents=True, exist_ok=True)
    (attachments / "attachments.json").write_text(
        json.dumps(
            [
                {
                    "file": {"id": FILE_ID, "name": "index.html"},
                    "path": str((workspace / "index.html").resolve()),
                }
            ],
            indent=2,
        )
        + "\n",
        encoding="utf-8",
    )
    return {"root": root, "app_data": app_data, "workspace": workspace, "markers": markers}


def edit_for_live_reload(workspace: Path) -> None:
    style = workspace / "style.css"
    style.write_text(style.read_text(encoding="utf-8").replace("rgb(15, 23, 42)", "rgb(185, 28, 28)"), encoding="utf-8")
    index = workspace / "index.html"
    index.write_text(index.read_text(encoding="utf-8").replace(">Local fixture<", ">Edited fixture<"), encoding="utf-8")
    app = workspace / "app.js"
    app.write_text(app.read_text(encoding="utf-8").replace("Updated by app.js", "Updated by edited app.js"), encoding="utf-8")


def parse_report(stdout: str) -> dict | None:
    for line in reversed(stdout.splitlines()):
        line = line.strip()
        if not line.startswith("{"):
            continue
        try:
            value = json.loads(line)
        except json.JSONDecodeError:
            continue
        if isinstance(value, dict) and value.get("selftest") == "html-preview":
            return value
    return None


def run_selftest(paths: dict, timeout: float = 120.0) -> dict:
    env = os.environ.copy()
    env.pop("HUTCH_DAEMON_URL", None)
    env.pop("HUTCH_CHANNEL_TOKEN", None)
    env.update(
        {
            "HUTCH_APP_DATA": str(paths["app_data"]),
            "HUTCH_NO_DAEMON_SPAWN": "1",
            "HUTCH_NO_BROWSER": "1",
            "HUTCH_SELFTEST_PREVIEW_FILE_ID": FILE_ID,
            "HUTCH_SELFTEST_SHOT_DIR": str(paths["markers"]),
        }
    )
    command = [str(SHELL), "--selftest", "html-preview", "--app-data", str(paths["app_data"])]
    process = subprocess.Popen(command, cwd=ROOT, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    ready = paths["markers"] / f"{MARKER}.ready"
    go = paths["markers"] / f"{MARKER}.go"
    edited = False
    deadline = time.monotonic() + timeout
    try:
        while process.poll() is None and time.monotonic() < deadline:
            if ready.exists() and not edited:
                edit_for_live_reload(paths["workspace"])
                go.write_text("go", encoding="utf-8")
                edited = True
            time.sleep(0.05)
        if process.poll() is None:
            process.kill()
            raise RuntimeError("html-preview selftest timed out")
        stdout, stderr = process.communicate(timeout=10)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=5)
    report = parse_report(stdout)
    if report is None:
        raise RuntimeError(f"html-preview produced no report; rc={process.returncode}; stderr={stderr[-1200:]}; stdout={stdout[-1200:]}")
    if report.get("passed") is not True:
        raise AssertionError(
            f"html-preview selftest failed: {report.get('steps')[-3:]} details={report.get('details')}"
        )
    if not edited:
        raise AssertionError("selftest finished without requesting the live edit")
    report["exit_code"] = process.returncode
    return report


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    if not args.skip_build:
        build()
    paths = prepare()
    report = run_selftest(paths)
    payload = {
        "date": time.strftime("%Y-%m-%d %H:%M:%S %z"),
        "hardware": hardware(),
        "fixture": {
            "files": ["index.html", "second.html", "style.css", "app.js", "data.json", "desk.png"],
            "workspace": str(paths["workspace"]),
        },
        "report": report,
    }
    write_evidence("html-preview.json", payload)
    print(f"preview: {len(report.get('steps', []))} steps passed; sandbox isolation and live reload proven")
    print("HTML PREVIEW CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"HTML PREVIEW CHECKS FAILED: {error}", file=sys.stderr)
        sys.exit(1)
