async function api(path, options) {
  const response = await fetch(path, options);
  if (!response.ok) throw new Error(await response.text());
  return response;
}

function query(parameters) {
  return Object.entries(parameters).map(([key, value]) => `${key}=${encodeURIComponent(value)}`).join("&");
}

const zoomLevels = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.25, 1.5, 2, 3, 4, 6, 8];
const minimumZoom = zoomLevels[0];
const maximumZoom = zoomLevels[zoomLevels.length - 1];
const panThreshold = 4;
const pinchSensitivity = 0.01;
const largestPinchStep = 25;
const viewAnimationDuration = 240;
const viewSettleDelay = 150;
const wheelLineHeight = 16;

const tabs = document.querySelector(".tabs");
const list = document.querySelector(".files");
const changeTree = document.querySelector(".change-tree");
const statusLine = document.querySelector(".status-line");

const pointer = { pan: null, gesture: null };
const shown = { watches: [], activeId: null, listedId: null, sections: new Map(), notRead: [], views: new Map(), chosen: new Map(), folded: new Set(), treeId: null, scrolls: new Map(), full: null, ticket: 0 };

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
  pointer.pan = null;
  renderCursor();
});

function folderName(folder) {
  return folder.split("/").filter(Boolean).pop() || folder;
}

function tabTitle(watch) {
  return watch.branch && watch.branch !== "HEAD" ? watch.branch : folderName(watch.folder);
}

function viewKey(id, file, sequence) {
  return `${id}\n${file}\n${sequence}`;
}

function chosenKey(id, file) {
  return `${id}\n${file}`;
}

function activeWatch() {
  return shown.watches.find((watch) => watch.id === shown.activeId) || null;
}

function renderTabs() {
  tabs.replaceChildren(...shown.watches.map((watch) => {
    const tab = document.createElement("div");
    tab.className = "tab" + (watch.id === shown.activeId ? " is-active" : "");
    tab.dataset.id = watch.id;
    tab.title = watch.folder;
    const names = document.createElement("div");
    names.className = "tab-names";
    const branch = document.createElement("span");
    branch.className = "tab-branch";
    branch.textContent = tabTitle(watch);
    const folder = document.createElement("span");
    folder.className = "tab-folder";
    folder.textContent = folderName(watch.folder);
    names.append(branch, folder);
    const close = document.createElement("button");
    close.type = "button";
    close.className = "tab-close";
    close.setAttribute("aria-label", `Stop watching ${tabTitle(watch)}`);
    close.textContent = "×";
    tab.append(names, close);
    return tab;
  }));
}

function statusOf(watch) {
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
  where.textContent = `${watch.folder} since ${watch.baseline}`;
  const state = document.createElement("span");
  state.textContent = statusOf(watch);
  if (!watch.building && watch.error) state.className = "is-failed";
  statusLine.replaceChildren(where, state);
}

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

function fileHeader(file, opensFull) {
  const header = document.createElement("header");
  header.className = "file-header";
  header.title = file;
  header.append(...fileNames(file));
  const actions = document.createElement("div");
  actions.className = "file-actions";
  actions.innerHTML = `<button type="button" class="file-step" data-step="-1" aria-label="Previous file">↑</button><button type="button" class="file-step" data-step="1" aria-label="Next file">↓</button>`;
  if (opensFull) actions.insertAdjacentHTML("beforeend", `<button type="button" class="file-full" aria-label="Full screen">⤢</button>`);
  header.append(actions);
  return header;
}

function stepSections() {
  const sections = [...list.querySelectorAll(".file-section")];
  sections.forEach((section, index) => {
    section.querySelector('[data-step="-1"]').disabled = index === 0;
    section.querySelector('[data-step="1"]').disabled = index === sections.length - 1;
  });
}

function renderGraphTabs(nav, graphs, active) {
  nav.replaceChildren(...graphs.map((graph) => {
    const tab = document.createElement("button");
    tab.type = "button";
    tab.className = "graph-tab" + (graph.id === active ? " is-active" : "");
    tab.dataset.sequence = graph.id;
    tab.textContent = graph.name;
    return tab;
  }));
}

function chosenSequence(watchId, file, graphs) {
  const chosen = shown.chosen.get(chosenKey(watchId, file));
  return graphs.some((graph) => graph.id === chosen) ? chosen : graphs[0]?.id ?? null;
}

async function drawingOf(watchId, sequence) {
  return (await api(`api/drawing?${query({ id: watchId, sequence })}`)).text();
}

function createSection(watch, file) {
  const element = document.createElement("section");
  element.className = "file-section";
  element.dataset.path = file;
  const graphTabs = document.createElement("nav");
  graphTabs.className = "graph-tabs";
  const picture = document.createElement("div");
  picture.className = "graph-picture";
  element.append(fileHeader(file, true), graphTabs, picture);
  return { element, graphTabs, picture, file, watchId: watch.id, graphs: [], sequence: null, version: -1 };
}

async function showGraph(section, watch) {
  const sequence = chosenSequence(section.watchId, section.file, section.graphs);
  if (sequence === section.sequence && section.version === watch.version) return;
  section.sequence = sequence;
  renderGraphTabs(section.graphTabs, section.graphs, sequence);
  const svg = await drawingOf(watch.id, sequence);
  if (section.sequence !== sequence) return;
  section.picture.innerHTML = svg;
  section.version = watch.version;
}

function notReadSection({ path, reason }) {
  const element = document.createElement("section");
  element.className = "file-section is-not-read";
  element.dataset.path = path;
  const note = document.createElement("p");
  note.className = "file-not-read";
  note.textContent = `Calls not read: ${reason}`;
  element.append(fileHeader(path, false), note);
  return element;
}

function placeNotRead(watch) {
  for (const element of shown.notRead) element.remove();
  shown.notRead = (watch?.notRead ?? []).map(notReadSection);
  list.append(...shown.notRead);
}

function dropSections() {
  for (const section of shown.sections.values()) section.element.remove();
  shown.sections.clear();
}

async function drawFiles(watch, ticket) {
  if (shown.listedId !== (watch?.id ?? null)) {
    if (shown.listedId) shown.scrolls.set(shown.listedId, list.scrollTop);
    dropSections();
    placeNotRead(null);
    shown.listedId = watch?.id ?? null;
  }
  if (!watch) return;
  const wanted = new Set(watch.files.map((file) => file.path));
  for (const [path, section] of shown.sections) {
    if (wanted.has(path)) continue;
    section.element.remove();
    shown.sections.delete(path);
  }
  const firstPlacing = shown.sections.size === 0;
  const placing = [];
  for (const file of watch.files) {
    let section = shown.sections.get(file.path);
    if (!section) {
      section = createSection(watch, file.path);
      shown.sections.set(file.path, section);
    }
    section.graphs = file.graphs;
    list.append(section.element);
    placing.push(showGraph(section, watch));
  }
  placeNotRead(watch);
  stepSections();
  await Promise.all(placing);
  if (ticket !== shown.ticket) return;
  if (firstPlacing) list.scrollTop = shown.scrolls.get(watch.id) ?? 0;
}

function sectionOf(path) {
  return [...list.querySelectorAll(".file-section")].find((section) => section.dataset.path === path) || null;
}

list.addEventListener("click", (event) => {
  const step = event.target.closest(".file-step");
  if (step) {
    const sections = [...list.querySelectorAll(".file-section")];
    const target = sections[sections.indexOf(step.closest(".file-section")) + Number(step.dataset.step)];
    if (target) list.scrollTop = target.offsetTop;
    return;
  }
  const full = event.target.closest(".file-full");
  if (full) {
    openFull(full.closest(".file-section").dataset.path);
    return;
  }
  const tab = event.target.closest(".graph-tab");
  if (!tab) return;
  const section = shown.sections.get(tab.closest(".file-section").dataset.path);
  const watch = activeWatch();
  if (!section || !watch || tab.dataset.sequence === section.sequence) return;
  shown.chosen.set(chosenKey(section.watchId, section.file), tab.dataset.sequence);
  showGraph(section, watch);
});

const stage = document.createElement("div");
stage.className = "full-view";
stage.hidden = true;
const stageBar = document.createElement("header");
stageBar.className = "full-bar";
const stageNames = document.createElement("div");
stageNames.className = "full-names";
const stageClose = document.createElement("button");
stageClose.type = "button";
stageClose.className = "full-close";
stageClose.setAttribute("aria-label", "Leave full screen");
stageClose.textContent = "×";
stageBar.append(stageNames, stageClose);
const stageTabs = document.createElement("nav");
stageTabs.className = "graph-tabs";
stage.append(stageBar, stageTabs);
const stageCanvas = createCanvas(stage);
document.body.append(stage);

async function showFullGraph(watch) {
  const full = shown.full;
  const sequence = chosenSequence(full.watchId, full.file, full.graphs);
  if (sequence === full.sequence && full.version === watch.version) return;
  const fresh = sequence !== full.sequence;
  full.sequence = sequence;
  renderGraphTabs(stageTabs, full.graphs, sequence);
  const svg = await drawingOf(watch.id, sequence);
  if (shown.full !== full || full.sequence !== sequence) return;
  if (fresh && stageCanvas.settleTimer) {
    clearTimeout(stageCanvas.settleTimer);
    settleView(stageCanvas);
  }
  stageCanvas.world.innerHTML = svg;
  full.version = watch.version;
  if (!fresh) return;
  stageCanvas.key = viewKey(watch.id, full.file, sequence);
  setView(stageCanvas, shown.views.get(stageCanvas.key) || widthFilledView(stageCanvas));
  flushView(stageCanvas);
}

function openFull(path) {
  const watch = activeWatch();
  const section = shown.sections.get(path);
  if (!watch || !section) return;
  shown.full = { watchId: watch.id, file: path, graphs: section.graphs, sequence: null, version: -1 };
  stageNames.replaceChildren(...fileNames(path));
  stage.hidden = false;
  stage.requestFullscreen?.().catch(() => {});
  showFullGraph(watch);
}

function closeFull() {
  if (!shown.full) return;
  if (stageCanvas.settleTimer) {
    clearTimeout(stageCanvas.settleTimer);
    settleView(stageCanvas);
  }
  stopViewAnimation(stageCanvas);
  if (pointer.pan?.canvas === stageCanvas) pointer.pan = null;
  pointer.gesture = null;
  const { file } = shown.full;
  shown.full = null;
  stageCanvas.key = "";
  stage.hidden = true;
  if (document.fullscreenElement) document.exitFullscreen().catch(() => {});
  const section = shown.sections.get(file);
  if (section) showGraph(section, activeWatch());
}

function refreshFull(watch) {
  const full = shown.full;
  if (!full) return;
  const file = watch?.id === full.watchId ? watch.files.find((candidate) => candidate.path === full.file) : null;
  if (!file) {
    closeFull();
    return;
  }
  full.graphs = file.graphs;
  showFullGraph(watch);
}

stageClose.addEventListener("click", closeFull);

stageTabs.addEventListener("click", (event) => {
  const tab = event.target.closest(".graph-tab");
  const full = shown.full;
  const watch = activeWatch();
  if (!tab || !full || !watch || tab.dataset.sequence === full.sequence) return;
  shown.chosen.set(chosenKey(full.watchId, full.file), tab.dataset.sequence);
  showFullGraph(watch);
});

document.addEventListener("fullscreenchange", () => {
  if (!document.fullscreenElement) closeFull();
});

function keyAction(event, canvas) {
  const commandHeld = event.metaKey || event.ctrlKey;
  const zoom = zoomActionsFor(canvas);
  if (event.shiftKey && event.code === "Digit1") return zoom.fit;
  if (event.code === "Digit0" && (event.shiftKey || commandHeld)) return zoom.actual;
  if (event.key === "=" || event.key === "+") return zoom.in;
  if (event.key === "-" || event.key === "_") return zoom.out;
  return null;
}

document.addEventListener("keydown", (event) => {
  if (!shown.full) return;
  if (event.key === "Escape") {
    event.preventDefault();
    closeFull();
    return;
  }
  const action = keyAction(event, stageCanvas);
  if (!action) return;
  event.preventDefault();
  action();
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
  row.style.paddingLeft = `calc(${depth} * var(--tree-indent) + 8px)`;
  return row;
}

function folderRow(depth, name, key) {
  const row = treeRow(depth, "is-folder");
  row.dataset.folder = key;
  const fold = document.createElement("span");
  fold.className = "tree-fold";
  fold.textContent = shown.folded.has(key) ? "▸" : "▾";
  const label = document.createElement("span");
  label.className = "tree-name";
  label.textContent = name;
  row.append(fold, label);
  return row;
}

function fileRow(depth, name, file) {
  const quiet = !sectionOf(file.path);
  const row = treeRow(depth, `is-file${quiet ? " is-quiet" : ""}${file.status === "removed" ? " is-removed" : ""}`);
  row.dataset.path = file.path;
  row.title = file.path;
  const dot = document.createElement("span");
  dot.className = `tree-dot ${file.status}`;
  const label = document.createElement("span");
  label.className = "tree-name";
  label.textContent = name;
  const counts = document.createElement("span");
  counts.className = "tree-counts";
  if (file.added) counts.insertAdjacentHTML("beforeend", `<span class="tree-added">+${file.added}</span>`);
  if (file.removed) counts.insertAdjacentHTML("beforeend", `<span class="tree-removed">−${file.removed}</span>`);
  row.append(dot, label, counts);
  return row;
}

function treeRows(folder, depth, prefix, rows) {
  const folders = [...folder.folders.entries()].sort(([left], [right]) => left.localeCompare(right));
  for (const [name, child] of folders) {
    const shownFolder = compacted(name, child);
    const key = `${prefix}${shownFolder.name}/`;
    rows.push(folderRow(depth, shownFolder.name, key));
    if (!shown.folded.has(key)) treeRows(shownFolder.folder, depth + 1, key, rows);
  }
  const files = [...folder.files].sort((left, right) => left.name.localeCompare(right.name));
  for (const { name, file } of files) rows.push(fileRow(depth, name, file));
  return rows;
}

function renderTree(watch) {
  if (shown.treeId !== (watch?.id ?? null)) {
    shown.treeId = watch?.id ?? null;
    changeTree.scrollTop = 0;
  }
  if (!watch) {
    changeTree.replaceChildren();
    return;
  }
  changeTree.replaceChildren(...treeRows(treeOf(watch.changed), 0, `${watch.id}\n`, []));
}

changeTree.addEventListener("click", (event) => {
  const folder = event.target.closest(".tree-row.is-folder");
  if (folder) {
    const key = folder.dataset.folder;
    if (shown.folded.has(key)) shown.folded.delete(key);
    else shown.folded.add(key);
    renderTree(activeWatch());
    return;
  }
  const file = event.target.closest(".tree-row.is-file:not(.is-quiet)");
  if (!file) return;
  const section = sectionOf(file.dataset.path);
  if (section) list.scrollTop = section.offsetTop;
});

async function refresh() {
  const ticket = ++shown.ticket;
  const watches = await (await api("api/watches")).json();
  if (ticket !== shown.ticket) return;
  shown.watches = watches;
  const ids = new Set(watches.map((watch) => watch.id));
  for (const key of shown.views.keys()) if (!ids.has(key.split("\n")[0])) shown.views.delete(key);
  for (const key of shown.chosen.keys()) if (!ids.has(key.split("\n")[0])) shown.chosen.delete(key);
  for (const key of shown.folded) if (!ids.has(key.split("\n")[0])) shown.folded.delete(key);
  for (const id of shown.scrolls.keys()) if (!ids.has(id)) shown.scrolls.delete(id);
  if (!ids.has(shown.activeId)) shown.activeId = watches[0]?.id ?? null;
  const active = activeWatch();
  document.body.classList.toggle("is-empty", !active);
  renderTabs();
  renderStatus(active);
  refreshFull(active);
  await drawFiles(active, ticket);
  if (ticket !== shown.ticket) return;
  renderTree(active);
}

tabs.addEventListener("click", async (event) => {
  const tab = event.target.closest(".tab");
  if (!tab) return;
  if (event.target.closest(".tab-close")) {
    await api(`api/stop?${query({ id: tab.dataset.id })}`, { method: "POST" });
    return;
  }
  shown.activeId = tab.dataset.id;
  await refresh();
});

new EventSource("api/events").addEventListener("message", refresh);
await refresh();
