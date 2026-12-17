const defaultLayout = "branches|history|files|diffs|map";
const panelGrowth = { diffs: 2, map: 1 };
const panelWidths = { branches: "200px", history: "18%", files: "16%" };
const edgeShare = 0.3;
const keptScrolls = [".branch-list", ".history-list", ".change-tree", ".files"];

const holder = document.querySelector(".panels");
const panels = new Map([...holder.querySelectorAll(".panel")].map((panel) => [panel.dataset.panel, panel]));
const hint = document.createElement("div");
hint.className = "drop-hint";
hint.hidden = true;

let layout = [];
let dragged = null;
let saveLayout = () => {};
let panelShown = () => {};

function parsed(text) {
  if (!text) return null;
  const groups = text.split("|").map((pane) => {
    const names = pane.split(",");
    const marked = names.find((name) => name.startsWith("*"));
    const tabs = names.map((name) => name.replace(/^\*/, ""));
    return { tabs, active: marked ? marked.slice(1) : tabs[0] };
  });
  const named = groups.flatMap((group) => group.tabs);
  const complete = named.length === panels.size && named.every((name) => panels.has(name)) && new Set(named).size === named.length;
  return complete ? groups : null;
}

function written(groups) {
  return groups.map((group) => group.tabs
    .map((tab) => (group.tabs.length > 1 && tab === group.active ? `*${tab}` : tab))
    .join(",")).join("|");
}

function scrollsOf() {
  return keptScrolls.flatMap((selector) => [...holder.querySelectorAll(selector)].map((element) => [element, element.scrollTop]));
}

function paneWidth(group) {
  const growth = Math.max(0, ...group.tabs.map((tab) => panelGrowth[tab] || 0));
  if (growth > 0) return `${growth} 1 0`;
  const widest = group.tabs.map((tab) => panelWidths[tab]).find(Boolean) || "20%";
  return `0 0 ${widest}`;
}

function tabOf(group, tab) {
  const button = document.createElement("button");
  button.type = "button";
  button.className = "pane-tab" + (tab === group.active ? " is-active" : "");
  button.draggable = true;
  button.dataset.panel = tab;
  button.textContent = panels.get(tab).dataset.title;
  return button;
}

function render() {
  const scrolls = scrollsOf();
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
  holder.replaceChildren(hint, ...panes);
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
  if (!tab) return;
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
  const target = targetAt(event);
  if (!target) return;
  event.preventDefault();
  event.dataTransfer.dropEffect = "move";
  showHint(target);
});

holder.addEventListener("dragleave", (event) => {
  if (!holder.contains(event.relatedTarget)) showHint(null);
});

holder.addEventListener("drop", (event) => {
  if (!dragged) return;
  event.preventDefault();
  const target = targetAt(event);
  const panel = dragged;
  showHint(null);
  if (target) changed(moved(panel, target));
});

holder.addEventListener("dragend", () => {
  dragged = null;
  showHint(null);
  document.body.classList.remove("is-dragging-pane");
});

export function startPanes(saved, { save, shown }) {
  saveLayout = save;
  panelShown = shown;
  layout = parsed(saved) || parsed(defaultLayout);
  render();
}
