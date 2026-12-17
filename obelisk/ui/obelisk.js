const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const zoomLevels = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 0.9, 1, 1.25, 1.5, 2, 3, 4, 6, 8];
const minimumZoom = zoomLevels[0];
const maximumZoom = zoomLevels[zoomLevels.length - 1];
const panThreshold = 4;
const pinchSensitivity = 0.01;
const largestPinchStep = 25;
const fitMargin = 40;
const viewAnimationDuration = 240;
const viewSettleDelay = 150;
const wheelLineHeight = 16;

const tabs = document.querySelector(".tabs");
const fileTabs = document.querySelector(".file-tabs");
const viewport = document.querySelector(".canvas-viewport");
const world = document.querySelector(".canvas-world");
const zoomLevelLabel = document.querySelector(".zoom-level");
const statusLine = document.querySelector(".status-line");

const canvas = { view: { x: 0, y: 0, z: 1 }, frame: 0, animation: 0, settleTimer: 0, zoomLabel: "" };
const pointer = { pan: null, spaceHeld: false, gestureStartZoom: null };
const shown = { watches: [], activeId: null, activeFiles: new Map(), drawnKey: null, drawnVersion: -1, drawnEmpty: true, views: new Map(), ticket: 0 };

function clampZoom(zoom) {
  return Math.min(maximumZoom, Math.max(minimumZoom, zoom));
}

function setView(view) {
  canvas.view = { x: view.x, y: view.y, z: clampZoom(view.z) };
  if (!canvas.frame) canvas.frame = requestAnimationFrame(renderView);
}

function showZoomLabel(z) {
  const label = `${Math.round(z * 100)}%`;
  if (label === canvas.zoomLabel) return;
  canvas.zoomLabel = label;
  zoomLevelLabel.textContent = label;
}

function renderView() {
  canvas.frame = 0;
  const { x, y, z } = canvas.view;
  world.classList.add("is-layered");
  world.style.transform = `translate(${x}px, ${y}px) scale(${z})`;
  showZoomLabel(z);
  clearTimeout(canvas.settleTimer);
  canvas.settleTimer = setTimeout(settleView, viewSettleDelay);
}

function flushView() {
  if (!canvas.frame) return;
  cancelAnimationFrame(canvas.frame);
  renderView();
}

function settleView() {
  canvas.settleTimer = 0;
  world.classList.remove("is-layered");
  if (shown.drawnKey) shown.views.set(shown.drawnKey, { ...canvas.view });
}

function stopViewAnimation() {
  cancelAnimationFrame(canvas.animation);
  canvas.animation = 0;
}

function animateView(target) {
  stopViewAnimation();
  const from = { ...canvas.view };
  const startedAt = performance.now();
  const step = (now) => {
    const progress = Math.min(1, (now - startedAt) / viewAnimationDuration);
    const eased = 1 - Math.pow(1 - progress, 3);
    setView({
      x: from.x + (target.x - from.x) * eased,
      y: from.y + (target.y - from.y) * eased,
      z: from.z + (target.z - from.z) * eased
    });
    flushView();
    canvas.animation = progress < 1 ? requestAnimationFrame(step) : 0;
  };
  canvas.animation = requestAnimationFrame(step);
}

function viewportRect() {
  return viewport.getBoundingClientRect();
}

function viewportPoint(clientX, clientY) {
  const rect = viewportRect();
  return { x: clientX - rect.left, y: clientY - rect.top };
}

function viewportCenter() {
  const rect = viewportRect();
  return { x: rect.width / 2, y: rect.height / 2 };
}

function worldBounds() {
  return { x: 0, y: 0, width: world.offsetWidth || 1, height: world.offsetHeight || 1 };
}

function viewZoomedAround(point, zoom) {
  const { x, y, z } = canvas.view;
  const nextZoom = clampZoom(zoom);
  const worldX = (point.x - x) / z;
  const worldY = (point.y - y) / z;
  return { x: point.x - worldX * nextZoom, y: point.y - worldY * nextZoom, z: nextZoom };
}

function fittedView() {
  const rect = viewportRect();
  const bounds = worldBounds();
  const zoom = clampZoom(Math.min(
    (rect.width - fitMargin * 2) / bounds.width,
    (rect.height - fitMargin * 2) / bounds.height
  ));
  return {
    x: rect.width / 2 - (bounds.x + bounds.width / 2) * zoom,
    y: rect.height / 2 - (bounds.y + bounds.height / 2) * zoom,
    z: zoom
  };
}

function steppedZoom(direction) {
  const current = canvas.view.z;
  const tolerance = 0.001;
  const next = direction > 0
    ? zoomLevels.find((level) => level > current + tolerance)
    : [...zoomLevels].reverse().find((level) => level < current - tolerance);
  return next || (direction > 0 ? maximumZoom : minimumZoom);
}

const zoomActions = {
  in: () => animateView(viewZoomedAround(viewportCenter(), steppedZoom(1))),
  out: () => animateView(viewZoomedAround(viewportCenter(), steppedZoom(-1))),
  actual: () => animateView(viewZoomedAround(viewportCenter(), 1)),
  fit: () => animateView(fittedView())
};

function wheelPixels(event, delta) {
  if (event.deltaMode === WheelEvent.DOM_DELTA_LINE) return delta * wheelLineHeight;
  if (event.deltaMode === WheelEvent.DOM_DELTA_PAGE) return delta * viewportRect().height;
  return delta;
}

function zoomByWheel(event) {
  if (pointer.gestureStartZoom !== null) return;
  const pinchStep = Math.max(-largestPinchStep, Math.min(largestPinchStep, wheelPixels(event, event.deltaY)));
  setView(viewZoomedAround(viewportPoint(event.clientX, event.clientY), canvas.view.z * Math.exp(-pinchStep * pinchSensitivity)));
}

function panByWheel(event) {
  const horizontalFromShift = event.shiftKey && !event.deltaX;
  const deltaX = wheelPixels(event, horizontalFromShift ? event.deltaY : event.deltaX);
  const deltaY = horizontalFromShift ? 0 : wheelPixels(event, event.deltaY);
  const { x, y, z } = canvas.view;
  setView({ x: x - deltaX, y: y - deltaY, z });
}

function renderCursor() {
  document.body.classList.toggle("canvas-grab", pointer.spaceHeld);
  document.body.classList.toggle("canvas-panning", Boolean(pointer.pan && pointer.pan.moved));
}

function setSpaceHeld(held) {
  if (pointer.spaceHeld === held) return;
  pointer.spaceHeld = held;
  renderCursor();
}

function keyAction(event) {
  const commandHeld = event.metaKey || event.ctrlKey;
  if (event.code === "Space") return () => setSpaceHeld(true);
  if (event.shiftKey && event.code === "Digit1") return zoomActions.fit;
  if (event.code === "Digit0" && (event.shiftKey || commandHeld)) return zoomActions.actual;
  if (event.key === "=" || event.key === "+") return zoomActions.in;
  if (event.key === "-" || event.key === "_") return zoomActions.out;
  return null;
}

viewport.addEventListener("wheel", (event) => {
  event.preventDefault();
  stopViewAnimation();
  if (event.ctrlKey || event.metaKey) zoomByWheel(event);
  else panByWheel(event);
}, { passive: false });

viewport.addEventListener("gesturestart", (event) => {
  event.preventDefault();
  stopViewAnimation();
  pointer.gestureStartZoom = canvas.view.z;
});

viewport.addEventListener("gesturechange", (event) => {
  event.preventDefault();
  if (pointer.gestureStartZoom === null) return;
  setView(viewZoomedAround(viewportPoint(event.clientX, event.clientY), pointer.gestureStartZoom * event.scale));
});

viewport.addEventListener("gestureend", (event) => {
  event.preventDefault();
  pointer.gestureStartZoom = null;
});

viewport.addEventListener("dragstart", (event) => event.preventDefault());

viewport.addEventListener("mousedown", (event) => {
  if (event.target.closest(".canvas-zoom")) return;
  if (event.button !== 1 && !(event.button === 0 && pointer.spaceHeld)) return;
  event.preventDefault();
  stopViewAnimation();
  pointer.pan = { fromX: event.clientX, fromY: event.clientY, origin: { ...canvas.view }, moved: false };
});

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
  setView({ x: pan.origin.x + deltaX, y: pan.origin.y + deltaY, z: pan.origin.z });
});

window.addEventListener("mouseup", () => {
  if (!pointer.pan) return;
  pointer.pan = null;
  renderCursor();
});

document.addEventListener("keydown", (event) => {
  if (!shown.drawnKey) return;
  const action = keyAction(event);
  if (!action) return;
  event.preventDefault();
  action();
});

document.addEventListener("keyup", (event) => {
  if (event.code !== "Space" || !pointer.spaceHeld) return;
  event.preventDefault();
  setSpaceHeld(false);
});

window.addEventListener("blur", () => setSpaceHeld(false));

document.querySelector(".canvas-zoom").addEventListener("click", (event) => {
  const control = event.target.closest("[data-zoom]");
  if (control) zoomActions[control.dataset.zoom]();
});

function folderName(folder) {
  return folder.split("/").filter(Boolean).pop() || folder;
}

function tabTitle(watch) {
  return watch.branch && watch.branch !== "HEAD" ? watch.branch : folderName(watch.folder);
}

function viewKey(id, file) {
  return `${id}\n${file ?? ""}`;
}

function activeFileOf(watch) {
  const file = shown.activeFiles.get(watch.id) ?? null;
  return file !== null && watch.files.includes(file) ? file : null;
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

function fileTab(label, folder, file, active) {
  const tab = document.createElement("button");
  tab.type = "button";
  tab.className = "file-tab" + (active ? " is-active" : "");
  tab.dataset.file = file ?? "";
  if (file) tab.title = file;
  const name = document.createElement("span");
  name.className = "file-name";
  name.textContent = label;
  tab.append(name);
  if (folder) {
    const where = document.createElement("span");
    where.className = "file-folder";
    where.textContent = folder;
    tab.append(where);
  }
  return tab;
}

function renderFileTabs(watch) {
  if (!watch) {
    fileTabs.replaceChildren();
    return;
  }
  const active = activeFileOf(watch);
  fileTabs.replaceChildren(
    fileTab("All", "", null, active === null),
    ...watch.files.map((file) => {
      const slash = file.lastIndexOf("/");
      return fileTab(file.slice(slash + 1), slash > 0 ? file.slice(0, slash) : "", file, file === active);
    })
  );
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

function leaveDrawn() {
  if (!shown.drawnKey) return;
  if (canvas.settleTimer) {
    clearTimeout(canvas.settleTimer);
    settleView();
  }
  stopViewAnimation();
}

function showView(key, fitted) {
  const saved = fitted ? null : shown.views.get(key);
  setView(saved || fittedView());
  flushView();
  shown.views.set(key, { ...canvas.view });
}

async function drawActive(watch, ticket) {
  if (!watch) {
    world.replaceChildren();
    shown.drawnKey = null;
    return;
  }
  const file = activeFileOf(watch);
  const key = viewKey(watch.id, file);
  const switched = key !== shown.drawnKey;
  if (!switched && watch.version === shown.drawnVersion) return;
  const svg = watch.drawn ? await invoke("drawing", { id: watch.id, file }) : "";
  if (ticket !== shown.ticket) return;
  if (switched) leaveDrawn();
  const wasEmpty = shown.drawnEmpty;
  world.innerHTML = svg;
  shown.drawnKey = key;
  shown.drawnVersion = watch.version;
  shown.drawnEmpty = !svg;
  if (switched) showView(key, false);
  else if (wasEmpty && svg) showView(key, true);
}

async function refresh() {
  const ticket = ++shown.ticket;
  const watches = await invoke("watches");
  if (ticket !== shown.ticket) return;
  shown.watches = watches;
  const ids = new Set(watches.map((watch) => watch.id));
  for (const key of shown.views.keys()) if (!ids.has(key.split("\n")[0])) shown.views.delete(key);
  for (const id of shown.activeFiles.keys()) if (!ids.has(id)) shown.activeFiles.delete(id);
  if (!ids.has(shown.activeId)) shown.activeId = watches[0]?.id ?? null;
  const active = watches.find((watch) => watch.id === shown.activeId);
  document.body.classList.toggle("is-empty", !active);
  renderTabs();
  renderFileTabs(active);
  renderStatus(active);
  await drawActive(active, ticket);
}

tabs.addEventListener("click", async (event) => {
  const tab = event.target.closest(".tab");
  if (!tab) return;
  if (event.target.closest(".tab-close")) {
    await invoke("stop_watching", { id: tab.dataset.id });
    return;
  }
  shown.activeId = tab.dataset.id;
  await refresh();
});

fileTabs.addEventListener("click", async (event) => {
  const tab = event.target.closest(".file-tab");
  if (!tab || !shown.activeId) return;
  shown.activeFiles.set(shown.activeId, tab.dataset.file || null);
  await refresh();
});

fileTabs.addEventListener("wheel", (event) => {
  if (event.deltaX || !event.deltaY) return;
  event.preventDefault();
  fileTabs.scrollLeft += wheelPixels(event, event.deltaY);
}, { passive: false });

new ResizeObserver(() => {
  if (!shown.drawnKey) return;
  flushView();
}).observe(viewport);

document.getElementById("font-faces").textContent = await invoke("font_faces");
await listen("watches-changed", refresh);
await refresh();
