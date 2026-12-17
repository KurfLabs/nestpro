//! Test in points. Splitter edges follow a drag convention, links take
//! their text line, and compact desktop actions have an 18 point minimum.
use super::*;
use accesskit::Role;

fn validate(c: &Control) -> Check {
    if !c.enabled || c.role == Role::Splitter {
        return Ok(());
    }
    if !c.rect.is_finite() || !c.rect.is_positive() {
        return Err(format!("invalid bounds {:?} for {}", c.rect, c.name));
    }
    // Allow less than a point of physical-pixel rounding at 130%.
    let minimum = if c.role == Role::Link { 15.0 } else { 18.0 };
    if c.rect.width().min(c.rect.height()) < minimum - 0.8 {
        return Err(format!(
            "{} target {:?} is smaller than {minimum} points",
            c.name, c.rect
        ));
    }
    Ok(())
}

type Check = Result<(), String>;

fn collision(a: &Control, b: &Control) -> bool {
    if a.id == b.id
        || a.layer != b.layer
        || !a.visible()
        || !b.visible()
        || !a.enabled
        || !b.enabled
        || a.role == Role::Splitter
        || b.role == Role::Splitter
    {
        return false;
    }
    let overlap = a.hit.intersect(b.hit);
    if overlap.width() <= 1.0 || overlap.height() <= 1.0 {
        return false;
    }
    // Header tools, row actions and a search field's clear button live
    // *inside* a larger hit target. The surrounding control remains usable.
    let (parent, child) = if a.rect.area() > b.rect.area() {
        (a, b)
    } else {
        (b, a)
    };
    !(matches!(
        parent.role,
        Role::Button | Role::RadioButton | Role::TextInput
    ) && parent.rect.expand(1.0).contains_rect(child.rect)
        && child.rect.area() < 0.4 * parent.rect.area())
}

impl Frame {
    pub(super) fn layout(&mut self, ctx: &Context) {
        for (i, c) in self.controls.iter().enumerate() {
            if let Err(reason) = validate(c) {
                self.issues.push(reason);
            }
            for other in &self.controls[..i] {
                if collision(c, other) {
                    self.issues.push(format!(
                        "overlapping actions {} {:?} and {} {:?}",
                        c.name, c.rect, other.name, other.rect
                    ));
                }
            }
        }
        let screen = ctx.content_rect().expand(1.0);
        ctx.memory(|memory| {
            for layer in memory.areas().visible_layer_ids() {
                if !matches!(layer.order, Order::Middle | Order::Foreground) {
                    continue;
                }
                if let Some(bounds) = memory.area_rect(layer.id)
                    && bounds.is_positive()
                    && !screen.contains_rect(bounds)
                    && let Some(control) = self
                        .controls
                        .iter()
                        .find(|c| c.layer == layer && c.role != Role::Splitter)
                {
                    self.issues.push(format!(
                        "window containing {} extends off screen at {bounds:?}",
                        control.name
                    ));
                }
            }
        });
    }

    pub(super) fn clipped<'a>(&'a self, ctx: &Context) -> Vec<&'a Control> {
        // A modal blocks the desktop behind it. Only probe the front layer.
        let front = ctx.memory(|m| {
            let layers = m.layer_ids().filter(|id| {
                matches!(id.order, Order::Middle | Order::Foreground)
                    && self
                        .controls
                        .iter()
                        .any(|c| c.layer == *id && c.enabled && c.role != Role::Splitter)
            });
            layers.last()
        });
        self.controls
            .iter()
            .filter(|c| {
                c.enabled
                    && !c.visible()
                    && c.role != Role::Splitter
                    && front.is_none_or(|layer| layer == c.layer)
                    && ctx
                        .read_response(c.id)
                        .is_some_and(|r| r.sense.is_focusable())
            })
            .collect()
    }
}

impl Desktop {
    pub(super) fn reach(&mut self, frame: &Frame) -> Value {
        let mut issues = vec![];
        let mut reached = 0;
        self.release_fixture();
        // Each target starts from the recorded view. Scrolling a virtual
        // list can unload the next row and its accessibility node entirely.
        let initial = self.ctx.memory(Clone::clone);
        let mut targets = frame.clipped(&self.ctx);
        targets.sort_by_key(|c| (c.rect.top() as i32, c.rect.left() as i32, c.id.value()));
        for (index, c) in targets.into_iter().enumerate() {
            if index > 0 {
                self.ctx.memory_mut(|m| *m = initial.clone());
                self.frame(vec![]);
            }
            self.actions.push(format!("Focus {}", c.name));
            self.focus(c.id);
            match self.check_focus(&c.name) {
                Ok(r) if r.id == c.id => reached += 1,
                Ok(r) => issues.push(format!("{}: focus went to {:?}", c.name, r.id)),
                Err(reason) => issues.push(reason),
            }
            if !issues.is_empty() {
                // Each focus starts from the same state. Keep the shortest
                // reproducer and its actual failed frame for the reviewer.
                self.actions.drain(..self.actions.len() - 1);
                break;
            }
        }
        json!({"tested":"reach","reached":reached,"issues":issues})
    }
}
