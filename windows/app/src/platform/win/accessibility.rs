use super::{DefSubclassProc, GetForegroundWindow, Hwnd, RemoveWindowSubclass, SetWindowSubclass, window_named};
use accesskit_windows::{Adapter, HWND, LPARAM, WPARAM};
use eframe::egui::{
    Context, Event, RawInput, ViewportId, ViewportIdMap,
    accesskit::{ActionRequest, ActivationHandler, Live, TreeUpdate},
};
use std::{cell::RefCell, sync::mpsc};

mod notification;
pub(super) mod trace;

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
    trace: Option<AlertTrace>,
}

struct AlertTrace {
    hwnd: Hwnd,
    logged_update: bool,
    logged_assertive: bool,
    log_batch: bool,
}

impl InitialTree {
    fn take_tree(&mut self, activation: bool) -> Option<TreeUpdate> {
        let mut tree = self.latest.take();
        if tree.as_mut().is_some_and(|tree| self.first.prepare(tree, self.visible)) {
            self.ctx.request_repaint_of(self.id);
        }
        if let Some(trace) = &mut self.trace {
            let heading = tree.as_ref().and_then(trace::heading);
            let assertive = heading.is_some_and(|(_, live)| live == Live::Assertive);
            if activation || !trace.logged_update || (assertive && !trace.logged_assertive) {
                let kind = if activation { "alert_initial_tree" } else { "alert_active_update" };
                trace::record(|| {
                    format!(
                        "{kind} hwnd={:p} visible={} nodes={:?} heading={heading:?}",
                        trace.hwnd,
                        self.visible,
                        tree.as_ref().map(|tree| tree.nodes.len())
                    )
                });
            }
            if !activation {
                trace.log_batch = !trace.logged_update || (assertive && !trace.logged_assertive);
                trace.logged_update = true;
                trace.logged_assertive |= assertive;
            }
        }
        tree
    }
}

impl ActivationHandler for InitialTree {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        self.take_tree(true)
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
        let title = input.viewport().title.as_deref();
        let Some(hwnd) = title.and_then(window_named) else { return };
        let trace = (trace::enabled() && title == Some("Pulse limit alert")).then_some(AlertTrace {
            hwnd,
            logged_update: false,
            logged_assertive: false,
            log_batch: false,
        });
        let (handler, actions) = crate::accessibility::Actions::for_window(ctx, id);
        let adapter = Adapter::new(HWND(hwnd), input.viewport().focused.unwrap_or(input.focused), handler);
        let attached = unsafe { SetWindowSubclass(hwnd, window_proc, 1, 0) } != 0;
        if trace.is_some() {
            trace::record(|| {
                format!("alert_adapter_attach hwnd={hwnd:p} ok={attached} foreground={:p}", unsafe {
                    GetForegroundWindow()
                })
            });
        }
        if attached {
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
                            trace,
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
        let Some((events, hwnd, first_show, first_alert, trace_alert, log_batch)) =
            WINDOWS.with_borrow_mut(|windows| {
                let window = windows.get_mut(&id)?;
                window.initial.visible = unsafe { IsWindowVisible(window.hwnd) } != 0;
                let first_show = !window.announced_show && window.initial.visible;
                let first_alert = !window.announced_alert
                    && window.initial.visible
                    && crate::accessibility::first_announcement(&tree).is_some();
                window.announced_show |= first_show;
                window.announced_alert |= first_alert;
                let trace_alert = window.initial.trace.is_some();
                if trace_alert && first_show {
                    trace::record(|| {
                        format!(
                            "alert_first_visible_publish hwnd={:p} foreground={:p} heading={:?}",
                            window.hwnd,
                            unsafe { GetForegroundWindow() },
                            trace::heading(&tree)
                        )
                    });
                }
                // egui sends a complete tree each pass. Keep the latest for the first WM_GETOBJECT.
                window.initial.latest = Some(tree);
                let events = window.adapter.update_if_active(|| window.initial.take_tree(false).unwrap());
                let log_batch = window.initial.trace.as_mut().is_some_and(|trace| std::mem::take(&mut trace.log_batch));
                Some((events, window.hwnd, first_show, first_alert, trace_alert, log_batch))
            })
        else {
            return;
        };
        // UI Automation can synchronously re-enter window_proc during either notification.
        if log_batch {
            trace::record(|| format!("alert_event_batch hwnd={hwnd:p} available={}", events.is_some()));
        }
        if let Some(events) = events {
            events.raise();
            if log_batch {
                trace::record(|| {
                    format!("alert_event_batch_returned hwnd={hwnd:p} foreground={:p}", unsafe {
                        GetForegroundWindow()
                    })
                });
            }
        }
        if first_show {
            let show = || unsafe { NotifyWinEvent(0x8002, hwnd, -4, 0) }; // EVENT_OBJECT_SHOW, OBJID_CLIENT
            if trace_alert {
                trace::native_event(hwnd, "alert_event_object_show", show)
            } else {
                show()
            };
        }
        if first_alert {
            let alert = || unsafe { NotifyWinEvent(0x0002, hwnd, -4, 0) }; // EVENT_SYSTEM_ALERT, OBJID_CLIENT
            if trace_alert {
                trace::native_event(hwnd, "alert_event_system_alert", alert)
            } else {
                alert()
            };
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
                if window.initial.trace.is_some() {
                    trace::record(|| format!("alert_wm_getobject hwnd={hwnd:p} object_id={}", l as i32));
                }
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
