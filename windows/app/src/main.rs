#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

mod dock;
mod rail;
mod ring;

use eframe::egui;
use pulse_core::{Scenario, StubService, UsageService, WindowKind};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

const ICON: &[u8] = include_bytes!("../../../docs/brand/pulse-icon.png");

fn main() -> eframe::Result {
    let icon = eframe::icon_data::from_png_bytes(ICON).expect("bundled Pulse icon");
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([400.0, 540.0])
            .with_min_inner_size([280.0, 220.0])
            .with_icon(icon.clone()),
        ..Default::default()
    };
    eframe::run_native(
        "Pulse",
        options,
        Box::new(move |cc| {
            let tray = TrayIconBuilder::new()
                .with_icon(tray_icon::Icon::from_rgba(icon.rgba, icon.width, icon.height)?)
                .with_tooltip("Pulse usage")
                .build()?;
            let ctx = cc.egui_ctx.clone();
            TrayIconEvent::set_event_handler(Some(move |event| {
                if matches!(
                    event,
                    TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. }
                ) {
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Minimized(false));
                    ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
                }
            }));
            let scenario = std::env::var("PULSE_STUB")
                .ok()
                .and_then(|name| Scenario::from_name(&name))
                .unwrap_or(Scenario::Typical);
            let service: Arc<dyn UsageService> = Arc::new(StubService::new(scenario, Duration::from_secs(1)));
            let ctx = cc.egui_ctx.clone();
            service.set_listener(Box::new(move |_| {
                ctx.request_repaint_of(egui::ViewportId::ROOT);
                ctx.request_repaint_of(rail::id());
            }));
            service.start();
            let monitor = cc.winit_window().and_then(|w| w.current_monitor()).map(|m| {
                egui::pos2(
                    m.position().x as f32 + m.size().width as f32 / 2.0,
                    m.position().y as f32 + m.size().height as f32 / 2.0,
                )
            });
            Ok(Box::new(Pulse {
                service,
                rail: Arc::new(Mutex::new(rail::Rail::new(&cc.egui_ctx, monitor, dock::Dock::load()))),
                _tray: tray,
            }))
        }),
    )
}

struct Pulse {
    service: Arc<dyn UsageService>,
    rail: Arc<Mutex<rail::Rail>>,
    _tray: TrayIcon,
}

impl eframe::App for Pulse {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let mut rail = self.rail.lock().unwrap();
        let before = rail.dock.remaining;
        let save_error = rail.save_error.clone();
        usage_window(ui, self.service.as_ref(), &mut rail.dock.remaining, save_error.as_deref());
        if before != rail.dock.remaining {
            rail.save();
            ui.ctx().request_repaint_of(rail::id());
        }
        drop(rail);
        let Some(window) = frame.winit_window().cloned() else { return };
        let rail = self.rail.clone();
        let service = self.service.clone();
        let visible = !service.prefs().enabled.is_empty();
        ui.ctx().show_viewport_deferred(rail::id(), rail::builder().with_visible(visible), move |ui, _| {
            let screens: Vec<_> = window
                .available_monitors()
                .map(|m| {
                    let origin = egui::pos2(m.position().x as f32, m.position().y as f32);
                    let size = egui::vec2(m.size().width as f32, m.size().height as f32);
                    let rect = egui::Rect::from_min_size(origin, size);
                    #[cfg(windows)]
                    let rect = dock::work_area(rect);
                    rect
                })
                .collect();
            let mut rail = rail.lock().unwrap();
            let before = rail.dock;
            rail.show(ui, &service.report(SystemTime::now()), &screens);
            if rail.dock != before {
                rail.save();
                ui.ctx().request_repaint_of(egui::ViewportId::ROOT);
            }
        });
    }
}

fn usage_window(ui: &mut egui::Ui, service: &dyn UsageService, remaining: &mut bool, save_error: Option<&str>) {
    let report = service.report(SystemTime::now());
    ui.ctx().request_repaint_after(Duration::from_secs(60));
    egui::CentralPanel::default().frame(egui::Frame::central_panel(ui.style()).inner_margin(16)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.heading("Usage");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if report.refreshing {
                    ui.spinner();
                    ui.label("Refreshing");
                } else if ui.button("Refresh").clicked() {
                    service.refresh();
                }
            });
        });
        ui.checkbox(remaining, "Show what’s left");
        if let Some(error) = save_error {
            ui.label(error);
        }
        if let Some(notice) = &report.notice {
            ui.label(notice);
        }
        if report.providers.is_empty() {
            ui.label("All accounts disabled");
        }
        egui::ScrollArea::vertical().show(ui, |ui| {
            for provider in &report.providers {
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    ui.strong(&provider.name);
                    if let Some(plan) = &provider.plan {
                        ui.weak(plan);
                    }
                    if let Some(age) = &provider.age_label {
                        ui.weak(age);
                    }
                });
                if let Some(message) = &provider.health_message {
                    ui.label(message);
                }
                for window in &provider.windows {
                    ui.add_space(4.0);
                    ui.label(&window.label);
                    if window.kind == WindowKind::Share {
                        ui.small(window.share_label.as_deref().unwrap_or("Unavailable"));
                    } else if let Some(shown) = window.percent_shown(*remaining) {
                        let pool = provider.rings.iter().find(|r| r.pool == window.pool).map_or(0, |r| r.color_index);
                        let fill = if window.near_limit {
                            ui.visuals().error_fg_color
                        } else {
                            ring::accent(provider.id, pool)
                        };
                        ui.add(egui::ProgressBar::new((shown / 100.0) as f32).desired_height(6.0).fill(fill));
                        ui.small(if *remaining {
                            format!("{}% left", shown.ceil())
                        } else {
                            format!("{}% used", shown.floor())
                        });
                    } else {
                        ui.small("—");
                    }
                    if let Some(reset) = &window.reset_label {
                        ui.small(reset);
                    }
                    if let Some(forecast) = &window.forecast_label {
                        ui.small(forecast);
                    }
                }
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_each_stub_scenario() {
        for (scenario, expected) in [
            (Scenario::Typical, "77% of this week’s usage"),
            (Scenario::Trouble, "Sign in to Claude Code, then click Refresh"),
            (Scenario::NearLimit, "Reset since the last update"),
            (Scenario::FirstLaunch, "Pulse hasn't saved a usage reading yet. Try again in a moment."),
        ] {
            let service = StubService::new(scenario, Duration::ZERO);
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut output = ctx.run_ui(Default::default(), |ui| usage_window(ui, &service, &mut false, None));
            output.textures_delta.clear(); // The headless renderer only inspects the accessibility tree.
            let tree = output.platform_output.accesskit_update.unwrap();
            let labels: Vec<_> =
                tree.nodes.iter().flat_map(|(_, node)| [node.label(), node.value()]).flatten().collect();
            assert!(labels.contains(&"Refresh"), "{scenario:?}: missing refresh control");
            assert!(labels.contains(&expected), "{scenario:?}: {labels:?}");
        }
    }
}
