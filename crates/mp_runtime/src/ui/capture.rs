//! Pointer ownership and child-to-scroll drag handoff. Fixed capacity, no allocation.
use super::*;
use crate::TouchPhase;

#[derive(Clone, Copy)]
pub(super) struct Capture {
    pointer: u32,
    target: HitTarget,
    scroll: Option<HitTarget>,
    origin: [f32; 2],
    origin_us: u64,
}

impl UiTree {
    pub(super) fn route_touch(&mut self, event: TouchEvent, sink: &mut WidgetEventSink) -> bool {
        let point = [event.x, event.y];
        if let Some(index) = self
            .captures
            .iter()
            .position(|c| c.is_some_and(|c| c.pointer == event.pointer_id))
        {
            let mut capture = self.captures[index].unwrap();
            if event.phase == TouchPhase::Down {
                self.widgets.touch(
                    capture.target.widget,
                    point,
                    capture.target.rect,
                    TouchPhase::Cancel,
                    event.timestamp_us,
                    sink,
                );
                self.captures[index] = None;
            } else {
                if let Some(entry) = self.active_modal_entry()
                    && !(entry.node_start..entry.node_end).contains(&capture.target.node)
                {
                    self.widgets.touch(
                        capture.target.widget,
                        point,
                        capture.target.rect,
                        TouchPhase::Cancel,
                        event.timestamp_us,
                        sink,
                    );
                    self.captures[index] = None;
                    return true;
                }
                if event.phase == TouchPhase::Move
                    && (point[1] - capture.origin[1]).abs() > 6.0
                    && let Some(scroll) = capture.scroll.take()
                {
                    self.widgets.touch(
                        capture.target.widget,
                        point,
                        capture.target.rect,
                        TouchPhase::Cancel,
                        event.timestamp_us,
                        sink,
                    );
                    self.widgets.touch(
                        scroll.widget,
                        capture.origin,
                        scroll.rect,
                        TouchPhase::Down,
                        capture.origin_us,
                        sink,
                    );
                    capture.target = scroll;
                }
                let Some(target) = self.hit.target_for(capture.target.widget) else {
                    self.widgets.touch(
                        capture.target.widget,
                        point,
                        capture.target.rect,
                        TouchPhase::Cancel,
                        event.timestamp_us,
                        sink,
                    );
                    self.captures[index] = None;
                    return true;
                };
                self.widgets.touch(
                    target.widget,
                    point,
                    target.rect,
                    event.phase,
                    event.timestamp_us,
                    sink,
                );
                self.captures[index] = match event.phase {
                    TouchPhase::Up | TouchPhase::Cancel => None,
                    _ => Some(capture),
                };
                return true;
            }
        }
        if self
            .spotlight
            .target()
            .is_some_and(|target| !target.contains(point))
        {
            return true;
        }
        let Some(target) = self.hit.hit_target(point) else {
            return self.active_modal_entry().is_some();
        };
        if event.phase != TouchPhase::Down {
            return self.active_modal_entry().is_some();
        }
        if let Some(entry) = self.active_modal_entry()
            && !(entry.node_start..entry.node_end).contains(&target.node)
        {
            return true;
        }
        let mut cursor = 0;
        let scroll = scroll_ancestor(&self.root, &self.widgets, target.node, &mut cursor, None)
            .flatten()
            .and_then(|widget| self.hit.target_for(widget));
        let Some(index) = self.captures.iter().position(Option::is_none) else {
            return true;
        };
        self.captures[index] = Some(Capture {
            pointer: event.pointer_id,
            target,
            scroll,
            origin: point,
            origin_us: event.timestamp_us,
        });
        self.widgets.touch(
            target.widget,
            point,
            target.rect,
            event.phase,
            event.timestamp_us,
            sink,
        );
        true
    }
}

fn scroll_ancestor(
    node: &UINode,
    widgets: &WidgetSet,
    target: u16,
    cursor: &mut usize,
    parent: Option<u16>,
) -> Option<Option<u16>> {
    let index = *cursor;
    *cursor += 1;
    let parent = if u16::try_from(index)
        .ok()
        .and_then(|i| widgets.widget_for_node(i))
        .and_then(|w| widgets.slot(w))
        .is_some_and(|s| s.kind == WidgetKind::Modal)
    {
        None
    } else {
        parent
    };
    if index == usize::from(target) {
        return Some(parent);
    }
    let parent = u16::try_from(index)
        .ok()
        .and_then(|n| widgets.widget_for_node(n))
        .filter(|w| {
            widgets
                .slot(*w)
                .is_some_and(|s| s.kind == WidgetKind::ScrollContainer)
        })
        .or(parent);
    for child in &node.children {
        if let Some(found) = scroll_ancestor(child, widgets, target, cursor, parent) {
            return Some(found);
        }
    }
    None
}
