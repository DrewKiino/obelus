use std::collections::HashSet;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum EdgeKind {
    ToParent,
    PassingThrough,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphEdge {
    pub from_column: u32,
    pub to_column: u32,
    pub kind: EdgeKind,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub column: u32,
    pub edges: Vec<GraphEdge>,
}

pub struct LaidOutCommit<'a> {
    pub id: &'a str,
    pub parents: &'a [String],
}

struct RowLanes<'a> {
    column: usize,
    lanes_before: Vec<Option<&'a str>>,
    lanes_after: Vec<Option<&'a str>>,
    parent_lanes: Vec<usize>,
}

fn free_lane(lanes: &mut Vec<Option<&str>>, taken: usize) -> usize {
    match lanes
        .iter()
        .enumerate()
        .position(|(index, lane)| lane.is_none() && index != taken)
    {
        Some(index) => index,
        None => {
            lanes.push(None);
            lanes.len() - 1
        }
    }
}

fn lanes_per_row<'a>(commits: &[LaidOutCommit<'a>]) -> Vec<RowLanes<'a>> {
    let mut lanes: Vec<Option<&'a str>> = Vec::new();
    commits
        .iter()
        .map(|commit| {
            let lanes_before = lanes.clone();
            let column = match lanes.iter().position(|lane| *lane == Some(commit.id)) {
                Some(index) => index,
                None => free_lane(&mut lanes, usize::MAX),
            };
            for lane in lanes.iter_mut() {
                if *lane == Some(commit.id) {
                    *lane = None;
                }
            }
            let mut parent_lanes = Vec::new();
            if let Some(first) = commit.parents.first() {
                lanes[column] = Some(first.as_str());
                parent_lanes.push(column);
            }
            for parent in commit.parents.iter().skip(1) {
                let lane = match lanes.iter().position(|lane| *lane == Some(parent.as_str())) {
                    Some(index) => index,
                    None => {
                        let index = free_lane(&mut lanes, column);
                        lanes[index] = Some(parent.as_str());
                        index
                    }
                };
                parent_lanes.push(lane);
            }
            while lanes.last() == Some(&None) {
                lanes.pop();
            }
            RowLanes {
                column,
                lanes_before,
                lanes_after: lanes.clone(),
                parent_lanes,
            }
        })
        .collect()
}

pub fn laid_out_rows(commits: &[LaidOutCommit<'_>]) -> Vec<GraphRow> {
    let rows = lanes_per_row(commits);
    rows.iter()
        .enumerate()
        .map(|(index, row)| {
            let next = commits
                .get(index + 1)
                .map(|commit| commit.id)
                .zip(rows.get(index + 1).map(|next_row| next_row.column));
            let mut edges = Vec::new();
            for (lane, expected) in row.lanes_after.iter().enumerate() {
                let Some(expected) = expected else { continue };
                let to_column = match next {
                    Some((next_id, next_column)) if next_id == *expected => next_column,
                    _ => lane,
                } as u32;
                let lane_was_open = row
                    .lanes_before
                    .get(lane)
                    .copied()
                    .flatten()
                    .is_some_and(|before| before != commits[index].id);
                if lane_was_open && lane != row.column {
                    edges.push(GraphEdge {
                        from_column: lane as u32,
                        to_column,
                        kind: EdgeKind::PassingThrough,
                    });
                }
                if row.parent_lanes.contains(&lane) {
                    edges.push(GraphEdge {
                        from_column: row.column as u32,
                        to_column,
                        kind: EdgeKind::ToParent,
                    });
                }
            }
            GraphRow {
                column: row.column as u32,
                edges,
            }
        })
        .collect()
}

pub struct OwnFirst {
    pub order: Vec<usize>,
    pub own: usize,
    pub on_head: Vec<bool>,
}

pub fn own_first<'a>(
    commits: &[LaidOutCommit<'a>],
    head: Option<&'a str>,
    default: Option<&'a str>,
) -> OwnFirst {
    let on_head = head
        .map(|head| reachable_from(commits, head))
        .unwrap_or_else(|| vec![false; commits.len()]);
    let on_default = default
        .map(|default| reachable_from(commits, default))
        .unwrap_or_else(|| vec![true; commits.len()]);
    let is_own: Vec<bool> = on_head
        .iter()
        .zip(&on_default)
        .map(|(on_head, on_default)| *on_head && !*on_default)
        .collect();
    let mut order: Vec<usize> = (0..commits.len()).filter(|&index| is_own[index]).collect();
    let own = order.len();
    order.extend((0..commits.len()).filter(|&index| !is_own[index]));
    OwnFirst {
        order,
        own,
        on_head,
    }
}

pub fn reachable_from<'a>(commits: &[LaidOutCommit<'a>], head: &'a str) -> Vec<bool> {
    let mut reached: HashSet<&str> = HashSet::from([head]);
    commits
        .iter()
        .map(|commit| {
            let on_head = reached.contains(commit.id);
            if on_head {
                reached.extend(commit.parents.iter().map(String::as_str));
            }
            on_head
        })
        .collect()
}
