use indexmap::{IndexMap, IndexSet};

use crate::components::{Component, Components, Status, Uses};

const FEWEST_WORTH_FOLDING: usize = 2;

fn segments(folder: &str) -> Vec<&str> {
    folder.split('/').collect()
}

fn is_inside(folder: &str, holder: &str) -> bool {
    folder == holder
        || folder
            .strip_prefix(holder)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn shared_depth(boxes: &[Component]) -> usize {
    let Some((first, rest)) = boxes.split_first() else {
        return 0;
    };
    let mut shared = segments(&first.folder);
    for component in rest {
        let same = shared
            .iter()
            .zip(segments(&component.folder))
            .take_while(|(left, right)| **left == *right)
            .count();
        shared.truncate(same);
    }
    shared.len()
}

fn holders_below(folder: &str, depth: usize) -> impl Iterator<Item = String> {
    let parts: Vec<String> = segments(folder).into_iter().map(str::to_string).collect();
    (depth + 1..=parts.len()).map(move |length| parts[..length].join("/"))
}

impl Components {
    pub fn folded(&self, most: usize) -> Components {
        let layer_depth = shared_depth(&self.boxes) + 1;
        let mut folded = self.clone();
        while folded.boxes.len() > most {
            let Some(holder) = folded.smallest_holder(layer_depth) else {
                break;
            };
            folded = folded.renamed(|folder| {
                if is_inside(folder, &holder) {
                    holder.clone()
                } else {
                    folder.to_string()
                }
            });
        }
        if folded.boxes.len() > most {
            let names = folded.names_of_small_folders(layer_depth, folded.boxes.len() - most);
            folded = folded.renamed(|folder| {
                names
                    .get(folder)
                    .cloned()
                    .unwrap_or_else(|| folder.to_string())
            });
        }
        folded
    }

    fn smallest_holder(&self, layer_depth: usize) -> Option<String> {
        let mut holders: IndexMap<String, (usize, usize)> = IndexMap::new();
        for component in &self.boxes {
            for holder in holders_below(&component.folder, layer_depth) {
                let (lines, boxes) = holders.entry(holder).or_default();
                *lines += component.lines;
                *boxes += 1;
            }
        }
        holders
            .into_iter()
            .filter(|(_, (_, boxes))| *boxes >= FEWEST_WORTH_FOLDING)
            .min_by_key(|(holder, (lines, _))| (*lines, usize::MAX - holder.len()))
            .map(|(holder, _)| holder)
    }

    fn names_of_small_folders(
        &self,
        layer_depth: usize,
        to_save: usize,
    ) -> IndexMap<String, String> {
        let mut smallest_first: Vec<&Component> = self
            .boxes
            .iter()
            .filter(|component| segments(&component.folder).len() > layer_depth)
            .collect();
        smallest_first.sort_by_key(|component| component.lines);
        let mut layers: IndexMap<String, Vec<&str>> = IndexMap::new();
        let mut saved = 0;
        for component in smallest_first {
            if saved >= to_save {
                break;
            }
            let layer = segments(&component.folder)[..layer_depth].join("/");
            let held = layers.entry(layer).or_default();
            held.push(&component.folder);
            if held.len() >= FEWEST_WORTH_FOLDING {
                saved += 1;
            }
        }
        layers
            .into_iter()
            .filter(|(_, held)| held.len() >= FEWEST_WORTH_FOLDING)
            .flat_map(|(layer, held)| {
                let name = format!("{layer}/{} other folders", held.len());
                held.into_iter()
                    .map(move |folder| (folder.to_string(), name.clone()))
            })
            .collect()
    }

    fn renamed(&self, name_of: impl Fn(&str) -> String) -> Components {
        let mut boxes: IndexMap<String, (Component, Vec<Status>)> = IndexMap::new();
        for component in &self.boxes {
            let folder = name_of(&component.folder);
            let (merged, statuses) = boxes.entry(folder.clone()).or_insert_with(|| {
                let empty = Component {
                    folder,
                    ..Component::default()
                };
                (empty, Vec::new())
            });
            merged.changed += component.changed;
            merged.lines += component.lines;
            merged.added += component.added;
            merged.removed += component.removed;
            statuses.push(component.status);
        }
        let mut uses: IndexMap<(String, String), (usize, IndexSet<Status>)> = IndexMap::new();
        for used in &self.uses {
            let (from, to) = (name_of(&used.from), name_of(&used.to));
            if from == to {
                continue;
            }
            let (calls, statuses) = uses.entry((from, to)).or_default();
            *calls += used.calls;
            statuses.insert(used.status);
        }
        Components {
            boxes: boxes
                .into_values()
                .map(|(merged, statuses)| Component {
                    status: Status::combined(&statuses),
                    ..merged
                })
                .collect(),
            uses: uses
                .into_iter()
                .map(|((from, to), (calls, statuses))| Uses {
                    from,
                    to,
                    status: Status::combined(&statuses.into_iter().collect::<Vec<_>>()),
                    calls,
                })
                .collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str, lines: usize) -> Component {
        Component {
            folder: name.to_string(),
            status: Status::Changed,
            changed: 1,
            lines,
            added: lines,
            removed: 0,
        }
    }

    fn call(from: &str, to: &str) -> Uses {
        Uses {
            from: from.to_string(),
            to: to.to_string(),
            status: Status::New,
            calls: 1,
        }
    }

    fn names(components: &Components) -> Vec<&str> {
        components
            .boxes
            .iter()
            .map(|component| component.folder.as_str())
            .collect()
    }

    #[test]
    fn a_map_that_fits_stays_as_it_is() {
        let map = Components {
            boxes: vec![folder("App/A", 1), folder("App/B", 1)],
            uses: vec![call("App/A", "App/B")],
        };
        assert_eq!(map.folded(2), map);
    }

    #[test]
    fn the_smallest_folder_with_folders_inside_rolls_up_first() {
        let map = Components {
            boxes: vec![
                folder("App/Feature/Big/View", 90),
                folder("App/Feature/Big/Model", 90),
                folder("App/Feature/Small/View", 1),
                folder("App/Feature/Small/Model", 2),
                folder("App/Service/Task", 5),
            ],
            uses: vec![
                call("App/Feature/Small/View", "App/Feature/Small/Model"),
                call("App/Feature/Small/View", "App/Service/Task"),
                call("App/Feature/Small/Model", "App/Service/Task"),
            ],
        };
        let folded = map.folded(4);
        assert_eq!(
            names(&folded),
            [
                "App/Feature/Big/View",
                "App/Feature/Big/Model",
                "App/Feature/Small",
                "App/Service/Task"
            ]
        );
        assert_eq!(folded.boxes[2].lines, 3);
        assert_eq!(
            folded.uses,
            [Uses {
                calls: 2,
                ..call("App/Feature/Small", "App/Service/Task")
            }]
        );
    }

    #[test]
    fn small_folders_of_one_layer_share_a_counted_box() {
        let map = Components {
            boxes: vec![
                folder("App/Feature/A", 1),
                folder("App/Feature/B", 2),
                folder("App/Feature/C", 3),
                folder("App/Feature/D", 90),
                folder("App/Service/E", 4),
            ],
            uses: vec![call("App/Feature/A", "App/Service/E")],
        };
        let folded = map.folded(3);
        assert_eq!(
            names(&folded),
            [
                "App/Feature/3 other folders",
                "App/Feature/D",
                "App/Service/E"
            ]
        );
        assert_eq!(folded.boxes[0].lines, 6);
        assert_eq!(folded.uses[0].from, "App/Feature/3 other folders");
    }

    #[test]
    fn folding_keeps_every_line_and_ends_when_nothing_more_can_fold() {
        let map = Components {
            boxes: vec![folder("App/A", 1), folder("App/B", 2), folder("App/C", 3)],
            uses: Vec::new(),
        };
        let folded = map.folded(1);
        assert_eq!(folded, map);
    }
}
