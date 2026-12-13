import { element } from "./diff-render.js";
import { LINE_HEIGHT } from "./diff-geometry.js";

const MERGE_FRACTION = 0.002;
const MIN_THUMB_PX = 18;

const percent = (fraction) => `${(fraction * 100).toFixed(4)}%`;

function changeRuns(geometry, layout, rowsBySection) {
  const hunks = new Map();
  for (const file of geometry.files) for (const placed of file.hunks) hunks.set(`${file.section.view}:${placed.hunk.key}`, placed);
  const runs = [];
  for (const { section, rows } of rowsBySection) {
    for (const row of rows) {
      if (row.kind !== "line" || (row.lineKind !== "added" && row.lineKind !== "deleted")) continue;
      const placed = hunks.get(`${section.view}:${row.hunk}`);
      if (!placed) continue;
      const index = layout === "split" ? row.splitRow : row.row;
      const top = (placed.linesY + (index - placed.firstRow) * LINE_HEIGHT) / geometry.height;
      const bottom = top + LINE_HEIGHT / geometry.height;
      const kind = row.lineKind === "added" ? "is-add" : "is-del";
      const last = runs.findLast((run) => run.kind === kind);
      if (last && top - last.bottom <= MERGE_FRACTION) last.bottom = Math.max(last.bottom, bottom);
      else runs.push({ kind, top, bottom });
    }
  }
  return runs;
}

export function scrollRail({ jump }) {
  const marks = element("div", "ob-rail-marks");
  const thumb = element("div", "ob-thumb");
  const rail = element("div", "ob-rail", marks, thumb);
  let pressed = false;

  const fractionAt = (event) => {
    const box = rail.getBoundingClientRect();
    return Math.min(1, Math.max(0, (event.clientY - box.top) / box.height));
  };

  rail.addEventListener("pointerdown", (event) => {
    pressed = true;
    rail.setPointerCapture(event.pointerId);
    jump(fractionAt(event));
  });
  rail.addEventListener("pointermove", (event) => {
    if (pressed) jump(fractionAt(event));
  });
  rail.addEventListener("pointerup", () => {
    pressed = false;
  });

  function build(geometry, layout, rowsBySection) {
    const made = [];
    if (geometry.height > 0) {
      for (const file of geometry.files.slice(1)) {
        const line = element("div", "ob-rail-file");
        line.style.top = percent(file.y / geometry.height);
        made.push(line);
      }
      for (const run of changeRuns(geometry, layout, rowsBySection)) {
        const tick = element("div", `ob-rail-tick ${run.kind}`);
        tick.style.top = percent(run.top);
        tick.style.height = percent(run.bottom - run.top);
        made.push(tick);
      }
    }
    marks.replaceChildren(...made);
  }

  function showView(top, height, total) {
    const railHeight = rail.clientHeight;
    const shown = total > 0 ? Math.min(1, height / total) : 1;
    const thumbHeight = Math.max(MIN_THUMB_PX, shown * railHeight);
    const travel = railHeight - thumbHeight;
    const scrolled = total > height ? top / (total - height) : 0;
    thumb.style.height = `${thumbHeight}px`;
    thumb.style.transform = `translateY(${scrolled * travel}px)`;
    thumb.hidden = total <= height;
  }

  return { element: rail, build, showView };
}
