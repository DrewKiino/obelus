const MINUS = "−";

export function element(tag, className, ...children) {
  const made = document.createElement(tag);
  if (className) made.className = className;
  for (const child of children) if (child !== null && child !== undefined && child !== false) made.append(child);
  return made;
}

function button(label, className, action, dataset = {}) {
  const made = element("button", `ob-btn is-small ${className}`.trim(), label);
  made.type = "button";
  made.dataset.action = action;
  Object.assign(made.dataset, dataset);
  return made;
}

export function codeOf(text, wordRanges, wordClass, hits) {
  const code = element("code", "");
  const cuts = new Set([0, text.length]);
  for (const [start, end] of wordRanges) cuts.add(start).add(end);
  for (const hit of hits) cuts.add(hit.range[0]).add(hit.range[1]);
  const points = [...cuts].filter((point) => point >= 0 && point <= text.length).sort((first, second) => first - second);
  for (let index = 0; index < points.length - 1; index += 1) {
    const start = points[index];
    const end = points[index + 1];
    if (start === end) continue;
    const piece = text.slice(start, end);
    const inWord = wordRanges.some(([from, to]) => from <= start && end <= to);
    const hit = hits.find((one) => one.range[0] <= start && end <= one.range[1]);
    if (!inWord && !hit) {
      code.append(piece);
      continue;
    }
    const classes = [inWord ? wordClass : "", hit ? "ob-hit" : "", hit?.isCurrent ? "is-current" : ""].filter(Boolean).join(" ");
    code.append(element("span", classes, piece));
  }
  return code;
}

function splitPath(path) {
  const slash = path.lastIndexOf("/");
  return slash < 0 ? ["", path] : [path.slice(0, slash + 1), path.slice(slash + 1)];
}

export function fileHeader(placed, { isStaged, isStuck }) {
  const file = placed.file;
  const [folder, name] = splitPath(file.path);
  const header = element(
    "div",
    `ob-fhead${isStuck ? " is-stuck" : ""}`,
    element("span", `ob-cb${isStaged ? " is-on" : ""}`),
    element("span", "ob-fpath", folder ? element("span", "ob-fdir", folder) : null, name),
    element("span", "ob-fcounts", element("span", "ob-add", `+${file.additions}`), " ", element("span", "ob-del", `${MINUS}${file.deletions}`)),
    element("div", "ob-grow"),
    button(isStaged ? "Unstage file" : "Stage file", "", "file", { file: String(placed.index) })
  );
  header.querySelector(".ob-cb").dataset.action = "file";
  header.querySelector(".ob-cb").dataset.file = String(placed.index);
  return header;
}

export function noticeRow(placed) {
  return element("div", "ob-diff-notice", placed.notice);
}

export function hunkHeaderText(hunk) {
  const ranges = `@@ -${hunk.oldStart},${hunk.oldCount} +${hunk.newStart},${hunk.newCount} @@`;
  return hunk.context ? `${ranges} ${hunk.context}` : ranges;
}

export function hunkHeader(placedHunk, fileIndex, { isStaged, pickedLines, isConfirming }) {
  const dataset = { file: String(fileIndex), hunk: String(placedHunk.hunk.key) };
  const header = element("div", "ob-hunk", element("span", "ob-mono", hunkHeaderText(placedHunk.hunk)), element("div", "ob-grow"));
  const discard = isConfirming ? button("Confirm discard", "is-danger", "discard", dataset) : button("Discard", "is-quiet", "discard", dataset);
  if (pickedLines > 0) {
    const say = element("span", "ob-pill-say", `${pickedLines} line${pickedLines === 1 ? "" : "s"}`);
    header.append(element("div", "ob-pill-inline", say, button(isStaged ? "Unstage lines" : "Stage lines", "is-lapis", "lines", dataset), isStaged ? null : discard));
  } else {
    header.append(button(isStaged ? "Unstage hunk" : "Stage hunk", "", "hunk", dataset));
    if (!isStaged) header.append(discard);
  }
  return header;
}

function gutter(className, text, row) {
  const cell = element("span", className, text);
  if (row) {
    cell.dataset.gutter = "1";
    cell.dataset.row = String(row.row);
  }
  return cell;
}

const lineMark = (row) => (row.lineKind === "added" ? "+" : row.lineKind === "deleted" ? MINUS : " ");
const wordClassOf = (row) => (row.lineKind === "added" ? "w-add" : "w-del");
const numberText = (number) => (number === null || number === undefined ? " " : String(number));

export function unifiedLine(row, { isPicked, hits }) {
  if (!row) return element("div", "ob-ln is-waiting");
  const kindClass = row.lineKind === "added" ? " is-add" : row.lineKind === "deleted" ? " is-del" : row.lineKind === "noNewline" ? " is-marker" : "";
  const line = element(
    "div",
    `ob-ln${kindClass}${isPicked ? " is-sel" : ""}`,
    gutter("o", numberText(row.oldNo), row),
    gutter("n", numberText(row.newNo), row),
    element("span", "m", lineMark(row)),
    codeOf(row.text, row.wordRanges, wordClassOf(row), hits)
  );
  return line;
}

function markerSide(marker, rowsBefore) {
  const before = rowsBefore.find((row) => row.row === marker.row - 1);
  if (before?.lineKind === "deleted") return "left";
  if (before?.lineKind === "added") return "right";
  return "both";
}

export function splitSides(rowsHere, rowsBefore) {
  let left = null;
  let right = null;
  for (const row of rowsHere) {
    if (row.lineKind === "context") {
      left = row;
      right = row;
    } else if (row.lineKind === "deleted") {
      left = row;
    } else if (row.lineKind === "added") {
      right = row;
    } else {
      const sharesWith = rowsHere.find((other) => other !== row && other.lineKind !== "noNewline");
      const side = sharesWith ? (sharesWith.lineKind === "added" ? "left" : "right") : rowsHere.length > 1 ? (rowsHere[0] === row ? "left" : "right") : markerSide(row, rowsBefore);
      if (side === "left" || side === "both") left = row;
      if (side === "right" || side === "both") right = row;
    }
  }
  return { left, right };
}

function splitHalf(row, side, hitsOf) {
  const isLeft = side === "left";
  const number = row ? (isLeft ? row.oldNo : row.newNo) : null;
  const mark = row && row.lineKind !== "context" && row.lineKind !== "noNewline" ? lineMark(row) : " ";
  const code = row ? codeOf(row.text, row.wordRanges, wordClassOf(row), hitsOf(row)) : element("code", "");
  code.className = isLeft ? "lc" : "rc";
  return [gutter(isLeft ? "o" : "n", numberText(number), row && row.lineKind !== "context" && row.lineKind !== "noNewline" ? row : null), element("span", isLeft ? "ml" : "mr", mark), code];
}

export function splitLine(rowsHere, rowsBefore, { isPicked, hitsOf }) {
  if (!rowsHere) return element("div", "ob-sx is-waiting");
  const { left, right } = splitSides(rowsHere, rowsBefore);
  const classes = ["ob-sx"];
  if (left?.lineKind === "deleted") classes.push("is-del");
  if (right?.lineKind === "added") classes.push("is-add");
  if (left?.lineKind === "noNewline" || right?.lineKind === "noNewline") classes.push("is-marker");
  if (!left) classes.push("is-left-none");
  if (!right) classes.push("is-right-none");
  if (left?.lineKind === "deleted" && isPicked(left)) classes.push("is-sel-left");
  if (right?.lineKind === "added" && isPicked(right)) classes.push("is-sel");
  return element("div", classes.join(" "), ...splitHalf(left, "left", hitsOf), ...splitHalf(right, "right", hitsOf));
}
