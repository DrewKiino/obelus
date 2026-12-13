import { call, onRepoChanged } from "./api.js";

const UNCHANGED = "unchanged";
const STALE = "stale";
const NOTHING_TO_UNDO = "not_found";

const statusListeners = new Set();
const errorListeners = new Set();
let latestStatus = null;
let lastAsked = 0;
let busy = false;

function publish(status) {
  latestStatus = status;
  for (const heard of statusListeners) heard(status);
}

function report(message) {
  for (const heard of errorListeners) heard(message);
}

export function onStatus(heard) {
  statusListeners.add(heard);
  if (latestStatus) heard(latestStatus);
}

export function onOperationError(heard) {
  errorListeners.add(heard);
}

export async function readStatus() {
  const asked = ++lastAsked;
  try {
    const status = await call("status", {});
    if (asked === lastAsked) publish(status);
  } catch (error) {
    if (asked === lastAsked && error?.kind !== "no_repo") report(error?.message ?? String(error));
  }
}

export async function operate(command, args) {
  if (busy) return null;
  busy = true;
  report("");
  try {
    const answer = await call(command, args);
    if (answer?.snapshot !== undefined) {
      lastAsked++;
      publish(answer);
    } else {
      await readStatus();
    }
    return answer;
  } catch (error) {
    if (error?.kind !== STALE && error?.kind !== NOTHING_TO_UNDO) report(error?.message ?? String(error));
    await readStatus();
    return null;
  } finally {
    busy = false;
  }
}

const isStaged = (entry) => entry.staged.kind !== UNCHANGED;
const isUnstaged = (entry) => entry.untracked || entry.unstaged.kind !== UNCHANGED;

function checkState(entries) {
  const staged = entries.filter(isStaged).length;
  if (staged === 0) return "off";
  return staged === entries.length && !entries.some(isUnstaged) ? "on" : "mixed";
}

export function stagedCount(status) {
  return status.entries.filter(isStaged).length;
}

function newFolder(name, path) {
  return { name, path, folders: new Map(), files: [] };
}

function folderTree(entries) {
  const root = newFolder("", "");
  for (const entry of entries) {
    const parts = entry.path.split("/");
    let folder = root;
    for (const part of parts.slice(0, -1)) {
      const path = folder.path ? `${folder.path}/${part}` : part;
      if (!folder.folders.has(part)) folder.folders.set(part, newFolder(part, path));
      folder = folder.folders.get(part);
    }
    folder.files.push(entry);
  }
  return root;
}

function filesUnder(folder) {
  return [...folder.files, ...[...folder.folders.values()].flatMap(filesUnder)];
}

function folded(folder) {
  let name = folder.name;
  let inner = folder;
  while (inner.files.length === 0 && inner.folders.size === 1) {
    inner = [...inner.folders.values()][0];
    name = `${name}/${inner.name}`;
  }
  return { name, inner };
}

function treeRows(folder, level, closed) {
  const items = [];
  for (const child of folder.folders.values()) {
    const files = filesUnder(child);
    if (files.length === 1) {
      items.push({ sortName: child.name, row: { kind: "file", level, name: files[0].path.slice(folder.path ? folder.path.length + 1 : 0), entry: files[0] } });
    } else {
      const { name, inner } = folded(child);
      items.push({ sortName: name, row: { kind: "folder", level, name, path: inner.path, entries: files }, inner });
    }
  }
  for (const entry of folder.files) items.push({ sortName: entry.path.split("/").pop(), row: { kind: "file", level, name: entry.path.split("/").pop(), entry } });
  items.sort((left, right) => left.sortName.localeCompare(right.sortName));
  return items.flatMap(({ row, inner }) => (inner && !closed.has(row.path) ? [row, ...treeRows(inner, level + 1, closed)] : [row]));
}

function span(className, text) {
  const element = document.createElement("span");
  element.className = className;
  if (text !== undefined) element.textContent = text;
  return element;
}

function counts(additions, deletions) {
  const holder = span("ob-tn-at");
  if (additions === null || deletions === null) return holder;
  holder.append(span("ob-add", `+${additions}`), " ", span("ob-del", `−${deletions}`));
  return holder;
}

function checkbox(state, label, toggled) {
  const box = span(state === "off" ? "ob-cb" : `ob-cb is-${state}`);
  box.setAttribute("role", "checkbox");
  box.setAttribute("aria-checked", state === "on" ? "true" : state === "mixed" ? "mixed" : "false");
  box.setAttribute("aria-label", label);
  box.addEventListener("click", (event) => {
    event.stopPropagation();
    toggled(state);
  });
  return box;
}

function entryTone(entry) {
  if (entry.untracked || entry.unstaged.kind === "added" || entry.staged.kind === "added") return "is-add";
  if (entry.unstaged.kind === "deleted" || entry.staged.kind === "deleted") return "is-del";
  return "";
}

function totals(entries) {
  const known = entries.filter((entry) => entry.additions !== null && entry.deletions !== null);
  return {
    additions: known.reduce((sum, entry) => sum + entry.additions, 0),
    deletions: known.reduce((sum, entry) => sum + entry.deletions, 0)
  };
}

function subtitle(status) {
  const line = document.createDocumentFragment();
  if (status.entries.length === 0) {
    line.append("No changes");
    return line;
  }
  const { additions, deletions } = totals(status.entries);
  const files = status.entries.length;
  line.append(`${files} file${files === 1 ? "" : "s"} · `, span("ob-add ob-mono", `+${additions}`), " ", span("ob-del ob-mono", `−${deletions}`), ` · ${stagedCount(status)} staged`);
  return line;
}

export function mount(element) {
  const list = document.createElement("div");
  list.className = "ob-tree-list";
  const problem = document.createElement("div");
  problem.className = "ob-tree-problem";
  element.replaceChildren(list, problem);
  const sub = document.getElementById("working-copy-sub");
  const closed = new Set();

  const setStaged = (entries, staged) =>
    operate(staged ? "stage_file" : "unstage_file", { snapshot: latestStatus.snapshot, entries: entries.map((entry) => entry.key) });

  function fileRow(row) {
    const { entry } = row;
    const state = checkState([entry]);
    const element = document.createElement("div");
    element.className = ["ob-tn", "is-file", entryTone(entry)].filter(Boolean).join(" ");
    element.style.setProperty("--level", row.level);
    const name = span("ob-tn-nm", row.name);
    if (entry.oldPath) name.append(span("ob-tn-was", `was ${entry.oldPath}`));
    element.append(checkbox(state, entry.path, (now) => setStaged([entry], now !== "on")), span("ob-tn-kind"), name, counts(entry.additions, entry.deletions));
    return element;
  }

  function folderRow(row) {
    const state = checkState(row.entries);
    const element = document.createElement("div");
    element.className = ["ob-tn", "is-dir", "is-parent", closed.has(row.path) ? "is-folded" : ""].filter(Boolean).join(" ");
    element.style.setProperty("--level", row.level);
    element.append(checkbox(state, row.name, (now) => setStaged(row.entries, now !== "on")), span("ob-tn-kind"), span("ob-tn-nm", row.name), span("ob-tn-at"));
    element.addEventListener("click", () => {
      if (closed.has(row.path)) closed.delete(row.path);
      else closed.add(row.path);
      draw();
    });
    return element;
  }

  function draw() {
    if (!latestStatus) return;
    sub.replaceChildren(subtitle(latestStatus));
    const rows = treeRows(folderTree(latestStatus.entries), 0, closed);
    list.replaceChildren(...rows.map((row) => (row.kind === "folder" ? folderRow(row) : fileRow(row))));
  }

  onStatus(draw);
  onOperationError((message) => {
    problem.textContent = message;
  });
  onRepoChanged(() => readStatus());
  document.addEventListener("keydown", (event) => {
    const typing = event.target instanceof HTMLElement && event.target.closest("input, textarea, [contenteditable]");
    if (event.metaKey && !event.shiftKey && !event.altKey && event.key.toLowerCase() === "z" && !typing) {
      event.preventDefault();
      operate("undo_discard", {});
    }
  });
  readStatus();
}
