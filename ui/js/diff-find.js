const isSearchedRow = (row) => row.kind === "line" && row.lineKind !== "noNewline";

function occurrences(text, needle) {
  const found = [];
  const folded = text.toLowerCase();
  const haystack = folded.length === text.length ? folded : text;
  let from = 0;
  while (needle && from <= haystack.length - needle.length) {
    const at = haystack.indexOf(needle, from);
    if (at < 0) break;
    found.push([at, at + needle.length]);
    from = at + needle.length;
  }
  return found;
}

export function findState({ store, changed }) {
  let query = "";
  let matches = [];
  let filesWithMatches = 0;
  let current = -1;
  let byRow = new Map();
  let searching = 0;

  const rowKey = (view, row) => `${view}:${row}`;

  async function search(sections, nextQuery) {
    query = nextQuery;
    const ticket = ++searching;
    const needle = query.toLowerCase();
    if (!needle) {
      matches = [];
      byRow = new Map();
      filesWithMatches = 0;
      current = -1;
      changed();
      return;
    }
    const found = [];
    const files = new Set();
    const nextByRow = new Map();
    for (const section of sections) {
      const rows = await store.everyRow(section.view, section.outline.totalRows);
      if (ticket !== searching) return;
      rows.sort((first, second) => first.row - second.row);
      for (const row of rows) {
        if (!isSearchedRow(row)) continue;
        const ranges = occurrences(row.text, needle);
        if (!ranges.length) continue;
        files.add(`${section.view}:${row.file}`);
        nextByRow.set(rowKey(section.view, row.row), ranges.map((range) => ({ range, order: found.length + ranges.indexOf(range) })));
        for (const range of ranges) found.push({ section, row, range });
      }
    }
    matches = found;
    byRow = nextByRow;
    filesWithMatches = files.size;
    current = found.length ? 0 : -1;
    changed();
  }

  function step(direction) {
    if (!matches.length) return null;
    current = (current + direction + matches.length) % matches.length;
    changed();
    return matches[current];
  }

  const hitsIn = (view, row) => (byRow.get(rowKey(view, row)) ?? []).map((hit) => ({ range: hit.range, isCurrent: hit.order === current }));

  const summary = () => {
    if (!query) return "";
    if (!matches.length) return "No matches";
    return `${matches.length} in ${filesWithMatches} file${filesWithMatches === 1 ? "" : "s"}`;
  };

  return { search, step, hitsIn, summary, query: () => query, currentMatch: () => matches[current] ?? null, count: () => matches.length };
}
