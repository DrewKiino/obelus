import { call, callJson } from "./engine.js";

const picker = document.querySelector(".remote-picker");
const button = picker.querySelector(".remote-button");
const menu = picker.querySelector(".remote-menu");
const remoteIcon = `<svg class="branch-remote" viewBox="0 0 24 24" aria-hidden="true"><path d="M2 8.8a15 15 0 0 1 20 0"/><path d="M5 12.9a10 10 0 0 1 14 0"/><path d="M8.5 16.4a5 5 0 0 1 7 0"/><path d="M12 20h.01"/></svg>`;

export function remoteMark(watch) {
  const holder = document.createElement("template");
  holder.innerHTML = remoteIcon;
  const icon = holder.content.firstChild;
  icon.setAttribute("aria-hidden", "false");
  icon.setAttribute("role", "img");
  icon.setAttribute("aria-label", `On ${watch.machine}`);
  return icon;
}

export function isAway(watch) {
  return Boolean(watch.machine) && watch.stream !== "live";
}

export function streamStatus(watch) {
  if (watch.stream === "reconnecting") return `Reconnecting to ${watch.machine}`;
  if (watch.stream === "ended") return `${watch.machine} stopped this watch`;
  return null;
}

function note(text, className) {
  const line = document.createElement("div");
  line.className = className;
  line.textContent = text;
  return line;
}

function watchItem(watch, folderName) {
  const item = document.createElement("button");
  item.type = "button";
  item.className = "remote-watch";
  item.setAttribute("role", "menuitem");
  item.dataset.id = watch.id;
  item.title = watch.folder;
  const folder = document.createElement("span");
  folder.textContent = folderName(watch.folder);
  item.append(watch.branch, folder);
  return item;
}

async function machineRows(machine, openIds, folderName) {
  const heading = note(machine.name, "remote-machine");
  if (!machine.connected) return [heading, note(machine.problem ?? "Connecting", "remote-note")];
  try {
    const watches = await callJson("list_watches", { machine: machine.name });
    const closed = watches.filter((watch) => !openIds.has(watch.id));
    if (closed.length) return [heading, ...closed.map((watch) => watchItem(watch, folderName))];
    return [heading, note(watches.length ? "Every watch is open" : "No watches", "remote-note")];
  } catch (error) {
    return [heading, note(error.message, "remote-note")];
  }
}

function showMenu(open) {
  menu.hidden = !open;
  button.setAttribute("aria-expanded", String(open));
  if (!open) return;
  menu.classList.remove("is-right");
  menu.classList.toggle("is-right", menu.getBoundingClientRect().right > window.innerWidth);
}

export async function renderRemotePicker() {
  const machines = await callJson("list_machines");
  picker.hidden = machines.length === 0;
  if (picker.hidden) showMenu(false);
}

export function startRemotePicker({ openIds, folderName }) {
  button.addEventListener("click", async () => {
    if (!menu.hidden) return showMenu(false);
    const machines = await callJson("list_machines");
    const rows = await Promise.all(machines.map((machine) => machineRows(machine, openIds(), folderName)));
    menu.replaceChildren(...rows.flat());
    showMenu(true);
  });
  menu.addEventListener("click", async (event) => {
    const item = event.target.closest(".remote-watch");
    if (!item) return;
    try {
      await call("subscribe", { id: item.dataset.id });
      showMenu(false);
    } catch (error) {
      item.replaceWith(note(error.message, "remote-note"));
    }
  });
  document.addEventListener("click", (event) => {
    if (!picker.contains(event.target)) showMenu(false);
  });
  document.addEventListener("keydown", (event) => {
    if (event.key === "Escape") showMenu(false);
  });
}
