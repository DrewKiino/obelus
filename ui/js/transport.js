import { tauriTransport } from "./tauri-transport.js";

function chosenTransport() {
  if (window.__TAURI__) return tauriTransport(window.__TAURI__);
  throw new Error("Obelus runs only in its own window.");
}

export const transport = chosenTransport();
