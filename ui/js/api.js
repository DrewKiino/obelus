import { transport } from "./transport.js";

export const call = (command, args) => transport.call(command, args);
export const onRepoChanged = (heard) => transport.listen("repo-changed", heard);
