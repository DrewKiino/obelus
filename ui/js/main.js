import { call } from "./api.js";
import { mount as mountHistory } from "./history.js";
import { mount as mountTree } from "./tree.js";
import { mount as mountCommitBox } from "./commit-box.js";
import { mount as mountDiff } from "./diff.js";

const reportViewError = (message, source, line) => call("report_view_error", { message: String(message), source: source ?? null, line: line ?? null }).catch(() => {});
window.addEventListener("error", (event) => reportViewError(event.message, event.filename, event.lineno));
window.addEventListener("unhandledrejection", (event) => reportViewError(event.reason?.message ?? event.reason));

const columns = [
  [mountHistory, "history-list"],
  [mountTree, "change-tree"],
  [mountCommitBox, "commit-box"],
  [mountDiff, "diff-pane"]
];

for (const [mount, elementId] of columns) {
  try {
    mount(document.getElementById(elementId));
  } catch (error) {
    reportViewError(error?.message ?? error, elementId, null);
  }
}
call("view_started").catch(() => {});
