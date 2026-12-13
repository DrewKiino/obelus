import { element } from "./diff-render.js";

const SVG_NAMESPACE = "http://www.w3.org/2000/svg";

function arrow(text, label, pressed) {
  const made = element("button", "ob-arrow", text);
  made.type = "button";
  made.title = label;
  made.addEventListener("click", pressed);
  return made;
}

function segmented(choices, chosen) {
  const buttons = choices.map(([value, label]) => {
    const made = element("button", "", label);
    made.type = "button";
    made.dataset.value = value;
    made.addEventListener("click", () => chosen(value));
    return made;
  });
  const holder = element("div", "ob-seg is-small", ...buttons);
  return { element: holder, show: (value) => buttons.forEach((made) => made.classList.toggle("is-on", made.dataset.value === value)) };
}

function searchIcon() {
  const svg = document.createElementNS(SVG_NAMESPACE, "svg");
  svg.setAttribute("width", "13");
  svg.setAttribute("height", "13");
  svg.setAttribute("viewBox", "0 0 14 14");
  svg.setAttribute("fill", "none");
  const circle = document.createElementNS(SVG_NAMESPACE, "circle");
  Object.entries({ cx: "6", cy: "6", r: "4.25", stroke: "currentColor", "stroke-width": "1.5" }).forEach(([key, value]) => circle.setAttribute(key, value));
  const handle = document.createElementNS(SVG_NAMESPACE, "path");
  Object.entries({ d: "M9.2 9.2 L12.5 12.5", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round" }).forEach(([key, value]) => handle.setAttribute(key, value));
  svg.append(circle, handle);
  return svg;
}

const fileName = (path) => path.slice(path.lastIndexOf("/") + 1);

export function toolbar({ stepFile, chooseLayout, chooseContext, findTyped, stepMatch }) {
  const fileCount = element("span", "ob-filecount");
  const here = element("span", "ob-mono ob-here");
  const contextMark = element("span", "ob-gt", "›");
  const contextText = element("span", "ob-mono ob-crumb-context");
  const layoutSwitch = segmented([["unified", "Unified"], ["split", "Side by side"]], chooseLayout);
  const crumbs = element(
    "div",
    "ob-crumbs",
    element("div", "ob-filestep", arrow("↑", "Previous file", () => stepFile(-1)), arrow("↓", "Next file", () => stepFile(1))),
    fileCount,
    element("span", "ob-gt", "·"),
    here,
    contextMark,
    contextText,
    element("div", "ob-grow"),
    layoutSwitch.element
  );

  const input = element("input", "ob-find-input");
  input.type = "text";
  input.placeholder = "Find in files";
  input.spellcheck = false;
  input.addEventListener("input", () => findTyped(input.value));
  input.addEventListener("keydown", (event) => {
    if (event.key === "Enter") {
      event.preventDefault();
      stepMatch(event.shiftKey ? -1 : 1);
    } else if (event.key === "Escape") {
      input.blur();
    }
  });
  const findCount = element("span", "ob-find-count");
  const contextSwitch = segmented([["aroundChanges", "Only diffs"], ["entireFile", "Entire files"]], chooseContext);
  const findBar = element(
    "div",
    "ob-find",
    element("label", "ob-find-field", searchIcon(), input),
    findCount,
    element("div", "ob-filestep", arrow("↑", "Previous match", () => stepMatch(-1)), arrow("↓", "Next match", () => stepMatch(1))),
    element("div", "ob-grow"),
    contextSwitch.element
  );

  const leftLabel = element("span", "");
  const rightLabel = element("span", "");
  const sideHead = element("div", "ob-sx-head", leftLabel, rightLabel);

  function label(holder, [name, id]) {
    holder.replaceChildren(name, id ? element("span", "ob-mono", id) : "");
  }

  return {
    crumbs,
    findBar,
    sideHead,
    showLayout(layout, context) {
      layoutSwitch.show(layout);
      contextSwitch.show(context);
    },
    showPlace({ fileNumber, fileCount: count, path, hunkContext, sideLabels }) {
      fileCount.textContent = count ? `File ${fileNumber} of ${count}` : "No files";
      here.textContent = fileName(path);
      contextMark.hidden = !hunkContext;
      contextText.textContent = hunkContext;
      label(leftLabel, sideLabels[0]);
      label(rightLabel, sideLabels[1]);
    },
    showFindCount(text) {
      findCount.textContent = text;
    },
    focusFind() {
      input.focus();
      input.select();
    }
  };
}
