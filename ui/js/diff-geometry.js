import { noticeOf } from "./diff-notice.js";

export const FILE_HEAD_HEIGHT = 32;
export const NOTICE_HEIGHT = 28;
export const HUNK_HEAD_HEIGHT = 26;
export const LINE_HEIGHT = 18;

function lastAtOrBefore(items, value, valueOf) {
  let low = 0;
  let high = items.length - 1;
  let found = -1;
  while (low <= high) {
    const middle = (low + high) >> 1;
    if (valueOf(items[middle]) <= value) {
      found = middle;
      low = middle + 1;
    } else {
      high = middle - 1;
    }
  }
  return found;
}

function placedHunk(section, file, hunk, layout, y) {
  const isSplit = layout === "split";
  const firstRow = (isSplit ? hunk.splitRow : hunk.row) + 1;
  const lineCount = (isSplit ? hunk.splitRows : hunk.rows) - 1;
  return { section, file, hunk, y, linesY: y + HUNK_HEAD_HEIGHT, firstRow, lineCount, end: y + HUNK_HEAD_HEIGHT + lineCount * LINE_HEIGHT };
}

export function buildGeometry(sections, layout) {
  const files = [];
  let y = 0;
  for (const section of sections) {
    for (const file of section.outline.files) {
      const notice = noticeOf(file);
      const placed = { section, file, notice, y, noticeY: null, hunks: [], end: 0, index: files.length };
      y += FILE_HEAD_HEIGHT;
      if (notice) {
        placed.noticeY = y;
        y += NOTICE_HEIGHT;
      }
      for (const hunk of file.hunks) {
        const placedOne = placedHunk(section, file, hunk, layout, y);
        placed.hunks.push(placedOne);
        y = placedOne.end;
      }
      placed.end = y;
      files.push(placed);
    }
  }

  const fileAt = (top) => files[Math.max(0, lastAtOrBefore(files, top, (file) => file.y))];

  function hunkAt(top) {
    const file = fileAt(top);
    if (!file) return null;
    const index = lastAtOrBefore(file.hunks, top, (hunk) => hunk.y);
    return file.hunks[Math.max(0, index)] ?? null;
  }

  function yOfIndex(section, index) {
    const sectionFiles = files.filter((file) => file.section === section);
    for (const file of sectionFiles) {
      for (const hunk of file.hunks) {
        if (index >= hunk.firstRow && index < hunk.firstRow + hunk.lineCount) return hunk.linesY + (index - hunk.firstRow) * LINE_HEIGHT;
      }
    }
    return null;
  }

  function itemsBetween(top, bottom) {
    const items = [];
    const startFile = Math.max(0, lastAtOrBefore(files, top, (file) => file.y));
    for (let fileIndex = startFile; fileIndex < files.length; fileIndex += 1) {
      const file = files[fileIndex];
      if (file.y > bottom) break;
      if (file.end <= top) continue;
      if (file.y + FILE_HEAD_HEIGHT > top) items.push({ type: "file", file, y: file.y });
      if (file.notice && file.noticeY + NOTICE_HEIGHT > top && file.noticeY < bottom) items.push({ type: "notice", file, y: file.noticeY });
      for (const hunk of file.hunks) {
        if (hunk.end < top) continue;
        if (hunk.y > bottom) break;
        if (hunk.linesY > top) items.push({ type: "hunk", file, hunk, y: hunk.y });
        const first = Math.max(0, Math.floor((top - hunk.linesY) / LINE_HEIGHT));
        const last = Math.min(hunk.lineCount - 1, Math.floor((bottom - hunk.linesY) / LINE_HEIGHT));
        for (let slot = first; slot <= last; slot += 1) items.push({ type: "line", file, hunk, index: hunk.firstRow + slot, y: hunk.linesY + slot * LINE_HEIGHT });
      }
    }
    return items;
  }

  return { files, height: y, layout, fileAt, hunkAt, yOfIndex, itemsBetween };
}
