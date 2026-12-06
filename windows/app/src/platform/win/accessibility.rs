use super::{DefSubclassProc, Hwnd, RemoveWindowSubclass, SetWindowSubclass, window_named};
use accesskit_windows::{Adapter, HWND, LPARAM, WPARAM};
use eframe::egui::{
    Context, Event, RawInput, ViewportId, ViewportIdMap,
    accesskit::{ActionRequest, ActivationHandler, TreeUpdate},
};
use std::{cell::RefCell, sync::mpsc};

#[link(name = "user32")]
unsafe extern "system" {
    fn NotifyWinEvent(event: u32, hwnd: Hwnd, object: i32, child: i32);
}

#[link(name = "uiautomationcore")]
unsafe extern "system" {
    fn UiaClientsAreListening() -> i32;
}

#[derive(Default)]
struct InitialTree(Option<TreeUpdate>);

impl ActivationHandler for InitialTree {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.0.take()
    }
}

struct Window {
    hwnd: Hwnd,
    adapter: Adapter,
    initial: InitialTree,
    actions: mpsc::Receiver<ActionRequest>,
    published: bool,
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
                windows
                    .insert(id, Window { hwnd, adapter, initial: InitialTree::default(), actions, published: false });
            });
        }
    }

    fn publish(&mut self, id: ViewportId, tree: TreeUpdate) {
        let Some((baseline_events, events, first_show)) = WINDOWS.with_borrow_mut(|windows| {
            let window = windows.get_mut(&id)?;
            let first_show = (!window.published).then_some(window.hwnd);
            window.published = true;
            let mut baseline_events = None;
            if first_show.is_some()
                && unsafe { UiaClientsAreListening() } != 0
                && let Some(baseline) = crate::accessibility::before_first_announcement(&tree)
            {
                window.initial.0 = Some(baseline);
                baseline_events = window.adapter.update_if_active(|| window.initial.0.take().unwrap());
                if window.initial.0.is_some() {
                    // A nonactivating alert can precede Narrator's first query. Initialize its UIA
                    // root locally; only an actual WM_GETOBJECT caller needs a marshaled LRESULT.
                    const UIA_ROOT_OBJECT_ID: isize = -25;
                    drop(window.adapter.handle_wm_getobject(
                        WPARAM(0),
                        LPARAM(UIA_ROOT_OBJECT_ID),
                        &mut window.initial,
                    ));
                }
            }
            // egui sends a complete tree each pass. Keep the latest for the first WM_GETOBJECT.
            window.initial.0 = Some(tree);
            let events = window.adapter.update_if_active(|| window.initial.0.take().unwrap());
            Some((baseline_events, events, first_show))
        }) else {
            return;
        };
        // UI Automation can synchronously re-enter window_proc during either notification.
        if let Some(hwnd) = first_show {
            unsafe { NotifyWinEvent(0x8002, hwnd, -4, 0) }; // EVENT_OBJECT_SHOW, OBJID_CLIENT
        }
        for events in [baseline_events, events].into_iter().flatten() {
            events.raise();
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
