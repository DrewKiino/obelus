import { forgetHistories, showHistory, whenBranchTapped, whenHistoryLoading } from "./history.js";
import { showBusy, startPanes } from "./panes.js";
import { call, callJson, whenChanged } from "./engine.js";
import { isAway, remoteMark, renderRemotePicker, startRemotePicker, streamStatus } from "./remote.js";

const zoomLevels = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.25, 1.5, 2, 3, 4, 6, 8];
const minimumZoom = zoomLevels[0];
const maximumZoom = zoomLevels[zoomLevels.length - 1];
const panThreshold = 4;
const pinchSensitivity = 0.01;
const largestPinchStep = 25;
const viewAnimationDuration = 240;
const viewSettleDelay = 150;
const wheelLineHeight = 16;

const branchTabs = document.querySelector(".branch-tabs");
const list = document.querySelector(".files");
const changeTree = document.querySelector(".change-tree");
const changeCounts = document.querySelector(".change-counts");
const treeSearch = document.querySelector(".tree-search");
const treeSort = document.querySelector(".tree-sort");
const review = document.querySelector(".review");
const statusLine = document.querySelector(".status-line");

const pointer = { pan: null, gesture: null };
const shown = { watches: [], activeId: null, listedId: null, sections: new Map(), notRead: [], views: new Map(), folded: new Set(), searchFolded: new Set(), search: "", sort: "none", diffView: "inline", loaded: false, picked: { id: null, paths: new Set(), anchor: null, box: null }, folders: new Map(), treeId: null, scrolls: new Map(), ticket: 0 };

function clampZoom(zoom) {
  return Math.min(maximumZoom, Math.max(minimumZoom, zoom));
}

function setView(canvas, view) {
  canvas.view = { x: view.x, y: view.y, z: clampZoom(view.z) };
  if (!canvas.frame) canvas.frame = requestAnimationFrame(() => renderView(canvas));
}

function showZoomLabel(canvas, z) {
  const label = `${Math.round(z * 100)}%`;
  if (label === canvas.zoomLabel) return;
  canvas.zoomLabel = label;
  canvas.zoomLevelLabel.textContent = label;
}

function renderView(canvas) {
  canvas.frame = 0;
  const { x, y, z } = canvas.view;
  canvas.world.classList.add("is-layered");
  canvas.world.style.transform = `translate(${x}px, ${y}px) scale(${z})`;
  showZoomLabel(canvas, z);
  clearTimeout(canvas.settleTimer);
  canvas.settleTimer = setTimeout(() => settleView(canvas), viewSettleDelay);
}

function flushView(canvas) {
  if (!canvas.frame) return;
  cancelAnimationFrame(canvas.frame);
  renderView(canvas);
}

function settleView(canvas) {
  canvas.settleTimer = 0;
  canvas.world.classList.remove("is-layered");
  if (canvas.key) shown.views.set(canvas.key, { ...canvas.view });
}

function stopViewAnimation(canvas) {
  cancelAnimationFrame(canvas.animation);
  canvas.animation = 0;
}

function animateView(canvas, target) {
  stopViewAnimation(canvas);
  const from = { ...canvas.view };
  const startedAt = performance.now();
  const step = (now) => {
    const progress = Math.min(1, (now - startedAt) / viewAnimationDuration);
    const eased = 1 - Math.pow(1 - progress, 3);
    setView(canvas, {
      x: from.x + (target.x - from.x) * eased,
      y: from.y + (target.y - from.y) * eased,
      z: from.z + (target.z - from.z) * eased
    });
    flushView(canvas);
    canvas.animation = progress < 1 ? requestAnimationFrame(step) : 0;
  };
  canvas.animation = requestAnimationFrame(step);
}

function viewportPoint(canvas, clientX, clientY) {
  const rect = canvas.viewport.getBoundingClientRect();
  return { x: clientX - rect.left, y: clientY - rect.top };
}

function viewportCenter(canvas) {
  return { x: canvas.viewport.clientWidth / 2, y: canvas.viewport.clientHeight / 2 };
}

function drawingSize(canvas) {
  return { width: canvas.world.offsetWidth || 1, height: canvas.world.offsetHeight || 1 };
}

function viewZoomedAround(canvas, point, zoom) {
  const { x, y, z } = canvas.view;
  const nextZoom = clampZoom(zoom);
  const worldX = (point.x - x) / z;
  const worldY = (point.y - y) / z;
  return { x: point.x - worldX * nextZoom, y: point.y - worldY * nextZoom, z: nextZoom };
}

function fittedView(canvas) {
  const width = canvas.viewport.clientWidth;
  const height = canvas.viewport.clientHeight;
  const size = drawingSize(canvas);
  const zoom = clampZoom(Math.min(width / size.width, height / size.height));
  return { x: width / 2 - (size.width / 2) * zoom, y: height / 2 - (size.height / 2) * zoom, z: zoom };
}

function widthFilledView(canvas) {
  const zoom = clampZoom(canvas.viewport.clientWidth / drawingSize(canvas).width);
  return { x: (canvas.viewport.clientWidth - drawingSize(canvas).width * zoom) / 2, y: 0, z: zoom };
}

function steppedZoom(canvas, direction) {
  const current = canvas.view.z;
  const tolerance = 0.001;
  const next = direction > 0
    ? zoomLevels.find((level) => level > current + tolerance)
    : [...zoomLevels].reverse().find((level) => level < current - tolerance);
  return next || (direction > 0 ? maximumZoom : minimumZoom);
}

function zoomActionsFor(canvas) {
  return {
    in: () => animateView(canvas, viewZoomedAround(canvas, viewportCenter(canvas), steppedZoom(canvas, 1))),
    out: () => animateView(canvas, viewZoomedAround(canvas, viewportCenter(canvas), steppedZoom(canvas, -1))),
    actual: () => animateView(canvas, viewZoomedAround(canvas, viewportCenter(canvas), 1)),
    fit: () => animateView(canvas, fittedView(canvas))
  };
}

function wheelPixels(event, delta, canvas) {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return delta * wheelLineHeight;
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) return delta * canvas.viewport.clientHeight;
  return delta;
}

function zoomByWheel(canvas, event) {
  if (pointer.gesture) return;
  const pinchStep = Math.max(-largestPinchStep, Math.min(largestPinchStep, wheelPixels(event, event.deltaY, canvas)));
  setView(canvas, viewZoomedAround(canvas, viewportPoint(canvas, event.clientX, event.clientY), canvas.view.z * Math.exp(-pinchStep * pinchSensitivity)));
}

function panByWheel(canvas, event) {
  const shiftedSideways = event.shiftKey && !event.deltaX;
  const sideways = wheelPixels(event, shiftedSideways ? event.deltaY : event.deltaX, canvas);
  const downward = shiftedSideways ? 0 : wheelPixels(event, event.deltaY, canvas);
  const { x, y, z } = canvas.view;
  setView(canvas, { x: x - sideways, y: y - downward, z });
}

function renderCursor() {
  document.body.classList.toggle("canvas-panning", Boolean(pointer.pan && pointer.pan.moved));
}

function createCanvas(holder) {
  const viewport = document.createElement("div");
  viewport.className = "canvas-viewport";
  const world = document.createElement("div");
  world.className = "canvas-world";
  const zoomControl = document.createElement("div");
  zoomControl.className = "canvas-zoom";
  zoomControl.innerHTML = `<button type="button" data-zoom="out" aria-label="Zoom out">−</button><button type="button" class="zoom-level" data-zoom="actual" aria-label="Zoom to 100%">100%</button><button type="button" data-zoom="in" aria-label="Zoom in">+</button><span class="separator"></span><button type="button" data-zoom="fit" aria-label="Size to fit">Fit</button>`;
  viewport.append(world, zoomControl);
  holder.append(viewport);
  const canvas = {
    key: "",
    viewport,
    world,
    zoomLevelLabel: zoomControl.querySelector(".zoom-level"),
    view: { x: 0, y: 0, z: 1 },
    frame: 0,
    animation: 0,
    settleTimer: 0,
    zoomLabel: ""
  };
  zoomControl.addEventListener("click", (event) => {
    const control = event.target.closest("[data-zoom]");
    if (control) zoomActionsFor(canvas)[control.dataset.zoom]();
  });
  viewport.addEventListener("wheel", (event) => {
    event.preventDefault();
    stopViewAnimation(canvas);
    if (event.ctrlKey || event.metaKey) zoomByWheel(canvas, event);
    else panByWheel(canvas, event);
  }, { passive: false });
  viewport.addEventListener("gesturestart", (event) => {
    event.preventDefault();
    stopViewAnimation(canvas);
    pointer.gesture = { canvas, startZoom: canvas.view.z };
  });
  viewport.addEventListener("gesturechange", (event) => {
    event.preventDefault();
    if (pointer.gesture?.canvas !== canvas) return;
    setView(canvas, viewZoomedAround(canvas, viewportPoint(canvas, event.clientX, event.clientY), pointer.gesture.startZoom * event.scale));
  });
  viewport.addEventListener("gestureend", (event) => {
    event.preventDefault();
    pointer.gesture = null;
  });
  viewport.addEventListener("dragstart", (event) => event.preventDefault());
  viewport.addEventListener("mousedown", (event) => {
    if (event.target.closest(".canvas-zoom")) return;
    if (event.button !== 0 && event.button !== 1) return;
    event.preventDefault();
    stopViewAnimation(canvas);
    pointer.pan = { canvas, fromX: event.clientX, fromY: event.clientY, origin: { ...canvas.view }, moved: false };
  });
  return canvas;
}

window.addEventListener("mousemove", (event) => {
  const pan = pointer.pan;
  if (!pan) return;
  const deltaX = event.clientX - pan.fromX;
  const deltaY = event.clientY - pan.fromY;
  if (!pan.moved && Math.hypot(deltaX, deltaY) < panThreshold) return;
  if (!pan.moved) {
    pan.moved = true;
    renderCursor();
  }
  setView(pan.canvas, { x: pan.origin.x + deltaX, y: pan.origin.y + deltaY, z: pan.origin.z });
});

window.addEventListener("mouseup", () => {
  if (!pointer.pan) return;
  pointer.pan.canvas.justPanned = pointer.pan.moved;
  pointer.pan = null;
  renderCursor();
});

function folderName(folder) {
  return folder.split("/").filter(Boolean).pop() || folder;
}

function tabTitle(watch) {
  return watch.branch && watch.branch !== "HEAD" ? watch.branch : folderName(watch.folder);
}

function viewKey(id, file, drawing) {
  return `${id}\n${file}\n${drawing}`;
}

function activeWatch() {
  return shown.watches.find((watch) => watch.id === shown.activeId) || null;
}

const loading = { history: new Map(), diffs: new Map(), map: new Map() };

function countLoading(kind, watchId, step) {
  const count = (loading[kind].get(watchId) ?? 0) + step;
  if (count > 0) loading[kind].set(watchId, count);
  else loading[kind].delete(watchId);
  renderBusy();
}

function renderBusy() {
  const watch = activeWatch();
  if (!watch) return showBusy([]);
  const listing = watch.building && watch.changed.length === 0;
  const busy = {
    history: loading.history.has(watch.id),
    files: listing,
    diffs: listing || loading.diffs.has(watch.id),
    map: watch.building || loading.map.has(watch.id)
  };
  showBusy(Object.keys(busy).filter((panel) => busy[panel]));
}

whenHistoryLoading((watchId, started) => countLoading("history", watchId, started ? 1 : -1));

function renderBranches() {
  branchTabs.replaceChildren(...shown.watches.map((watch) => {
    const tab = document.createElement("div");
    tab.className = "branch-tab" + (watch.id === shown.activeId ? " is-active" : "") + (isAway(watch) ? " is-away" : "");
    tab.dataset.id = watch.id;
    tab.title = placeOf(watch);
    const branch = document.createElement("span");
    branch.className = "branch-name";
    branch.textContent = tabTitle(watch);
    const close = document.createElement("button");
    close.type = "button";
    close.className = "branch-close";
    close.setAttribute("aria-label", `${watch.machine ? "Close" : "Stop watching"} ${tabTitle(watch)}`);
    close.textContent = "×";
    if (watch.machine) tab.append(remoteMark(watch));
    tab.append(branch, close);
    return tab;
  }));
  branchTabs.querySelector(".branch-tab.is-active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
}

function placeOf(watch) {
  return watch.machine ? `${watch.machine}:${watch.folder}` : watch.folder;
}

function statusOf(watch) {
  if (isAway(watch)) return streamStatus(watch);
  if (watch.building) return "Drawing the changes";
  if (watch.error) return watch.error;
  return "Up to date";
}

function renderStatus(watch) {
  if (!watch) {
    statusLine.replaceChildren();
    return;
  }
  const where = document.createElement("span");
  where.textContent = `${placeOf(watch)} ${watch.range}`;
  const state = document.createElement("span");
  state.textContent = statusOf(watch);
  if (!watch.building && watch.error) state.className = "is-failed";
  statusLine.replaceChildren(where, state);
  if (!watch.viewers?.length) return;
  const viewers = document.createElement("span");
  viewers.textContent = `Streaming to ${watch.viewers.join(", ")}`;
  statusLine.append(viewers);
}

const reviewBar = document.querySelector(".review-bar");
const largeDiffLines = 500;
const icons = {
  chevron: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m9 18 6-6-6-6"/></svg>`,
  minimize: `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m14 10 7-7"/><path d="M20 10h-6V4"/><path d="m3 21 7-7"/><path d="M4 14h6v6"/></svg>`
};
const sectionOfElement = new WeakMap();

function fileNames(file) {
  const slash = file.lastIndexOf("/");
  const name = document.createElement("span");
  name.className = "file-name";
  name.textContent = file.slice(slash + 1);
  if (slash <= 0) return [name];
  const folder = document.createElement("span");
  folder.className = "file-folder";
  folder.textContent = file.slice(0, slash);
  return [name, folder];
}

function fileHeader(file) {
  const header = document.createElement("header");
  header.className = "file-header";
  header.title = file;
  const fold = document.createElement("button");
  fold.type = "button";
  fold.className = "file-fold";
  fold.innerHTML = icons.chevron;
  header.append(fold, ...fileNames(file));
  return header;
}

async function changeMapOf(watchId) {
  return call("change_map", { id: watchId, boxes: changeMap.boxes });
}

function createSection(watchId, file) {
  const element = document.createElement("section");
  element.className = "file-section";
  element.dataset.path = file;
  const diffBox = document.createElement("div");
  diffBox.className = "file-diff";
  const note = document.createElement("p");
  note.className = "file-not-read";
  element.append(fileHeader(file), note, diffBox);
  const section = { element, diffBox, note, file, watchId, diffVersion: -1, diff: null, renderedDiff: null, large: false, open: false, near: false };
  sectionOfElement.set(element, section);
  nearObserver.observe(element);
  sectionResize.observe(element);
  return section;
}

function paintedCode(text, marks, tokens, className) {
  const code = document.createElement("span");
  code.className = className;
  if (!marks.length && !tokens.length) {
    code.textContent = text;
    return code;
  }
  const characters = Array.from(text);
  const cuts = new Set([0, characters.length]);
  for (const [start, end] of [...marks, ...tokens]) {
    cuts.add(Math.min(start, characters.length));
    cuts.add(Math.min(end, characters.length));
  }
  const points = [...cuts].sort((left, right) => left - right);
  for (let index = 0; index < points.length - 1; index += 1) {
    const start = points[index];
    const end = points[index + 1];
    const piece = characters.slice(start, end).join("");
    const token = tokens.find(([from, to]) => from <= start && end <= to);
    const marked = marks.some(([from, to]) => from <= start && end <= to);
    if (!token && !marked) {
      code.append(piece);
      continue;
    }
    const span = document.createElement("span");
    span.className = [marked ? "diff-mark" : "", token ? `token-${token[2]}` : ""].filter(Boolean).join(" ");
    span.textContent = piece;
    code.append(span);
  }
  return code;
}

function diffCode(row) {
  return paintedCode(row.text, row.marks, row.tokens ?? [], "diff-code");
}

const diffSigns = { context: " ", added: "+", removed: "−", note: "" };

function textSpan(className, text) {
  const span = document.createElement("span");
  span.className = className;
  span.textContent = text;
  return span;
}

function signOf(row) {
  return row.inner ? `${diffSigns[row.kind]}${diffSigns[row.inner]}` : diffSigns[row.kind];
}

function diffRow(row) {
  const element = document.createElement("div");
  element.className = `diff-row ${row.kind}`;
  element.append(textSpan("diff-number", row.old ?? ""), textSpan("diff-number", row.new ?? ""), textSpan("diff-sign", signOf(row)), diffCode(row));
  return element;
}

const splitLinesOf = new WeakMap();

function splitLines(hunk) {
  let lines = splitLinesOf.get(hunk);
  if (lines) return lines;
  lines = [];
  const rows = hunk.rows;
  let index = 0;
  while (index < rows.length) {
    const kind = rows[index].kind;
    if (kind === "note") {
      lines.push({ note: index });
      index += 1;
      continue;
    }
    if (kind !== "removed" && kind !== "added") {
      lines.push({ left: index, right: index });
      index += 1;
      continue;
    }
    const removed = [];
    while (index < rows.length && rows[index].kind === "removed") removed.push(index++);
    const added = [];
    while (index < rows.length && rows[index].kind === "added") added.push(index++);
    for (let at = 0; at < Math.max(removed.length, added.length); at += 1) lines.push({ left: removed[at] ?? null, right: added[at] ?? null });
  }
  splitLinesOf.set(hunk, lines);
  return lines;
}

const tabColumns = 8;

function widestLine(diff) {
  let widest = 0;
  for (const hunk of diff.hunks) {
    for (const row of hunk.rows) {
      const tabs = row.text.split("\t").length - 1;
      widest = Math.max(widest, row.text.length + tabs * (tabColumns - 1));
    }
  }
  return widest;
}

function isSplit() {
  return shown.diffView === "split";
}

function hunkLineCount(hunk) {
  return isSplit() ? splitLines(hunk).length : hunk.rows.length;
}

function holdLine(section, row, cell, element) {
  if (row.kind !== "removed" && row.kind !== "note" && row.new) codeLines.set(cell, { path: section.file, line: row.new, row: element });
}

function inlineRows(section, hunk, first) {
  return hunk.rows.map((row, index) => {
    const element = diffRow(row);
    const cell = element.lastElementChild;
    section.codeCells[first + index] = cell;
    holdLine(section, row, cell, element);
    return element;
  });
}

function splitHalf(section, hunk, first, index, side) {
  const half = document.createElement("div");
  if (index === null) {
    half.className = "diff-half empty";
    half.append(textSpan("diff-number", ""), textSpan("diff-sign", ""), textSpan("diff-blank", ""));
    return half;
  }
  const row = hunk.rows[index];
  half.className = `diff-half ${row.kind}`;
  const cell = diffCode(row);
  half.append(textSpan("diff-number", row[side] ?? ""), textSpan("diff-sign", signOf(row)), cell);
  if (side === "new" || row.kind === "removed") section.codeCells[first + index] = cell;
  holdLine(section, row, cell, half);
  return half;
}

function splitRows(section, hunk, first) {
  return splitLines(hunk).map((line) => {
    if (line.note !== undefined) {
      const row = hunk.rows[line.note];
      const element = document.createElement("div");
      element.className = "diff-row note";
      const cell = diffCode(row);
      element.append(textSpan("diff-number", ""), textSpan("diff-sign", ""), cell);
      section.codeCells[first + line.note] = cell;
      return element;
    }
    const pair = document.createElement("div");
    pair.className = "diff-pair";
    pair.append(splitHalf(section, hunk, first, line.left, "old"), splitHalf(section, hunk, first, line.right, "new"));
    return pair;
  });
}

function diffNote(text) {
  const note = document.createElement("p");
  note.className = "diff-note";
  note.textContent = text;
  return note;
}

function isFolded(section) {
  return section.large && !section.open;
}

function showFolding(section) {
  const folded = isFolded(section);
  section.element.classList.toggle("is-large", section.large);
  section.element.classList.toggle("is-folded", folded);
  const fold = section.element.querySelector(".file-fold");
  const label = folded ? "Show the diff" : "Hide the diff";
  fold.setAttribute("aria-expanded", String(!folded));
  fold.setAttribute("aria-label", label);
  fold.title = label;
}

function setOpen(section, open) {
  section.open = open;
  showFolding(section);
  renderDiff(section);
  renderSteps();
}

function diffHasTable(section) {
  const diff = section.diff;
  return Boolean(diff && !diff.binary && diff.hunks.length && !isFolded(section));
}

function diffTableHeight(diff) {
  return diff.hunks.reduce((height, hunk) => height + hunkHeaderHeight + hunkLineCount(hunk) * diffLineHeight, 0);
}

function placeDiff(section) {
  if (section.near || !diffHasTable(section)) {
    renderDiff(section);
    return;
  }
  section.renderedDiff = null;
  section.diffBox.replaceChildren();
  section.diffBox.style.height = `${diffTableHeight(section.diff)}px`;
  scheduleMinimap();
}

function renderDiff(section) {
  const diff = section.diff;
  if (!diff) return;
  section.renderedDiff = diff;
  section.diffBox.style.height = "";
  scheduleMinimap();
  if (diff.binary) {
    section.diffBox.replaceChildren(diffNote("Binary file"));
    return;
  }
  if (!diff.hunks.length) {
    section.diffBox.replaceChildren(diffNote("No text changes"));
    return;
  }
  if (isFolded(section)) {
    section.diffBox.replaceChildren();
    return;
  }
  const table = document.createElement("div");
  table.className = isSplit() ? "diff-table is-split" : "diff-table";
  if (isSplit()) table.style.setProperty("--half-code", `${widestLine(diff)}ch`);
  section.codeCells = [];
  let first = 0;
  for (const hunk of diff.hunks) {
    const header = textSpan("diff-hunk", hunk.header);
    const rows = isSplit() ? splitRows(section, hunk, first) : inlineRows(section, hunk, first);
    table.append(header, ...rows);
    first += hunk.rows.length;
  }
  section.diffBox.replaceChildren(table);
  paintFind();
}

async function loadDiff(section, watch) {
  if (!watch || section.diffVersion === watch.version) return;
  const version = watch.version;
  section.diffVersion = version;
  countLoading("diffs", watch.id, 1);
  try {
    const diff = await callJson("diff", { id: watch.id, file: section.file });
    if (section.diffVersion !== version) return;
    section.diff = diff;
    placeDiff(section);
    if (find.query) scheduleFind();
  } catch (error) {
    if (section.diffVersion === version) section.diffBox.replaceChildren(diffNote(`The diff could not be read: ${error.message}`));
  } finally {
    countLoading("diffs", watch.id, -1);
  }
  if (section.watchId === shown.listedId) renderSteps();
}

const nearObserver = new IntersectionObserver((entries) => {
  const watch = activeWatch();
  for (const entry of entries) {
    const section = sectionOfElement.get(entry.target);
    if (!section) continue;
    section.near = entry.isIntersecting;
    if (!section.near) continue;
    if (section.diff && section.renderedDiff !== section.diff) renderDiff(section);
    loadDiff(section, watch);
  }
}, { root: list, rootMargin: "1500px 0px" });

function dropSection(section) {
  nearObserver.unobserve(section.element);
  sectionResize.unobserve(section.element);
  section.element.remove();
}

const sectionsByWatch = new Map();

function setAsideSections() {
  for (const section of shown.sections.values()) {
    nearObserver.unobserve(section.element);
    sectionResize.unobserve(section.element);
    section.element.remove();
    section.near = false;
    section.setAside = true;
  }
}

function bringBack(section) {
  if (!section.setAside) return;
  section.setAside = false;
  nearObserver.observe(section.element);
  sectionResize.observe(section.element);
}

function forgetSections(liveIds) {
  for (const id of sectionsByWatch.keys()) if (!liveIds.has(id) && id !== shown.listedId) sectionsByWatch.delete(id);
}

const fileSorts = {
  none: {
    label: "Name",
    title: "Sorted by name",
    symbol: '<path d="M20 8h-5"/><path d="M15 10V6.5a2.5 2.5 0 0 1 5 0V10"/><path d="M15 14h5l-5 6h5"/>',
    score: null,
  },
  net: {
    label: "Net change: added minus removed",
    title: "Sorted by most net change: added minus removed",
    symbol: '<path d="M17.5 4v7"/><path d="M14 7.5h7"/><path d="M14 17h7"/>',
    score: (tally) => tally.added - tally.removed,
  },
  total: {
    label: "Total change: added plus removed",
    title: "Sorted by most total change: added plus removed",
    symbol: '<path d="M11 4h10"/><path d="M11 8h7"/><path d="M11 12h4"/>',
    score: (tally) => tally.added + tally.removed,
  },
};
const treeSortMenu = document.querySelector(".tree-sort-menu");

function sortIcon(sort) {
  return `<svg viewBox="0 0 24 24" aria-hidden="true"><path d="m3 16 4 4 4-4"/><path d="M7 20V4"/>${sort.symbol}</svg>`;
}

for (const [key, sort] of Object.entries(fileSorts)) {
  const item = document.createElement("button");
  item.type = "button";
  item.setAttribute("role", "menuitemradio");
  item.dataset.sort = key;
  item.innerHTML = `${sortIcon(sort)}<span></span>`;
  item.querySelector("span").textContent = sort.label;
  treeSortMenu.append(item);
}

function showSortMenu(open) {
  treeSortMenu.hidden = !open;
  treeSort.setAttribute("aria-expanded", String(open));
}

function sortedByChoice(entries, tallyOf, nameOf) {
  const score = fileSorts[shown.sort].score;
  const scoreOf = (entry) => (score ? score(tallyOf(entry)) : 0);
  return [...entries].sort((left, right) => scoreOf(right) - scoreOf(left) || nameOf(left).localeCompare(nameOf(right)));
}

function sortedFolders(folder) {
  return sortedByChoice(folder.folders.entries(), ([, child]) => folderTotals(child), ([name]) => name);
}

function sortedFiles(folder) {
  return sortedByChoice(folder.files, ({ file }) => file, ({ name }) => name);
}

function renderSort() {
  const sort = fileSorts[shown.sort];
  treeSort.title = sort.title;
  treeSort.setAttribute("aria-label", sort.title);
  treeSort.querySelector(".tree-sort-icon").innerHTML = sortIcon(sort);
  for (const item of treeSortMenu.children) item.setAttribute("aria-checked", String(item.dataset.sort === shown.sort));
}

treeSort.addEventListener("click", () => showSortMenu(treeSortMenu.hidden));

treeSortMenu.addEventListener("click", async (event) => {
  const item = event.target.closest("[data-sort]");
  if (!item) return;
  showSortMenu(false);
  if (item.dataset.sort === shown.sort) return;
  shown.sort = item.dataset.sort;
  renderSort();
  await refresh();
  await call("set_setting", { key: "file_sort", value: shown.sort });
});

document.addEventListener("click", (event) => {
  if (!event.target.closest(".tree-sort-picker")) showSortMenu(false);
});

function orderedFiles(folder, files) {
  for (const [, child] of sortedFolders(folder)) orderedFiles(child, files);
  for (const { file } of sortedFiles(folder)) files.push(file);
  return files;
}

async function drawFiles(watch, ticket) {
  const switched = shown.listedId !== (watch?.id ?? null);
  if (switched) {
    if (shown.listedId) shown.scrolls.set(shown.listedId, list.scrollTop);
    setAsideSections();
    shown.listedId = watch?.id ?? null;
    shown.sections = sectionsByWatch.get(shown.listedId) ?? new Map();
    if (shown.listedId) sectionsByWatch.set(shown.listedId, shown.sections);
  }
  if (!watch) return;
  const ordered = orderedFiles(treeOf(watch.changed), []);
  const wanted = new Set(ordered.map((file) => file.path));
  for (const [path, section] of shown.sections) {
    if (wanted.has(path)) continue;
    dropSection(section);
    shown.sections.delete(path);
  }
  const firstPlacing = switched || shown.sections.size === 0;
  for (const file of ordered) {
    let section = shown.sections.get(file.path);
    if (!section) {
      section = createSection(watch.id, file.path);
      shown.sections.set(file.path, section);
    }
    section.large = file.added + file.removed > largeDiffLines;
    showFolding(section);
    const notRead = watch.notRead.find((entry) => entry.path === file.path);
    const renamed = file.renamed_from ? `Renamed from ${file.renamed_from}` : "";
    section.note.textContent = [renamed, notRead ? `Calls not read: ${notRead.reason}` : ""].filter(Boolean).join(". ");
    list.append(section.element);
    bringBack(section);
    if (section.near || find.query) loadDiff(section, watch);
  }
  const picks = picked();
  for (const path of picks.paths) if (!wanted.has(path)) picks.paths.delete(path);
  for (const [path, section] of shown.sections) section.element.classList.toggle("is-filtered-out", isFilteredOut(path));
  if (ticket !== shown.ticket) return;
  if (firstPlacing) list.scrollTop = shown.scrolls.get(watch.id) ?? 0;
  renderSteps();
  scheduleMinimap();
}

function shownSections() {
  return [...list.querySelectorAll(".file-section")].filter((section) => section.offsetParent !== null);
}

function sectionShowing(path) {
  return shownSections().find((section) => section.dataset.path === path) || null;
}

function currentSectionIndex(sections) {
  const top = list.scrollTop;
  return sections.findIndex((section) => section.offsetTop + section.offsetHeight > top + 1);
}

function renderSteps() {
  const sections = shownSections();
  const index = currentSectionIndex(sections);
  const intoFirst = sections.length > 0 && list.scrollTop > sections[0].offsetTop + 1;
  reviewBar.querySelector('[data-step="-1"]').disabled = index < 0 || (index === 0 && !intoFirst);
  reviewBar.querySelector('[data-step="1"]').disabled = index < 0 || index >= sections.length - 1;
}

reviewBar.addEventListener("click", (event) => {
  const step = event.target.closest(".review-step");
  if (!step) return;
  const sections = shownSections();
  const index = currentSectionIndex(sections);
  if (index < 0) return;
  const target = Number(step.dataset.step) > 0
    ? sections[index + 1]
    : list.scrollTop > sections[index].offsetTop + 1 ? sections[index] : sections[index - 1];
  if (!target) return;
  remember();
  list.scrollTop = target.offsetTop;
});

const diffViewButtons = [...reviewBar.querySelectorAll(".review-view")];

function renderDiffView() {
  for (const button of diffViewButtons) button.setAttribute("aria-pressed", String(button.dataset.view === shown.diffView));
}

for (const button of diffViewButtons) {
  button.addEventListener("click", () => {
    if (button.dataset.view === shown.diffView) return;
    const sections = shownSections();
    const top = sections[currentSectionIndex(sections)];
    shown.diffView = button.dataset.view;
    renderDiffView();
    for (const section of shown.sections.values()) placeDiff(section);
    if (top) list.scrollTop = top.offsetTop;
    paintFind();
    call("set_setting", { key: "diff_view", value: shown.diffView }).catch(() => {});
  });
}

list.addEventListener("scroll", () => {
  renderSteps();
  scheduleMinimap();
}, { passive: true });

const minimap = document.querySelector(".minimap");
const minimapPicture = minimap.querySelector(".minimap-picture");
const minimapView = minimap.querySelector(".minimap-view");
const diffLineHeight = 18;
const hunkHeaderHeight = 22;
const minimapLineHeight = 2;
const minimapScale = minimapLineHeight / diffLineHeight;
const minimapCharWidth = 0.75;
const minimapInset = 4;
const minimapTabWidth = 4;
const tokenKinds = ["keyword", "string", "comment", "type", "function", "constant", "property", "attribute", "tag"];
let minimapFrame = 0;
let minimapOffset = 0;
let minimapDrag = null;

function scheduleMinimap() {
  if (minimapFrame) return;
  minimapFrame = requestAnimationFrame(() => {
    minimapFrame = 0;
    drawMinimap();
  });
}

const sectionResize = new ResizeObserver(scheduleMinimap);
new ResizeObserver(scheduleMinimap).observe(list);

function minimapColors() {
  const style = getComputedStyle(document.documentElement);
  const color = (name) => style.getPropertyValue(name).trim();
  return {
    page: color("--raised"), edge: color("--border"), ink: color("--text"), subtle: color("--subtle"),
    tokens: Object.fromEntries(tokenKinds.map((kind) => [kind, color(`--token-${kind}`)])),
    hunk: color("--hunk-row"), found: color("--find-minimap"), addedRow: color("--added-row"), removedRow: color("--removed-row"), addedMark: color("--added-mark"), removedMark: color("--removed-mark")
  };
}

function minimapGeometry() {
  const strip = minimap.clientHeight;
  const total = list.scrollHeight * minimapScale;
  const farthest = list.scrollHeight - list.clientHeight;
  const slider = list.clientHeight * minimapScale;
  const overflow = Math.max(0, total - strip);
  const offset = overflow > 0 && farthest > 0 ? (list.scrollTop / farthest) * overflow : 0;
  return { strip, slider, offset, farthest, overflow };
}

function drawMinimapCode(context, text, tokens, x, y, width, colors, fallback) {
  let column = 0;
  let index = 0;
  let next = 0;
  let runStart = -1;
  let runColor = null;
  const flush = (end) => {
    if (runStart < 0) return;
    const left = x + minimapInset + runStart * minimapCharWidth;
    const right = x + width - minimapInset;
    if (left <= right) {
      context.fillStyle = runColor;
      context.fillRect(left, y + 0.5, Math.min(right - left, (end - runStart) * minimapCharWidth), minimapLineHeight - 1);
    }
    runStart = -1;
  };
  for (const character of text) {
    while (next < tokens.length && tokens[next][1] <= index) next += 1;
    const token = next < tokens.length && tokens[next][0] <= index ? tokens[next] : null;
    const color = token ? colors.tokens[token[2]] || fallback : fallback;
    const blank = character === " " || character === "\t";
    if (blank || color !== runColor) flush(column);
    if (!blank && runStart < 0) {
      runStart = column;
      runColor = color;
    }
    column += character === "\t" ? minimapTabWidth : 1;
    index += 1;
  }
  flush(column);
}

function drawMinimapRow(context, row, x, y, width, colors) {
  const tint = row.kind === "added" ? colors.addedRow : row.kind === "removed" ? colors.removedRow : null;
  if (tint) {
    context.fillStyle = tint;
    context.fillRect(x, y, width, minimapLineHeight);
  }
  const markColor = row.kind === "added" ? colors.addedMark : colors.removedMark;
  if (tint && row.marks.length) {
    context.fillStyle = markColor;
    for (const [start, end] of row.marks) {
      const left = x + minimapInset + start * minimapCharWidth;
      const room = x + width - left;
      if (room > 0) context.fillRect(left, y, Math.min(room, Math.max(minimapCharWidth, (end - start) * minimapCharWidth)), minimapLineHeight);
    }
  }
  drawMinimapCode(context, row.text, row.tokens ?? [], x, y, width, colors, row.kind === "note" ? colors.subtle : colors.ink);
}

function minimapLines(hunk, width) {
  if (!isSplit()) return hunk.rows.map((row, index) => [{ index, x: 0, width }]);
  const half = width / 2;
  return splitLines(hunk).map((line) => {
    if (line.note !== undefined) return [{ index: line.note, x: 0, width }];
    const parts = [];
    if (line.left !== null) parts.push({ index: line.left, x: 0, width: half });
    if (line.right !== null) parts.push({ index: line.right, x: half, width: half });
    return parts;
  });
}

function drawMinimap() {
  if (minimap.offsetParent === null) return;
  const width = minimap.clientWidth;
  const geometry = minimapGeometry();
  minimapOffset = geometry.offset;
  const ratio = window.devicePixelRatio || 1;
  minimapPicture.width = Math.round(width * ratio);
  minimapPicture.height = Math.round(geometry.strip * ratio);
  const context = minimapPicture.getContext("2d");
  context.setTransform(ratio, 0, 0, ratio, 0, 0);
  const colors = minimapColors();
  context.fillStyle = colors.page;
  context.fillRect(0, 0, width, geometry.strip);
  const from = geometry.offset / minimapScale;
  const to = (geometry.offset + geometry.strip) / minimapScale;
  const dividers = [];
  for (const element of shownSections()) {
    const top = element.offsetTop;
    const bottom = top + element.offsetHeight;
    if (bottom < from || top > to) continue;
    dividers.push(top * minimapScale - geometry.offset);
    const section = shown.sections.get(element.dataset.path);
    const diff = section?.diff;
    if (!diff || !diffHasTable(section)) continue;
    let y = section.diffBox.offsetTop;
    let first = 0;
    const found = foundLinesOf(element.dataset.path);
    for (const hunk of diff.hunks) {
      if (y > to) break;
      const hunkBottom = y + hunkHeaderHeight + hunkLineCount(hunk) * diffLineHeight;
      if (hunkBottom < from) {
        y = hunkBottom;
        first += hunk.rows.length;
        continue;
      }
      context.fillStyle = colors.hunk;
      context.fillRect(0, y * minimapScale - geometry.offset, width, hunkHeaderHeight * minimapScale);
      y += hunkHeaderHeight;
      for (const parts of minimapLines(hunk, width)) {
        if (y > to) break;
        if (y + diffLineHeight >= from) {
          const top = y * minimapScale - geometry.offset;
          for (const part of parts) drawMinimapRow(context, hunk.rows[part.index], part.x, top, part.width, colors);
          if (parts.some((part) => found?.has(first + part.index))) {
            context.fillStyle = colors.found;
            context.fillRect(0, top, width, minimapLineHeight);
          }
        }
        y += diffLineHeight;
      }
      first += hunk.rows.length;
    }
  }
  context.fillStyle = colors.edge;
  for (const y of dividers) context.fillRect(0, y, width, 1);
  minimapView.style.top = `${list.scrollTop * minimapScale - geometry.offset}px`;
  minimapView.style.height = `${geometry.slider}px`;
}

function minimapY(event) {
  return event.clientY - minimap.getBoundingClientRect().top;
}

function minimapDragRate(geometry) {
  return geometry.overflow > 0 ? geometry.farthest / Math.max(1, geometry.strip - geometry.slider) : 1 / minimapScale;
}

minimap.addEventListener("mousedown", (event) => {
  if (event.button !== 0) return;
  event.preventDefault();
  const y = minimapY(event);
  const sliderTop = minimapView.offsetTop;
  if (y < sliderTop || y > sliderTop + minimapView.offsetHeight) {
    remember();
    list.scrollTop = (y + minimapOffset) / minimapScale - list.clientHeight / 2;
  }
  minimapDrag = { fromY: y, fromScroll: list.scrollTop, rate: minimapDragRate(minimapGeometry()) };
  minimap.classList.add("is-dragging");
});

window.addEventListener("mousemove", (event) => {
  if (!minimapDrag) return;
  list.scrollTop = minimapDrag.fromScroll + (minimapY(event) - minimapDrag.fromY) * minimapDrag.rate;
});

window.addEventListener("mouseup", () => {
  if (!minimapDrag) return;
  minimapDrag = null;
  minimap.classList.remove("is-dragging");
});

const findField = document.querySelector(".find-field");
const findCount = document.querySelector(".find-count");
const findScrollFraction = 1 / 3;
const loweredLines = new WeakMap();
const find = { query: "", matches: [], current: -1, foundLines: new Map(), frame: 0 };

function linesOf(diff) {
  let lines = loweredLines.get(diff);
  if (lines) return lines;
  lines = diff.hunks.flatMap((hunk) => hunk.rows.map((row) => row.text.toLowerCase()));
  loweredLines.set(diff, lines);
  return lines;
}

function foundLinesOf(path) {
  return find.query ? find.foundLines.get(path) : null;
}

function sectionsInOrder() {
  return [...list.querySelectorAll(".file-section:not(.is-filtered-out)")].map((element) => shown.sections.get(element.dataset.path)).filter(Boolean);
}

function runFind() {
  const query = findField.value.toLowerCase();
  const previous = find.matches[find.current];
  find.query = query;
  find.matches = [];
  find.foundLines = new Map();
  if (query) {
    const watch = activeWatch();
    for (const section of sectionsInOrder()) loadDiff(section, watch);
    for (const section of sectionsInOrder()) {
      const diff = section.diff;
      if (!diff || diff.binary) continue;
      const lines = linesOf(diff);
      const found = new Set();
      lines.forEach((text, line) => {
        let at = text.indexOf(query);
        while (at >= 0) {
          find.matches.push({ path: section.file, line, start: at, end: at + query.length });
          found.add(line);
          at = text.indexOf(query, at + query.length);
        }
      });
      if (found.size) find.foundLines.set(section.file, found);
    }
  }
  const kept = previous ? find.matches.findIndex((match) => match.path === previous.path && match.line >= previous.line) : -1;
  find.current = find.matches.length ? Math.max(0, kept) : -1;
  renderFindCount();
  paintFind();
  scheduleMinimap();
}

function scheduleFind() {
  if (find.frame) return;
  find.frame = requestAnimationFrame(() => {
    find.frame = 0;
    runFind();
  });
}

function renderFindCount() {
  findCount.textContent = !find.query ? "" : find.matches.length ? `${find.current + 1} of ${find.matches.length}` : "No matches";
}

function rangeIn(cell, start, end) {
  const range = document.createRange();
  const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
  let passed = 0;
  let opened = false;
  for (let node = walker.nextNode(); node; node = walker.nextNode()) {
    const length = node.data.length;
    if (!opened && start <= passed + length) {
      range.setStart(node, start - passed);
      opened = true;
    }
    if (opened && end <= passed + length) {
      range.setEnd(node, end - passed);
      return range;
    }
    passed += length;
  }
  return null;
}

function eraseHighlight(name) {
  window.CSS?.highlights?.get(name)?.clear();
  window.CSS?.highlights?.delete(name);
}

function paintFind() {
  if (!window.CSS?.highlights) return;
  eraseHighlight("find");
  eraseHighlight("find-current");
  if (!find.query) return;
  const ranges = [];
  let currentRange = null;
  find.matches.forEach((match, index) => {
    const section = shown.sections.get(match.path);
    const cell = section?.renderedDiff === section?.diff ? section?.codeCells?.[match.line] : null;
    if (!cell) return;
    const range = rangeIn(cell, match.start, match.end);
    if (!range) return;
    if (index === find.current) currentRange = range;
    else ranges.push(range);
  });
  CSS.highlights.set("find", new Highlight(...ranges));
  if (currentRange) CSS.highlights.set("find-current", new Highlight(currentRange));
}

function showFound(step) {
  if (!find.matches.length) return;
  find.current = (find.current + step + find.matches.length) % find.matches.length;
  const match = find.matches[find.current];
  const section = shown.sections.get(match.path);
  if (!section) return;
  closeFileView();
  if (isFolded(section)) setOpen(section, true);
  if (section.renderedDiff !== section.diff) renderDiff(section);
  const cell = section.codeCells?.[match.line];
  if (cell) list.scrollTop = cell.offsetTop - list.clientHeight * findScrollFraction;
  renderFindCount();
  paintFind();
}

findField.addEventListener("input", scheduleFind);

findField.addEventListener("keydown", (event) => {
  if (event.key === "Enter") {
    event.preventDefault();
    if (find.query !== findField.value.toLowerCase()) runFind();
    showFound(event.shiftKey ? -1 : find.current < 0 ? 0 : 1);
    return;
  }
  if (event.key !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  findField.value = "";
  runFind();
  findField.blur();
});

document.addEventListener("keydown", (event) => {
  if (!(event.metaKey || event.ctrlKey) || event.key.toLowerCase() !== "f") return;
  event.preventDefault();
  findField.focus();
  findField.select();
});

minimap.addEventListener("mousemove", (event) => {
  const y = (minimapY(event) + minimapOffset) / minimapScale;
  const section = shownSections().find((candidate) => candidate.offsetTop + candidate.offsetHeight > y);
  minimap.title = section ? section.dataset.path : "";
});

list.addEventListener("click", (event) => {
  const fold = event.target.closest(".file-fold");
  if (fold) {
    const section = sectionOfElement.get(fold.closest(".file-section"));
    if (section) setOpen(section, isFolded(section));
  }
});

const changeMapCanvas = createCanvas(document.querySelector(".change-map"));
const changeMap = { watchId: null, version: -1, placed: false, boxes: "all" };
const mapBoxButtons = [...document.querySelectorAll(".map-boxes")];

function renderMapBoxes() {
  for (const button of mapBoxButtons) button.setAttribute("aria-pressed", String(button.dataset.boxes === changeMap.boxes));
}

for (const button of mapBoxButtons) {
  button.addEventListener("click", () => {
    if (button.dataset.boxes === changeMap.boxes) return;
    changeMap.boxes = button.dataset.boxes;
    renderMapBoxes();
    call("set_setting", { key: "map_boxes", value: changeMap.boxes }).catch(() => {});
    showChangeMap(activeWatch()).catch(() => {});
  });
}

function placeChangeMap() {
  if (!changeMapCanvas.key || changeMap.placed || !changeMapCanvas.viewport.clientWidth) return;
  setView(changeMapCanvas, shown.views.get(changeMapCanvas.key) || widthFilledView(changeMapCanvas));
  flushView(changeMapCanvas);
  changeMap.placed = true;
}

const keptMaps = new Map();

function forgetMaps(liveIds) {
  for (const key of keptMaps.keys()) if (!liveIds.has(key.split("\n")[0])) keptMaps.delete(key);
}

async function showChangeMap(watch) {
  if (!watch) {
    changeMapCanvas.world.replaceChildren();
    changeMapCanvas.key = "";
    Object.assign(changeMap, { watchId: null, version: -1, placed: false, drawnBoxes: null });
    return;
  }
  if (watch.id === changeMap.watchId && watch.mapped === changeMap.version && changeMap.boxes === changeMap.drawnBoxes) return;
  const blank = changeMapCanvas.world.childElementCount === 0;
  const fresh = blank || watch.id !== changeMap.watchId || changeMap.boxes !== changeMap.drawnBoxes;
  const boxes = changeMap.boxes;
  Object.assign(changeMap, { watchId: watch.id, version: watch.mapped, drawnBoxes: boxes });
  const drawingKey = `${watch.id}\n${boxes}`;
  const kept = keptMaps.get(drawingKey);
  let svg = kept?.version === watch.mapped ? kept.svg : null;
  if (svg === null) {
    countLoading("map", watch.id, 1);
    try {
      svg = await changeMapOf(watch.id);
    } finally {
      countLoading("map", watch.id, -1);
    }
    keptMaps.set(drawingKey, { version: watch.mapped, svg });
  }
  if (changeMap.watchId !== watch.id || changeMap.drawnBoxes !== boxes) return;
  if (fresh && changeMapCanvas.settleTimer) {
    clearTimeout(changeMapCanvas.settleTimer);
    settleView(changeMapCanvas);
  }
  changeMapCanvas.world.innerHTML = svg;
  focusMap(focusedFolders());
  if (!fresh) return;
  changeMapCanvas.key = svg ? viewKey(watch.id, "", `change-map ${boxes}`) : "";
  changeMap.placed = false;
  placeChangeMap();
}

new ResizeObserver(placeChangeMap).observe(changeMapCanvas.viewport);

function focusMap(folders) {
  const drawing = changeMapCanvas.world.querySelector("svg");
  if (!drawing) return;
  const boxes = [...drawing.querySelectorAll(".bx")];
  const focused = new Set(boxes.map((box) => box.dataset.folder).filter((folder) => folders?.has(folder)));
  const neighbours = new Set(focused);
  for (const edge of drawing.querySelectorAll(".sm")) {
    const touches = focused.has(edge.dataset.from) || focused.has(edge.dataset.to);
    edge.classList.toggle("is-lit", touches);
    if (touches) neighbours.add(edge.dataset.from).add(edge.dataset.to);
  }
  for (const box of boxes) box.classList.toggle("is-lit", neighbours.has(box.dataset.folder));
  drawing.classList.toggle("is-focused", focused.size > 0);
}

function picked() {
  if (shown.picked.id !== shown.activeId) shown.picked = { id: shown.activeId, paths: new Set(), anchor: null, box: null };
  return shown.picked;
}

function focusedFolders() {
  const picks = picked();
  if (picks.box) return new Set([picks.box]);
  return picks.paths.size ? new Set([...picks.paths].map(folderOfPath)) : null;
}

function isFilteredOut(path) {
  const { paths } = picked();
  return paths.size > 0 && !paths.has(path);
}

function applyPicks() {
  const { paths } = picked();
  for (const row of changeTree.querySelectorAll(".tree-row.is-file")) row.classList.toggle("is-selected", paths.has(row.dataset.path));
  for (const [path, section] of shown.sections) section.element.classList.toggle("is-filtered-out", isFilteredOut(path));
  focusMap(focusedFolders());
  renderSteps();
  scheduleMinimap();
  if (find.query) scheduleFind();
}

function clearFilePicks() {
  Object.assign(picked(), { paths: new Set(), anchor: null, box: null });
}

function pickBox(folder) {
  const picks = picked();
  const changed = activeWatch()?.changed ?? [];
  Object.assign(picks, { box: folder, anchor: null, paths: new Set(changed.filter((file) => folderOfPath(file.path) === folder).map((file) => file.path)) });
}

document.querySelector(".change-map").addEventListener("click", (event) => {
  const panned = changeMapCanvas.justPanned;
  changeMapCanvas.justPanned = false;
  if (panned || event.target.closest(".map-bar")) return;
  const folder = event.target.closest(".bx")?.dataset.folder ?? null;
  if (folder === null || folder === picked().box) clearFilePicks();
  else pickBox(folder);
  applyPicks();
  list.scrollTop = 0;
});


function treeOf(changed) {
  const root = { folders: new Map(), files: [] };
  for (const file of changed) {
    const parts = file.path.split("/");
    let folder = root;
    for (const part of parts.slice(0, -1)) {
      if (!folder.folders.has(part)) folder.folders.set(part, { folders: new Map(), files: [] });
      folder = folder.folders.get(part);
    }
    folder.files.push({ name: parts[parts.length - 1], file });
  }
  return root;
}

function compacted(name, folder) {
  while (folder.files.length === 0 && folder.folders.size === 1) {
    const [childName, child] = folder.folders.entries().next().value;
    name = `${name}/${childName}`;
    folder = child;
  }
  return { name, folder };
}

function treeRow(depth, className) {
  const row = document.createElement("div");
  row.className = `tree-row ${className}`;
  row.style.paddingLeft = `calc(${depth} * var(--tree-indent) + 5px)`;
  return row;
}

function folderTotals(folder) {
  const totals = { added: 0, removed: 0 };
  for (const { file } of folder.files) {
    totals.added += file.added;
    totals.removed += file.removed;
  }
  for (const child of folder.folders.values()) {
    const inner = folderTotals(child);
    totals.added += inner.added;
    totals.removed += inner.removed;
  }
  return totals;
}

function countsOf(added, removed) {
  const counts = document.createElement("span");
  counts.className = "tree-counts";
  if (added) counts.insertAdjacentHTML("beforeend", `<span class="tree-added">+${added}</span>`);
  if (removed) counts.insertAdjacentHTML("beforeend", `<span class="tree-removed">−${removed}</span>`);
  return counts;
}

function onlyUntracked(folder) {
  return folder.files.every(({ file }) => file.untracked) && [...folder.folders.values()].every(onlyUntracked);
}

function folderRow(depth, name, key, folder) {
  const row = treeRow(depth, onlyUntracked(folder) ? "is-folder is-untracked" : "is-folder");
  row.dataset.folder = key;
  const fold = document.createElement("span");
  fold.className = "tree-fold";
  fold.textContent = foldedNow().has(key) ? "▸" : "▾";
  const label = document.createElement("span");
  label.className = "tree-name";
  label.textContent = name;
  row.append(fold, label);
  if (foldedNow().has(key)) {
    const totals = folderTotals(folder);
    row.append(countsOf(totals.added, totals.removed));
  }
  return row;
}

function fileRow(depth, name, file) {
  const row = treeRow(depth, `is-file${file.status === "removed" ? " is-removed" : ""}${file.untracked ? " is-untracked" : ""}`);
  row.dataset.path = file.path;
  row.title = file.renamed_from ? `${file.path}\nRenamed from ${file.renamed_from}` : file.path;
  if (picked().paths.has(file.path)) row.classList.add("is-selected");
  const foldColumn = document.createElement("span");
  foldColumn.className = "tree-fold";
  const label = document.createElement("span");
  label.className = `tree-name ${file.status}`;
  label.textContent = name;
  row.append(foldColumn, label, countsOf(file.added, file.removed));
  return row;
}

function childFolders(folder, prefix) {
  return sortedFolders(folder)
    .map(([name, child]) => {
      const shownFolder = compacted(name, child);
      return { name: shownFolder.name, folder: shownFolder.folder, key: `${prefix}${shownFolder.name}/` };
    });
}

function folderKeysWithin(folder, key) {
  return [key, ...childFolders(folder, key).flatMap((child) => folderKeysWithin(child.folder, child.key))];
}

function treeRows(folder, depth, prefix, rows) {
  for (const child of childFolders(folder, prefix)) {
    shown.folders.set(child.key, child.folder);
    rows.push(folderRow(depth, child.name, child.key, child.folder));
    if (!foldedNow().has(child.key)) treeRows(child.folder, depth + 1, child.key, rows);
  }
  for (const { name, file } of sortedFiles(folder)) rows.push(fileRow(depth, name, file));
  return rows;
}

function renderTree(watch) {
  if (shown.treeId !== (watch?.id ?? null)) {
    shown.treeId = watch?.id ?? null;
    changeTree.scrollTop = 0;
  }
  renderTotals(watch);
  shown.folders.clear();
  if (!watch) {
    changeTree.replaceChildren();
    return;
  }
  const matching = watch.changed.filter((file) => nameMatches(file.path));
  const root = treeOf(matching);
  const rootKey = `${watch.id}\n/`;
  shown.folders.set(rootKey, root);
  const rows = [folderRow(0, folderName(watch.folder), rootKey, root)];
  if (!foldedNow().has(rootKey)) treeRows(root, 1, rootKey, rows);
  if (!matching.length && shown.search) {
    const empty = treeRow(1, "is-empty");
    empty.textContent = "No file names match";
    rows.push(empty);
  }
  changeTree.replaceChildren(...rows);
}

function foldedNow() {
  return shown.search ? shown.searchFolded : shown.folded;
}

function nameMatches(path) {
  return !shown.search || path.slice(path.lastIndexOf("/") + 1).toLowerCase().includes(shown.search);
}

function searchFor(text) {
  const search = text.trim().toLowerCase();
  if (search === shown.search) return;
  shown.search = search;
  shown.searchFolded.clear();
  renderTree(activeWatch());
}

treeSearch.addEventListener("input", () => searchFor(treeSearch.value));

treeSearch.addEventListener("keydown", (event) => {
  if (event.key !== "Escape") return;
  event.preventDefault();
  event.stopPropagation();
  treeSearch.value = "";
  searchFor("");
});

function renderTotals(watch) {
  if (!watch) {
    changeCounts.replaceChildren();
    return;
  }
  const added = watch.changed.reduce((total, file) => total + file.added, 0);
  const removed = watch.changed.reduce((total, file) => total + file.removed, 0);
  changeCounts.innerHTML = `<span class="tree-counts"><span class="tree-added">+${added}</span><span class="tree-removed">−${removed}</span></span>`;
}

function foldWithin(key, fold) {
  const folder = shown.folders.get(key);
  if (!folder) return;
  for (const within of folderKeysWithin(folder, key)) {
    if (fold) foldedNow().add(within);
    else foldedNow().delete(within);
  }
}

function folderOfPath(path) {
  return path.includes("/") ? path.slice(0, path.lastIndexOf("/")) : path;
}

function pickFile(path, event) {
  const picks = picked();
  picks.box = null;
  if (event.shiftKey && picks.anchor) {
    const order = [...changeTree.querySelectorAll(".tree-row.is-file")].map((row) => row.dataset.path);
    const from = order.indexOf(picks.anchor);
    const to = order.indexOf(path);
    if (from >= 0 && to >= 0) {
      picks.paths = new Set(order.slice(Math.min(from, to), Math.max(from, to) + 1));
      return;
    }
  }
  picks.anchor = path;
  if (event.metaKey || event.ctrlKey) {
    if (picks.paths.has(path)) picks.paths.delete(path);
    else picks.paths.add(path);
    return;
  }
  picks.paths = picks.paths.size === 1 && picks.paths.has(path) ? new Set() : new Set([path]);
}

changeTree.addEventListener("click", (event) => {
  const folder = event.target.closest(".tree-row.is-folder");
  if (folder) {
    const key = folder.dataset.folder;
    const folded = foldedNow();
    const folding = !folded.has(key);
    if (event.metaKey) foldWithin(key, folding);
    else if (folding) folded.add(key);
    else folded.delete(key);
    renderTree(activeWatch());
    return;
  }
  const file = event.target.closest(".tree-row.is-file");
  if (!file) return;
  pickFile(file.dataset.path, event);
  applyPicks();
  if (!file.classList.contains("is-selected")) return;
  const section = sectionShowing(file.dataset.path);
  if (!section) return;
  remember();
  closeFileView();
  list.scrollTop = section.offsetTop;
});

const codeLines = new WeakMap();
const placesAsked = new Map();
const placeSearchDelay = 60;
const landedFor = 1200;
const pointing = { cell: null, start: -1, end: -1, timer: 0, places: null };
const travel = { back: [], forward: [] };
const historyButtons = { back: reviewBar.querySelector('[data-history="back"]'), forward: reviewBar.querySelector('[data-history="forward"]') };
const fileView = { open: false, path: "", element: null, body: null, names: null };

function wordCharacter(character) {
  return /[\p{L}\p{N}_$]/u.test(character);
}

function offsetInCell(cell, node, offset) {
  const walker = document.createTreeWalker(cell, NodeFilter.SHOW_TEXT);
  let passed = 0;
  for (let text = walker.nextNode(); text; text = walker.nextNode()) {
    if (text === node) return passed + offset;
    passed += text.data.length;
  }
  return -1;
}

function caretAt(x, y) {
  if (document.caretPositionFromPoint) {
    const position = document.caretPositionFromPoint(x, y);
    return position ? { node: position.offsetNode, offset: position.offset } : null;
  }
  const range = document.caretRangeFromPoint?.(x, y);
  return range ? { node: range.startContainer, offset: range.startOffset } : null;
}

function wordAt(cell, event) {
  const caret = caretAt(event.clientX, event.clientY);
  if (!caret || !cell.contains(caret.node)) return null;
  const at = offsetInCell(cell, caret.node, caret.offset);
  const text = cell.textContent;
  if (at < 0) return null;
  let start = at;
  let end = at;
  while (start > 0 && wordCharacter(text[start - 1])) start -= 1;
  while (end < text.length && wordCharacter(text[end])) end += 1;
  if (start === end || /^\p{N}/u.test(text.slice(start, end))) return null;
  return { start, end };
}

function placesOf(path, line, column) {
  const watch = activeWatch();
  if (!watch) return Promise.resolve(null);
  const key = `${watch.id}\n${watch.version}\n${path}\n${line}\n${column}`;
  if (!placesAsked.has(key)) {
    placesAsked.set(key, callJson("places", { id: watch.id, file: path, line, column }).catch(() => null));
  }
  return placesAsked.get(key);
}

function clearPointing() {
  clearTimeout(pointing.timer);
  pointing.cell = null;
  pointing.places = null;
  document.body.classList.remove("is-pointing");
  eraseHighlight("goto");
}

function pointAt(cell, word) {
  if (pointing.cell === cell && pointing.start === word.start) return;
  clearPointing();
  Object.assign(pointing, { cell, start: word.start, end: word.end });
  const target = codeLines.get(cell);
  pointing.timer = setTimeout(async () => {
    const places = await placesOf(target.path, target.line, word.start);
    if (pointing.cell !== cell || pointing.start !== word.start || !places?.places.length) return;
    pointing.places = places;
    document.body.classList.add("is-pointing");
    const range = rangeIn(cell, word.start, word.end);
    if (range && window.CSS?.highlights) CSS.highlights.set("goto", new Highlight(range));
  }, placeSearchDelay);
}

document.addEventListener("mousemove", (event) => {
  if (!event.metaKey) {
    if (pointing.cell) clearPointing();
    return;
  }
  const cell = event.target.closest?.(".diff-code, .file-code");
  const word = cell && codeLines.has(cell) ? wordAt(cell, event) : null;
  if (!word) {
    if (pointing.cell) clearPointing();
    return;
  }
  pointAt(cell, word);
});

document.addEventListener("keyup", (event) => {
  if (event.key === "Meta") clearPointing();
});

window.addEventListener("blur", clearPointing);

document.addEventListener("click", async (event) => {
  if (!event.metaKey) return;
  const cell = event.target.closest?.(".diff-code, .file-code");
  if (!cell || !codeLines.has(cell)) return;
  const word = wordAt(cell, event);
  if (!word) return;
  event.preventDefault();
  const target = codeLines.get(cell);
  const places = await placesOf(target.path, target.line, word.start);
  if (!places?.places.length) return;
  const range = rangeIn(cell, word.start, word.end);
  const anchor = range ? range.getBoundingClientRect() : cell.getBoundingClientRect();
  if (places.places.length === 1 && places.places[0].inside) {
    goTo(places.places[0]);
    return;
  }
  openPicker(places, anchor);
});

const picker = document.createElement("div");
picker.className = "place-picker";
picker.hidden = true;
picker.setAttribute("role", "listbox");
document.body.append(picker);

function baseName(path) {
  return path.slice(path.lastIndexOf("/") + 1);
}

function openPicker(places, anchor) {
  const title = document.createElement("div");
  title.className = "picker-title";
  title.textContent = places.kind === "callers" ? `Callers (${places.places.length})` : places.places.length > 1 ? `Definitions (${places.places.length})` : "Definition";
  const rows = places.places.map((place, index) => {
    const row = document.createElement("button");
    row.type = "button";
    row.className = "picker-row";
    row.dataset.index = String(index);
    row.disabled = !place.inside;
    row.title = `${place.path}:${place.line}`;
    const where = document.createElement("span");
    where.className = "picker-where";
    where.textContent = place.inside ? `${baseName(place.path)}:${place.line}` : `Outside the repo · ${baseName(place.path)}:${place.line}`;
    const code = document.createElement("span");
    code.className = "picker-code";
    code.textContent = place.text;
    row.append(where, code);
    row.addEventListener("click", () => {
      closePicker();
      goTo(place);
    });
    return row;
  });
  picker.replaceChildren(title, ...rows);
  picker.hidden = false;
  const width = picker.offsetWidth;
  const height = picker.offsetHeight;
  const left = Math.max(8, Math.min(anchor.left, window.innerWidth - width - 8));
  const below = anchor.bottom + 4;
  picker.style.left = `${left}px`;
  picker.style.top = `${below + height > window.innerHeight - 8 ? Math.max(8, anchor.top - height - 4) : below}px`;
  picker.querySelector(".picker-row:not(:disabled)")?.focus();
}

function closePicker() {
  picker.hidden = true;
  picker.replaceChildren();
}

picker.addEventListener("keydown", (event) => {
  const rows = [...picker.querySelectorAll(".picker-row:not(:disabled)")];
  const at = rows.indexOf(document.activeElement);
  if (event.key === "ArrowDown" || event.key === "ArrowUp") {
    event.preventDefault();
    const step = event.key === "ArrowDown" ? 1 : -1;
    rows[(at + step + rows.length) % rows.length]?.focus();
  }
  if (event.key === "Escape") {
    event.preventDefault();
    event.stopPropagation();
    closePicker();
  }
});

document.addEventListener("mousedown", (event) => {
  if (!picker.hidden && !picker.contains(event.target)) closePicker();
});

function whereNow() {
  return fileView.open ? { file: fileView.path, scroll: fileView.body.scrollTop } : { list: list.scrollTop };
}

function renderHistory() {
  historyButtons.back.disabled = travel.back.length === 0;
  historyButtons.forward.disabled = travel.forward.length === 0;
}

function remember() {
  travel.back.push(whereNow());
  travel.forward = [];
  renderHistory();
}

async function restore(place) {
  if (place.file) {
    await openFileView(place.file);
    fileView.body.scrollTop = place.scroll;
    return;
  }
  closeFileView();
  list.scrollTop = place.list;
}

function travelThrough(from, to) {
  const place = from.pop();
  if (!place) return;
  to.push(whereNow());
  renderHistory();
  restore(place);
}

reviewBar.addEventListener("click", (event) => {
  const step = event.target.closest(".review-history-step");
  if (!step) return;
  if (step.dataset.history === "back") travelThrough(travel.back, travel.forward);
  else travelThrough(travel.forward, travel.back);
});

document.addEventListener("keydown", (event) => {
  if (!event.metaKey || (event.key !== "ArrowLeft" && event.key !== "ArrowRight")) return;
  if (event.target.closest?.("input, textarea")) return;
  event.preventDefault();
  if (event.key === "ArrowLeft") travelThrough(travel.back, travel.forward);
  else travelThrough(travel.forward, travel.back);
});

function land(row) {
  row.classList.add("is-landed");
  setTimeout(() => row.classList.remove("is-landed"), landedFor);
}

function lineInList(place) {
  const section = shown.sections.get(place.path);
  if (!section?.diff || section.element.offsetParent === null) return null;
  const rows = section.diff.hunks.flatMap((hunk) => hunk.rows);
  const index = rows.findIndex((row) => row.kind !== "removed" && row.new === place.line);
  return index < 0 ? null : { section, index };
}

async function goTo(place) {
  if (!place.inside) return;
  remember();
  const found = lineInList(place);
  if (found) {
    closeFileView();
    if (isFolded(found.section)) setOpen(found.section, true);
    if (found.section.renderedDiff !== found.section.diff) renderDiff(found.section);
    const cell = found.section.codeCells?.[found.index];
    if (!cell) return;
    list.scrollTop = cell.offsetTop - list.clientHeight * findScrollFraction;
    land(cell.parentElement);
    return;
  }
  await openFileView(place.path);
  const row = fileView.body.children[place.line - 1];
  if (!row) return;
  fileView.body.scrollTop = row.offsetTop - fileView.body.clientHeight * findScrollFraction;
  land(row);
}

function buildFileView() {
  const element = document.createElement("div");
  element.className = "file-view";
  element.hidden = true;
  const bar = document.createElement("header");
  bar.className = "full-bar";
  const names = document.createElement("div");
  names.className = "full-names";
  const close = document.createElement("button");
  close.type = "button";
  close.className = "full-close";
  close.setAttribute("aria-label", "Close the file");
  close.title = "Close the file";
  close.innerHTML = icons.minimize;
  close.addEventListener("click", () => {
    remember();
    closeFileView();
  });
  bar.append(names, close);
  const body = document.createElement("div");
  body.className = "file-lines";
  element.append(bar, body);
  review.append(element);
  Object.assign(fileView, { element, body, names });
}

async function openFileView(path) {
  const watch = activeWatch();
  if (!watch) return;
  if (!fileView.element) buildFileView();
  if (!(fileView.open && fileView.path === path)) {
    const { lines, tokens } = await callJson("file", { id: watch.id, file: path });
    fileView.names.replaceChildren(...fileNames(path));
    fileView.body.replaceChildren(...lines.map((text, index) => {
      const row = document.createElement("div");
      row.className = "file-line";
      const number = document.createElement("span");
      number.className = "diff-number";
      number.textContent = String(index + 1);
      const code = paintedCode(text, [], tokens[index] ?? [], "file-code");
      codeLines.set(code, { path, line: index + 1, row });
      row.append(number, code);
      return row;
    }));
  }
  fileView.path = path;
  fileView.open = true;
  fileView.element.hidden = false;
  document.body.classList.add("is-reading-file");
}

function closeFileView() {
  if (!fileView.open) return;
  fileView.open = false;
  fileView.element.hidden = true;
  document.body.classList.remove("is-reading-file");
}

document.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || !fileView.open || !picker.hidden) return;
  if (event.target.closest?.("input, textarea")) return;
  event.preventDefault();
  remember();
  closeFileView();
});

async function refresh() {
  const ticket = ++shown.ticket;
  const watches = await callJson("list_watches");
  if (ticket !== shown.ticket) return;
  const opened = shown.loaded ? watches.find((watch) => watch.machine && !shown.watches.some((known) => known.id === watch.id)) : null;
  shown.loaded = true;
  shown.watches = watches;
  if (opened) shown.activeId = opened.id;
  renderRemotePicker().catch(() => {});
  const ids = new Set(watches.map((watch) => watch.id));
  for (const key of shown.views.keys()) if (!ids.has(key.split("\n")[0])) shown.views.delete(key);
  for (const key of shown.folded) if (!ids.has(key.split("\n")[0])) shown.folded.delete(key);
  for (const id of shown.scrolls.keys()) if (!ids.has(id)) shown.scrolls.delete(id);
  forgetSections(ids);
  forgetHistories(ids);
  forgetMaps(ids);
  if (!ids.has(shown.activeId)) shown.activeId = watches[0]?.id ?? null;
  await showActive(ticket);
}

async function showActive(ticket) {
  const active = activeWatch();
  document.body.classList.toggle("is-empty", !active);
  renderBranches();
  renderBusy();
  renderStatus(active);
  showHistory(active).catch(() => {});
  showChangeMap(active).catch(() => {});
  await drawFiles(active, ticket);
  if (ticket !== shown.ticket) return;
  renderTree(active);
}

branchTabs.addEventListener("click", async (event) => {
  const tab = event.target.closest(".branch-tab");
  if (!tab) return;
  if (event.target.closest(".branch-close")) {
    await call("stop_watching", { id: tab.dataset.id });
    return;
  }
  if (tab.dataset.id === shown.activeId) return;
  shown.activeId = tab.dataset.id;
  await showActive(++shown.ticket);
});

branchTabs.addEventListener("wheel", (event) => {
  if (event.deltaX !== 0 || event.deltaY === 0) return;
  event.preventDefault();
  branchTabs.scrollLeft += event.deltaY;
}, { passive: false });

whenBranchTapped((branch) => {
  const watch = shown.watches.find((candidate) => candidate.branch === branch && candidate.machine === activeWatch()?.machine);
  if (!watch || watch.id === shown.activeId) return false;
  shown.activeId = watch.id;
  showActive(++shown.ticket);
  return true;
});

scheduleMinimap();
const savedSettings = await callJson("settings");
const saveSetting = (key) => (value) => call("set_setting", { key, value }).catch(() => {});
startPanes({ layout: savedSettings.pane_layout, sizes: savedSettings.pane_sizes }, {
  save: { layout: saveSetting("pane_layout"), sizes: saveSetting("pane_sizes") },
  shown: (panel) => {
    if (panel === "map") placeChangeMap();
    if (panel === "diffs") scheduleMinimap();
  }
});
if (fileSorts[savedSettings.file_sort]) shown.sort = savedSettings.file_sort;
renderSort();
if (mapBoxButtons.some((button) => button.dataset.boxes === savedSettings.map_boxes)) changeMap.boxes = savedSettings.map_boxes;
renderMapBoxes();
if (diffViewButtons.some((button) => button.dataset.view === savedSettings.diff_view)) shown.diffView = savedSettings.diff_view;
renderDiffView();
startRemotePicker({ openIds: () => new Set(shown.watches.map((watch) => watch.id)), folderName });
whenChanged(refresh);
await refresh();
