use std::cmp::Reverse;
use std::collections::BinaryHeap;

use super::canvas::{Point, Rect};

const STUB: f64 = 15.0;
const CLEARANCE: f64 = 7.0;
const LANES: [f64; 3] = [8.0, 11.0, 14.0];
const BEND_COST: f64 = 16.0;
const SHARED_CORNER_COST: f64 = 40.0;
const SLANT_COST: f64 = 60.0;
const STEEPEST_SLANT: f64 = 1.0;
const QUEUE_STEPS_PER_PIXEL: f64 = 1024.0;
const SIDES: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

#[derive(Clone, Copy)]
struct Port {
    side: Side,
    at: Point,
}

impl Port {
    fn on(rect: &Rect, side: Side, share: f64) -> Port {
        let along_width = rect.x + rect.width * share;
        let along_height = rect.y + rect.height * share;
        let at = match side {
            Side::Top => Point {
                x: along_width,
                y: rect.y,
            },
            Side::Bottom => Point {
                x: along_width,
                y: rect.bottom(),
            },
            Side::Left => Point {
                x: rect.x,
                y: along_height,
            },
            Side::Right => Point {
                x: rect.right(),
                y: along_height,
            },
        };
        Port { side, at }
    }

    fn stub(&self) -> Point {
        let Point { x, y } = self.at;
        match self.side {
            Side::Top => Point { x, y: y - STUB },
            Side::Bottom => Point { x, y: y + STUB },
            Side::Left => Point { x: x - STUB, y },
            Side::Right => Point { x: x + STUB, y },
        }
    }

    fn slant_toward(&self, next: Point) -> f64 {
        let (dx, dy) = (next.x - self.at.x, next.y - self.at.y);
        match self.side {
            Side::Top | Side::Bottom => dx.atan2(dy.abs()),
            Side::Left | Side::Right => dy.atan2(dx.abs()),
        }
    }

    fn slant_cost(&self, next: Point) -> f64 {
        SLANT_COST * self.slant_toward(next).abs()
    }
}

struct Way {
    from: Port,
    to: Port,
    corners: Vec<usize>,
}

struct Roads {
    blocked: Vec<Rect>,
    corners: Vec<Point>,
    seen_from: Vec<Vec<(usize, f64)>>,
    arrows_at: Vec<usize>,
}

fn crosses(rect: &Rect, a: Point, b: Point) -> bool {
    if a.x.max(b.x) <= rect.x
        || a.x.min(b.x) >= rect.right()
        || a.y.max(b.y) <= rect.y
        || a.y.min(b.y) >= rect.bottom()
    {
        return false;
    }
    let (mut enters, mut leaves) = (0.0_f64, 1.0_f64);
    for (start, step, low, high) in [
        (a.x, b.x - a.x, rect.x, rect.right()),
        (a.y, b.y - a.y, rect.y, rect.bottom()),
    ] {
        if step == 0.0 {
            if start <= low || start >= high {
                return false;
            }
            continue;
        }
        let (first, second) = ((low - start) / step, (high - start) / step);
        enters = enters.max(first.min(second));
        leaves = leaves.min(first.max(second));
    }
    enters < leaves
}

impl Roads {
    fn between(boxes: &[Rect]) -> Roads {
        let blocked: Vec<Rect> = boxes.iter().map(|rect| rect.grown(CLEARANCE)).collect();
        let corners: Vec<Point> = boxes
            .iter()
            .flat_map(|rect| LANES.map(|lane| rect.grown(lane)))
            .flat_map(|lane| {
                [
                    Point {
                        x: lane.x,
                        y: lane.y,
                    },
                    Point {
                        x: lane.right(),
                        y: lane.y,
                    },
                    Point {
                        x: lane.x,
                        y: lane.bottom(),
                    },
                    Point {
                        x: lane.right(),
                        y: lane.bottom(),
                    },
                ]
            })
            .filter(|corner| !blocked.iter().any(|rect| crosses(rect, *corner, *corner)))
            .collect();
        let mut roads = Roads {
            arrows_at: vec![0; corners.len()],
            seen_from: vec![Vec::new(); corners.len()],
            blocked,
            corners,
        };
        for a in 0..roads.corners.len() {
            for b in a + 1..roads.corners.len() {
                let (from, to) = (roads.corners[a], roads.corners[b]);
                if roads.is_clear(from, to) {
                    let length = from.distance(to);
                    roads.seen_from[a].push((b, length));
                    roads.seen_from[b].push((a, length));
                }
            }
        }
        roads
    }

    fn is_clear(&self, a: Point, b: Point) -> bool {
        !self.blocked.iter().any(|rect| crosses(rect, a, b))
    }

    fn cost_of(&self, corner: usize) -> f64 {
        BEND_COST + SHARED_CORNER_COST * self.arrows_at[corner] as f64
    }

    fn shortest(&self, from: &[Port], to: &[Port]) -> Option<Way> {
        let mut best: Option<(f64, Way)> = None;
        let mut offer = |cost: f64, way: Way| {
            if best.as_ref().is_none_or(|(least, _)| cost < *least) {
                best = Some((cost, way));
            }
        };
        for start in from {
            for end in to {
                let (a, b) = (start.stub(), end.stub());
                if self.is_clear(a, b) {
                    offer(
                        a.distance(b) + start.slant_cost(b) + end.slant_cost(a),
                        Way {
                            from: *start,
                            to: *end,
                            corners: Vec::new(),
                        },
                    );
                }
            }
        }
        for start in from {
            let (cost, came_from) = self.costs_from(start);
            for end in to {
                let stub = end.stub();
                let last = (0..self.corners.len())
                    .filter(|&corner| cost[corner].is_finite())
                    .map(|corner| {
                        let at = self.corners[corner];
                        (
                            corner,
                            cost[corner] + at.distance(stub) + end.slant_cost(at),
                        )
                    })
                    .filter(|&(corner, _)| self.is_clear(self.corners[corner], stub))
                    .min_by(|a, b| a.1.total_cmp(&b.1));
                let Some((last, total)) = last else {
                    continue;
                };
                let mut corners: Vec<usize> =
                    std::iter::successors(Some(last), |&corner| came_from[corner]).collect();
                corners.reverse();
                offer(
                    total,
                    Way {
                        from: *start,
                        to: *end,
                        corners,
                    },
                );
            }
        }
        best.map(|(_, way)| way)
    }

    fn costs_from(&self, port: &Port) -> (Vec<f64>, Vec<Option<usize>>) {
        let start = port.stub();
        let count = self.corners.len();
        let mut came_from = vec![None; count];
        let mut settled = vec![false; count];
        let mut cost: Vec<f64> = (0..count)
            .map(|corner| {
                let at = self.corners[corner];
                if self.is_clear(start, at) {
                    start.distance(at) + port.slant_cost(at) + self.cost_of(corner)
                } else {
                    f64::INFINITY
                }
            })
            .collect();
        let queued = |cost: f64, corner: usize| {
            Reverse(((cost * QUEUE_STEPS_PER_PIXEL).round() as u64, corner))
        };
        let mut queue: BinaryHeap<_> = (0..count)
            .filter(|&corner| cost[corner].is_finite())
            .map(|corner| queued(cost[corner], corner))
            .collect();
        while let Some(Reverse((_, nearest))) = queue.pop() {
            if std::mem::replace(&mut settled[nearest], true) {
                continue;
            }
            for &(next, length) in &self.seen_from[nearest] {
                let through = cost[nearest] + length + self.cost_of(next);
                if through < cost[next] {
                    cost[next] = through;
                    came_from[next] = Some(nearest);
                    queue.push(queued(through, next));
                }
            }
        }
        (cost, came_from)
    }

    fn take(&mut self, way: &Way) {
        for &corner in &way.corners {
            self.arrows_at[corner] += 1;
        }
    }

    fn points(&self, way: &Way) -> Vec<Point> {
        let corners = way.corners.iter().map(|&corner| self.corners[corner]);
        if way.corners.is_empty() && self.straight_line_is_clear(way) {
            return vec![way.from.at, way.to.at];
        }
        [way.from.at, way.from.stub()]
            .into_iter()
            .chain(corners)
            .chain([way.to.stub(), way.to.at])
            .collect()
    }

    fn straight_line_is_clear(&self, way: &Way) -> bool {
        let (a, b) = (way.from.at, way.to.at);
        let steepest = way
            .from
            .slant_toward(b)
            .abs()
            .max(way.to.slant_toward(a).abs());
        if steepest > STEEPEST_SLANT {
            return false;
        }
        let crossed = self
            .blocked
            .iter()
            .filter(|rect| crosses(rect, a, b))
            .count();
        crossed <= 2
    }
}

fn spread_ports(
    boxes: &[Rect],
    arrows: &[(usize, usize)],
    ways: &[Option<Way>],
    roads: &Roads,
) -> Vec<Option<(Port, Port)>> {
    struct End {
        arrow: usize,
        is_start: bool,
        slant: f64,
    }
    let mut ports: Vec<Option<(Port, Port)>> = ways
        .iter()
        .map(|way| way.as_ref().map(|way| (way.from, way.to)))
        .collect();
    for (index, rect) in boxes.iter().enumerate() {
        for side in SIDES {
            let mut ends: Vec<End> = Vec::new();
            for (arrow, way) in ways.iter().enumerate() {
                let Some(way) = way else {
                    continue;
                };
                let (from, to) = arrows[arrow];
                let corner = |at: Option<&usize>| at.map(|&corner| roads.corners[corner]);
                if from == index && way.from.side == side {
                    ends.push(End {
                        arrow,
                        is_start: true,
                        slant: way.from.slant_toward(
                            corner(way.corners.first()).unwrap_or(boxes[to].center()),
                        ),
                    });
                }
                if to == index && way.to.side == side {
                    ends.push(End {
                        arrow,
                        is_start: false,
                        slant: way.to.slant_toward(
                            corner(way.corners.last()).unwrap_or(boxes[from].center()),
                        ),
                    });
                }
            }
            ends.sort_by(|a, b| a.slant.total_cmp(&b.slant));
            let gaps = (ends.len() + 1) as f64;
            for (at, end) in ends.iter().enumerate() {
                let port = Port::on(rect, side, (at + 1) as f64 / gaps);
                if let Some((from, to)) = &mut ports[end.arrow] {
                    *(if end.is_start { from } else { to }) = port;
                }
            }
        }
    }
    ports
}

pub(super) fn routes(boxes: &[Rect], arrows: &[(usize, usize)]) -> Vec<Vec<Point>> {
    let mut roads = Roads::between(boxes);
    let middle_of_each_side = |index: usize| SIDES.map(|side| Port::on(&boxes[index], side, 0.5));
    let ways: Vec<Option<Way>> = arrows
        .iter()
        .map(|&(from, to)| roads.shortest(&middle_of_each_side(from), &middle_of_each_side(to)))
        .collect();
    let ports = spread_ports(boxes, arrows, &ways, &roads);
    arrows
        .iter()
        .zip(ports)
        .map(|(&(from, to), ports)| {
            let way = ports.and_then(|(start, end)| roads.shortest(&[start], &[end]));
            match way {
                Some(way) => {
                    roads.take(&way);
                    roads.points(&way)
                }
                None => vec![boxes[from].center(), boxes[to].center()],
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::canvas::{Point, Rect};
    use super::{crosses, routes};

    fn box_at(x: f64, y: f64) -> Rect {
        Rect {
            x,
            y,
            width: 140.0,
            height: 52.0,
        }
    }

    fn crossed_boxes(boxes: &[Rect], points: &[Point]) -> usize {
        points
            .windows(2)
            .map(|pair| {
                boxes
                    .iter()
                    .filter(|rect| crosses(rect, pair[0], pair[1]))
                    .count()
            })
            .sum()
    }

    #[test]
    fn an_arrow_between_neighbours_is_one_straight_line() {
        let boxes = [box_at(0.0, 0.0), box_at(0.0, 108.0)];
        let routed = routes(&boxes, &[(0, 1)]);
        assert_eq!(
            routed[0],
            [Point { x: 70.0, y: 52.0 }, Point { x: 70.0, y: 108.0 }]
        );
    }

    #[test]
    fn an_arrow_goes_round_the_box_in_its_way() {
        let boxes = [box_at(0.0, 0.0), box_at(0.0, 108.0), box_at(0.0, 216.0)];
        let routed = routes(&boxes, &[(0, 2)]);
        assert_eq!(crossed_boxes(&boxes, &routed[0]), 0);
    }

    #[test]
    fn no_arrow_crosses_a_box_in_a_full_grid() {
        let boxes: Vec<Rect> = (0..16)
            .map(|at| box_at(f64::from(at % 4) * 172.0, f64::from(at / 4) * 108.0))
            .collect();
        let arrows: Vec<(usize, usize)> = (0..16)
            .flat_map(|from| (0..16).map(move |to| (from, to)))
            .filter(|(from, to)| from != to && (from * 7 + to) % 5 == 0)
            .collect();
        for points in routes(&boxes, &arrows) {
            assert_eq!(crossed_boxes(&boxes, &points), 0, "{points:?}");
        }
    }

    #[test]
    fn two_folders_that_call_each_other_get_two_arrows_side_by_side() {
        let boxes = [box_at(0.0, 0.0), box_at(0.0, 108.0)];
        let routed = routes(&boxes, &[(0, 1), (1, 0)]);
        assert_ne!(routed[0].first(), routed[1].last());
    }
}
