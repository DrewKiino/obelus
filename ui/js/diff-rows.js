import { call } from "./api.js";

export const WINDOW_ROWS = 200;
const PARALLEL_WINDOWS = 8;
const KEPT_WINDOWS = 16;

const indexOf = (row, layout) => (layout === "split" ? row.splitRow : row.row);

export function rowStore({ loaded, failed }) {
  let windows = new Map();
  let fetchedWindows = 0;

  function fetchWindow(view, layout, windowIndex) {
    const key = `${view}:${layout}:${windowIndex}`;
    if (windows.has(key)) return windows.get(key);
    const loading = call("diff_rows", { view, from: windowIndex * WINDOW_ROWS, count: WINDOW_ROWS, layout })
      .then((rows) => {
        const byIndex = new Map();
        for (const row of rows) {
          const index = indexOf(row, layout);
          if (!byIndex.has(index)) byIndex.set(index, []);
          byIndex.get(index).push(row);
        }
        fetchedWindows += 1;
        if (windows.get(key) === loading) {
          windows.delete(key);
          windows.set(key, byIndex);
          dropOldWindows();
        }
        loaded();
        return byIndex;
      })
      .catch((error) => {
        if (windows.get(key) === loading) windows.delete(key);
        failed(error);
        throw error;
      });
    loading.catch(() => {});
    windows.set(key, loading);
    return loading;
  }

  function dropOldWindows() {
    const loadedKeys = [...windows.keys()].filter((key) => windows.get(key) instanceof Map);
    for (const key of loadedKeys.slice(0, Math.max(0, loadedKeys.length - KEPT_WINDOWS))) windows.delete(key);
  }

  function rowsAt(view, layout, index) {
    const key = `${view}:${layout}:${Math.floor(index / WINDOW_ROWS)}`;
    const held = fetchWindow(view, layout, Math.floor(index / WINDOW_ROWS));
    if (!(held instanceof Map)) return null;
    windows.delete(key);
    windows.set(key, held);
    return held.get(index) ?? [];
  }

  const heldRows = () => [...windows.values()].filter((held) => held instanceof Map).reduce((total, held) => total + [...held.values()].reduce((sum, rows) => sum + rows.length, 0), 0);

  function loadedRows(view, layout) {
    const rows = [];
    for (const [key, held] of windows) {
      if (held instanceof Map && key.startsWith(`${view}:${layout}:`)) for (const atIndex of held.values()) rows.push(...atIndex);
    }
    return rows;
  }

  async function everyRow(view, totalRows) {
    const windowCount = Math.ceil(totalRows / WINDOW_ROWS);
    const found = [];
    for (let start = 0; start < windowCount; start += PARALLEL_WINDOWS) {
      const batch = [];
      for (let windowIndex = start; windowIndex < Math.min(windowCount, start + PARALLEL_WINDOWS); windowIndex += 1) batch.push(fetchWindow(view, "unified", windowIndex));
      for (const byIndex of await Promise.all(batch)) for (const atIndex of byIndex.values()) found.push(...atIndex);
    }
    return found;
  }

  function clear() {
    windows = new Map();
  }

  return { rowsAt, loadedRows, everyRow, clear, heldRows, fetched: () => fetchedWindows };
}
