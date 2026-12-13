import { onStatus, operate, stagedCount } from "./tree.js";

function field(label, control, extraClass) {
  const holder = document.createElement("label");
  holder.className = ["ob-field", extraClass].filter(Boolean).join(" ");
  const say = document.createElement("span");
  say.className = "ob-field-say";
  say.textContent = label;
  holder.append(say, control);
  return holder;
}

export function mount(element) {
  const title = document.createElement("input");
  title.className = "ob-field-text";
  title.type = "text";
  title.spellcheck = false;
  const description = document.createElement("textarea");
  description.className = "ob-field-text";
  description.spellcheck = false;
  const staged = document.createElement("span");
  staged.className = "ob-sub";
  const grow = document.createElement("div");
  grow.className = "ob-grow";
  const commitButton = document.createElement("button");
  commitButton.className = "ob-btn is-main";
  commitButton.type = "button";
  commitButton.textContent = "Commit";
  const row = document.createElement("div");
  row.className = "ob-commit-row";
  row.append(staged, grow, commitButton);
  element.replaceChildren(field("Title", title), field("Description", description, "is-body"), row);

  let stagedFiles = 0;

  function refresh() {
    commitButton.disabled = stagedFiles === 0 || title.value.trim() === "";
  }

  async function commit() {
    refresh();
    if (commitButton.disabled) return;
    const answer = await operate("commit", { title: title.value, description: description.value });
    if (answer?.id) {
      title.value = "";
      description.value = "";
    }
    refresh();
  }

  onStatus((status) => {
    stagedFiles = stagedCount(status);
    staged.textContent = `${stagedFiles} staged`;
    refresh();
  });
  title.addEventListener("input", refresh);
  commitButton.addEventListener("click", commit);
  for (const control of [title, description]) {
    control.addEventListener("keydown", (event) => {
      if (event.metaKey && event.key === "Enter") {
        event.preventDefault();
        commit();
      }
    });
  }
  refresh();
}
