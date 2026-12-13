import { mount as mountHistory } from "./history.js";
import { mount as mountTree } from "./tree.js";
import { mount as mountCommitBox } from "./commit-box.js";
import { mount as mountDiff } from "./diff.js";

const columns = [
  [mountHistory, "history-list"],
  [mountTree, "change-tree"],
  [mountCommitBox, "commit-box"],
  [mountDiff, "diff-pane"]
];

for (const [mount, elementId] of columns) mount(document.getElementById(elementId));
