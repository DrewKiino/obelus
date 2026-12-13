import { call, onRepoChanged } from "./api.js";
import { onOperationError, onStatus, operate } from "./tree.js";
import { buildGeometry, FILE_HEAD_HEIGHT, HUNK_HEAD_HEIGHT, LINE_HEIGHT } from "./diff-geometry.js";
import { rowStore } from "./diff-rows.js";
import { findState } from "./diff-find.js";
import { lineSelection, isSelectable } from "./diff-select.js";
import { element, fileHeader, noticeRow, hunkHeader, unifiedLine, splitLine } from "./diff-render.js";
import { toolbar } from "./diff-toolbar.js";
import { scrollRail } from "./diff-rail.js";

const OVERSCAN_PX = 360;
const CONFIRM_MS = 4000;
const TOAST_MS = 6000;
const FIND_PAUSE_MS = 150;
const SIDES = ["unstaged", "staged"];

const indexOfRow = (row, layout) => (layout === "split" ? row.splitRow : row.row);

export function mount(pane) {
  let layout = "unified";
  let context = "aroundChanges";
  let sections = [];
  let geometry = buildGeometry([], layout);
  let headId = "";
  let latestStatus = null;
  let reloadTicket = 0;
  let railTicket = 0;
  let drawQueued = false;
  let confirming = null;
  let confirmTimer = 0;
  let toastTimer = 0;
  let findTimer = 0;
  let visibleRows = new Map();

  const store = rowStore({ loaded: queueDraw, failed: rowsFailed });
  const find = findState({ store, changed: findChanged });
  const selection = lineSelection({ changed: queueDraw });

  const spacer = element("div", "ob-diff-spacer");
  const scroller = element("div", "ob-diff-scroller", spacer);
  const stuck = element("div", "ob-diff-stuck");
  const empty = element("div", "ob-diff-empty");
  const rail = scrollRail({ jump: (fraction) => { scroller.scrollTop = fraction * geometry.height - scroller.clientHeight / 2; } });
  const body = element("div", "ob-diff-body", scroller, stuck, rail.element, empty);
  const toast = element("div", "ob-diff-toast");
  const bar = toolbar({
    stepFile,
    chooseLayout: (next) => {
      if (next === layout) return;
      const anchor = topAnchor();
      layout = next;
      relayout(anchor);
    },
    chooseContext: (next) => {
      if (next === context) return;
      context = next;
      reload();
    },
    findTyped: (query) => {
      clearTimeout(findTimer);
      findTimer = setTimeout(() => find.search(sections, query).then(() => revealMatch(find.currentMatch())), FIND_PAUSE_MS);
    },
    stepMatch: (direction) => revealMatch(find.step(direction))
  });
  pane.replaceChildren(bar.crumbs, bar.findBar, bar.sideHead, body, toast);

  function showToast(message) {
    toast.textContent = message;
    toast.classList.add("is-shown");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => toast.classList.remove("is-shown"), TOAST_MS);
  }

  const messageOf = (error) => error?.message ?? String(error);

  function rowsFailed(error) {
    if (error?.kind === "stale") reload();
    else showToast(messageOf(error));
  }

  function findChanged() {
    bar.showFindCount(find.summary());
    queueDraw();
  }

  function topAnchor() {
    const top = scroller.scrollTop;
    const file = geometry.fileAt(top);
    if (!file) return null;
    const line = geometry.itemsBetween(top, top + LINE_HEIGHT).find((item) => item.type === "line" && item.y >= top - LINE_HEIGHT);
    const rows = line ? store.rowsAt(line.file.section.view, layout, line.index) : null;
    return { side: file.section.side, path: file.file.path, offset: top - file.y, row: rows?.[0] ?? null, rowOffset: line ? top - line.y : 0 };
  }

  function restore(anchor) {
    if (!anchor) return;
    const file = geometry.files.find((placed) => placed.section.side === anchor.side && placed.file.path === anchor.path);
    if (!file) return;
    const rowY = anchor.row ? geometry.yOfIndex(file.section, indexOfRow(anchor.row, layout)) : null;
    scroller.scrollTop = rowY !== null && anchor.row.file === file.file.key ? rowY + anchor.rowOffset : file.y + Math.min(anchor.offset, file.end - file.y - 1);
  }

  function fitSpacer() {
    const lastFile = geometry.files.at(-1);
    const roomForLastFile = lastFile ? Math.max(0, scroller.clientHeight - (lastFile.end - lastFile.y)) : 0;
    spacer.style.height = `${geometry.height + roomForLastFile}px`;
  }

  function relayout(anchor) {
    geometry = buildGeometry(sections, layout);
    fitSpacer();
    pane.classList.toggle("is-split", layout === "split");
    bar.showLayout(layout, context);
    rail.build(geometry, layout, []);
    loadRail();
    empty.textContent = geometry.files.length ? "" : "No changes in the working copy";
    empty.hidden = geometry.files.length > 0;
    restore(anchor);
    queueDraw();
  }

  async function loadRail() {
    const ticket = ++railTicket;
    const shownGeometry = geometry;
    try {
      const rowsBySection = [];
      for (const section of sections) rowsBySection.push({ section, rows: await store.everyRow(section.view, section.outline.totalRows) });
      if (ticket === railTicket) rail.build(shownGeometry, shownGeometry.layout, rowsBySection);
    } catch (error) {
      rowsFailed(error);
    }
  }

  async function reload() {
    const ticket = ++reloadTicket;
    const anchor = topAnchor();
    try {
      const outlines = await Promise.all(SIDES.map((side) => call("diff_outline", { request: { side, context, ignoreWhitespace: false } })));
      const repo = await call("repo").catch(() => null);
      if (ticket !== reloadTicket) return;
      headId = repo?.head?.slice(0, 7) ?? "";
      sections = outlines.map((outline, place) => ({ view: outline.view, side: SIDES[place], outline }));
      store.clear();
      selection.clear();
      relayout(anchor);
      if (find.query()) find.search(sections, find.query());
    } catch (error) {
      if (ticket === reloadTicket) showToast(messageOf(error));
    }
  }

  function revealMatch(match) {
    if (!match) return;
    const y = geometry.yOfIndex(match.section, indexOfRow(match.row, layout));
    if (y === null) return;
    const top = scroller.scrollTop + FILE_HEAD_HEIGHT + HUNK_HEAD_HEIGHT;
    const bottom = scroller.scrollTop + scroller.clientHeight - LINE_HEIGHT;
    if (y < top || y > bottom) scroller.scrollTop = y - scroller.clientHeight / 3;
    queueDraw();
  }

  function stepFile(direction) {
    const top = scroller.scrollTop;
    const file = geometry.fileAt(top + 1);
    if (!file) return;
    const target = direction < 0 && top > file.y + 1 ? file : geometry.files[file.index + direction];
    if (target) scroller.scrollTop = target.y;
  }

  const isStagedSection = (section) => section.side === "staged";
  const confirmKey = (view, hunk) => `${view}:${hunk}`;

  function hitsOf(view) {
    return (row) => find.hitsIn(view, row.row);
  }

  function lineNode(item) {
    const view = item.file.section.view;
    const rows = store.rowsAt(view, layout, item.index);
    for (const row of rows ?? []) visibleRows.set(`${view}:${row.row}`, row);
    if (layout === "split") {
      const before = item.index > item.hunk.firstRow ? store.rowsAt(view, layout, item.index - 1) ?? [] : [];
      return splitLine(rows, before, { isPicked: (row) => selection.isPicked(view, row), hitsOf: hitsOf(view) });
    }
    const row = rows ? rows[0] ?? null : null;
    return unifiedLine(row, { isPicked: row ? selection.isPicked(view, row) : false, hits: row ? find.hitsIn(view, row.row) : [] });
  }

  function nodeOf(item) {
    const section = item.file.section;
    switch (item.type) {
      case "file":
        return fileHeader(item.file, { isStaged: isStagedSection(section), isStuck: false });
      case "notice":
        return noticeRow(item.file);
      case "hunk":
        return hunkHeader(item.hunk, item.file.index, {
          isStaged: isStagedSection(section),
          pickedLines: selection.linesIn(section.view, item.hunk.hunk.key).length,
          isConfirming: confirming === confirmKey(section.view, item.hunk.hunk.key)
        });
      default:
        return lineNode(item);
    }
  }

  function drawStuck(top) {
    const file = geometry.fileAt(top);
    if (!file || top <= file.y) {
      stuck.replaceChildren();
      return;
    }
    const header = fileHeader(file, { isStaged: isStagedSection(file.section), isStuck: true });
    stuck.style.transform = `translateY(${Math.min(0, file.end - top - FILE_HEAD_HEIGHT)}px)`;
    stuck.replaceChildren(header);
  }

  function draw() {
    drawQueued = false;
    fitSpacer();
    const top = scroller.scrollTop;
    const height = scroller.clientHeight;
    visibleRows = new Map();
    const nodes = [];
    for (const item of geometry.itemsBetween(Math.max(0, top - OVERSCAN_PX), top + height + OVERSCAN_PX)) {
      const node = nodeOf(item);
      node.style.top = `${item.y}px`;
      node.dataset.view = String(item.file.section.view);
      node.classList.add("ob-diff-item");
      nodes.push(node);
    }
    spacer.replaceChildren(...nodes);
    drawStuck(top);
    const topFile = geometry.fileAt(top + 1);
    const topHunk = geometry.hunkAt(top + FILE_HEAD_HEIGHT);
    bar.showPlace({
      fileNumber: topFile ? topFile.index + 1 : 0,
      fileCount: geometry.files.length,
      path: topFile?.file.path ?? "",
      hunkContext: topHunk && topHunk.file === topFile?.file ? topHunk.hunk.context : "",
      sideLabels: topFile && isStagedSection(topFile.section) ? [["HEAD", headId], ["Staged", ""]] : [["Staged", ""], ["Working copy", ""]]
    });
    rail.showView(top, height, parseFloat(spacer.style.height));
  }

  function queueDraw() {
    if (drawQueued) return;
    drawQueued = true;
    requestAnimationFrame(draw);
  }

  async function act(command, args) {
    await operate(command, args);
    await reload();
  }

  function stageFile(placed) {
    const entry = latestStatus?.entries.find((one) => one.path === placed.file.path);
    if (!entry) {
      showToast(`${placed.file.path} is not in the working copy status`);
      return;
    }
    act(isStagedSection(placed.section) ? "unstage_file" : "stage_file", { snapshot: latestStatus.snapshot, entries: [entry.key] });
  }

  function discard(section, hunk) {
    const key = confirmKey(section.view, hunk);
    clearTimeout(confirmTimer);
    if (confirming !== key) {
      confirming = key;
      confirmTimer = setTimeout(() => {
        confirming = null;
        queueDraw();
      }, CONFIRM_MS);
      queueDraw();
      return;
    }
    confirming = null;
    const lines = selection.linesIn(section.view, hunk);
    if (lines.length) act("discard_lines", { view: section.view, hunk, lines });
    else act("discard_hunk", { view: section.view, hunk });
  }

  function actionClicked(target) {
    const placed = geometry.files[Number(target.dataset.file)];
    if (!placed) return;
    const section = placed.section;
    const hunk = Number(target.dataset.hunk);
    const isStaged = isStagedSection(section);
    switch (target.dataset.action) {
      case "file":
        stageFile(placed);
        break;
      case "hunk":
        act(isStaged ? "unstage_hunk" : "stage_hunk", { view: section.view, hunk });
        break;
      case "lines":
        act(isStaged ? "unstage_lines" : "stage_lines", { view: section.view, hunk, lines: selection.linesIn(section.view, hunk) });
        break;
      case "discard":
        discard(section, hunk);
        break;
    }
  }

  function gutterClicked(target, event) {
    const view = Number(target.closest("[data-view]")?.dataset.view);
    const row = visibleRows.get(`${view}:${target.dataset.row}`);
    if (!row || !isSelectable(row)) return;
    const rowsOfHunk = () => store.loadedRows(view, layout).filter((one) => one.hunk === row.hunk);
    selection.click(view, row, { extend: event.shiftKey, toggle: event.metaKey }, rowsOfHunk);
  }

  function clicked(event) {
    const action = event.target.closest("[data-action]");
    if (action) {
      actionClicked(action);
      return;
    }
    const gutterCell = event.target.closest("[data-gutter]");
    if (gutterCell) gutterClicked(gutterCell, event);
  }

  scroller.addEventListener("scroll", queueDraw, { passive: true });
  scroller.addEventListener("click", clicked);
  stuck.addEventListener("click", (event) => {
    const action = event.target.closest("[data-action]");
    if (action) actionClicked(action);
  });
  toast.addEventListener("click", () => toast.classList.remove("is-shown"));
  document.addEventListener("keydown", (event) => {
    if (event.metaKey && event.key.toLowerCase() === "f") {
      event.preventDefault();
      bar.focusFind();
    } else if (event.key === "Escape" && document.activeElement === document.body) {
      selection.clear();
    }
  });
  new ResizeObserver(queueDraw).observe(scroller);
  onRepoChanged(reload);
  onStatus((status) => {
    latestStatus = status;
  });
  onOperationError((message) => {
    if (message) showToast(message);
  });
  reload();
}
