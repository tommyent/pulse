use super::{DefSubclassProc, Hwnd, RemoveWindowSubclass, SetWindowSubclass, window_named};
use accesskit_windows::{Adapter, HWND, LPARAM, WPARAM};
use eframe::egui::{
    Context, Event, RawInput, ViewportId, ViewportIdMap,
    accesskit::{ActionRequest, ActivationHandler, TreeUpdate},
};
use std::{cell::RefCell, sync::mpsc};

mod notification;

#[link(name = "user32")]
unsafe extern "system" {
    fn NotifyWinEvent(event: u32, hwnd: Hwnd, object: i32, child: i32);
    fn IsWindowVisible(hwnd: Hwnd) -> i32;
}

struct InitialTree {
    latest: Option<TreeUpdate>,
    first: crate::accessibility::FirstLiveRegion,
    ctx: Context,
    id: ViewportId,
    visible: bool,
}

impl ActivationHandler for InitialTree {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let mut tree = self.latest.take()?;
        if self.first.prepare(&mut tree, self.visible) {
            self.ctx.request_repaint_of(self.id);
        }
        Some(tree)
    }
}

struct Window {
    hwnd: Hwnd,
    adapter: Adapter,
    initial: InitialTree,
    actions: mpsc::Receiver<ActionRequest>,
    announced_show: bool,
    announced_alert: bool,
}

thread_local! {
    static WINDOWS: RefCell<ViewportIdMap<Window>> = RefCell::default();
}

pub struct WindowAccessibility;

impl crate::accessibility::Windows for WindowAccessibility {
    fn input(&mut self, ctx: &Context, input: &mut RawInput) {
        let id = input.viewport_id;
        if WINDOWS.with_borrow(|windows| {
            if let Some(window) = windows.get(&id) {
                input.events.extend(window.actions.try_iter().map(Event::AccessKitActionRequest));
                true
            } else {
                false
            }
        }) {
            return;
        }
        let Some(hwnd) = input.viewport().title.as_deref().and_then(window_named) else { return };
        let (handler, actions) = crate::accessibility::Actions::for_window(ctx, id);
        let adapter = Adapter::new(HWND(hwnd), input.viewport().focused.unwrap_or(input.focused), handler);
        if unsafe { SetWindowSubclass(hwnd, window_proc, 1, 0) } != 0 {
            WINDOWS.with_borrow_mut(|windows| {
                windows.insert(
                    id,
                    Window {
                        hwnd,
                        adapter,
                        initial: InitialTree {
                            latest: None,
                            first: Default::default(),
                            ctx: ctx.clone(),
                            id,
                            visible: false,
                        },
                        actions,
                        announced_show: false,
                        announced_alert: false,
                    },
                );
            });
        }
    }

    fn publish(&mut self, id: ViewportId, tree: TreeUpdate) {
        let Some((events, hwnd, first_show, first_alert)) = WINDOWS.with_borrow_mut(|windows| {
            let window = windows.get_mut(&id)?;
            window.initial.visible = unsafe { IsWindowVisible(window.hwnd) } != 0;
            let first_show = !window.announced_show && window.initial.visible;
            let first_alert = !window.announced_alert
                && window.initial.visible
                && crate::accessibility::first_announcement(&tree).is_some();
            window.announced_show |= first_show;
            window.announced_alert |= first_alert;
            // egui sends a complete tree each pass. Keep the latest for the first WM_GETOBJECT.
            window.initial.latest = Some(tree);
            let events = window.adapter.update_if_active(|| window.initial.request_initial_tree().unwrap());
            Some((events, window.hwnd, first_show, first_alert))
        }) else {
            return;
        };
        // UI Automation can synchronously re-enter window_proc during either notification.
        if let Some(events) = events {
            events.raise();
        }
        if first_show {
            unsafe { NotifyWinEvent(0x8002, hwnd, -4, 0) }; // EVENT_OBJECT_SHOW, OBJID_CLIENT
        }
        if first_alert {
            unsafe { NotifyWinEvent(0x0002, hwnd, -4, 0) }; // EVENT_SYSTEM_ALERT, OBJID_CLIENT
            notification::connect(hwnd);
        }
    }
}

unsafe extern "system" fn window_proc(hwnd: Hwnd, msg: u32, w: usize, l: isize, subclass: usize, _: usize) -> isize {
    match msg {
        0x003d => {
            // WM_GETOBJECT
            let result = WINDOWS.with_borrow_mut(|windows| {
                let window = windows.values_mut().find(|s| s.hwnd == hwnd)?;
                window.adapter.handle_wm_getobject(WPARAM(w), LPARAM(l), &mut window.initial)
            });
            if let Some(result) = result {
                return result.into().0;
            }
        }
        0x0007 | 0x0008 | 0x0211 | 0x0212 | 0x0231 | 0x0232 => {
            // Focus changes and the native menu and move/resize modal loops.
            let focused = matches!(msg, 0x0007 | 0x0212 | 0x0232);
            let events = WINDOWS.with_borrow_mut(|windows| {
                windows.values_mut().find(|s| s.hwnd == hwnd)?.adapter.update_window_focus_state(focused)
            });
            if let Some(events) = events {
                events.raise();
            }
        }
        0x0082 => {
            // WM_NCDESTROY
            unsafe { RemoveWindowSubclass(hwnd, window_proc, subclass) };
            // Release UIA's native objects after leaving the window map.
            let closed = WINDOWS.with_borrow_mut(|windows| {
                let id = windows.iter().find_map(|(id, s)| (s.hwnd == hwnd).then_some(*id))?;
                windows.remove(&id)
            });
            drop(closed);
        }
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, w, l) }
}
