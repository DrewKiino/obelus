function modeChange(file) {
  if (!file.oldMode || !file.newMode || file.oldMode === file.newMode) return null;
  return `Mode ${file.oldMode} → ${file.newMode}`;
}

function changeSaying(file) {
  const change = file.change;
  switch (change.kind) {
    case "added":
      return file.newMode ? `New file · mode ${file.newMode}` : "New file";
    case "deleted":
      return file.oldMode ? `Deleted file · was mode ${file.oldMode}` : "Deleted file";
    case "renamed":
      return `Renamed from ${file.oldPath} · ${change.similarity}% similar`;
    case "copied":
      return `Copied from ${file.oldPath} · ${change.similarity}% similar`;
    case "typeChanged":
      return "File type changed";
    case "submodule":
      return "Submodule · the commit it points to changed";
    case "conflicted":
      return "Conflicted";
    default:
      return null;
  }
}

export function noticeOf(file) {
  const parts = [changeSaying(file), file.binary ? "Binary file" : null];
  if (file.change.kind !== "added" && file.change.kind !== "deleted") parts.push(modeChange(file));
  const shown = parts.filter(Boolean);
  return shown.length ? shown.join(" · ") : null;
}
