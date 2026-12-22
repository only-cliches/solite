//! Pure focus navigation helpers over Blitz's resolved document tree.
//!
//! The caller supplies the eligible document order (normally the sequential
//! focus order from `focus::collect_tab_order`). These helpers add spatial
//! selection, per-element overrides, navigation groups and scroll reveal.

use blitz_dom::BaseDocument;
use blitz_dom::CopyStyleGetters;
use blitz_dom::NodeId;
use style::values::specified::box_::Overflow;

use crate::NavigationAction;

/// Choose the next focus target for a navigation action.
///
/// `order` is also used to break equal spatial scores and to filter targets
/// that cannot receive focus. A visible modal restricts all actions to its
/// descendants. Explicit `navUp`/`navDown`/`navLeft`/`navRight` attributes
/// take precedence over geometric selection.
pub(crate) fn choose(
    doc: &BaseDocument,
    order: &[NodeId],
    focused: Option<NodeId>,
    action: NavigationAction,
) -> Option<NodeId> {
    let eligible = eligible_order(doc, order);
    let focused = focused.filter(|id| eligible.contains(id))?;

    match action {
        NavigationAction::Next | NavigationAction::Previous => {
            return sequential_target(doc, &eligible, focused, action);
        }
        NavigationAction::Submit | NavigationAction::Cancel => return None,
        _ => {}
    }

    if let Some(target) = explicit_target(doc, focused, action, &eligible) {
        return Some(target);
    }

    let current_rect = rect(doc, focused)?;
    let current_group = navigation_group(doc, focused);
    let mut candidates: Vec<(NodeId, f32, f32, usize)> = Vec::new();
    for (order_index, &candidate) in eligible.iter().enumerate() {
        if candidate == focused || !same_group(doc, current_group, candidate) {
            continue;
        }
        let Some(candidate_rect) = rect(doc, candidate) else {
            continue;
        };
        if let Some((cross_axis_gap, primary_gap)) =
            directional_gaps(current_rect, candidate_rect, action)
        {
            candidates.push((candidate, cross_axis_gap, primary_gap, order_index));
        }
    }
    candidates.sort_by(|a, b| {
        a.1.total_cmp(&b.1)
            .then(a.2.total_cmp(&b.2))
            .then(a.3.cmp(&b.3))
    });
    if let Some((candidate, ..)) = candidates.first() {
        return Some(*candidate);
    }

    // Wrapping is opt-in. It is bounded to the current navigation group, so
    // a controller cannot unexpectedly jump into another menu or panel.
    if !group_wraps(doc, focused) {
        return None;
    }
    wrapped_target(doc, &eligible, focused, current_rect, action, current_group)
}

/// Pick the initial focus target, honoring the first visible `autofocus`.
/// A non-boolean value on `autofocus` is treated as an explicit element ID;
/// otherwise the element carrying the attribute receives focus.
pub(crate) fn initial(doc: &BaseDocument, order: &[NodeId]) -> Option<NodeId> {
    let eligible = eligible_order(doc, order);
    let modal = crate::focus::active_modal(doc);
    let available = |id: NodeId| {
        doc.get_node(id).is_some_and(|node| {
            !crate::focus::is_disabled_control(node)
                && !crate::focus::is_hidden_in_document(doc, id)
                && modal.is_none_or(|modal| crate::focus::is_within(doc, id, modal))
        })
    };
    let mut explicit_id = None;
    let mut autofocused = None;
    doc.visit(|id, _| {
        if autofocused.is_some() || explicit_id.is_some() || !available(id) {
            return;
        }
        let Some(value) = attr(doc, id, &["autofocus", "auto-focus"]) else {
            return;
        };
        let value = value.trim();
        if value.eq_ignore_ascii_case("false") {
            return;
        }
        if !value.is_empty() && !is_true(value) {
            explicit_id = Some(value.to_owned());
            return;
        }
        let focusable = doc.get_node(id).is_some_and(|node| node.is_focussable());
        autofocused = if focusable {
            Some(id)
        } else {
            eligible
                .iter()
                .copied()
                .find(|&candidate| candidate != id && crate::focus::is_within(doc, candidate, id))
        };
    });
    if let Some(id) = autofocused {
        return Some(id);
    }
    let id = explicit_id?;
    let target = eligible
        .iter()
        .copied()
        .find(|&node_id| attr(doc, node_id, &["id"]).is_some_and(|candidate| candidate == id));
    target.or_else(|| {
        let mut found = None;
        doc.visit(|node_id, _| {
            if found.is_none()
                && available(node_id)
                && attr(doc, node_id, &["id"]).is_some_and(|candidate| candidate == id)
            {
                found = if doc
                    .get_node(node_id)
                    .is_some_and(|node| node.is_focussable())
                {
                    Some(node_id)
                } else {
                    eligible.iter().copied().find(|&candidate| {
                        candidate != node_id && crate::focus::is_within(doc, candidate, node_id)
                    })
                };
            }
        });
        found
    })
}

/// Reveal the focused border box in each scrolling ancestor, from the
/// innermost out. The position changes each time an inner region scrolls.
pub(crate) fn reveal(doc: &mut BaseDocument, node_id: NodeId) {
    reveal_above_keyboard(doc, node_id, 0.);
}

pub(crate) fn reveal_above_keyboard(doc: &mut BaseDocument, node_id: NodeId, inset: f32) {
    fn delta(start: f32, size: f32, viewport_start: f32, extent: f32) -> f64 {
        let offset = start - viewport_start;
        if offset < 0. || size >= extent {
            -offset as f64
        } else {
            -(offset + size - extent).max(0.) as f64
        }
    }
    let mut parent_id = doc.get_node(node_id).and_then(|node| node.parent);
    while let Some(id) = parent_id {
        let Some(parent) = doc.get_node(id) else {
            return;
        };
        parent_id = parent.parent;
        let Some(styles) = parent.primary_styles() else {
            continue;
        };
        let scrollable = |overflow| matches!(overflow, Overflow::Auto | Overflow::Scroll);
        let (x, y) = (
            scrollable(styles.clone_overflow_x()),
            scrollable(styles.clone_overflow_y()),
        );
        drop(styles);
        if !x && !y {
            continue;
        }
        let (Some(target), Some(viewport)) = (rect(doc, node_id), rect(doc, id)) else {
            return;
        };
        let dx = if x {
            delta(target.x, target.w, viewport.x, viewport.w)
        } else {
            0.
        };
        let dy = if y {
            delta(target.y, target.h, viewport.y, viewport.h)
        } else {
            0.
        };
        if dx != 0. || dy != 0. {
            doc.scroll_node_by(id, dx, dy);
        }
    }
    let Some(target) = rect(doc, node_id) else {
        return;
    };
    let scroll = doc.viewport_scroll();
    let viewport = doc.viewport();
    let scale = viewport.scale() as f32;
    let dx = delta(
        target.x,
        target.w,
        scroll.x as f32,
        viewport.window_size.0 as f32 / scale,
    );
    let dy = delta(
        target.y,
        target.h,
        scroll.y as f32,
        (viewport.window_size.1 as f32 / scale - inset).max(1.),
    );
    if dx != 0. || dy != 0. {
        doc.scroll_viewport_by(dx, dy);
        if inset > 0. && dy < 0. {
            // Keyboards can cover even a fixed-size, non-scrolling root.
            let mut adjusted = doc.viewport_scroll();
            adjusted.y = (scroll.y - dy).min(adjusted.y + inset as f64);
            doc.set_viewport_scroll(adjusted);
        }
    }
}

fn eligible_order(doc: &BaseDocument, order: &[NodeId]) -> Vec<NodeId> {
    let modal = crate::focus::active_modal(doc);
    order
        .iter()
        .copied()
        .filter(|&id| {
            doc.get_node(id).is_some_and(|node| {
                !crate::focus::is_disabled_control(node)
                    && !crate::focus::is_hidden_in_document(doc, id)
                    && modal.is_none_or(|modal| crate::focus::is_within(doc, id, modal))
            })
        })
        .collect()
}

fn sequential_target(
    doc: &BaseDocument,
    order: &[NodeId],
    focused: NodeId,
    action: NavigationAction,
) -> Option<NodeId> {
    if order.is_empty() {
        return None;
    }
    let index = order.iter().position(|&id| id == focused)?;
    let step: isize = if action == NavigationAction::Next {
        1
    } else {
        -1
    };
    let group = navigation_group(doc, focused);
    let wraps = group_wraps(doc, focused);
    let mut next = index as isize + step;
    while next >= 0 && (next as usize) < order.len() {
        let candidate = order[next as usize];
        if !wraps || same_group(doc, group, candidate) {
            return Some(candidate);
        }
        next += step;
    }
    if wraps {
        if step > 0 {
            order
                .iter()
                .copied()
                .find(|&candidate| candidate != focused && same_group(doc, group, candidate))
        } else {
            order
                .iter()
                .rev()
                .copied()
                .find(|&candidate| candidate != focused && same_group(doc, group, candidate))
        }
    } else {
        if step > 0 {
            order
                .iter()
                .copied()
                .find(|&candidate| candidate != focused)
        } else {
            order
                .iter()
                .rev()
                .copied()
                .find(|&candidate| candidate != focused)
        }
    }
}

fn explicit_target(
    doc: &BaseDocument,
    focused: NodeId,
    action: NavigationAction,
    eligible: &[NodeId],
) -> Option<NodeId> {
    let names: &[&str] = match action {
        NavigationAction::Up => &["navup", "nav-up"],
        NavigationAction::Down => &["navdown", "nav-down"],
        NavigationAction::Left => &["navleft", "nav-left"],
        NavigationAction::Right => &["navright", "nav-right"],
        _ => return None,
    };
    let id = attr(doc, focused, names)?;
    eligible.iter().copied().find(|&candidate| {
        attr(doc, candidate, &["id"]).is_some_and(|candidate_id| candidate_id == id)
    })
}

fn directional_gaps(from: Rect, to: Rect, action: NavigationAction) -> Option<(f32, f32)> {
    let (from_center_x, from_center_y) = from.center();
    let (to_center_x, to_center_y) = to.center();
    let (cross_gap, primary_gap, in_direction) = match action {
        NavigationAction::Right => (
            interval_gap(from.y, from.y + from.h, to.y, to.y + to.h),
            to_center_x - from_center_x,
            to_center_x > from_center_x,
        ),
        NavigationAction::Left => (
            interval_gap(from.y, from.y + from.h, to.y, to.y + to.h),
            from_center_x - to_center_x,
            to_center_x < from_center_x,
        ),
        NavigationAction::Down => (
            interval_gap(from.x, from.x + from.w, to.x, to.x + to.w),
            to_center_y - from_center_y,
            to_center_y > from_center_y,
        ),
        NavigationAction::Up => (
            interval_gap(from.x, from.x + from.w, to.x, to.x + to.w),
            from_center_y - to_center_y,
            to_center_y < from_center_y,
        ),
        _ => return None,
    };
    in_direction.then_some((cross_gap, primary_gap))
}

fn wrapped_target(
    doc: &BaseDocument,
    order: &[NodeId],
    focused: NodeId,
    from: Rect,
    action: NavigationAction,
    group: Option<NodeId>,
) -> Option<NodeId> {
    let mut candidates: Vec<(NodeId, f32, usize)> = order
        .iter()
        .enumerate()
        .filter_map(|(i, &id)| {
            if id == focused || !same_group(doc, group, id) {
                return None;
            }
            let rect = rect(doc, id)?;
            let (primary, cross) = match action {
                NavigationAction::Right => (rect.x, (rect.center().1 - from.center().1).abs()),
                NavigationAction::Left => (-rect.x, (rect.center().1 - from.center().1).abs()),
                NavigationAction::Down => (rect.y, (rect.center().0 - from.center().0).abs()),
                NavigationAction::Up => (-rect.y, (rect.center().0 - from.center().0).abs()),
                _ => return None,
            };
            Some((id, primary + cross * 0.001, i))
        })
        .collect();
    candidates.sort_by(|a, b| a.1.total_cmp(&b.1).then(a.2.cmp(&b.2)));
    candidates.first().map(|candidate| candidate.0)
}

fn navigation_group(doc: &BaseDocument, node_id: NodeId) -> Option<NodeId> {
    let mut current = Some(node_id);
    while let Some(id) = current {
        if attr(doc, id, &["navgroup", "nav-group"]).is_some() {
            return Some(id);
        }
        current = doc.get_node(id).and_then(|node| node.parent);
    }
    None
}

fn same_group(doc: &BaseDocument, group: Option<NodeId>, candidate: NodeId) -> bool {
    group.is_none() || navigation_group(doc, candidate) == group
}

fn group_wraps(doc: &BaseDocument, node_id: NodeId) -> bool {
    navigation_group(doc, node_id).is_some_and(|group| {
        attr(doc, group, &["navwrap", "nav-wrap"]).is_some_and(|value| is_true(value.trim()))
    })
}

fn attr<'a>(doc: &'a BaseDocument, id: NodeId, names: &[&str]) -> Option<&'a str> {
    let element = doc.get_node(id)?.element_data()?;
    element
        .attrs
        .iter()
        .find(|attribute| {
            names
                .iter()
                .any(|name| (&*attribute.name.local).eq_ignore_ascii_case(name))
        })
        .map(|attribute| attribute.value.as_ref())
}

fn is_true(value: &str) -> bool {
    value.is_empty() || value.eq_ignore_ascii_case("true") || value == "1"
}

#[derive(Clone, Copy)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn center(self) -> (f32, f32) {
        (self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
}

fn rect(doc: &BaseDocument, id: NodeId) -> Option<Rect> {
    let node = doc.get_node(id)?;
    let abs = node.absolute_position(node.scroll_offset().x as f32, node.scroll_offset().y as f32);
    Some(Rect {
        x: abs.x,
        y: abs.y,
        w: node.final_layout().size.width,
        h: node.final_layout().size.height,
    })
}

fn interval_gap(a0: f32, a1: f32, b0: f32, b1: f32) -> f32 {
    if a1 < b0 {
        b0 - a1
    } else if b1 < a0 {
        a0 - b1
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use blitz_dom::{Attribute, DocumentConfig, LocalName, QualName, ns};

    fn element(doc: &mut BaseDocument, tag: &str, attrs: &[(&str, &str)]) -> NodeId {
        let attrs = attrs
            .iter()
            .map(|(name, value)| Attribute {
                name: QualName::new(None, ns!(), LocalName::from(*name)),
                value: (*value).into(),
            })
            .collect();
        doc.mutate()
            .create_element(QualName::new(None, ns!(html), LocalName::from(tag)), attrs)
    }

    #[test]
    fn interval_gap_prefers_perpendicular_overlap() {
        assert_eq!(interval_gap(0.0, 10.0, 10.0, 20.0), 0.0);
        assert_eq!(interval_gap(0.0, 10.0, 14.0, 20.0), 4.0);
    }

    #[test]
    fn autofocus_container_uses_first_focusable_descendant_and_skips_false() {
        let mut doc = BaseDocument::new(DocumentConfig::default());
        let root = doc.root_node().id;
        let panel = element(&mut doc, "div", &[("autofocus", ""), ("id", "panel")]);
        let first = element(&mut doc, "button", &[("id", "first")]);
        let disabled_auto = element(&mut doc, "button", &[("autofocus", "false")]);
        let later_auto = element(&mut doc, "button", &[("autofocus", "true")]);
        doc.mutate()
            .append_children(root, &[panel, disabled_auto, later_auto]);
        doc.mutate().append_children(panel, &[first]);

        assert_eq!(
            initial(&doc, &[first, disabled_auto, later_auto]),
            Some(first)
        );
    }

    #[test]
    fn explicit_autofocus_id_resolves_a_focusable_descendant() {
        let mut doc = BaseDocument::new(DocumentConfig::default());
        let root = doc.root_node().id;
        let dialog = element(&mut doc, "div", &[("autofocus", "settings")]);
        let settings = element(&mut doc, "button", &[("id", "settings")]);
        doc.mutate().append_children(root, &[dialog]);
        doc.mutate().append_children(dialog, &[settings]);

        assert_eq!(initial(&doc, &[settings]), Some(settings));
    }
}

/// Reveal the caret using the current clipped scrollports and keyboard sample.
pub(crate) fn reveal_keyboard_caret(
    doc: &mut BaseDocument,
    id: NodeId,
    mut caret: crate::SurfaceRect,
    keyboard: crate::KeyboardFrame,
    safe_area: crate::Insets,
    gap: f32,
) {
    let Some(occlusion) = keyboard.occlusion else {
        return;
    };
    let viewport = doc.viewport();
    let height = viewport.window_size.1 as f32 / viewport.scale();
    let mut top = safe_area.top;
    let mut bottom = height - safe_area.bottom;
    if keyboard.docked {
        bottom = bottom.min(occlusion.y - gap);
    } else if caret.x < occlusion.x + occlusion.width
        && caret.x + caret.width > occlusion.x
        && caret.y < occlusion.y + occlusion.height
        && caret.y + caret.height > occlusion.y - gap
    {
        let lower = occlusion.y + occlusion.height + gap;
        if bottom - lower >= caret.height && lower - caret.y < caret.y + caret.height - occlusion.y
        {
            top = top.max(lower);
        } else {
            bottom = bottom.min(occlusion.y - gap);
        }
    }
    let delta = |caret: crate::SurfaceRect, top: f32, bottom: f32| {
        if bottom <= top {
            return 0.;
        }
        if caret.height >= bottom - top || caret.y < top {
            caret.y - top
        } else {
            (caret.y + caret.height - bottom).max(0.)
        }
    };

    let mut parent = doc.get_node(id).and_then(|node| node.parent);
    while let Some(parent_id) = parent {
        let Some(node) = doc.get_node(parent_id) else {
            break;
        };
        parent = node.parent;
        if !node.primary_styles().is_some_and(|style| {
            matches!(style.clone_overflow_y(), Overflow::Auto | Overflow::Scroll)
        }) {
            continue;
        }
        let Some(bounds) = doc.get_client_bounding_rect(parent_id) else {
            continue;
        };
        let offset = node.scroll_offset().y;
        let scroll_top = bounds.y as f32 + offset as f32 + node.final_layout().border.top;
        let scroll_bottom = scroll_top + node.client_height();
        let dy = delta(caret, top.max(scroll_top), bottom.min(scroll_bottom));
        if dy != 0. {
            doc.scroll_by(parent_id, 0., dy as f64, blitz_dom::ScrollBehavior::Instant);
            let after = doc.get_node(parent_id).unwrap().scroll_offset().y;
            caret.y -= (after - offset) as f32;
        }
    }

    let dy = delta(caret, top, bottom);
    if dy != 0. {
        let previous = doc.viewport_scroll().y;
        doc.scroll_viewport_by(0., -(dy as f64));
        if dy > 0. {
            let mut offset = doc.viewport_scroll();
            // Fixed-height surfaces need temporary viewport travel while the IME covers them.
            offset.y = (previous + dy as f64).min(offset.y + occlusion.height as f64);
            doc.set_viewport_scroll(offset);
        }
    }
}
