const rowHeight = 44;
const pageSize = 200;
const overscanRows = 8;
const laneStart = 10;
const laneGap = 10;
const textGap = 5;
const nodeY = rowHeight / 2;
const nodeRadius = 4;
const headRadius = 5;
const shortShaLength = 7;
const svgNamespace = "http://www.w3.org/2000/svg";
const minute = 60;
const hour = 60 * minute;
const day = 24 * hour;
const month = 30 * day;
const year = 365 * day;
const uncommittedIndex = 0;

const panel = document.querySelector(".history");
const historyList = panel.querySelector(".history-list");
const spacer = panel.querySelector(".history-spacer");
const settingsButton = panel.querySelector(".diff-settings-button");
const settingsName = settingsButton.querySelector(".diff-settings-name");
const settingsMenu = panel.querySelector(".diff-settings-menu");
const problem = panel.querySelector(".history-problem");

const state = {
  watch: null,
  pages: new Map(),
  total: 0,
  lanes: 1,
  head: null,
  branch: null,
  upstream: null,
  ownCommits: 0,
  firstPage: "",
  marks: { newer: new Set(), older: new Set(), skipped: new Set(), uncommitted: false },
  selection: { ids: new Set(), uncommitted: false, anchor: null },
  pickedBranch: null,
  beforeChosen: new Map(),
  switchBranch: () => false,
  showLoading: () => {},
  drawQueued: false,
};
const keptHistories = new Map();
const keptFields = ["pages", "total", "lanes", "head", "branch", "upstream", "ownCommits", "firstPage", "marks"];

export function whenBranchTapped(switchBranch) {
  state.switchBranch = switchBranch;
}

export function whenHistoryLoading(showLoading) {
  state.showLoading = showLoading;
}

export function forgetHistories(liveIds) {
  for (const id of keptHistories.keys()) if (!liveIds.has(id)) keptHistories.delete(id);
}

function keepHistory() {
  if (!state.watch) return;
  const kept = Object.fromEntries(keptFields.map((field) => [field, state[field]]));
  keptHistories.set(state.watch.id, { ...kept, scrollTop: historyList.scrollTop });
}

function restoreHistory(id) {
  const kept = keptHistories.get(id);
  if (!kept) return false;
  for (const field of keptFields) state[field] = kept[field];
  historyList.scrollTop = kept.scrollTop;
  return true;
}

function localName(chip) {
  return chip.classList.contains("is-remote") ? withoutRemoteName(chip.dataset.name) : chip.dataset.name;
}

const laneX = (column) => laneStart + column * laneGap;
const textAfter = (column) => laneX(column) + textGap + laneGap / 2;
const graphWidth = () => textAfter(Math.max(state.lanes, 1) - 1);
const edgeColumns = (edges) => edges.flatMap((edge) => [edge.fromColumn, edge.toColumn]);

async function answer(path, options) {
  const response = await fetch(path, options);
  if (!response.ok) throw new Error(await response.text());
  return response;
}

function query(parameters) {
  return Object.entries(parameters).map(([key, value]) => `${key}=${encodeURIComponent(value)}`).join("&");
}

function ago(seconds) {
  const elapsed = Math.max(0, Date.now() / 1000 - seconds);
  const spans = [[year, "year"], [month, "month"], [day, "day"], [hour, "hour"], [minute, "minute"]];
  for (const [length, unit] of spans) {
    const count = Math.floor(elapsed / length);
    if (count >= 1) return `${count} ${unit}${count === 1 ? "" : "s"} ago`;
  }
  return "just now";
}

function svgElement(name, attributes) {
  const element = document.createElementNS(svgNamespace, name);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  return element;
}

function edgePath(edge) {
  const x1 = laneX(edge.fromColumn);
  const x2 = laneX(edge.toColumn);
  const y2 = nodeY + rowHeight;
  if (x1 === x2) return `M${x1} ${nodeY} L${x2} ${y2}`;
  const middle = nodeY + rowHeight / 2;
  return `M${x1} ${nodeY} C${x1} ${middle} ${x2} ${middle} ${x2} ${y2}`;
}

function lanesOf(node, edges) {
  const width = graphWidth();
  const svg = svgElement("svg", { class: "history-lanes", width, height: rowHeight * 2, viewBox: `0 0 ${width} ${rowHeight * 2}` });
  for (const edge of edges) svg.append(svgElement("path", { d: edgePath(edge), class: node.edgeClass ?? "history-edge" }));
  svg.append(svgElement("circle", { cx: laneX(node.column), cy: nodeY, r: node.radius, class: node.className }));
  return svg;
}

function span(className, text) {
  const element = document.createElement("span");
  element.className = className;
  element.textContent = text;
  return element;
}

function pageOf(index) {
  const page = Math.floor(index / pageSize);
  if (!state.pages.has(page)) state.pages.set(page, loadPage(page));
  const held = state.pages.get(page);
  return Array.isArray(held) ? held[index - page * pageSize] : undefined;
}

async function loadPage(page) {
  const watch = state.watch;
  const pages = state.pages;
  const loaded = await (await answer(`api/history?${query({ id: watch.id, from: page * pageSize, count: pageSize })}`)).json();
  pages.set(page, loaded.commits);
  if (state.watch?.id === watch.id) queueDraw();
  return loaded.commits;
}

async function commitsBetween(first, last) {
  const pages = [];
  for (let page = Math.floor(first / pageSize); page <= Math.floor(last / pageSize); page += 1) {
    if (!state.pages.has(page)) state.pages.set(page, loadPage(page));
    pages.push(state.pages.get(page));
  }
  await Promise.all(pages);
  const commits = [];
  for (let index = first; index <= last; index += 1) {
    const commit = pageOf(index);
    if (commit) commits.push(commit);
  }
  return commits;
}

function markOf(id) {
  if (state.marks.skipped.has(id)) return "is-skipped";
  if (state.marks.newer.has(id)) return "is-newer";
  if (state.marks.older.has(id)) return "is-older";
  return null;
}

function refChip(ref) {
  const chip = span(`history-ref is-${ref.kind}`, ref.name);
  chip.dataset.name = ref.name;
  chip.title = ref.name;
  if (ref.kind === "branch" && ref.name === state.branch) chip.classList.add("is-checked-out");
  if (ref.name === state.pickedBranch) chip.classList.add("is-picked");
  return chip;
}

const withoutRemoteName = (name) => name.slice(name.indexOf("/") + 1);

function withoutTrackedRemotes(refs) {
  const locals = new Set(refs.filter((ref) => ref.kind === "branch").map((ref) => ref.name));
  return refs.filter((ref) => ref.kind !== "remote" || !locals.has(withoutRemoteName(ref.name)));
}

function headColumnAbove() {
  const headCommit = pageOf(0);
  return headCommit?.id === state.head ? headCommit.graph.column : 0;
}

function widestColumnAt(listIndex, commit) {
  const own = [commit.graph.column, ...edgeColumns(commit.graph.edges)];
  if (listIndex <= 1) return Math.max(headColumnAbove(), ...own);
  const above = pageOf(listIndex - 2);
  if (!above) return Math.max(state.lanes - 1, 0);
  return Math.max(...own, ...edgeColumns(above.graph.edges));
}

function rowElement(listIndex, classNames, lanes, line, meta, widestColumn) {
  const row = document.createElement("div");
  row.className = ["history-row", ...classNames].filter(Boolean).join(" ");
  row.style.top = `${listIndex * rowHeight}px`;
  row.style.paddingLeft = `${textAfter(widestColumn)}px`;
  row.dataset.index = String(listIndex);
  const first = document.createElement("div");
  first.className = "history-line";
  first.append(...line);
  const second = document.createElement("div");
  second.className = "history-meta";
  second.append(...meta);
  row.append(lanes, first, second);
  return row;
}

function uncommittedRow() {
  const headCommit = pageOf(0);
  const headColumn = headCommit?.id === state.head ? headCommit.graph.column : 0;
  const edges = headCommit?.id === state.head ? [{ fromColumn: headColumn, toColumn: headColumn }] : [];
  const lanes = lanesOf({ column: headColumn, radius: nodeRadius, className: "history-node is-work", edgeClass: "history-edge is-work" }, edges);
  const pickedAlone = state.selection.uncommitted && state.selection.ids.size === 0;
  const classes = ["is-work", "is-on-head", state.marks.uncommitted ? "is-newer" : null, state.marks.skipped.has("uncommitted") ? "is-skipped" : null, pickedAlone ? "is-picked" : null];
  const line = state.branch ? [refChip({ kind: "branch", name: state.branch })] : [span("history-subject", "detached HEAD")];
  const row = rowElement(uncommittedIndex, classes, lanes, line, ["Uncommitted changes"], headColumn);
  row.dataset.uncommitted = "true";
  return row;
}

function commitRow(listIndex, commit) {
  const isHead = commit.id === state.head;
  const isMerge = commit.parents.length > 1;
  const className = ["history-node", isHead ? "is-head" : null, isMerge ? "is-merge" : null].filter(Boolean).join(" ");
  const lanes = lanesOf({ column: commit.graph.column, radius: isHead ? headRadius : nodeRadius, className }, commit.graph.edges);
  const line = [...withoutTrackedRemotes(commit.refs).map(refChip), span("history-subject", commit.subject)];
  const meta = [span("history-sha", commit.id.slice(0, shortShaLength)), `${commit.author} · ${ago(commit.time)}`];
  const firstOther = state.ownCommits > 0 && listIndex === state.ownCommits + 1 ? "is-first-other" : null;
  const row = rowElement(listIndex, [commit.onHead ? "is-on-head" : "is-off-head", markOf(commit.id), firstOther], lanes, line, meta, widestColumnAt(listIndex, commit));
  row.dataset.id = commit.id;
  row.title = commit.subject;
  return row;
}

function draw() {
  state.drawQueued = false;
  if (!state.watch) {
    spacer.replaceChildren();
    spacer.style.height = "0px";
    return;
  }
  const rowCount = state.total + 1;
  spacer.style.height = `${rowCount * rowHeight}px`;
  panel.style.setProperty("--history-graph-width", `${graphWidth()}px`);
  const first = Math.max(0, Math.floor(historyList.scrollTop / rowHeight) - overscanRows);
  const last = Math.min(rowCount - 1, Math.ceil((historyList.scrollTop + historyList.clientHeight) / rowHeight) + overscanRows);
  const rows = [];
  for (let listIndex = first; listIndex <= last; listIndex += 1) {
    if (listIndex === uncommittedIndex) {
      rows.push(uncommittedRow());
      continue;
    }
    const commit = pageOf(listIndex - 1);
    if (commit) rows.push(commitRow(listIndex, commit));
  }
  spacer.replaceChildren(...rows);
}

function queueDraw() {
  if (state.drawQueued) return;
  state.drawQueued = true;
  requestAnimationFrame(draw);
}

function showProblem(text) {
  problem.textContent = text;
  problem.hidden = !text;
}

async function setDiff(comparison) {
  try {
    await answer(`api/set_diff?${query({ id: state.watch.id, comparison: JSON.stringify(comparison) })}`, { method: "POST" });
    showProblem("");
  } catch (error) {
    showProblem(error.message);
  }
}

function clearPicks() {
  state.selection = { ids: new Set(), uncommitted: false, anchor: null };
  state.pickedBranch = null;
}

function applySelection() {
  const { ids, uncommitted } = state.selection;
  if (ids.size === 0) return setDiff({ mode: "onlyUncommitted" });
  return setDiff({ mode: "commits", ids: [...ids], uncommitted });
}

function againstOurs(branch) {
  clearPicks();
  return setDiff({ mode: "againstBranch", b: branch });
}

function pickBranch(name) {
  const onlyOurs = state.selection.uncommitted && state.selection.ids.size === 0;
  if (!state.pickedBranch && onlyOurs) return againstOurs(name);
  if (!state.pickedBranch || state.pickedBranch === name) {
    const picked = state.pickedBranch === name ? null : name;
    clearPicks();
    state.pickedBranch = picked;
    queueDraw();
    return;
  }
  const base = state.pickedBranch;
  clearPicks();
  return setDiff({ mode: "againstBranch", a: name, b: base });
}

function toggleRow(row) {
  const listIndex = Number(row.dataset.index);
  if (row.dataset.uncommitted) {
    if (state.pickedBranch) return againstOurs(state.pickedBranch);
    state.selection.uncommitted = !state.selection.uncommitted;
    state.selection.anchor = listIndex;
    if (state.selection.uncommitted && state.selection.ids.size === 0) {
      queueDraw();
      return;
    }
    return applySelection();
  }
  if (!row.classList.contains("is-on-head")) return;
  state.pickedBranch = null;
  const id = row.dataset.id;
  if (state.selection.ids.has(id)) state.selection.ids.delete(id);
  else state.selection.ids.add(id);
  state.selection.anchor = listIndex;
  return applySelection();
}

async function paintTo(row) {
  const target = Number(row.dataset.index);
  const anchor = state.selection.anchor;
  if (anchor === null || !row.classList.contains("is-on-head")) return;
  const first = Math.min(anchor, target);
  const last = Math.max(anchor, target);
  if (first === uncommittedIndex) state.selection.uncommitted = true;
  const commits = await commitsBetween(Math.max(first, 1) - 1, last - 1);
  for (const commit of commits) if (commit.onHead) state.selection.ids.add(commit.id);
  state.selection.anchor = target;
  state.pickedBranch = null;
  return applySelection();
}

function chosenAlone(comparison) {
  return comparison?.mode === "commits" && comparison.ids.length === 1 && !comparison.uncommitted ? comparison.ids[0] : null;
}

function chooseRow(row) {
  clearPicks();
  if (row.dataset.uncommitted) return setDiff({ mode: "onlyUncommitted" });
  if (!row.classList.contains("is-on-head")) return;
  const watchId = state.watch.id;
  const current = state.watch.comparison;
  const alone = chosenAlone(current);
  if (alone === row.dataset.id) {
    const before = state.beforeChosen.get(watchId) ?? { mode: "onlyUncommitted" };
    state.beforeChosen.delete(watchId);
    return setDiff(before);
  }
  if (!alone) state.beforeChosen.set(watchId, current);
  state.selection.ids.add(row.dataset.id);
  state.selection.anchor = Number(row.dataset.index);
  return applySelection();
}

historyList.addEventListener("click", (event) => {
  const row = event.target.closest(".history-row");
  if (!row || !state.watch) return;
  const chip = event.target.closest(".history-ref");
  if (event.metaKey && chip) return pickBranch(chip.dataset.name);
  if (chip && !event.shiftKey && !event.metaKey && localName(chip) !== state.branch && state.switchBranch(localName(chip))) return;
  if (event.metaKey) return toggleRow(row);
  if (event.shiftKey) return paintTo(row);
  return chooseRow(row);
});

historyList.addEventListener("scroll", queueDraw, { passive: true });
new ResizeObserver(queueDraw).observe(historyList);

function chosenDiffName(comparison) {
  const listed = settingsMenu.querySelector(`[data-mode="${comparison?.mode}"]`);
  if (listed) return listed.textContent;
  switch (comparison?.mode) {
    case "againstBranch": return comparison.a ? `${comparison.a} against ${comparison.b}` : `Against ${comparison.b}`;
    case "commits": return `${comparison.ids.length} commit${comparison.ids.length === 1 ? "" : "s"}${comparison.uncommitted ? " and uncommitted" : ""}`;
    case "rangeDiff": return "Range diff";
    default: return "Diff Settings";
  }
}

function renderSettings() {
  const comparison = state.watch?.comparison;
  for (const item of settingsMenu.querySelectorAll("[data-mode]")) item.setAttribute("aria-checked", String(item.dataset.mode === comparison?.mode));
  settingsName.textContent = chosenDiffName(comparison);
}

function openSettings(open) {
  if (open) {
    const box = settingsButton.getBoundingClientRect();
    settingsMenu.style.left = `${box.left}px`;
    settingsMenu.style.top = `${box.bottom + 4}px`;
  }
  settingsMenu.hidden = !open;
  settingsButton.setAttribute("aria-expanded", String(open));
}

settingsButton.addEventListener("click", () => {
  if (!state.watch) return;
  renderSettings();
  openSettings(settingsMenu.hidden);
});

settingsMenu.addEventListener("click", (event) => {
  const item = event.target.closest("[data-mode]");
  if (!item) return;
  openSettings(false);
  clearPicks();
  setDiff({ mode: item.dataset.mode });
});

document.addEventListener("mousedown", (event) => {
  if (!settingsMenu.hidden && !event.target.closest(".diff-settings")) openSettings(false);
});

document.addEventListener("keydown", (event) => {
  if (event.key === "Escape" && !settingsMenu.hidden) openSettings(false);
});

function selectionFrom(comparison) {
  if (comparison?.mode !== "commits") return { ids: new Set(), uncommitted: false, anchor: state.selection.anchor };
  return { ids: new Set(comparison.ids), uncommitted: Boolean(comparison.uncommitted), anchor: state.selection.anchor };
}

export async function showHistory(watch) {
  const changedWatch = state.watch?.id !== watch?.id;
  if (changedWatch) keepHistory();
  state.watch = watch;
  if (!watch) {
    state.pages = new Map();
    state.total = 0;
    queueDraw();
    return;
  }
  let restored = false;
  if (changedWatch) {
    clearPicks();
    showProblem("");
    restored = restoreHistory(watch.id);
    if (!restored) {
      state.pages = new Map();
      state.total = 0;
      state.firstPage = "";
      historyList.scrollTop = 0;
    }
    queueDraw();
  }
  const shownEmpty = changedWatch && !restored;
  if (shownEmpty) state.showLoading(watch.id, true);
  let firstPage;
  let marks;
  try {
    [firstPage, marks] = await Promise.all([
      answer(`api/history?${query({ id: watch.id, from: 0, count: pageSize })}`).then((response) => response.text()),
      answer(`api/marks?${query({ id: watch.id })}`).then((response) => response.json()).catch(() => null),
    ]);
  } finally {
    if (shownEmpty) state.showLoading(watch.id, false);
  }
  if (state.watch?.id !== watch.id) return;
  if (firstPage !== state.firstPage) {
    const loaded = JSON.parse(firstPage);
    state.firstPage = firstPage;
    state.pages = new Map([[0, loaded.commits]]);
    state.total = loaded.total;
    state.lanes = loaded.lanes;
    state.head = loaded.head;
    state.branch = loaded.branch;
    state.upstream = loaded.upstream;
    state.ownCommits = loaded.ownCommits;
  }
  state.marks = marks
    ? { newer: new Set(marks.newer), older: new Set(marks.older), skipped: new Set(marks.skipped), uncommitted: marks.uncommitted }
    : { newer: new Set(), older: new Set(), skipped: new Set(), uncommitted: false };
  const oursPicked = state.selection.uncommitted && state.selection.ids.size === 0;
  if (!state.pickedBranch && !oursPicked) state.selection = selectionFrom(watch.comparison);
  renderSettings();
  queueDraw();
}
