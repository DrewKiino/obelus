import { call, onRepoChanged } from "./api.js";

const ROW_HEIGHT = 60;
const PAGE_SIZE = 200;
const OVERSCAN_ROWS = 6;
const LANE_START = 16;
const LANE_GAP = 16;
const TEXT_GAP = 14;
const NODE_Y = 21;
const NODE_RADIUS = 4.5;
const HEAD_RADIUS = 5.5;
const SVG_NAMESPACE = "http://www.w3.org/2000/svg";
const MINUTE = 60;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;
const MONTH = 30 * DAY;
const YEAR = 365 * DAY;

const laneX = (column) => LANE_START + column * LANE_GAP;

function ago(seconds) {
  const elapsed = Math.max(0, Date.now() / 1000 - seconds);
  const spans = [[YEAR, "year"], [MONTH, "month"], [DAY, "day"], [HOUR, "hour"], [MINUTE, "minute"]];
  for (const [length, unit] of spans) {
    const count = Math.floor(elapsed / length);
    if (count >= 1) return `${count} ${unit}${count === 1 ? "" : "s"} ago`;
  }
  return "just now";
}

function svgElement(name, attributes) {
  const element = document.createElementNS(SVG_NAMESPACE, name);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  return element;
}

function edgePath(edge) {
  const x1 = laneX(edge.fromColumn);
  const x2 = laneX(edge.toColumn);
  const y1 = NODE_Y;
  const y2 = NODE_Y + ROW_HEIGHT;
  if (x1 === x2) return `M${x1} ${y1} L${x2} ${y2}`;
  const middle = (y1 + y2) / 2;
  return `M${x1} ${y1} C${x1} ${middle} ${x2} ${middle} ${x2} ${y2}`;
}

function graphOf(node, edges, width) {
  const svg = svgElement("svg", { class: "ob-hc-graph", width, height: ROW_HEIGHT * 2, viewBox: `0 0 ${width} ${ROW_HEIGHT * 2}` });
  for (const edge of edges) svg.append(svgElement("path", { d: edgePath(edge), class: "ob-graph-line" }));
  svg.append(svgElement("circle", { cx: laneX(node.column), cy: NODE_Y, r: node.radius, class: node.className }));
  return svg;
}

function rowElement(index, graph, title, metaParts, classNames) {
  const row = document.createElement("div");
  row.className = ["ob-hc", ...classNames].join(" ");
  row.style.top = `${index * ROW_HEIGHT}px`;
  const say = document.createElement("div");
  say.className = "ob-hc-say";
  say.textContent = title;
  const meta = document.createElement("div");
  meta.className = "ob-hc-meta";
  meta.append(...metaParts);
  row.append(graph, say, meta);
  return row;
}

function span(className, text) {
  const element = document.createElement("span");
  element.className = className;
  element.textContent = text;
  return element;
}

export function mount(element) {
  const subtitle = document.getElementById("history-sub");
  const spacer = document.createElement("div");
  spacer.className = "ob-hist-spacer";
  element.replaceChildren(spacer);
  let pages = new Map();
  let total = 0;
  let widestColumn = 0;
  let workingCopyMeta = "";
  let drawQueued = false;

  const graphWidth = () => laneX(widestColumn) + TEXT_GAP;

  function pageOf(index) {
    const page = Math.floor(index / PAGE_SIZE);
    if (!pages.has(page)) {
      const loading = call("history", { from: page * PAGE_SIZE, count: PAGE_SIZE }).then((answer) => {
        total = answer.total;
        for (const commit of answer.commits) widestColumn = Math.max(widestColumn, commit.graph.column, ...commit.graph.edges.map((edge) => edge.toColumn));
        pages.set(page, answer.commits);
        queueDraw();
      });
      pages.set(page, loading);
    }
    const held = pages.get(page);
    return Array.isArray(held) ? held[index - page * PAGE_SIZE] : undefined;
  }

  function workingCopyRow(width, headColumn) {
    const edges = headColumn === undefined ? [] : [{ fromColumn: 0, toColumn: headColumn }];
    const graph = graphOf({ column: 0, radius: NODE_RADIUS, className: "ob-node is-work" }, edges, width);
    return rowElement(0, graph, "Working copy", workingCopyMeta ? [workingCopyMeta] : [], ["is-work", "is-picked"]);
  }

  function commitRow(listIndex, commit, width) {
    const isHead = listIndex === 1;
    const isMerge = commit.parents.length > 1;
    const className = isHead || isMerge ? "ob-node is-filled" : "ob-node";
    const graph = graphOf({ column: commit.graph.column, radius: isHead ? HEAD_RADIUS : NODE_RADIUS, className }, commit.graph.edges, width);
    const meta = [span("ob-mono", commit.shortId), ...commit.refs.map((name) => span("ob-ref", name)), ago(commit.time)];
    return rowElement(listIndex, graph, commit.title, meta, isHead ? ["is-head"] : []);
  }

  function draw() {
    drawQueued = false;
    const rowCount = total + 1;
    spacer.style.height = `${rowCount * ROW_HEIGHT}px`;
    element.style.setProperty("--graph-width", `${graphWidth()}px`);
    const first = Math.max(0, Math.floor(element.scrollTop / ROW_HEIGHT) - OVERSCAN_ROWS);
    const last = Math.min(rowCount - 1, Math.ceil((element.scrollTop + element.clientHeight) / ROW_HEIGHT) + OVERSCAN_ROWS);
    const width = graphWidth();
    const rows = [];
    for (let listIndex = first; listIndex <= last; listIndex += 1) {
      if (listIndex === 0) {
        rows.push(workingCopyRow(width, pageOf(0)?.graph.column));
        continue;
      }
      const commit = pageOf(listIndex - 1);
      if (commit) rows.push(commitRow(listIndex, commit, width));
    }
    spacer.replaceChildren(...rows);
  }

  function queueDraw() {
    if (drawQueued) return;
    drawQueued = true;
    requestAnimationFrame(draw);
  }

  async function reload() {
    pages = new Map();
    widestColumn = 0;
    const repo = await call("repo").catch(() => null);
    const status = await call("status").catch(() => null);
    workingCopyMeta = status ? `${status.entries.length} files · ${status.entries.filter((entry) => entry.staged.kind !== "unchanged").length} staged` : "";
    pageOf(0);
    await pages.get(0);
    subtitle.replaceChildren(span("ob-mono", repo?.branch ?? "detached HEAD"), ` · ${total} commits`);
    queueDraw();
  }

  element.addEventListener("scroll", queueDraw, { passive: true });
  new ResizeObserver(queueDraw).observe(element);
  onRepoChanged(reload);
  reload();
}
