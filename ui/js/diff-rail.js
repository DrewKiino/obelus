import { element } from "./diff-render.js";
import { LINE_HEIGHT } from "./diff-geometry.js";

const MERGE_FRACTION = 0.002;
const MIN_THUMB_PX = 18;

const percent = (fraction) => `${(fraction * 100).toFixed(4)}%`;

function changeMarks(geometry) {
  const isSplit = geometry.layout === "split";
  const marks = [];
  for (const file of geometry.files) {
    for (const placed of file.hunks) {
      for (const change of placed.hunk.changes) {
        const index = isSplit ? change.splitRow : change.row;
        const top = (placed.linesY + (index - placed.firstRow) * LINE_HEIGHT) / geometry.height;
        const bottom = top + (change.rows * LINE_HEIGHT) / geometry.height;
        const kind = change.kind === "added" ? "is-add" : "is-del";
        const last = marks.findLast((mark) => mark.kind === kind);
        if (last && top - last.bottom <= MERGE_FRACTION) last.bottom = Math.max(last.bottom, bottom);
        else marks.push({ kind, top, bottom });
      }
    }
  }
  return marks;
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

  function build(geometry) {
    const made = [];
    if (geometry.height > 0) {
      for (const file of geometry.files.slice(1)) {
        const line = element("div", "ob-rail-file");
        line.style.top = percent(file.y / geometry.height);
        made.push(line);
      }
      for (const run of changeMarks(geometry)) {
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
