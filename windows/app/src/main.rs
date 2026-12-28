#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod accessibility;
mod agents;
mod alert;
mod atlas;
mod battery;
mod breaks;
mod classic;
mod connect;
mod dock;
mod icon_menu;
mod palette;
mod pet;
#[allow(dead_code, reason = "the break screen draws the rest of it once it is plugged in")]
mod pet_sheet;
mod platform;
// The parts that plug in use these; until they have all landed, some of it has no caller.
mod plug;
mod prefs;
mod preview;
mod rail;
mod relaunch;
mod ring;
mod scenes;
mod settings;
mod shortcut;
mod sound;
#[cfg(any(windows, test))]
mod system_font;
#[cfg(any(windows, test))]
mod theme;
mod themes;
mod updates;
mod usage;

use eframe::egui::{self, Rect, ViewportCommand as Cmd, ViewportId as Id, pos2, vec2};
use palette::Palette;
use pulse_core::{Event, Scenario, StubService, UsageService};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, SystemTime};
use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent, menu::MenuEvent};

const ICON: &[u8] = include_bytes!("../assets/pulse-icon.png");
const USAGE_TITLE: &str = "Pulse usage";
const USAGE_MINIMUM: egui::Vec2 = vec2(280.0, 220.0);

#[cfg(any(windows, test))]
fn enforce_window_minimum(ctx: &egui::Context, minimum: egui::Vec2, previous_scale: &mut Option<f32>) {
    let scale = ctx.pixels_per_point();
    if previous_scale.replace(scale) != Some(scale) {
        ctx.send_viewport_cmd(Cmd::MinInnerSize(minimum));
    }
    let Some(size) = ctx.input(|i| {
        let view = i.viewport();
        (view.minimized != Some(true) && view.maximized != Some(true)).then_some(view.inner_rect?.size())
    }) else {
        return;
    };
    // SetWindowPos can bypass winit's border-drag limit. Compare the realized client size in pixels.
    let missing = (minimum * scale).round() - (size * scale).round();
    if missing.max_elem() > 0.0 {
        ctx.send_viewport_cmd(Cmd::InnerSize(size.max(minimum)));
    }
}

fn overlay(title: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(title)
        .with_decorations(false)
        .with_transparent(true)
        .with_taskbar(false)
        .with_resizable(false)
        .with_active(false)
        .with_has_shadow(false)
}

fn wake_root(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("pending root layout"), true));
    ctx.request_repaint_of(Id::ROOT);
}

#[cfg(any(windows, test))]
fn request_hidden_child_paint(ctx: &egui::Context, child: Id) {
    ctx.send_viewport_cmd_to(child, Cmd::RequestPaintWhileHidden);
    // The new child has no HWND yet. A full root pass delivers its buffered paint request after creation.
    ctx.send_viewport_cmd_to(Id::ROOT, Cmd::RequestPaintWhileHidden);
    ctx.request_repaint_after(Duration::from_millis(30));
}

#[cfg(any(windows, test))]
fn prepare_hidden_rail(ctx: &egui::Context, builder: egui::ViewportBuilder, initial: Rect) -> egui::ViewportBuilder {
    request_hidden_child_paint(ctx, rail::id());
    builder.with_visible(false).with_inner_size(initial.size()).with_position(initial.min)
}

fn focus_open_settings(ctx: &egui::Context, id: Id) {
    ctx.send_viewport_cmd_to(id, Cmd::Minimized(false));
    ctx.send_viewport_cmd_to(id, Cmd::Focus);
}

fn scroll_to_keyboard_focus(ui: &egui::Ui) {
    if let Some(focus) = ui.memory(|m| m.focused()).and_then(|id| ui.ctx().read_response(id))
        && focus.gained_focus()
    {
        focus.scroll_to_me(None);
    }
}

fn semibold(ui: &mut egui::Ui, text: egui::RichText, sense: egui::Sense) -> egui::Response {
    #[cfg(windows)]
    let variable = ui.fonts(|fonts| {
        fonts.definitions().families[&egui::FontFamily::Proportional]
            .first()
            .is_some_and(|name| name == system_font::NAME)
    });
    #[cfg(not(windows))]
    let variable = false;
    let label = egui::Label::new(text.variation(b"wght", 600.0)).sense(sense).selectable(false);
    if variable {
        return ui.add(label);
    }
    let (pos, galley, response) = label.layout_in_ui(ui);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, ui.is_enabled(), galley.text()));
    if ui.is_rect_visible(response.rect) {
        let ink = ui.visuals().text_color();
        let underline = if response.has_focus() { egui::Stroke::new(1.0, ink) } else { egui::Stroke::NONE };
        // The bundled Ubuntu face is static. A second, faint pass adds weight without changing layout.
        let offset = vec2(1.0 / ui.ctx().pixels_per_point(), 0.0);
        ui.painter().galley(pos + offset, galley.clone(), ink.gamma_multiply(0.45));
        ui.painter().add(egui::epaint::TextShape::new(pos, galley, ink).with_underline(underline));
    }
    response
}

fn heading(ui: &mut egui::Ui, text: &str) -> egui::Id {
    let title = semibold(ui, egui::RichText::new(text).heading(), egui::Sense::hover());
    ui.ctx().accesskit_node_builder(title.id, |node| {
        node.set_role(egui::accesskit::Role::Heading);
        node.set_label(text);
        node.clear_value();
        node.set_level(1);
    });
    title.id
}

fn request_pending_layout(ctx: &egui::Context) -> bool {
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("pending root layout"))).is_some() {
        // A hidden root gets a logic pass first. Ask for a full pass once the backend has the command.
        ctx.send_viewport_cmd_to(Id::ROOT, Cmd::RequestPaintWhileHidden);
        ctx.request_repaint_of(Id::ROOT);
        return true;
    }
    false
}

fn repaint_child(ctx: &egui::Context, id: Id, repaint_children: bool) {
    if repaint_children {
        ctx.request_repaint_of(id);
    }
}

enum Action {
    Usage {
        anchor: Option<Rect>,
        card: Option<(pulse_core::ProviderId, Option<String>)>,
        about: bool,
    },
    /// Shows the rings, or hides them.
    ShowRings,
    /// Tucks the rings, or brings them back.
    TuckRings,
    CheckForUpdates,
    /// Opens Settings, on this pane or where it is.
    Settings(Option<plug::Pane>),
    CloseSettings,
    /// A shortcut went down or came up.
    #[cfg_attr(not(windows), allow(dead_code))]
    Shortcut(usize, bool),
    PreviewTheme(egui::ThemePreference),
    PreviewLook(dock::Look),
    PreviewEdge(dock::Edge),
    PreviewState(Option<preview::Preview>),
    Limit(pulse_core::ProviderId, Vec<pulse_core::Window>),
    Quit,
}

#[derive(Clone)]
struct Dispatch {
    sender: mpsc::Sender<Action>,
    ctx: egui::Context,
}
impl Dispatch {
    fn service_event(&self, event: Event) {
        if let Event::NearLimit { provider, windows } = event {
            self.send(Action::Limit(provider, windows));
        } else {
            wake_root(&self.ctx);
        }
    }

    /// A click on the notification-area icon or in its menu.
    fn icon(&self, action: Action) {
        #[cfg(windows)]
        if matches!(action, Action::Usage { .. }) {
            platform::activate_usage();
        }
        self.send(action);
    }

    fn send(&self, action: Action) {
        if self.sender.send(action).is_ok() {
            wake_root(&self.ctx);
        }
    }
}

fn tray_icon(light: bool) -> Result<tray_icon::Icon, tray_icon::BadIcon> {
    let mut ico =
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/pulse-tray.png")).expect("bundled tray artwork");
    for pixel in ico.rgba.as_chunks_mut::<4>().0 {
        pixel[..3].fill(palette::tray_ink(light));
    }
    tray_icon::Icon::from_rgba(ico.rgba, ico.width, ico.height)
}

fn stub_scenario(windows: bool, choice: Option<&std::ffi::OsStr>) -> Option<Scenario> {
    if windows && choice.is_none() {
        return None;
    }
    Some(choice.and_then(|value| value.to_str()).and_then(Scenario::from_name).unwrap_or(Scenario::Typical))
}

/// Runs the app, and starts it again when it stops on its own: see `relaunch`.
fn main() -> eframe::Result {
    let attempt = relaunch::attempt(std::env::args_os().skip(1));
    std::thread::sleep(relaunch::wait(attempt));
    let started = std::time::Instant::now();
    relaunch::keep_panic_message();
    let result = std::panic::catch_unwind(|| run(attempt));
    if result.is_err() {
        relaunch::leave_note(attempt);
    }
    let end = relaunch::end(&result, relaunch::has_quit());
    if let Some(next) = relaunch::after(end, attempt, started.elapsed()) {
        relaunch::start(next);
    }
    pulse_core::providers::grok::finish_refresh(std::time::Duration::from_secs(5));
    // A panic goes on as it would have without the catch, so this process ends with the exit code it always had.
    result.unwrap_or_else(|panic| std::panic::resume_unwind(panic))
}

/// The live service, or `None` when another Pulse is running. A copy that started itself again gives the copy that
/// crashed ten seconds to go: that one holds the "Pulse is running" lock until Windows has closed its files.
fn open_live(attempt: u32) -> Result<Option<pulse_core::LiveService>, pulse_core::OpenError> {
    let mut tries = if attempt > 0 { 20 } else { 0 };
    loop {
        match pulse_core::LiveService::open(Arc::new(pulse_core::UreqClient::new()), connect::web()) {
            Err(pulse_core::OpenError::AlreadyRunning) if tries > 0 => {
                tries -= 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(pulse_core::OpenError::AlreadyRunning) => return Ok(None),
            other => return other.map(Some),
        }
    }
}

/// `attempt` is 0 for a start by the user and 1 to 3 for a copy that started itself again after a crash.
fn run(attempt: u32) -> eframe::Result {
    #[cfg(windows)]
    platform::start_alert_trace();
    let choice = std::env::var_os("PULSE_STUB");
    let service: Arc<dyn UsageService> = match stub_scenario(cfg!(windows), choice.as_deref()) {
        Some(scenario) => Arc::new(StubService::new(scenario, Duration::from_secs(1))),
        None => match open_live(attempt) {
            Ok(Some(service)) => Arc::new(service),
            Ok(None) => return Ok(()),
            Err(error) => return Err(eframe::Error::AppCreation(Box::new(error))),
        },
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(USAGE_TITLE)
            // A copy that started itself again must not take the keyboard from what the user is doing.
            .with_active(attempt == 0)
            .with_transparent(true)
            .with_taskbar(false)
            .with_inner_size([380.0, 520.0])
            .with_min_inner_size(USAGE_MINIMUM)
            .with_icon(eframe::icon_data::from_png_bytes(ICON).expect("bundled Pulse icon")),
        #[cfg(windows)]
        wgpu_options: {
            // The default adapter selection prefers hardware and also accepts the Windows software adapter.
            let mut setup = eframe::egui_wgpu::WgpuSetupCreateNew::without_display_handle();
            setup.power_preference = wgpu::PowerPreference::LowPower;
            setup.instance_descriptor.backends = wgpu::Backends::DX12;
            setup.instance_descriptor.backend_options.dx12.presentation_system =
                wgpu::Dx12SwapchainKind::DxgiFromVisual;
            eframe::WgpuConfiguration { wgpu_setup: setup.into(), ..Default::default() }
        },
        ..Default::default()
    };
    eframe::run_native(
        "Pulse",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.add_plugin(atlas::FontAtlasOrder::default());
            #[cfg(windows)]
            cc.egui_ctx.add_plugin(theme::WindowsAppTheme::new(platform::app_theme));
            #[cfg(windows)]
            cc.egui_ctx.add_plugin(accessibility::SecondaryWindows::new(platform::WindowAccessibility));
            let (sender, events) = mpsc::channel();
            let dispatch = Dispatch { sender, ctx: cc.egui_ctx.clone() };
            let preview = preview::Preview::requested();
            let dock = if preview.is_some() {
                dock::Dock { theme: egui::ThemePreference::Light, ..Default::default() }
            } else {
                dock::Dock::load()
            };
            let wake = plug::Wake::new(&cc.egui_ctx);
            let features = plug::features(&wake, &service);
            let plugs = plug::Plugs::new(wake, prefs::Prefs::load(), features);
            let mut icon_menu = icon_menu::IconMenu::new(dock, plugs.updates());
            let builder = TrayIconBuilder::new()
                .with_menu(Box::new(icon_menu.build()?))
                .with_menu_on_left_click(false)
                .with_menu_on_right_click(true)
                .with_tooltip("Pulse usage");
            #[cfg(windows)]
            let light = platform::taskbar_light();
            #[cfg(windows)]
            let tray = builder.with_icon(tray_icon(light)?).build()?;
            #[cfg(not(windows))]
            let tray = builder.with_icon_templated(tray_icon(false)?).build()?;
            #[cfg(windows)]
            platform::watch_theme_changes(tray.window_handle().cast(), &cc.egui_ctx);
            #[cfg(windows)]
            {
                let d = dispatch.clone();
                platform::watch_shortcuts(tray.window_handle().cast(), move |number, down| {
                    d.send(Action::Shortcut(number, down));
                });
            }
            let d = dispatch.clone();
            TrayIconEvent::set_event_handler(Some(move |event| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    rect,
                    position,
                    ..
                } = event
                {
                    let origin = if rect.size.width == 0 || rect.size.height == 0 { position } else { rect.position };
                    let icon = Rect::from_min_size(
                        pos2(origin.x as f32, origin.y as f32),
                        vec2(rect.size.width as f32, rect.size.height as f32),
                    );
                    d.icon(Action::Usage { anchor: Some(icon), card: None, about: false });
                }
            }));
            let d = dispatch.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event| {
                if let Some(action) = icon_menu::action(event.id.as_ref()) {
                    d.icon(action);
                }
            })));
            let d = dispatch.clone();
            service.set_listener(Box::new(move |event| d.service_event(event)));
            if let Some(preview) = preview {
                preview.open(dispatch.clone());
            }
            cc.egui_ctx.set_theme(dock.effective_theme());
            Palette::install(&cc.egui_ctx, dock.look);
            #[cfg(windows)]
            platform::sync_title_bar(&cc.egui_ctx, USAGE_TITLE, dock);
            let monitor = cc.winit_window().and_then(|w| w.current_monitor()).map(|m| {
                pos2(
                    m.position().x as f32 + m.size().width as f32 / 2.0,
                    m.position().y as f32 + m.size().height as f32 / 2.0,
                )
            });
            service.start();
            Ok(Box::new(Pulse {
                service,
                plugs: Arc::new(Mutex::new(plugs)),
                rail: Arc::new(Mutex::new(rail::Rail::new(&cc.egui_ctx, monitor, dock))),
                #[cfg(windows)]
                system_font: system_font::SystemFont::from_system(),
                _tray: Some(tray),
                icon_menu,
                #[cfg(windows)]
                tray_light: light,
                #[cfg(windows)]
                usage_scale: None,
                settings: None,
                focus_settings: false,
                browser: Default::default(),
                alert: Default::default(),
                events,
                dispatch,
                about: false,
                focus_about: false,
                hide_usage: attempt > 0,
                tray_popup_focused: None,
                tray_anchor: None,
                repaint_children: false,
            }))
        }),
    )
}

struct Pulse {
    #[cfg(windows)]
    usage_scale: Option<f32>,
    repaint_children: bool,
    browser: usage::Browser,
    service: Arc<dyn UsageService>,
    /// Locked before `plugs`, and `plugs` before `settings` and `alert`.
    rail: Arc<Mutex<rail::Rail>>,
    plugs: Arc<Mutex<plug::Plugs>>,
    #[cfg(windows)]
    system_font: Option<system_font::SystemFont>,
    _tray: Option<TrayIcon>,
    icon_menu: icon_menu::IconMenu,
    #[cfg(windows)]
    tray_light: bool,
    events: mpsc::Receiver<Action>,
    dispatch: Dispatch,
    settings: Option<Arc<Mutex<settings::Settings>>>,
    focus_settings: bool,
    alert: Arc<Mutex<alert::Alert>>,
    about: bool,
    /// About was just chosen: its Close button takes the focus once the window has it.
    focus_about: bool,
    /// A copy that started itself again after a crash brings back the rings only.
    hide_usage: bool,
    tray_popup_focused: Option<bool>,
    tray_anchor: Option<Rect>,
}

fn screens(frame: &eframe::Frame) -> Vec<Rect> {
    frame
        .winit_window()
        .into_iter()
        .flat_map(|window| window.available_monitors())
        .map(|m| {
            let rect = Rect::from_min_size(
                pos2(m.position().x as f32, m.position().y as f32),
                vec2(m.size().width as f32, m.size().height as f32),
            );
            #[cfg(windows)]
            let rect = dock::work_area(rect);
            rect
        })
        .collect()
}

/// The displays in pixels, whole, the main one first.
fn displays(frame: &eframe::Frame) -> Vec<Rect> {
    let Some(window) = frame.winit_window() else { return Vec::new() };
    let main = window.primary_monitor();
    let others = window.available_monitors().filter(|m| Some(m) != main.as_ref());
    main.iter()
        .cloned()
        .chain(others)
        .map(|m| {
            Rect::from_min_size(
                pos2(m.position().x as f32, m.position().y as f32),
                vec2(m.size().width as f32, m.size().height as f32),
            )
        })
        .collect()
}

fn popup_origin(icon: Rect, size: egui::Vec2, area: Rect) -> egui::Pos2 {
    let above = icon.top() - area.top();
    let below = area.bottom() - icon.bottom();
    let y = if below >= size.y || below >= above { icon.bottom() + 3.0 } else { icon.top() - size.y - 3.0 };
    let mut p = pos2(icon.center().x - size.x / 2.0, y);
    if icon.center().x <= area.left() {
        p = pos2(icon.right() + 3.0, icon.center().y - size.y / 2.0);
    }
    if icon.center().x >= area.right() {
        p = pos2(icon.left() - size.x - 3.0, icon.center().y - size.y / 2.0);
    }
    usage::clamp_origin(p, size, area)
}

fn restored_popup_origin(
    anchor: &mut Option<Rect>,
    viewport: &egui::ViewportInfo,
    scale: f32,
    screens: &[Rect],
) -> Option<egui::Pos2> {
    let icon = (*anchor)?;
    if viewport.minimized == Some(true) {
        return None;
    }
    let size = viewport.outer_rect?.size();
    let area = dock::monitor_at(screens, icon.center())?;
    *anchor = None;
    Some(popup_origin(dock::logical_rect(icon, scale), size, dock::logical_rect(area, scale)))
}

fn command_icon() -> egui::Button<'static> {
    egui::Button::new("").min_size(vec2(32.0, 32.0)).corner_radius(6).frame_when_inactive(false)
}

/// The commit a test build was made from; a release has none.
const COMMIT: Option<&str> = option_env!("PULSE_COMMIT");

fn version_line(commit: Option<&str>) -> String {
    let version = concat!("Pulse ", env!("CARGO_PKG_VERSION"));
    commit.map_or_else(|| version.to_owned(), |commit| format!("{version} ({commit})"))
}

/// Returns whether it was closed just now.
fn about_panel(ui: &mut egui::Ui, open: &mut bool, focus: &mut bool) -> bool {
    if !*open {
        return false;
    }
    let frame = egui::Frame::group(ui.style()).fill(ui.visuals().faint_bg_color);
    let dismissed = frame
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            semibold(ui, egui::RichText::new("About Pulse"), egui::Sense::hover());
            ui.horizontal(|ui| {
                ui.label(version_line(COMMIT));
                let close = ui.button("Close");
                if *focus && ui.input(|i| i.focused) {
                    close.request_focus();
                    *focus = false;
                }
                close.clicked() || ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            })
            .inner
        })
        .inner;
    *open = !dismissed;
    dismissed
}

fn name_command(ui: &egui::Ui, response: egui::Response, name: &str) -> egui::Response {
    ui.ctx().accesskit_node_builder(response.id, |node| node.set_label(name));
    response.on_hover_ui(|ui| {
        ui.label(name);
    })
}

fn settings_button(ui: &mut egui::Ui) -> egui::Response {
    let response = ui.add(command_icon());
    let center = response.rect.center();
    let stroke = egui::Stroke::new(1.6, ui.visuals().text_color());
    let mut teeth = Vec::with_capacity(32);
    for tooth in 0..8 {
        for (offset, radius) in [(-0.42, 6.3), (-0.25, 8.0), (0.25, 8.0), (0.42, 6.3)] {
            let angle = (tooth as f32 + offset) * std::f32::consts::FRAC_PI_4;
            teeth.push(center + egui::Vec2::angled(angle) * radius);
        }
    }
    ui.painter().add(egui::Shape::closed_line(teeth, stroke));
    ui.painter().circle_stroke(center, 2.2, stroke);
    name_command(ui, response, "Settings…")
}

/// One pass of the rail's window. `areas` are the displays' work areas in pixels.
fn draw_rail(
    ui: &mut egui::Ui,
    rail: &Mutex<rail::Rail>,
    plugs: &Mutex<plug::Plugs>,
    service: &dyn UsageService,
    dispatch: &Dispatch,
    areas: &[Rect],
) {
    let mut rail = rail.lock().unwrap();
    let mut plugs = plugs.lock().unwrap();
    let tucked = rail.dock.tucked;
    let action = rail.draw(ui, &service.report(SystemTime::now()), &mut plugs, areas);
    rail.settle(&mut plugs, ui.visuals().dark_mode);
    match action {
        Some(rail::Action::Refresh) => service.refresh(),
        Some(rail::Action::OpenCard(id, pool)) => {
            dispatch.send(Action::Usage { anchor: None, card: Some((id, pool)), about: false })
        }
        Some(rail::Action::Quit) => dispatch.send(Action::Quit),
        None => {}
    }
    let settled = rail.take_settled_drop();
    if settled {
        rail.save();
    }
    // The icon's menu shows whether the rail is tucked, from the moment it is let go.
    if settled || rail.dock.tucked != tucked {
        wake_root(ui.ctx());
    }
}

#[cfg(any(windows, test))]
fn set_reduced_motion(ctx: &egui::Context, reduced: bool) {
    if (ctx.global_style().animation_time == 0.0) != reduced {
        let duration = if reduced { 0.0 } else { egui::Style::default().animation_time };
        ctx.all_styles_mut(|style| {
            style.animation_time = duration;
            style.scroll_animation = if reduced { egui::style::ScrollAnimation::none() } else { Default::default() };
        });
    }
}

impl Pulse {
    /// A break's countdown while there is no rail for it to stand beside.
    fn show_detached_popup(&self, ui: &mut egui::Ui, frame: &eframe::Frame) {
        let Some(area_px) = displays(frame).first().copied() else { return };
        #[cfg(windows)]
        let area_px = dock::work_area(area_px);
        let scale = ui.ctx().pixels_per_point();
        let rail = self.rail.lock().unwrap();
        let mut plugs = self.plugs.lock().unwrap();
        let Some((i, place, width)) = rail.detached_popup(&plugs, dock::logical_rect(area_px, scale), scale) else {
            return;
        };
        let window = rail.detached_window(width);
        let id = window.id;
        let plug::Plugs { features, host, .. } = &mut *plugs;
        let (builder, opening) =
            usage::beside_window(ui, &place, &window, &mut |ui| (false, features[i].draw_popup(ui, host).ceil()));
        #[cfg(windows)]
        if opening {
            request_hidden_child_paint(ui.ctx(), id);
        }
        let (rail, plugs) = (self.rail.clone(), self.plugs.clone());
        ui.ctx().show_viewport_deferred(id, builder, move |ui, _| {
            let rail = rail.lock().unwrap();
            let plug::Plugs { features, host, .. } = &mut *plugs.lock().unwrap();
            usage::beside_contents(
                ui,
                &place,
                &rail.detached_window(width),
                scale,
                opening,
                #[cfg(windows)]
                None,
                &mut |ui| (false, features[i].draw_popup(ui, host).ceil()),
            );
        });
        repaint_child(ui.ctx(), id, true);
    }
}

impl eframe::App for Pulse {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        palette::CLEAR.to_normalized_gamma_f32()
    }

    fn on_exit(&mut self, #[cfg(not(windows))] _gl: Option<&eframe::glow::Context>) {
        let mut rail = self.rail.lock().unwrap();
        rail.hide();
        if rail.take_settled_drop() {
            rail.save();
        }
        self.plugs.lock().unwrap().quit();
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        if std::mem::take(&mut self.hide_usage) {
            // eframe shows the root window after its first frame whatever its builder says, then runs the frame's
            // commands. So this closes the Usage window in that same frame, as its close button would.
            ctx.send_viewport_cmd(Cmd::Visible(false));
        }
        self.repaint_children |= request_pending_layout(ctx);
        #[cfg(windows)]
        {
            set_reduced_motion(ctx, platform::reduced_motion());
            let light = platform::taskbar_light();
            if light != self.tray_light
                && let Some(tray) = &self._tray
                && let Ok(icon) = tray_icon(light)
                && tray.set_icon(Some(icon)).is_ok()
            {
                self.tray_light = light;
            }
        }
        for event in self.events.try_iter() {
            match event {
                Action::Usage { anchor, card, about } => {
                    self.browser = Default::default();
                    (self.about, self.focus_about) = (about, about);
                    if let Some((id, pool)) = card {
                        self.browser.open(id, pool);
                    } else if !about {
                        self.browser.focus_overview();
                    }
                    self.tray_anchor = anchor;
                    self.tray_popup_focused = Some(false);
                    ctx.send_viewport_cmd(Cmd::Visible(true));
                    ctx.send_viewport_cmd(Cmd::Minimized(false));
                    #[cfg(windows)]
                    if !platform::activate_usage() {
                        ctx.send_viewport_cmd(Cmd::Focus);
                    }
                    #[cfg(not(windows))]
                    ctx.send_viewport_cmd(Cmd::Focus);
                    ctx.request_repaint();
                }
                Action::ShowRings => {
                    let mut rail = self.rail.lock().unwrap();
                    rail.dock.show = !rail.dock.show;
                    rail.save();
                }
                Action::TuckRings => {
                    let mut rail = self.rail.lock().unwrap();
                    rail.dock.tucked = !rail.dock.tucked;
                    rail.save();
                }
                Action::CheckForUpdates => self.plugs.lock().unwrap().check_for_updates(),
                Action::Settings(pane) => {
                    let new = || Arc::new(Mutex::new(settings::Settings::new(Default::default())));
                    let settings = self.settings.get_or_insert_with(new);
                    if let Some(pane) = pane {
                        settings.lock().unwrap().pane = pane;
                    }
                    self.focus_settings = true;
                }
                Action::CloseSettings => {
                    self.settings = None;
                    self.plugs.lock().unwrap().host.shortcuts.stop_recording();
                }
                Action::Shortcut(number, down) => self.plugs.lock().unwrap().shortcut(number, down),
                Action::PreviewTheme(theme) => {
                    let mut rail = self.rail.lock().unwrap();
                    rail.dock.theme = theme;
                    ctx.set_theme(rail.dock.effective_theme());
                    self.repaint_children = true;
                }
                Action::PreviewEdge(edge) => {
                    self.rail.lock().unwrap().dock.edge = edge;
                    ctx.request_repaint_of(rail::id());
                }
                Action::PreviewLook(look) => {
                    let mut rail = self.rail.lock().unwrap();
                    if rail.dock.look != look {
                        Palette::install(ctx, look);
                        self.repaint_children = true;
                    }
                    rail.dock.look = look;
                    ctx.set_theme(rail.dock.effective_theme());
                }
                Action::PreviewState(state) => {
                    use preview::Preview;
                    egui::Popup::close_all(ctx);
                    self.about = state == Some(Preview::About);
                    self.settings = (state == Some(Preview::Settings))
                        .then(|| Arc::new(Mutex::new(settings::Settings::new(Default::default()))));
                    let report = self.service.report(SystemTime::now());
                    self.rail.lock().unwrap().set_preview(state, &report);
                    self.browser = Default::default();
                    if state == Some(Preview::KeyboardCard)
                        && let Some((provider, ring)) =
                            report.providers.iter().find_map(|p| Some((p.id, p.rings.first()?)))
                    {
                        self.browser.open(provider, ring.pool.clone());
                    }
                    let mut alert = self.alert.lock().unwrap();
                    *alert = Default::default();
                    if state == Some(Preview::Alert) {
                        let fixture = StubService::new(Scenario::NearLimit, Duration::ZERO).report(SystemTime::now());
                        if let Some(provider) =
                            fixture.providers.into_iter().find(|p| p.id == pulse_core::ProviderId::Claude)
                        {
                            alert.merge(provider.id, provider.windows.into_iter().take(1).collect());
                        }
                    }
                }
                Action::Limit(id, windows) => {
                    self.alert.lock().unwrap().merge(id, windows);
                }
                Action::Quit => {
                    relaunch::quit();
                    ctx.send_viewport_cmd(Cmd::Close);
                }
            }
        }
        {
            let dock = self.rail.lock().unwrap().dock;
            let mut plugs = self.plugs.lock().unwrap();
            plugs.rings_shown(dock.show);
            plugs.host.edge = dock.edge;
            let (next, changed) = plugs.tick(std::time::Instant::now());
            if let Some(next) = next {
                ctx.request_repaint_after(next);
            }
            if changed {
                wake_root(ctx);
            }
            if let Some(pane) = plugs.host.pane.take() {
                self.dispatch.send(Action::Settings(Some(pane)));
            }
            plugs.sync_shortcuts(platform::register_shortcut);
            let look = plugs.host.look.take();
            self.icon_menu.sync(dock, plugs.updates());
            drop(plugs);
            if let Some(look) = look {
                // Nobody chose here, so the rail's settings aren't saved.
                let mut rail = self.rail.lock().unwrap();
                rail.dock.look = look;
                ctx.set_theme(rail.dock.effective_theme());
                drop(rail);
                Palette::install(ctx, look);
                self.repaint_children = true;
                wake_root(ctx);
            }
        }
        #[cfg(windows)]
        platform::sync_title_bar(ctx, USAGE_TITLE, self.rail.lock().unwrap().dock);
        if !relaunch::has_quit() && ctx.input(|i| i.viewport().close_requested()) {
            ctx.send_viewport_cmd(Cmd::CancelClose);
            ctx.send_viewport_cmd(Cmd::Visible(false));
            self.tray_popup_focused = None;
            self.tray_anchor = None;
        }
        if let Some(was_focused) = &mut self.tray_popup_focused {
            match ctx.input(|i| i.viewport().focused) {
                Some(true) => *was_focused = true,
                Some(false) if *was_focused => {
                    ctx.send_viewport_cmd(Cmd::Visible(false));
                    self.tray_popup_focused = None;
                    self.tray_anchor = None;
                }
                _ => {}
            }
        }
        if self.tray_anchor.is_some() {
            let screens = screens(frame);
            let origin = ctx
                .input(|i| restored_popup_origin(&mut self.tray_anchor, i.viewport(), i.pixels_per_point(), &screens));
            if let Some(p) = origin {
                ctx.send_viewport_cmd(Cmd::OuterPosition(p));
            }
        }
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        #[cfg(windows)]
        enforce_window_minimum(&ctx, USAGE_MINIMUM, &mut self.usage_scale);
        let repaint_children = std::mem::take(&mut self.repaint_children);
        let report = self.service.report(SystemTime::now());
        let mut rail = self.rail.lock().unwrap();
        #[cfg(windows)]
        if let Some(font) = self.system_font.take() {
            font.apply(&ctx);
        }
        let palette = Palette::of(rail.dock.look, ui.visuals().dark_mode);
        let panel = usage::window_frame(ui, &rail.marks, palette);
        egui::CentralPanel::default().frame(panel).show(ui, |ui| {
            #[cfg(windows)]
            {
                let mut alert = self.alert.lock().unwrap();
                alert.route_announcement(rail.dock.remaining, platform::usage_foreground);
                alert.usage_live_region(ui, rail.dock.remaining);
            }
            let mut plugs = self.plugs.lock().unwrap();
            let plugs = &mut *plugs;
            let remaining = rail.dock.remaining;
            if let Some(refresh) = self.browser.selected_card(ui, &report, plugs, remaining, &rail.marks, palette) {
                if refresh {
                    self.service.refresh();
                }
                return;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.style_mut().text_styles.insert(egui::TextStyle::Heading, egui::FontId::proportional(24.0));
                heading(ui, "Usage");
                let controls_width = 2.0 * 32.0 + ui.spacing().item_spacing.x;
                ui.add_space((ui.available_width() - controls_width).max(0.0));
                if usage::refresh_button(ui, report.refreshing, command_icon()) {
                    self.service.refresh();
                }
                let settings = settings_button(ui);
                if report.providers.iter().all(|p| p.rings.is_empty()) {
                    self.browser.focus_entry(&settings);
                }
                if settings.clicked() {
                    self.dispatch.send(Action::Settings(None));
                }
            });
            let closed_about = about_panel(ui, &mut self.about, &mut self.focus_about);
            for line in plugs.features.iter().filter_map(|f| f.usage_line()) {
                ui.label(line);
                ui.ctx().request_repaint_after(Duration::from_secs(20));
            }
            if let Some(error) = &rail.save_error {
                ui.label(error);
            }
            self.alert.lock().unwrap().tray_dismiss(ui);
            self.browser.overview(ui, &report, plugs, rail.dock.remaining, &rail.marks, palette);
            if closed_about {
                // From the next frame on: what is below the panel gets other ids once it is gone.
                self.browser.focus_overview();
                ui.ctx().request_repaint();
            }
        });
        let dark = ui.visuals().dark_mode;
        let count = rail.count(dark, &report, &self.plugs.lock().unwrap());
        let visible = (rail.dock.show || rail.preview_expanded().is_some()) && count.0 > 0;
        let look = rail.dock.look;
        let topmost = rail.dock.topmost;
        let remaining = rail.dock.remaining;
        if !visible {
            rail.hide();
            let mut plugs = self.plugs.lock().unwrap();
            plugs.host.card = None; // there is no ring to open one beside
            rail.settle(&mut plugs, dark);
            if rail.take_settled_drop() {
                rail.save();
            }
        }
        let screens = screens(frame);
        rail.displays = displays(frame);
        #[cfg(windows)]
        let initial_window = rail.initial_window(&screens, ctx.pixels_per_point(), count);
        drop(rail);
        if visible {
            let rail = self.rail.clone();
            let plugs = self.plugs.clone();
            let service = self.service.clone();
            let d = self.dispatch.clone();
            let areas = screens.clone();
            let level = if topmost { egui::WindowLevel::AlwaysOnTop } else { egui::WindowLevel::Normal };
            let builder = rail::builder().with_window_level(level);
            #[cfg(windows)]
            let builder =
                if let Some(initial) = initial_window { prepare_hidden_rail(&ctx, builder, initial) } else { builder };
            ctx.show_viewport_deferred(rail::id(), builder, move |ui, _| {
                draw_rail(ui, &rail, &plugs, service.as_ref(), &d, &areas);
            });
            repaint_child(&ctx, rail::id(), repaint_children);
        }
        if !visible {
            self.show_detached_popup(ui, frame);
        }
        let focus_settings = std::mem::take(&mut self.focus_settings);
        if let Some(settings) = self.settings.clone() {
            let service = self.service.clone();
            let rail = self.rail.clone();
            let plugs = self.plugs.clone();
            let d = self.dispatch.clone();
            let id = Id::from_hash_of("settings");
            let state = settings.lock().unwrap();
            let builder = state.viewport(&ctx, &screens);
            #[cfg(windows)]
            let focus_settings = if state.opening {
                request_hidden_child_paint(&ctx, id);
                false
            } else {
                focus_settings
            };
            drop(state);
            ctx.show_viewport_deferred(id, builder, move |ui, _| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    d.send(Action::CloseSettings);
                    return;
                }
                let mut rail = rail.lock().unwrap();
                let before = rail.dock;
                let rail::Rail { dock, marks, .. } = &mut *rail;
                let mut plugs = plugs.lock().unwrap();
                let mut settings = settings.lock().unwrap();
                settings.draw(ui, service.as_ref(), dock, marks, &mut plugs);
                #[cfg(windows)]
                settings.show_with_title_bar(ui.ctx(), *dock);
                if before != rail.dock {
                    rail.save();
                    wake_root(ui.ctx());
                }
            });
            if focus_settings {
                focus_open_settings(&ctx, id);
            } else {
                repaint_child(&ctx, id, repaint_children);
            }
        }
        let rail = self.rail.lock().unwrap();
        let mut plugs = self.plugs.lock().unwrap();
        plugs.host.palette = Palette::of(look, ui.visuals().dark_mode);
        plugs.windows(&ctx, &displays(frame));
        let mut alert = self.alert.lock().unwrap();
        if !alert.is_open() && !plugs.alert_open() {
            alert.closed();
        } else {
            let scale = ctx.pixels_per_point();
            let area = dock::monitor_at(
                &screens,
                ctx.input(|i| i.viewport().inner_rect.map_or(egui::Pos2::ZERO, |r| r.center())) * scale,
            )
            .map(|area| dock::logical_rect(area, scale));
            let available = area.map_or_else(
                || ctx.input(|i| i.viewport().monitor_size.unwrap_or(i.content_rect().size())),
                |r| r.size(),
            );
            let size = alert.size(ui, &rail.marks, remaining, &mut plugs, available);
            drop(rail);
            drop(alert);
            drop(plugs);
            let mut builder = overlay("Pulse limit alert").with_inner_size(size).with_always_on_top();
            if let Some(area) = area {
                builder = builder.with_position(area.center() - size / 2.0);
            }
            let alert = self.alert.clone();
            let rail = self.rail.clone();
            let plugs = self.plugs.clone();
            ctx.show_viewport_deferred(Id::from_hash_of("limit alert"), builder, move |ui, _| {
                let rail = rail.lock().unwrap();
                let palette = Palette::of(rail.dock.look, ui.visuals().dark_mode);
                if palette.gloss {
                    classic::panel(ui, 26.0, &rail.marks.gloss, true, None);
                }
                let mut plugs = plugs.lock().unwrap();
                alert.lock().unwrap().draw(ui, &rail.marks, rail.dock.remaining, &mut plugs);
            });
            repaint_child(&ctx, Id::from_hash_of("limit alert"), repaint_children);
        }
        ctx.request_repaint_after(Duration::from_secs(60));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn key(key: egui::Key, modifiers: egui::Modifiers) -> egui::RawInput {
        egui::RawInput {
            events: [true, false]
                .map(|pressed| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers })
                .into(),
            ..Default::default()
        }
    }

    pub(super) fn focused(tree: &egui::accesskit::TreeUpdate) -> Option<&str> {
        tree.nodes.iter().find(|(id, _)| *id == tree.focus).and_then(|(_, n)| n.label())
    }

    #[test]
    fn usage_resize_corrects_a_forced_narrow_client_and_reapplies_the_limit_on_dpi_change() {
        let ctx = egui::Context::default();
        let mut scale = None;
        for (dpi, width, minimized, set_limit, resize) in [
            (2.0, 148.0, false, true, true),
            (2.0, 280.0, false, false, false),
            (2.25, 280.0, false, true, false),
            (2.25, 0.0, true, false, false),
        ] {
            let mut input = egui::RawInput::default();
            let view = input.viewports.get_mut(&Id::ROOT).unwrap();
            view.native_pixels_per_point = Some(dpi);
            view.inner_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 440.0)));
            view.minimized = Some(minimized);
            let mut output = ctx.run_ui(input, |ui| enforce_window_minimum(ui.ctx(), USAGE_MINIMUM, &mut scale));
            output.textures_delta.clear();
            let commands = &output.viewport_output[&Id::ROOT].commands;
            assert_eq!(commands.contains(&Cmd::MinInnerSize(USAGE_MINIMUM)), set_limit);
            assert_eq!(commands.contains(&Cmd::InnerSize(vec2(280.0, 440.0))), resize);
        }
    }

    #[test]
    fn about_uses_the_selected_surface_in_dark_mode() {
        let ctx = egui::Context::default();
        ctx.set_theme(egui::Theme::Dark);
        for (i, look) in [dock::Look::Windows, dock::Look::Classic, dock::Look::Windows].into_iter().enumerate() {
            let palette = Palette::of(look, true);
            Palette::install(&ctx, look);
            let render = |time| {
                let input = egui::RawInput { time: Some(time), ..Default::default() };
                ctx.run_ui(input, |ui| {
                    let _ = ui.button("Settings…");
                    about_panel(ui, &mut true, &mut false);
                    ui.label("Provider readings");
                })
            };
            render(i as f64).textures_delta.clear();
            let mut out = render(i as f64 + 0.5);
            out.textures_delta.clear();
            let version = out
                .shapes
                .iter()
                .find_map(|s| match &s.shape {
                    egui::Shape::Text(t) if t.galley.job.text == version_line(COMMIT) => Some(t),
                    _ => None,
                })
                .unwrap();
            let text_bounds = |label| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        egui::Shape::Text(t) if t.galley.text() == label => Some(t.visual_bounding_rect()),
                        _ => None,
                    })
                    .unwrap()
            };
            assert!(text_bounds("Settings…").bottom() < text_bounds("About Pulse").top());
            assert!(text_bounds("Close").bottom() < text_bounds("Provider readings").top());
            assert_eq!(version.fallback_color, palette.primary);
            let is_surface = |s: &egui::Shape| {
                matches!(s, egui::Shape::Rect(r)
                if r.fill == palette.group && r.rect.contains_rect(version.visual_bounding_rect()))
            };
            assert!(out.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Vec(group) => group.iter().any(is_surface),
                shape => is_surface(shape),
            }));
        }
    }

    #[test]
    fn reduced_motion_snaps_widget_transitions_in_both_themes() {
        let ctx = egui::Context::default();
        let normal = ctx.global_style().animation_time;
        set_reduced_motion(&ctx, true);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            ctx.set_theme(theme);
            let id = egui::Id::unique(("motion", theme == egui::Theme::Dark));
            ctx.run_ui(Default::default(), |ui| {
                assert_eq!(ui.style().animation_time, 0.0);
                assert_eq!(ui.style().scroll_animation, egui::style::ScrollAnimation::none());
                assert_eq!(ctx.animate_bool(id, false), 0.0);
                assert_eq!(ctx.animate_bool(id, true), 1.0);
            })
            .textures_delta
            .clear();
        }
        set_reduced_motion(&ctx, false);
        for theme in [egui::Theme::Light, egui::Theme::Dark] {
            assert_eq!(ctx.style_of(theme).animation_time, normal);
            assert_eq!(ctx.style_of(theme).scroll_animation, egui::style::ScrollAnimation::default());
        }
    }

    #[test]
    fn tab_scroll_to_an_offscreen_button_has_no_intermediate_offsets_with_reduced_motion() {
        let ctx = egui::Context::default();
        set_reduced_motion(&ctx, true);
        let render = |step: u32| {
            let mut input = if step == 1 { key(egui::Key::Tab, egui::Modifiers::NONE) } else { Default::default() };
            input.time = Some(f64::from(step) / 60.0);
            input.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(200.0, 100.0)));
            let mut visible = false;
            let mut offset = 0.0;
            ctx.run_ui(input, |ui| {
                let result = egui::ScrollArea::vertical().show(ui, |ui| {
                    let first = ui.button("First");
                    if step == 0 {
                        first.request_focus();
                    }
                    ui.add_space(500.0);
                    let last = ui.button("Last");
                    visible = last.has_focus() && ui.clip_rect().contains_rect(last.rect);
                    scroll_to_keyboard_focus(ui);
                });
                offset = result.state.clamped_offset().y;
            })
            .textures_delta
            .clear();
            (offset, visible)
        };
        assert_eq!(render(0), (0.0, false));
        render(1);
        let (offset, _) = render(2);
        assert!(offset > 0.0);
        assert_eq!(render(3), (offset, true));
    }

    /// The app without its icon, on made-up readings.
    pub(super) fn pulse(ctx: &egui::Context, dock: dock::Dock, features: Vec<Box<dyn plug::Feature>>) -> Pulse {
        let (sender, events) = mpsc::channel();
        let plugs = plug::tests::plugs(ctx, features);
        Pulse {
            #[cfg(windows)]
            usage_scale: None,
            repaint_children: false,
            browser: Default::default(),
            service: Arc::new(StubService::new(Scenario::Typical, Duration::ZERO)),
            rail: Arc::new(Mutex::new(rail::Rail::new(ctx, None, dock))),
            #[cfg(windows)]
            system_font: None,
            _tray: None,
            icon_menu: icon_menu::IconMenu::new(dock, plugs.updates()),
            #[cfg(windows)]
            tray_light: false,
            events,
            dispatch: Dispatch { sender, ctx: ctx.clone() },
            plugs: Arc::new(Mutex::new(plugs)),
            settings: None,
            focus_settings: false,
            alert: Default::default(),
            about: false,
            focus_about: false,
            hide_usage: false,
            tray_popup_focused: None,
            tray_anchor: None,
        }
    }

    /// The app's own window, which is hidden while Usage is closed.
    struct Root {
        ctx: egui::Context,
        app: Pulse,
    }

    impl Root {
        fn new(dock: dock::Dock, features: Vec<Box<dyn plug::Feature>>) -> Self {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            ctx.set_embed_viewports(false);
            let app = pulse(&ctx, dock, features);
            Self { ctx, app }
        }

        /// Chooses a line of the icon's menu.
        fn choose(&self, title: &str) {
            self.app.dispatch.send(icon_menu::tests::choose(&self.app.icon_menu, title));
        }

        /// A pass, with what it told its window to do before it drew.
        fn pass(&mut self, input: egui::RawInput) -> (Vec<Cmd>, egui::FullOutput) {
            use eframe::App as _;
            let mut frame = eframe::Frame::_new_kittest();
            let mut logic = self.ctx.run_logic(&input, |ctx| self.app.logic(ctx, &mut frame));
            let mut out = self.ctx.run_ui(input, |ui| self.app.ui(ui, &mut frame));
            out.textures_delta.clear();
            (logic.viewport_commands.remove(&Id::ROOT).unwrap_or_default(), out)
        }

        fn focused(&mut self, input: egui::RawInput) -> Option<String> {
            focused(&self.pass(input).1.platform_output.accesskit_update.unwrap()).map(str::to_owned)
        }
    }

    fn hidden() -> egui::RawInput {
        let mut input = egui::RawInput { focused: false, ..Default::default() };
        input.viewports.get_mut(&Id::ROOT).unwrap().occluded = Some(true);
        input
    }

    fn named(out: &egui::FullOutput, label: &str) -> Option<egui::accesskit::NodeId> {
        let tree = out.platform_output.accesskit_update.as_ref().unwrap();
        tree.nodes.iter().find(|(_, n)| n.label() == Some(label)).map(|(id, _)| *id)
    }

    #[test]
    fn the_icons_menu_shows_and_tucks_the_rings_while_usage_is_closed() {
        let mut root = Root::new(dock::Dock { show: true, tucked: false, ..Default::default() }, Vec::new());
        let rings = |root: &Root| icon_menu::tests::lines(&root.app.icon_menu)[2..4].join(", ");
        let saved = |root: &Root| root.app.rail.lock().unwrap().saved.map(|dock| (dock.show, dock.tucked));
        assert!(root.pass(hidden()).1.viewport_output.contains_key(&rail::id()));
        let (requests, requested) = mpsc::channel();
        root.ctx.set_repaint_observer(move |request| requests.send(request.viewport_id).unwrap());
        for (title, on_screen, state, lines) in [
            ("Minimize rings to edge", true, (true, true), "✓ Show rings on desktop, ✓ Minimize rings to edge"),
            ("Show rings on desktop", false, (false, true), "Show rings on desktop, (✓ Minimize rings to edge)"),
            ("Show rings on desktop", true, (true, true), "✓ Show rings on desktop, ✓ Minimize rings to edge"),
            ("Minimize rings to edge", true, (true, false), "✓ Show rings on desktop, Minimize rings to edge"),
        ] {
            root.choose(title);
            let (commands, out) = root.pass(hidden());
            assert!(commands.contains(&Cmd::RequestPaintWhileHidden) && !commands.contains(&Cmd::Visible(true)));
            assert_eq!(out.viewport_output.contains_key(&rail::id()), on_screen, "{title}");
            assert_eq!(requested.try_iter().any(|id| id == rail::id()), on_screen, "{title}: drawn again at once");
            assert_eq!((saved(&root), rings(&root).as_str()), (Some(state), lines));
        }
    }

    #[test]
    fn the_icons_menu_follows_settings() {
        let mut root = Root::new(dock::Dock { show: true, tucked: true, ..Default::default() }, Vec::new());
        root.app.dispatch.send(Action::Settings(Some(plug::Pane::Rings)));
        let id = Id::from_hash_of("settings");
        let out = root.pass(hidden()).1;
        let callback = out.viewport_output[&id].viewport_ui_cb.clone().unwrap();
        let settings = |events| {
            let screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 900.0)));
            let mut input = egui::RawInput { viewport_id: id, screen_rect, events, ..Default::default() };
            input.viewports.insert(id, egui::ViewportInfo { parent: Some(Id::ROOT), ..Default::default() });
            let mut out = root.ctx.run_ui(input, |ui| callback(ui));
            out.textures_delta.clear();
            named(&out, "Show usage rings on desktop").unwrap()
        };
        let switch = settings(vec![]);
        settings(vec![click(switch)]);
        root.pass(hidden());
        let lines = icon_menu::tests::lines(&root.app.icon_menu);
        assert_eq!(lines[2..4], ["Show rings on desktop", "(✓ Minimize rings to edge)"]);
    }

    #[test]
    fn about_opens_usage_with_its_close_button_focused_and_leaves_the_focus_on_a_reading() {
        let mut root = Root::new(Default::default(), Vec::new());
        root.pass(hidden());
        for before in [None, Some("Close")] {
            root.choose("About Pulse");
            let (commands, out) = root.pass(hidden());
            assert!(commands.contains(&Cmd::Visible(true)) && commands.contains(&Cmd::Minimized(false)));
            let tree = out.platform_output.accesskit_update.as_ref().unwrap();
            assert!(named(&out, "Close").is_some());
            assert_eq!(focused(tree).filter(|name| *name == "Close"), before, "not before the window has it");
            root.pass(Default::default());
            assert_eq!(root.focused(Default::default()).as_deref(), Some("Close"));
        }
        root.pass(key(egui::Key::Escape, egui::Modifiers::NONE));
        assert!(!root.app.about);
        assert_eq!(root.focused(Default::default()).as_deref(), Some("Claude Usage"));

        root.choose("About Pulse");
        root.pass(Default::default());
        root.choose("Show usage");
        assert!(named(&root.pass(Default::default()).1, "Close").is_none(), "Show usage shows the readings");
    }

    #[test]
    fn the_icons_menu_checks_for_updates_and_quits() {
        let sample = plug::tests::Sample::new(plug::SlotId::Battery);
        let log = sample.log.clone();
        let mut root = Root::new(Default::default(), vec![Box::new(sample)]);
        root.pass(hidden());
        log.lock().unwrap().clear();
        root.choose("Check for Updates…");
        root.pass(hidden());
        assert_eq!(log.lock().unwrap().iter().filter(|line| *line == "updates").count(), 1);
        assert!(matches!(icon_menu::tests::choose(&root.app.icon_menu, "Quit Pulse"), Action::Quit));
        assert!(matches!(icon_menu::tests::choose(&root.app.icon_menu, "Settings…"), Action::Settings(None)));
    }

    #[test]
    fn usage_has_refresh_and_settings_and_no_more_menu() {
        let mut root = Root::new(Default::default(), Vec::new());
        let out = root.pass(Default::default()).1;
        assert!(named(&out, "Refresh").is_some() && named(&out, "Settings…").is_some());
        assert_eq!(named(&out, "More"), None);
    }

    #[test]
    fn only_windows_without_a_fixture_uses_live_readings() {
        assert_eq!(stub_scenario(false, None), Some(Scenario::Typical));
        assert_eq!(stub_scenario(true, None), None);
        assert_eq!(stub_scenario(true, Some("near-limit".as_ref())), Some(Scenario::NearLimit));
        assert_eq!(stub_scenario(true, Some("typo".as_ref())), Some(Scenario::Typical));
    }

    pub(super) fn click(target_node: egui::accesskit::NodeId) -> egui::Event {
        use egui::accesskit::{Action, ActionRequest, TreeId};
        egui::Event::AccessKitActionRequest(ActionRequest {
            action: Action::Click,
            target_tree: TreeId::ROOT,
            target_node,
            data: None,
        })
    }

    #[test]
    fn refresh_with_settings_and_rings_closed_only_wakes_root() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let (requests, requested) = mpsc::channel();
        ctx.set_repaint_observer(move |request| requests.send(request.viewport_id).unwrap());
        let (sender, _actions) = mpsc::channel();
        let dispatch = Dispatch { ctx: ctx.clone(), sender };
        let service = StubService::new(Scenario::Typical, Duration::ZERO);
        let (finished, done) = mpsc::channel();
        service.set_listener(Box::new(move |event| {
            let last = event == Event::RefreshFinished;
            dispatch.service_event(event);
            if last {
                finished.send(()).unwrap();
            }
        }));
        service.refresh();
        done.recv_timeout(Duration::from_secs(5)).unwrap();
        let ids: Vec<_> = requested.try_iter().collect();
        assert!(!ids.is_empty() && ids.iter().all(|id| *id == Id::ROOT), "{ids:?}");
        let output = ctx.run_logic(&Default::default(), |ctx| assert!(request_pending_layout(ctx)));
        assert_eq!(output.viewport_commands.keys().copied().collect::<Vec<_>>(), [Id::ROOT]);
    }

    #[test]
    fn creating_a_hidden_rail_requests_a_full_followup_paint_of_hidden_usage() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let frame = Rect::from_min_size(pos2(1200.0, 240.0), vec2(66.0, 438.0));
        let mut input = egui::RawInput::default();
        input.viewports.get_mut(&Id::ROOT).unwrap().occluded = Some(true);
        let mut output = ctx.run_ui(input, |ui| {
            let builder = prepare_hidden_rail(ui.ctx(), rail::builder(), frame);
            ui.ctx().show_viewport_deferred(rail::id(), builder, |_, _| {});
        });
        output.textures_delta.clear();
        let child = &output.viewport_output[&rail::id()];
        assert_eq!(child.builder.visible, Some(false));
        assert!(child.commands.contains(&Cmd::RequestPaintWhileHidden));
        let root = &output.viewport_output[&Id::ROOT];
        assert!(root.commands.contains(&Cmd::RequestPaintWhileHidden));
        assert!(!root.commands.contains(&Cmd::Visible(true)));
    }

    #[test]
    fn asking_for_open_settings_restores_it_before_focusing() {
        let ctx = egui::Context::default();
        ctx.set_embed_viewports(false);
        let id = Id::from_hash_of("settings");
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            ui.ctx().show_viewport_deferred(id, egui::ViewportBuilder::default(), |_, _| {});
            focus_open_settings(ui.ctx(), id);
        });
        out.textures_delta.clear();
        assert_eq!(out.viewport_output[&id].commands, [Cmd::Minimized(false), Cmd::Focus]);
    }

    #[test]
    fn hidden_root_processes_one_full_layout_request_per_wake() {
        let ctx = egui::Context::default();
        wake_root(&ctx);
        let output = ctx.run_logic(&Default::default(), |ctx| assert!(request_pending_layout(ctx)));
        assert!(output.viewport_commands[&Id::ROOT].iter().any(|cmd| matches!(cmd, Cmd::RequestPaintWhileHidden)));
        let output = ctx.run_logic(&Default::default(), |ctx| assert!(!request_pending_layout(ctx)));
        assert!(output.viewport_commands.is_empty());
    }

    #[test]
    fn tray_click_waits_for_the_restored_outer_size_then_moves_once() {
        let screens = [Rect::from_min_size(pos2(0.0, 0.0), vec2(1920.0, 1080.0))];
        let mut anchor = Some(Rect::from_center_size(pos2(1800.0, 1100.0), vec2(24.0, 24.0)));
        let old = Rect::from_min_size(pos2(48.0, 44.0), vec2(600.0, 400.0));
        let mut viewport = egui::ViewportInfo { minimized: Some(true), outer_rect: Some(old), ..Default::default() };
        assert_eq!(restored_popup_origin(&mut anchor, &viewport, 1.5, &screens), None);
        viewport.minimized = Some(false);
        viewport.outer_rect = None;
        assert_eq!(restored_popup_origin(&mut anchor, &viewport, 1.5, &screens), None);
        viewport.outer_rect = Some(old);
        assert_eq!(restored_popup_origin(&mut anchor, &viewport, 1.5, &screens), Some(pos2(680.0, 320.0)));
        assert_eq!(restored_popup_origin(&mut anchor, &viewport, 1.5, &screens), None);
    }

    #[test]
    fn tray_popup_fits_work_area_at_each_taskbar_edge() {
        let area = Rect::from_min_max(pos2(-1200.0, -100.0), pos2(0.0, 800.0));
        let size = vec2(380.0, 520.0);
        for (center, expected) in [
            (pos2(-40.0, 820.0), pos2(-380.0, 280.0)),
            (pos2(-1190.0, -120.0), pos2(-1200.0, -100.0)),
            (pos2(-1220.0, 350.0), pos2(-1200.0, 90.0)),
            (pos2(20.0, 350.0), pos2(-380.0, 90.0)),
        ] {
            assert_eq!(popup_origin(Rect::from_center_size(center, vec2(16.0, 16.0)), size, area), expected);
        }
    }

    #[test]
    fn renders_each_stub_scenario() {
        for (scenario, expected) in [
            (Scenario::Typical, "77% of this week’s usage"),
            (Scenario::Trouble, "Sign in to Claude Code, then click Refresh"),
            (Scenario::NearLimit, "Reset since the last update"),
            (Scenario::FirstLaunch, "Checking usage…"),
        ] {
            let service = StubService::new(scenario, Duration::ZERO);
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let marks = ring::Marks::load(&ctx);
            let mut output = ctx.run_ui(Default::default(), |ui| {
                let report = service.report(SystemTime::now());
                usage::refresh_button(ui, report.refreshing, command_icon());
                let plugs = &mut plug::tests::plugs(&ctx, Vec::new());
                let palette = Palette::of(dock::Look::Windows, true);
                usage::Browser::default().overview(ui, &report, plugs, false, &marks, palette);
            });
            output.textures_delta.clear(); // The headless renderer only inspects the accessibility tree.
            let tree = output.platform_output.accesskit_update.unwrap();
            let labels: Vec<_> =
                tree.nodes.iter().flat_map(|(_, node)| [node.label(), node.value()]).flatten().collect();
            assert!(labels.contains(&"Refresh"), "{scenario:?}: missing refresh control");
            assert!(labels.contains(&expected), "{scenario:?}: {labels:?}");
        }
    }
}
