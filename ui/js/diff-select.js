export const isSelectable = (row) => row.kind === "line" && (row.lineKind === "added" || row.lineKind === "deleted");

const hunkId = (view, hunk) => `${view}:${hunk}`;

export function lineSelection({ changed }) {
  let picked = new Map();
  let anchor = null;

  function pickedIn(view, hunk) {
    const id = hunkId(view, hunk);
    if (!picked.has(id)) picked.set(id, { view, hunk, lines: new Map() });
    return picked.get(id);
  }

  function click(view, row, { extend, toggle }, rowsOfHunk) {
    if (!isSelectable(row)) return;
    const id = hunkId(view, row.hunk);
    if (extend && anchor && anchor.id === id) {
      const low = Math.min(anchor.row, row.row);
      const high = Math.max(anchor.row, row.row);
      const held = pickedIn(view, row.hunk);
      for (const between of rowsOfHunk()) if (isSelectable(between) && between.row >= low && between.row <= high) held.lines.set(between.line, between.row);
    } else if (toggle) {
      const held = pickedIn(view, row.hunk);
      if (held.lines.has(row.line)) held.lines.delete(row.line);
      else held.lines.set(row.line, row.row);
      if (!held.lines.size) picked.delete(id);
      anchor = { id, row: row.row };
    } else {
      const only = picked.get(id);
      const isOnlyThis = picked.size === 1 && only?.lines.size === 1 && only.lines.has(row.line);
      picked = new Map();
      if (!isOnlyThis) pickedIn(view, row.hunk).lines.set(row.line, row.row);
      anchor = isOnlyThis ? null : { id, row: row.row };
    }
    changed();
  }

  const isPicked = (view, row) => picked.get(hunkId(view, row.hunk))?.lines.has(row.line) ?? false;
  const linesIn = (view, hunk) => [...(picked.get(hunkId(view, hunk))?.lines.keys() ?? [])];

  function clear() {
    if (!picked.size) return;
    picked = new Map();
    anchor = null;
    changed();
  }

  return { click, isPicked, linesIn, clear };
}
