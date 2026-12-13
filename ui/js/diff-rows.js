import { call } from "./api.js";

export const WINDOW_ROWS = 200;
const PARALLEL_WINDOWS = 8;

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
        if (windows.get(key) === loading) windows.set(key, byIndex);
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

  function rowsAt(view, layout, index) {
    const held = fetchWindow(view, layout, Math.floor(index / WINDOW_ROWS));
    return held instanceof Map ? held.get(index) ?? [] : null;
  }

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

  return { rowsAt, loadedRows, everyRow, clear, fetched: () => fetchedWindows };
}
