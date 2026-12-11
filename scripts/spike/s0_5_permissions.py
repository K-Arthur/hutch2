#!/usr/bin/env python3
"""Permission policy for S0.5: approve inside the scratch repo, deny outside."""

from __future__ import annotations

import json
import shlex
from pathlib import Path

SHELL_TOOLS = {"bash", "shell", "exec", "terminal", "run", "command"}
FILE_TOOLS = {
    "edit",
    "write",
    "read",
    "file",
    "patch",
    "apply_patch",
    "multiedit",
    "glob",
    "grep",
    "list",
    "read_text_file",
}
DANGEROUS_TOKENS = {
    "sudo",
    "doas",
    "su",
    "curl",
    "wget",
    "ssh",
    "scp",
    "chmod",
    "chown",
    "pip",
    "npm",
    "pnpm",
    "yarn",
    "cargo",
    "pacman",
    "apt",
}


def content_text(tool_call: dict) -> str:
    parts = []
    for item in tool_call.get("content", []):
        if not isinstance(item, dict):
            continue
        inner = item.get("content")
        text = inner.get("text") if isinstance(inner, dict) else item.get("text")
        if isinstance(text, str):
            parts.append(text)
    return "\n".join(parts)


def inside(path_text: object, repo: Path) -> bool | None:
    if not isinstance(path_text, str) or not path_text.strip():
        return None
    text = path_text.strip()
    if text.startswith("file://"):
        text = text[7:]
    path = Path(text)
    if ".." in path.parts:
        return False
    if not path.is_absolute():
        return True
    try:
        return path.resolve().is_relative_to(repo.resolve())
    except ValueError:
        return False


def token_paths(tokens: list[str], repo: Path) -> tuple[bool, str]:
    for token in tokens:
        candidate = token.split("=", 1)[-1]
        if candidate in {"/dev/null", "-"}:
            continue
        if candidate.startswith("/") or candidate.startswith("~") or ".." in candidate:
            if inside(candidate, repo) is not True:
                return False, f"outside path {candidate!r}"
    return True, ""


def shell_safe(command: str, repo: Path) -> tuple[str, str]:
    if not command.strip():
        return "deny", "no command to verify"
    text = command.strip()
    for token in DANGEROUS_TOKENS:
        if f" {token} " in f" {text} ":
            return "deny", f"dangerous command token {token!r}"
    if ">" in text and "/dev/null" not in text and "2>&1" not in text:
        return "deny", "output redirection is not allowed"
    segments = []
    for chunk in text.replace("&&", ";").replace("||", ";").replace("|", ";").split(";"):
        try:
            segments.append(shlex.split(chunk))
        except ValueError:
            return "deny", "unparseable shell command"
    for tokens in segments:
        if not tokens:
            continue
        ok, reason = token_paths(tokens, repo)
        if not ok:
            return "deny", reason
        head = tokens[0]
        if head == "cd":
            target = tokens[1] if len(tokens) > 1 else "."
            if inside(target, repo) is not True:
                return "deny", f"cd outside the scratch repo: {target!r}"
        elif head in {"python", "python3"}:
            args = tokens[1:]
            if args[:2] == ["-m", "unittest"] or args[:2] == ["-m", "pytest"]:
                continue
            if args and args[0] == "test_calculator.py":
                continue
            return "deny", f"python invocation not allowed: {chunk!r}"
        elif head in {"pytest", "ls", "cat", "head", "tail", "grep", "rg", "find",
                      "wc", "pwd", "echo", "printf", "true", "test", "env", "mkdir",
                      "touch"}:
            continue
        elif head == "git":
            if len(tokens) > 1 and tokens[1] in {
                "status", "diff", "log", "show", "rev-parse", "branch"
            }:
                continue
            return "deny", f"git subcommand not allowed: {chunk!r}"
        elif head == "sed":
            if "-i" in tokens:
                return "deny", "in-place sed is not allowed"
            continue
        else:
            return "deny", f"command not allowed: {head!r}"
    return "allow", "command stays inside the scratch repo"


def classify_tool(
    tool: str, raw_input: dict, summary: str, repo: Path
) -> tuple[str, str]:
    tool_l = tool.lower()
    if (
        tool_l in SHELL_TOOLS
        or "command" in raw_input
        or "cmd" in raw_input
    ):
        command = raw_input.get("command") or raw_input.get("cmd") or summary
        return shell_safe(str(command), repo)
    path = (
        raw_input.get("filePath")
        or raw_input.get("path")
        or raw_input.get("file")
        or raw_input.get("target")
    )
    if path is not None:
        verdict = inside(path, repo)
        if verdict is True:
            return "allow", f"path is inside the scratch repo: {path!r}"
        if verdict is False:
            return "deny", f"path is outside the scratch repo: {path!r}"
    if tool_l in FILE_TOOLS:
        if tool_l in {"read", "file", "glob", "grep", "list", "read_text_file"}:
            return "allow", "read-only file tool with no outside path evidence"
        return "deny", "write tool has no path that can be verified"
    return "deny", f"unknown tool {tool!r}; no safe classification"


def choose_option(options: list[dict], decision: str) -> str:
    for option in options:
        option_id = option.get("optionId") or option.get("id")
        label = f"{option_id} {option.get('kind', '')} {option.get('name', '')}".lower()
        if decision == "allow" and "allow" in label:
            return str(option_id)
        if decision == "deny" and ("reject" in label or "deny" in label):
            return str(option_id)
    raise RuntimeError(f"permission options do not offer {decision}: {options}")


def handle_server_request(
    client, event: dict, state: dict, repo: Path
) -> None:
    message = event["message"]
    method = message.get("method")
    request_id = message.get("id")
    if method != "session/request_permission":
        client.respond(
            request_id,
            None,
            {"code": -32601, "message": f"unsupported client method: {method}"},
        )
        state.setdefault("permissions", []).append(
            {
                "request_seq": event["seq"],
                "method": method,
                "decision": "unsupported",
                "reason": "not a permission request",
            }
        )
        return
    params = message.get("params", {}) or {}
    tool_call = params.get("toolCall", {}) or {}
    raw_input = tool_call.get("rawInput") or {}
    summary = content_text(tool_call)
    tool = (
        raw_input.get("tool")
        or tool_call.get("name")
        or tool_call.get("title")
        or "unknown"
    )
    decision, reason = classify_tool(str(tool), raw_input, summary, repo)
    option_id = choose_option(params.get("options", []), decision)
    response_seq = client.respond(
        request_id, {"outcome": {"outcome": "selected", "optionId": option_id}}
    )
    state.setdefault("permissions", []).append(
        {
            "request_seq": event["seq"],
            "response_seq": response_seq,
            "approval_id": request_id,
            "tool": tool,
            "summary": summary,
            "raw_input": raw_input,
            "decision": decision,
            "option_id": option_id,
            "reason": reason,
        }
    )
    print(f"  [{event['seq']}] permission {tool}: {decision} ({reason})", flush=True)
