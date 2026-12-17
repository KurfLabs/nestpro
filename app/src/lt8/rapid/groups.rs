//! TL258. Retain every face start, even a second contact at the same point.
//! Contact numbers here span the whole part and include lead-ins and exits.
use super::{Contact, Run};
use crate::lt8::dist;

#[derive(Clone, Copy, Debug)]
pub(super) struct Group {
    pub first: usize,
    pub last: usize,
    /// Fixed work and boundary contacts separate neighbouring runs.
    pub aim: Option<Aim>,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Aim {
    pub centre: f64,
    pub cap: f64,
    pub mark: bool,
}

impl Group {
    fn fixed(first: usize, last: usize) -> Self {
        Self { first, last, aim: None }
    }
}

struct Window {
    first: usize,
    low: f64,
    high: f64,
    cap: f64,
    mark: bool,
}

impl Window {
    fn start(first: usize, x: f64, run: &Run) -> Self {
        Self { first, low: x, high: x, cap: run.cap, mark: run.mark }
    }

    /// At a limit the first face and each explicit face start keep
    /// the last reached extreme, unless the window was still a point.
    fn full(&mut self, x: f64, span: f64, inside: bool) -> bool {
        let fix = inside || self.high == self.low;
        if x >= self.low + span {
            if fix {
                self.high = self.low + span;
            }
        } else if x <= self.high - span {
            if fix {
                self.low = self.high - span;
            }
        } else {
            self.high = self.high.max(x);
            self.low = self.low.min(x);
            return false;
        }
        true
    }

    fn group(&self, last: usize) -> Group {
        Group {
            first: self.first,
            last,
            aim: Some(Aim { centre: (self.low + self.high) * 0.5, cap: self.cap, mark: self.mark }),
        }
    }
}

/// A change in X direction can start a new run. To decide whether a
/// contact is distinct compare positions in space, then compare X to
/// the immediately preceding contact, including repeated face starts.
#[derive(Default)]
struct Travel {
    distinct: usize,
    previous: usize,
    direction: i8,
    step: i8,
}

impl Travel {
    fn reversed(&mut self, points: &[Contact<'_>], i: usize) -> bool {
        let p = points[i].point.p;
        if dist(p, points[self.distinct].point.p) > 0.01 {
            self.distinct = i;
            let dx = p[0] - points[self.previous].point.p[0];
            self.step = i8::from(dx > 0.) - i8::from(dx < 0.);
        }
        let change = self.step * self.direction < 0;
        if change || self.direction == 0 {
            self.direction = self.step;
        }
        change
    }
}

pub(super) fn collect(points: &[Contact<'_>], runs: &[Run]) -> Vec<Group> {
    if points.is_empty() {
        return Vec::new();
    }
    let last = points.len() - 1;
    let mut groups = vec![Group::fixed(0, 0)];
    let mut travel = Travel::default();
    let mut span = runs[0].span;
    let mut window = Window::start(0, points[0].point.p[0], &runs[0]);
    let mut end = 0;
    let mut pending = true;
    let mut previous_fixed = false;
    for run in runs {
        if previous_fixed && !run.fixed {
            window = Window::start(run.first, points[run.first].point.p[0], run);
        }
        previous_fixed = run.fixed;
        for i in run.first..=run.last {
            let p = &points[i];
            let x = p.point.p[0];
            let changed = span != run.span;
            if travel.reversed(points, i) {
                pending = true;
                end = travel.previous;
                if window.high < 0. {
                    window = Window::start(end, points[end].point.p[0], run);
                }
            }
            if window.high >= 0. {
                let finish = if changed || run.fixed {
                    if run.first > 0 {
                        end = run.first - 1;
                    }
                    true
                } else if window.full(x, run.span, p.inside) {
                    true
                } else if i == last {
                    end = i;
                    true
                } else {
                    false
                };
                if finish {
                    if pending {
                        groups.push(window.group(end));
                        pending = false;
                    }
                    if changed && run.first > 0 {
                        window = Window::start(i, x, run);
                    } else {
                        window.high = -1.;
                    }
                }
            }
            span = run.span;
            if run.fixed {
                if run.first > 0 {
                    groups.push(Group::fixed(run.first - 1, run.first - 1));
                }
                groups.push(Group::fixed(run.first, run.last));
                if run.last < last {
                    let next = run.last + 1;
                    groups.push(Group::fixed(next, next));
                    end = next;
                    travel.distinct = next;
                    travel.previous = next;
                    travel.direction = 0;
                    window.high = -1.;
                }
                break;
            }
            if changed {
                groups.push(Group::fixed(i, i));
                travel.direction = 0;
            }
            travel.previous = i;
        }
    }
    groups.push(Group::fixed(last, last));
    groups
}
