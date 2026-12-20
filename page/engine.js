const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

export async function call(command, parameters = {}) {
  try {
    return await invoke("call", { command, arguments: parameters });
  } catch (refusal) {
    throw new Error(String(refusal));
  }
}

export const callJson = async (command, parameters) => JSON.parse(await call(command, parameters));

export const whenChanged = (refresh) => listen("changed", refresh);
