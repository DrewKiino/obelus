use indexmap::IndexMap;

pub(super) type CallCounts = IndexMap<(usize, usize), usize>;

const ORDERING_PASSES: usize = 6;

pub(super) fn rows(count: usize, calls: &CallCounts) -> Vec<Vec<usize>> {
    let forward = without_the_calls_that_go_back(count, calls);
    let rank = ranks(count, &forward);
    let deepest = rank.iter().max().map_or(0, |deepest| deepest + 1);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new(); deepest];
    for (node, &row) in rank.iter().enumerate() {
        rows[row].push(node);
    }
    order_by_neighbours(&mut rows, count, calls);
    rows
}

fn without_the_calls_that_go_back(count: usize, calls: &CallCounts) -> Vec<(usize, usize)> {
    let mut place = vec![0; count];
    for (at, node) in callers_first(count, calls).into_iter().enumerate() {
        place[node] = at;
    }
    calls
        .keys()
        .copied()
        .filter(|&(from, to)| place[from] < place[to])
        .collect()
}

fn callers_first(count: usize, calls: &CallCounts) -> Vec<usize> {
    let mut left: Vec<usize> = (0..count).collect();
    let mut first = Vec::new();
    let mut last = Vec::new();
    while !left.is_empty() {
        let weight = |node: usize| {
            calls
                .iter()
                .filter(|((from, to), _)| left.contains(from) && left.contains(to))
                .fold((0, 0), |(out, into), ((from, to), calls)| {
                    (
                        out + if *from == node { *calls } else { 0 },
                        into + if *to == node { *calls } else { 0 },
                    )
                })
        };
        let weights: Vec<(usize, (usize, usize))> =
            left.iter().map(|&node| (node, weight(node))).collect();
        let picked = if let Some(&(node, _)) = weights.iter().find(|(_, (_, into))| *into == 0) {
            first.push(node);
            node
        } else if let Some(&(node, _)) = weights.iter().find(|(_, (out, _))| *out == 0) {
            last.push(node);
            node
        } else {
            let most_outgoing = weights
                .iter()
                .rev()
                .max_by_key(|(_, (out, into))| *out as i64 - *into as i64)
                .map_or(left[0], |(node, _)| *node);
            first.push(most_outgoing);
            most_outgoing
        };
        left.retain(|&node| node != picked);
    }
    first.extend(last.into_iter().rev());
    first
}

fn ranks(count: usize, forward: &[(usize, usize)]) -> Vec<usize> {
    let mut rank = vec![0; count];
    for _ in 0..count {
        for &(from, to) in forward {
            rank[to] = rank[to].max(rank[from] + 1);
        }
    }
    rank
}

fn order_by_neighbours(rows: &mut [Vec<usize>], count: usize, calls: &CallCounts) {
    let mut neighbours: Vec<Vec<usize>> = vec![Vec::new(); count];
    for &(from, to) in calls.keys() {
        neighbours[from].push(to);
        neighbours[to].push(from);
    }
    for _ in 0..ORDERING_PASSES {
        for index in 0..rows.len() {
            let mut place = vec![None; count];
            for (_, row) in rows.iter().enumerate().filter(|(other, _)| *other != index) {
                for (at, &node) in row.iter().enumerate() {
                    place[node] = Some((at as f64 + 0.5) / row.len() as f64);
                }
            }
            let pull = |node: usize| {
                let places: Vec<f64> = neighbours[node]
                    .iter()
                    .filter_map(|&neighbour| place[neighbour])
                    .collect();
                if places.is_empty() {
                    f64::INFINITY
                } else {
                    places.iter().sum::<f64>() / places.len() as f64
                }
            };
            rows[index].sort_by(|&a, &b| pull(a).total_cmp(&pull(b)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CallCounts, rows};

    #[test]
    fn a_caller_goes_above_what_it_calls() {
        let calls = CallCounts::from([((2, 0), 1), ((0, 1), 1), ((2, 1), 1)]);
        assert_eq!(rows(3, &calls), [vec![2], vec![0], vec![1]]);
    }

    #[test]
    fn of_two_folders_that_call_each_other_the_one_that_calls_more_goes_above() {
        let calls = CallCounts::from([((0, 1), 1), ((1, 0), 5)]);
        assert_eq!(rows(2, &calls), [vec![1], vec![0]]);
    }

    #[test]
    fn a_row_follows_the_order_of_its_callers() {
        let calls = CallCounts::from([((0, 3), 1), ((1, 2), 1)]);
        let rows = rows(4, &calls);
        assert_eq!(rows[0].len(), 2);
        let called: Vec<usize> = rows[0]
            .iter()
            .map(|&caller| if caller == 0 { 3 } else { 2 })
            .collect();
        assert_eq!(rows[1], called);
    }
}
