use eframe::egui::{
    self, Context, FullOutput, RawInput, ViewportId,
    accesskit::{ActionHandler, ActionRequest, TreeUpdate},
};
use std::sync::mpsc;

pub fn first_announcement(tree: &TreeUpdate) -> Option<&str> {
    tree.nodes.iter().find_map(|(_, node)| {
        node.label().filter(|s| !s.is_empty() && node.live() == Some(egui::accesskit::Live::Assertive))
    })
}

/// AccessKit does not raise live-region events when it initializes a provider tree.
/// Publish the named heading first, then turn on its live setting in an active update.
#[derive(Default)]
pub struct FirstLiveRegion {
    primed: bool,
}

impl FirstLiveRegion {
    pub fn prepare(&mut self, tree: &mut TreeUpdate, visible: bool) -> bool {
        if self.primed {
            return false;
        }
        for (_, node) in &mut tree.nodes {
            if node.live() == Some(egui::accesskit::Live::Assertive) {
                node.clear_live();
                self.primed = visible;
                return visible;
            }
        }
        false
    }
}

pub struct Actions {
    ctx: Context,
    viewport: ViewportId,
    send: mpsc::Sender<ActionRequest>,
}

impl Actions {
    pub fn for_window(ctx: &Context, viewport: ViewportId) -> (Self, mpsc::Receiver<ActionRequest>) {
        let (send, recv) = mpsc::channel();
        (Self { ctx: ctx.clone(), viewport, send }, recv)
    }
}

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        if self.send.send(request).is_ok() {
            self.ctx.request_repaint_of(self.viewport);
        }
    }
}

// eframe 0.38 installs its native AccessKit adapter only on the root window.
pub trait Windows: Send + Sync + 'static {
    fn input(&mut self, ctx: &Context, input: &mut RawInput);
    fn publish(&mut self, id: ViewportId, tree: TreeUpdate);
}

pub struct SecondaryWindows<W> {
    windows: W,
    passes: Vec<ViewportId>,
}

impl<W> SecondaryWindows<W> {
    pub fn new(windows: W) -> Self {
        Self { windows, passes: Vec::new() }
    }
}

impl<W: Windows> egui::plugin::Plugin for SecondaryWindows<W> {
    fn debug_name(&self) -> &'static str {
        "Windows viewport accessibility"
    }

    fn input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        self.passes.push(input.viewport_id);
        if input.viewport_id != ViewportId::ROOT {
            ctx.enable_accesskit();
            self.windows.input(ctx, input);
        }
    }

    fn output_hook(&mut self, _: &Context, output: &mut FullOutput) {
        // An immediate card can finish a nested pass before the rail finishes its own.
        let Some(id) = self.passes.pop() else { return };
        if id == ViewportId::ROOT {
            #[cfg(windows)]
            if let Some(tree) = &output.platform_output.accesskit_update {
                crate::platform::trace_usage_tree(tree);
            }
        } else if let Some(tree) = output.platform_output.accesskit_update.take() {
            self.windows.publish(id, tree);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    struct Capture(Arc<Mutex<Vec<(ViewportId, String)>>>);

    impl Windows for Capture {
        fn input(&mut self, _: &Context, _: &mut RawInput) {}

        fn publish(&mut self, id: ViewportId, tree: TreeUpdate) {
            let (_, button) = tree.nodes.iter().find(|(_, n)| n.role() == egui::accesskit::Role::Button).unwrap();
            self.0.lock().unwrap().push((id, button.label().unwrap().into()));
        }
    }

    #[test]
    fn a_delayed_action_from_a_closed_card_cannot_activate_its_replacement() {
        let ctx = Context::default();
        let id = ViewportId::from_hash_of("usage card");
        let (mut old, closed) = Actions::for_window(&ctx, id);
        drop(closed);
        let (mut current, events) = Actions::for_window(&ctx, id);
        let egui::Event::AccessKitActionRequest(click) = crate::tests::click(egui::accesskit::NodeId(17)) else {
            unreachable!()
        };
        old.do_action(click.clone());
        assert!(events.try_recv().is_err());
        current.do_action(click.clone());
        assert_eq!(events.try_recv().unwrap().target_node, click.target_node);
        assert!(ctx.has_requested_repaint_for(&id));
    }

    #[test]
    fn secondary_trees_reach_their_own_windows_even_during_a_nested_card_pass() {
        let ctx = Context::default();
        let captures = Arc::new(Mutex::new(Vec::new()));
        ctx.add_plugin(SecondaryWindows::new(Capture(captures.clone())));
        let rail = crate::rail::id();
        let card = ViewportId::from_hash_of("usage card");
        let alert = ViewportId::from_hash_of("limit alert");
        let settings = ViewportId::from_hash_of("settings");
        let input = |id| RawInput {
            viewport_id: id,
            viewports: [ViewportId::ROOT, rail, card, alert, settings]
                .into_iter()
                .map(|id| (id, Default::default()))
                .collect(),
            ..Default::default()
        };
        let draw = |id, name: &str| {
            let mut out = ctx.run_ui(input(id), |ui| {
                let _ = ui.button(name);
            });
            assert!(out.platform_output.accesskit_update.is_none());
            out.textures_delta.clear();
        };
        let mut out = ctx.run_ui(input(rail), |ui| {
            let _ = ui.button("Claude");
            draw(card, "Refresh");
        });
        out.textures_delta.clear();
        draw(alert, "Dismiss");
        draw(settings, "Move up");
        let mut root = ctx.run_ui(input(ViewportId::ROOT), |ui| {
            let _ = ui.button("Show usage");
        });
        root.textures_delta.clear();
        assert!(root.platform_output.accesskit_update.is_some());
        assert_eq!(
            *captures.lock().unwrap(),
            [
                (card, "Refresh".into()),
                (rail, "Claude".into()),
                (alert, "Dismiss".into()),
                (settings, "Move up".into())
            ]
        );
    }
}
