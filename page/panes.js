const defaultLayout = "history|files|*diffs,map";
const mostPanes = 4;
const fillingPanels = new Set(["diffs", "map"]);
const fixedWidth = "15%";
const retiredPanel = "branches";
const edgeShare = 0.3;
const keptScrolls = [".history-list", ".change-tree", ".files"];
const narrowestPane = 120;
const narrowestFill = 200;

const holder = document.querySelector(".panels");
const panels = new Map([...holder.querySelectorAll(".panel")].map((panel) => [panel.dataset.panel, panel]));
const hint = document.createElement("div");
hint.className = "drop-hint";
hint.hidden = true;
const rail = document.createElement("aside");
rail.className = "rail";

let layout = [];
let dragged = null;
let sizes = new Map();
let resizing = null;
let busyPanels = new Set();
const accessories = new Map([...panels].flatMap(([name, panel]) => {
  const accessory = panel.querySelector(".pane-tab-accessory");
  return accessory ? [[name, accessory]] : [];
}));
const tabSizer = new ResizeObserver((entries) => {
  const strips = new Set(entries.map((entry) => entry.target.closest(".pane-tabs")).filter(Boolean));
  for (const strip of strips) fitTabs(strip);
});
let saveLayout = () => {};
let saveSizes = () => {};
let panelShown = () => {};

function parsed(text) {
  if (!text) return null;
  const groups = text.split("|").map((pane) => {
    const names = pane.split(",").filter((name) => name.replace(/^\*/, "") !== retiredPanel);
    const marked = names.find((name) => name.startsWith("*"));
    const tabs = names.map((name) => name.replace(/^\*/, ""));
    return { tabs, active: marked ? marked.slice(1) : tabs[0] };
  }).filter((group) => group.tabs.length > 0);
  const named = groups.flatMap((group) => group.tabs);
  const complete = named.length === panels.size && named.every((name) => panels.has(name)) && new Set(named).size === named.length;
  return complete && groups.length <= mostPanes ? groups : null;
}

function written(groups) {
  return groups.map((group) => group.tabs
    .map((tab) => (group.tabs.length > 1 && tab === group.active ? `*${tab}` : tab))
    .join(",")).join("|");
}

function scrollsOf() {
  return keptScrolls.flatMap((selector) => [...holder.querySelectorAll(selector)].map((element) => [element, element.scrollTop]));
}

function fills(group) {
  return group.tabs.some((tab) => fillingPanels.has(tab));
}

function sizeKey(group) {
  return group.tabs[0];
}

function paneWidth(group) {
  const width = sizes.get(sizeKey(group));
  if (width) return `0 0 ${width}px`;
  return fills(group) ? "1 1 0" : `0 0 ${fixedWidth}`;
}

function parsedSizes(text) {
  const entries = (text || "").split(",").map((entry) => entry.split(":"))
    .filter(([name, width]) => panels.has(name) && Number(width) > 0)
    .map(([name, width]) => [name, Number(width)]);
  return new Map(entries);
}

function writtenSizes() {
  return [...sizes].map(([name, width]) => `${name}:${width}`).join(",");
}

function dividerAfter(index) {
  const divider = document.createElement("div");
  divider.className = "pane-divider";
  divider.dataset.index = String(index);
  return divider;
}

function sizedIndexAt(dividerIndex) {
  const left = layout[dividerIndex];
  const right = layout[dividerIndex + 1];
  return fills(left) && !fills(right) ? dividerIndex + 1 : dividerIndex;
}

function tabOf(group, tab) {
  const button = document.createElement("div");
  button.setAttribute("role", "tab");
  button.tabIndex = 0;
  button.className = "pane-tab" + (tab === group.active ? " is-active" : "");
  button.draggable = true;
  button.dataset.panel = tab;
  const title = document.createElement("span");
  title.textContent = panels.get(tab).dataset.title;
  button.append(title);
  const accessory = accessories.get(tab);
  if (accessory) button.append(accessory);
  button.classList.toggle("is-busy", busyPanels.has(tab));
  button.addEventListener("dragend", endDrag);
  tabSizer.observe(button);
  return button;
}

function fitTabs(strip) {
  const tabs = [...strip.children];
  if (!tabs.length) return;
  const style = getComputedStyle(strip);
  const padding = parseFloat(style.paddingLeft) + parseFloat(style.paddingRight);
  const gaps = parseFloat(style.columnGap || "0") * (tabs.length - 1);
  const tabsWidth = tabs.reduce((total, tab) => total + tab.getBoundingClientRect().width, 0);
  strip.closest(".pane").style.minWidth = `${Math.ceil(tabsWidth + gaps + padding)}px`;
}

function endDrag() {
  dragged = null;
  showHint(null);
  document.body.classList.remove("is-dragging-pane");
}

function render() {
  const scrolls = scrollsOf();
  tabSizer.disconnect();
  const panes = layout.map((group, index) => {
    const pane = document.createElement("div");
    pane.className = "pane";
    pane.dataset.index = String(index);
    pane.style.flex = paneWidth(group);
    const strip = document.createElement("nav");
    strip.className = "pane-tabs";
    strip.append(...group.tabs.map((tab) => tabOf(group, tab)));
    const body = document.createElement("div");
    body.className = "pane-body";
    for (const tab of group.tabs) {
      const panel = panels.get(tab);
      panel.hidden = tab !== group.active;
      body.append(panel);
    }
    pane.append(strip, body);
    return pane;
  });
  if (!panes.some((pane) => pane.style.flexGrow === "1")) {
    const growing = layout.findLastIndex(fills);
    panes[growing >= 0 ? growing : panes.length - 1].style.flex = "1 1 0";
  }
  const panesAndDividers = panes.flatMap((pane, index) => (index < panes.length - 1 ? [pane, dividerAfter(index)] : [pane]));
  holder.replaceChildren(hint, rail, ...panesAndDividers);
  for (const [element, top] of scrolls) element.scrollTop = top;
  for (const group of layout) panelShown(group.active);
}

function changed(next) {
  layout = next;
  render();
  saveLayout(written(layout));
}

function moved(panel, target) {
  const groups = layout.map((group) => ({ tabs: group.tabs.filter((tab) => tab !== panel), active: group.active }));
  const into = groups[target.index];
  if (target.where === "into") {
    const from = layout[target.index].tabs.indexOf(panel);
    const at = target.at ?? into.tabs.length;
    into.tabs.splice(from >= 0 && from < at ? at - 1 : at, 0, panel);
    into.active = panel;
  } else {
    groups.splice(target.where === "before" ? target.index : target.index + 1, 0, { tabs: [panel], active: panel });
  }
  return groups
    .filter((group) => group.tabs.length > 0)
    .map((group) => ({ tabs: group.tabs, active: group.tabs.includes(group.active) ? group.active : group.tabs[0] }));
}

function targetAt(event) {
  const pane = event.target.closest?.(".pane");
  if (!pane) return null;
  const index = Number(pane.dataset.index);
  const strip = event.target.closest(".pane-tabs");
  if (strip) {
    const tab = event.target.closest(".pane-tab");
    const tabs = [...strip.querySelectorAll(".pane-tab")];
    let at = tabs.length;
    if (tab) {
      const box = tab.getBoundingClientRect();
      at = tabs.indexOf(tab) + (event.clientX > box.left + box.width / 2 ? 1 : 0);
    }
    return { pane, index, where: "into", at };
  }
  const box = pane.getBoundingClientRect();
  const share = (event.clientX - box.left) / box.width;
  if (share < edgeShare) return { pane, index, where: "before" };
  if (share > 1 - edgeShare) return { pane, index, where: "after" };
  return { pane, index, where: "into" };
}

function allowedTargetAt(event) {
  const target = targetAt(event);
  return target && moved(dragged, target).length <= mostPanes ? target : null;
}

function showHint(target) {
  if (!target) {
    hint.hidden = true;
    return;
  }
  const area = holder.getBoundingClientRect();
  const box = target.pane.getBoundingClientRect();
  const left = box.left - area.left;
  const width = target.where === "into" ? box.width : box.width * edgeShare;
  hint.style.left = `${target.where === "after" ? left + box.width - width : left}px`;
  hint.style.width = `${width}px`;
  hint.hidden = false;
}

holder.addEventListener("click", (event) => {
  const tab = event.target.closest(".pane-tab");
  if (!tab || event.target.closest(".pane-tab-accessory")) return;
  const group = layout[Number(tab.closest(".pane").dataset.index)];
  if (group.active === tab.dataset.panel) return;
  changed(layout.map((each) => (each === group ? { tabs: each.tabs, active: tab.dataset.panel } : each)));
});

holder.addEventListener("dragstart", (event) => {
  const tab = event.target.closest?.(".pane-tab");
  if (!tab) return;
  dragged = tab.dataset.panel;
  event.dataTransfer.effectAllowed = "move";
  event.dataTransfer.setData("text/plain", dragged);
  document.body.classList.add("is-dragging-pane");
});

holder.addEventListener("dragover", (event) => {
  if (!dragged) return;
  const target = allowedTargetAt(event);
  showHint(target);
  if (!target) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "move";
});

holder.addEventListener("dragleave", (event) => {
  if (!holder.contains(event.relatedTarget)) showHint(null);
});

holder.addEventListener("drop", (event) => {
  if (!dragged) return;
  event.preventDefault();
  const target = allowedTargetAt(event);
  const panel = dragged;
  endDrag();
  if (target) changed(moved(panel, target));
});

holder.addEventListener("pointerdown", (event) => {
  const divider = event.target.closest(".pane-divider");
  if (!divider || event.button !== 0) return;
  event.preventDefault();
  const index = sizedIndexAt(Number(divider.dataset.index));
  const pane = holder.querySelector(`.pane[data-index="${index}"]`);
  const othersWidth = [...holder.querySelectorAll(".pane")]
    .filter((other) => other !== pane)
    .reduce((total, other) => total + (fills(layout[Number(other.dataset.index)]) ? narrowestFill : narrowestPane), 0);
  resizing = {
    pane,
    key: sizeKey(layout[index]),
    growsRight: index === Number(divider.dataset.index),
    fromX: event.clientX,
    fromWidth: pane.getBoundingClientRect().width,
    widest: holder.getBoundingClientRect().width - rail.getBoundingClientRect().width - othersWidth,
    width: null
  };
  divider.setPointerCapture(event.pointerId);
  divider.classList.add("is-resizing");
  document.body.classList.add("is-resizing-pane");
});

holder.addEventListener("pointermove", (event) => {
  if (!resizing) return;
  const delta = event.clientX - resizing.fromX;
  const wanted = resizing.fromWidth + (resizing.growsRight ? delta : -delta);
  resizing.width = Math.round(Math.max(narrowestPane, Math.min(resizing.widest, wanted)));
  resizing.pane.style.flex = `0 0 ${resizing.width}px`;
});

function endResize(event) {
  if (!resizing) return;
  const { key, width } = resizing;
  resizing = null;
  event.target.closest?.(".pane-divider")?.classList.remove("is-resizing");
  document.body.classList.remove("is-resizing-pane");
  if (width === null) return;
  sizes.set(key, width);
  render();
  saveSizes(writtenSizes());
}

holder.addEventListener("pointerup", endResize);
holder.addEventListener("pointercancel", endResize);

holder.addEventListener("dblclick", (event) => {
  const divider = event.target.closest(".pane-divider");
  if (!divider) return;
  const key = sizeKey(layout[sizedIndexAt(Number(divider.dataset.index))]);
  if (!sizes.delete(key)) return;
  render();
  saveSizes(writtenSizes());
});

export function showBusy(panelNames) {
  busyPanels = new Set(panelNames);
  for (const tab of holder.querySelectorAll(".pane-tab")) tab.classList.toggle("is-busy", busyPanels.has(tab.dataset.panel));
}

export function startPanes(saved, { save, shown }) {
  saveLayout = save.layout;
  saveSizes = save.sizes;
  panelShown = shown;
  layout = parsed(saved.layout) || parsed(defaultLayout);
  sizes = parsedSizes(saved.sizes);
  render();
}
