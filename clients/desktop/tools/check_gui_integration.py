#!/usr/bin/env python3
"""Phase 3 GUI integration proof: disconnected, error, connected, provider login
and a live agent task through the desktop webview and the real daemon channel.

Offline cases need no network. The provider connect proof uses a local
Ollama-compatible fixture server; sign-in uses the daemon's real PKCE attempt
without contacting OpenAI because the browser launch is disabled for the test.
"""

from __future__ import annotations

import json
import sys

from channel_harness import base_evidence, build, evidence
from gui_integration_cases import connected_case, offline_cases
from gui_integration_support import ASSERTIONS


def main() -> int:
    """Build, run all GUI integration cases and write the evidence file."""
    build()
    payload = base_evidence()
    payload["scope"] = {
        "daemon": "real hutch-daemon serve on loopback with bearer token",
        "engine": "scripted ACP source for the live task; real supervisor, channel and transcript store",
        "provider_connect": "local Ollama-compatible fixture server; no external network",
        "sign_in": "real daemon ChatGPT PKCE attempt; browser launch disabled by HUTCH_NO_BROWSER=1",
        "network_note": "outbound network is unavailable in this environment; a hosted key live-validation was proven by daemon tests and the GUI error path",
    }
    try:
        payload["offline"] = offline_cases()
        print("offline: disconnected and error states render with Retry")
        payload["connected"] = connected_case()
        print("connected: live daemon, GUI task output, sign-in attempt, invalid key error and local provider persisted")
    finally:
        payload["assertions"] = ASSERTIONS
        evidence("gui-integration.json", payload)
    print(f"{len(ASSERTIONS)} assertions passed")
    print("GUI INTEGRATION CHECKS PASSED")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as error:
        print(f"GUI INTEGRATION CHECKS FAILED: {error}", file=sys.stderr)
        print(json.dumps(ASSERTIONS, indent=2), file=sys.stderr)
        sys.exit(1)
