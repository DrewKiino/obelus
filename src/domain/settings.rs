use std::collections::HashSet;

pub const FILE_SORT: &str = "file_sort";
const FILE_SORTS: [&str; 3] = ["none", "net", "total"];

pub const PANE_LAYOUT: &str = "pane_layout";
const PANES: [&str; 5] = ["branches", "history", "files", "diffs", "map"];
const MOST_PANES: usize = 4;
const PANE_SEPARATOR: char = '|';
const TAB_SEPARATOR: char = ',';
const ACTIVE_MARK: char = '*';

pub const MAP_BOXES: &str = "map_boxes";
pub const CHANGED_BOXES: &str = "changed";
const MAP_BOX_CHOICES: [&str; 2] = ["all", CHANGED_BOXES];

pub const DIFF_VIEW: &str = "diff_view";
const DIFF_VIEWS: [&str; 2] = ["inline", "split"];

pub fn accepts(key: &str, value: &str) -> bool {
    match key {
        FILE_SORT => FILE_SORTS.contains(&value),
        MAP_BOXES => MAP_BOX_CHOICES.contains(&value),
        DIFF_VIEW => DIFF_VIEWS.contains(&value),
        PANE_LAYOUT => is_pane_layout(value),
        _ => false,
    }
}

fn is_pane_layout(value: &str) -> bool {
    if value.split(PANE_SEPARATOR).count() > MOST_PANES {
        return false;
    }
    let mut seen = HashSet::new();
    for pane in value.split(PANE_SEPARATOR) {
        let tabs: Vec<&str> = pane.split(TAB_SEPARATOR).collect();
        let marked = tabs
            .iter()
            .filter(|tab| tab.starts_with(ACTIVE_MARK))
            .count();
        if marked > 1 {
            return false;
        }
        for tab in tabs {
            let name = tab.strip_prefix(ACTIVE_MARK).unwrap_or(tab);
            if !PANES.contains(&name) || !seen.insert(name) {
                return false;
            }
        }
    }
    seen.len() == PANES.len()
}
