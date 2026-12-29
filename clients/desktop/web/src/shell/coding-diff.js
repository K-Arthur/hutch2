// Pure transforms for real Git diffs and check results.

export function changeGlyph(change) {
  if (change === "added" || change === "untracked") return "+";
  if (change === "deleted") return "−";
  return "~";
}

export function changeWord(change) {
  if (change === "untracked") return "New file";
  if (change === "added") return "Added";
  if (change === "deleted") return "Deleted";
  if (change === "renamed") return "Renamed";
  if (change === "conflicted") return "Conflict";
  return "Modified";
}

export function parsePatch(patch) {
  const lines = String(patch || "").split("\n");
  const out = [];
  let oldLine = 0;
  let newLine = 0;
  for (let index = 0; index < lines.length; index += 1) {
    const line = lines[index];
    if (line === "" && index === lines.length - 1) continue;
    if (line.startsWith("diff --git ") || line.startsWith("index ") || line.startsWith("--- ") || line.startsWith("+++ ")) {
      continue;
    }
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@(?: (.*))?$/.exec(line);
    if (hunk) {
      oldLine = Number(hunk[1]);
      newLine = Number(hunk[2]);
      out.push({ kind: "hunk", text: line });
      continue;
    }
    if (line.startsWith("\\ No newline")) continue;
    if (line.startsWith("+")) {
      out.push({ kind: "add", oldNo: "", newNo: newLine || "", text: line.slice(1) });
      newLine += 1;
    } else if (line.startsWith("-")) {
      out.push({ kind: "remove", oldNo: oldLine || "", newNo: "", text: line.slice(1) });
      oldLine += 1;
    } else if (line.length > 0 || out.length > 0) {
      out.push({ kind: "context", oldNo: oldLine || "", newNo: newLine || "", text: line.startsWith(" ") ? line.slice(1) : line });
      oldLine += 1;
      newLine += 1;
    }
  }
  return out;
}

export function changesPayload(payload) {
  const files = Array.isArray(payload?.files) ? payload.files : [];
  return {
    isRepo: Boolean(payload?.is_repo),
    branch: payload?.branch || "",
    head: payload?.head || "",
    ahead: payload?.ahead || 0,
    behind: payload?.behind || 0,
    clean: payload?.clean !== false,
    outsideEdits: Boolean(payload?.outside_edits),
    files: files.map((file) => ({
      path: file.path || "",
      change: file.change || "modified",
      glyph: changeGlyph(file.change),
      word: changeWord(file.change),
      added: Number(file.added || 0),
      removed: Number(file.removed || 0),
      patch: file.patch || "",
      lines: parsePatch(file.patch || ""),
      outsideChange: Boolean(file.outside_change),
    })),
  };
}

export function changesSummary(changes) {
  const files = changes?.files || [];
  const added = files.reduce((total, file) => total + file.added, 0);
  const removed = files.reduce((total, file) => total + file.removed, 0);
  const outside = files.filter((file) => file.outsideChange).length;
  return { files: files.length, added, removed, outside };
}

export function checksSummary(checks) {
  const results = Array.isArray(checks?.results) ? checks.results : [];
  const passed = results.filter((item) => item.passed).length;
  const failed = results.length - passed;
  return { results, passed, failed, allPassed: Boolean(checks?.passed) };
}

export function checkLabel(result) {
  const command = Array.isArray(result.command) ? result.command.join(" ") : "";
  const kind = result.kind || "check";
  const name = command.split(/\s+/).slice(0, 2).join(" ") || kind;
  return { kind, name, command, passed: Boolean(result.passed), exitCode: result.exit_code, output: result.output_tail || "" };
}
