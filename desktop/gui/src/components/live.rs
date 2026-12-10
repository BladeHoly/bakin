//! A live region (`aria-live="polite"`): what a screen reader says by itself when its text changes,
//! without the focus moving there. gpui-pre's `div()` can't mark one (it has no `live`), so this
//! wraps any element in a node of its own with the role, the name and `Live::Polite` (B6, QA C597):
//! the toasts and the selection counter («3 seleccionadas»). AccessKit's Windows adapter raises
//! UIA's LiveRegionChanged for it.

use gpui::accesskit::{Live, Node, Role};
use gpui::{AnyElement, App, Bounds, ElementId, GlobalElementId, InspectorElementId, IntoElement, LayoutId, Pixels, SharedString, Window};

pub struct LiveRegion {
    id: ElementId,
    role: Role,
    text: SharedString,
    child: AnyElement,
}

/// `child` inside a polite live region named `text`, with `role` (Status for a toast).
pub fn live_region(id: impl Into<SharedString>, role: Role, text: impl Into<SharedString>, child: impl IntoElement) -> LiveRegion {
    LiveRegion { id: ElementId::Name(id.into()), role, text: text.into(), child: child.into_any_element() }
}

impl LiveRegion {
    /// What it writes into its accessibility node (also what the tests read).
    pub fn node(&self) -> Node {
        let mut n = Node::new(self.role);
        gpui::Element::write_a11y_info(self, &mut n);
        n
    }
}

impl IntoElement for LiveRegion {
    type Element = Self;
    fn into_element(self) -> Self {
        self
    }
}

impl gpui::Element for LiveRegion {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, window: &mut Window, cx: &mut App) -> (LayoutId, ()) {
        (self.child.request_layout(window, cx), ())
    }

    fn prepaint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.prepaint(window, cx);
    }

    fn paint(&mut self, _: Option<&GlobalElementId>, _: Option<&InspectorElementId>, _: Bounds<Pixels>, _: &mut (), _: &mut (), window: &mut Window, cx: &mut App) {
        self.child.paint(window, cx);
    }

    fn a11y_role(&self) -> Option<Role> {
        Some(self.role)
    }

    fn write_a11y_info(&self, node: &mut Node) {
        if let ElementId::Name(n) = &self.id {
            node.set_author_id(n.to_string());
        }
        node.set_label(self.text.to_string());
        node.set_live(Live::Polite);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_region_is_polite_and_named() {
        // QA C597: what Narrator reads by itself (UIA LiveRegionChanged needs live != Off)
        let n = live_region("selbar-count", Role::Status, "3 seleccionadas", gpui::div()).node();
        assert_eq!(n.live(), Some(Live::Polite));
        assert_eq!(n.label(), Some("3 seleccionadas"));
        assert_eq!(n.author_id(), Some("selbar-count"));
        assert_eq!(n.role(), Role::Status);
    }
}
