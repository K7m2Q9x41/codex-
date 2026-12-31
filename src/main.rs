// Hide the console window on Windows: this is a GUI app, not a console app.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod codex;
mod platform;
mod state;
mod ui;

use eframe::{App, CreationContext, Frame, NativeOptions, egui};
use platform::{HitMode, apply_details_window_region, apply_orb_window_region, apply_window_style, bring_to_front, cursor_screen_pos, hwnd_of, install_hit_test, screen_to_client, set_expanded_alpha};
use state::{AppState, RepaintHub, SharedState, spawn_background};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ui::{UiState, paint_details_frame, paint_orb_frame, place_details, setup_fonts, toggle_details, work_area_near};

const DETAILS_TITLE: &str = "Codex Quota Ball Details";

fn details_viewport() -> egui::ViewportId {
    egui::ViewportId::from_hash_of(DETAILS_TITLE)
}

type OrbPos = Arc<Mutex<Option<(i32, i32)>>>;

struct Contexts {
    state: SharedState,
    repaints: RepaintHub,
    ui: Arc<Mutex<UiState>>,
    orb_pos: OrbPos,
    stop: Arc<AtomicBool>,
    /// Held for the whole process lifetime; owns the single-instance mutex.
    _instance_guard: state::InstanceGuard,
}

impl Contexts {
    fn new() -> Option<Self> {
        let instance_guard = state::acquire_instance_lock()?;
        let repaints: RepaintHub = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(AppState::new(Arc::clone(&repaints))));
        spawn_background(Arc::clone(&state), Arc::clone(&stop));
        Some(Self {
            state,
            repaints,
            ui: Arc::new(Mutex::new(UiState::default())),
            orb_pos: Arc::new(Mutex::new(None)),
            stop,
            _instance_guard: instance_guard,
        })
    }
}

struct OrbApp {
    ctx: Contexts,
    initialized: bool,
    details_viewport_created: bool,
}

impl OrbApp {
    fn new(cc: &CreationContext<'_>, ctx: Contexts) -> Self {
        setup_fonts(&cc.egui_ctx);
        ctx.repaints.lock().unwrap().push(cc.egui_ctx.clone());
        Self { ctx, initialized: false, details_viewport_created: false }
    }
}

impl App for OrbApp {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }

    fn logic(&mut self, ctx: &egui::Context, frame: &mut Frame) {
        let now = Instant::now();
        let Some(window) = frame.winit_window() else { return };
        let hwnd = hwnd_of(&**window);
        if !self.initialized {
            self.initialized = true;
            if let Some(hwnd) = hwnd {
                apply_window_style(hwnd);
                apply_orb_window_region(hwnd);
                install_hit_test(hwnd, HitMode::Orb);
            }
            window.set_outer_position(winit::dpi::LogicalPosition::new(42.0, 160.0));
        }
        if let Ok(pos) = window.outer_position() {
            *self.ctx.orb_pos.lock().unwrap() = Some((pos.x, pos.y));
        }

        let details_open = self.ctx.state.lock().unwrap().details_open;
        bring_details_to_front_if_opened(details_open);
        let cursor = hwnd.and_then(|h| cursor_screen_pos().and_then(|s| screen_to_client(h, s)));
        let (hx, hy) = cursor.unwrap_or((-9999.0, -9999.0));

        let mut ui_state = self.ctx.ui.lock().unwrap();
        ui_state.tick(cursor, details_open, now);
        if let Some(h) = hwnd {
            set_expanded_alpha(h, ui_state.expand_alpha);
        }

        if ctx.input(|i| i.pointer.primary_pressed()) && left_button_down() {
            ui_state.press_active = true;
            ui_state.drag_started = false;
            ui_state.press_client = Some((hx, hy));
            ui_state.hover_since = None;
            ui_state.cooldown_until = None;
            ui_state.drag_watchdog = None;
        }
        let mut begin_drag = false;
        if ui_state.press_active {
            let pressing = ctx.input(|i| i.pointer.primary_down());
            if !pressing && !left_button_down() {
                ui_state.finish_press(now);
            } else if let Some((px, py)) = ui_state.press_client {
                let dx = hx - px;
                let dy = hy - py;
                if !ui_state.drag_started && left_button_down() && dx * dx + dy * dy >= 16.0 {
                    ui_state.drag_started = true;
                    ui_state.expanded = false;
                    ui_state.transition_to(0.0, now);
                    ui_state.leave_since = None;
                    ui_state.cooldown_until = Some(now + Duration::from_millis(300));
                    ui_state.drag_watchdog = Some(now + Duration::from_millis(900));
                    begin_drag = true;
                }
            }
        }
        if details_open {
            let orb_pos = *self.ctx.orb_pos.lock().unwrap();
            if let Some((ox, oy)) = orb_pos {
                if ui_state.details_pos.is_none() || ui_state.last_orb_pos != Some((ox, oy)) {
                    let workspace = work_area_near(ox as f32 + 64.0, oy as f32 + 64.0);
                    let pos = place_details((ox, oy), (360.0, 300.0), workspace);
                    ui_state.details_pos = Some(pos);
                    ui_state.last_orb_pos = Some((ox, oy));
                }
            }
        }
        match platform::take_pending_cmd() {
            1 => {
                let mut s = self.ctx.state.lock().unwrap();
                if !s.details_open {
                    s.details_open = true;
                    s.mark_dirty();
                }
            }
            2 => {
                crate::state::refresh(Arc::clone(&self.ctx.state), true);
            }
            _ => {}
        }
        drop(ui_state);
        if begin_drag {
            let _ = window.drag_window();
        }
        if details_open && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            let mut s = self.ctx.state.lock().unwrap();
            s.details_open = false;
            s.mark_dirty();
        }
        ctx.request_repaint_after(Duration::from_millis(33));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut Frame) {
        let ctx = ui.ctx().clone();
        let resp = ui.interact(
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(362.0, 140.0)),
            ui.scope_id().with("orb_surface"),
            egui::Sense::click(),
        );
        if resp.double_clicked() {
            toggle_details(&self.ctx.state);
        }
        let mut ui_state = self.ctx.ui.lock().unwrap();
        let state = self.ctx.state.lock().unwrap();
        paint_orb_frame(&ctx, ui, &state, &mut ui_state);
        let open = state.details_open;
        let details_pos = ui_state.details_pos;
        drop(state);
        drop(ui_state);

        if !open && !self.details_viewport_created {
            return;
        }
        self.details_viewport_created = true;
        let shared_state = Arc::clone(&self.ctx.state);
        let shared_ui = Arc::clone(&self.ctx.ui);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(DETAILS_TITLE)
            .with_inner_size([360.0, 300.0])
            .with_decorations(false)
            .with_resizable(false)
            .with_transparent(true)
            .with_always_on_top()
            .with_taskbar(false)
            .with_visible(open);
        if let Some((x, y)) = details_pos {
            builder = builder.with_position(egui::pos2(x as f32, y as f32));
        }
        ctx.show_viewport_deferred(details_viewport(), builder, move |ui, _class| {
            setup_details_window();
            let dctx = ui.ctx().clone();
            let open = shared_state.lock().unwrap().details_open;
            if open && dctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                let mut s = shared_state.lock().unwrap();
                s.details_open = false;
                s.mark_dirty();
                return;
            }
            let mut ui_state = shared_ui.lock().unwrap();
            paint_details_frame(&dctx, ui, &shared_state, &mut ui_state);
        });
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.ctx.stop.store(true, Ordering::Relaxed);
        self.ctx.state.lock().unwrap().client.close();
    }
}

static DETAILS_HOOKED: AtomicBool = AtomicBool::new(false);
static DETAILS_WAS_OPEN: AtomicBool = AtomicBool::new(false);

fn setup_details_window() {
    if DETAILS_HOOKED.load(Ordering::Relaxed) {
        return;
    }
    use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
    let title = windows::core::w!("Codex Quota Ball Details");
    if let Ok(hwnd) = unsafe { FindWindowW(windows::core::PCWSTR::null(), title) } {
        apply_window_style(hwnd);
        apply_details_window_region(hwnd);
        install_hit_test(hwnd, HitMode::Details);
        DETAILS_HOOKED.store(true, Ordering::Relaxed);
    }
}

fn bring_details_to_front_if_opened(open: bool) {
    if open && !DETAILS_WAS_OPEN.swap(true, Ordering::Relaxed) {
        use windows::Win32::UI::WindowsAndMessaging::FindWindowW;
        let title = windows::core::w!("Codex Quota Ball Details");
        if let Ok(hwnd) = unsafe { FindWindowW(windows::core::PCWSTR::null(), title) } {
            bring_to_front(hwnd);
        }
    } else if !open {
        DETAILS_WAS_OPEN.store(false, Ordering::Relaxed);
    }
}

impl UiState {
    fn finish_press(&mut self, now: Instant) {
        if self.drag_started {
            self.cooldown_until = Some(now + Duration::from_millis(300));
        }
        self.drag_started = false;
        self.press_active = false;
        self.press_client = None;
        self.drag_watchdog = None;
    }
}

#[cfg(windows)]
fn left_button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    unsafe { (GetAsyncKeyState(0x01) as u16 & 0x8000) != 0 }
}

#[cfg(not(windows))]
fn left_button_down() -> bool {
    false
}

fn main() {
    let Some(ctx) = Contexts::new() else {
        eprintln!("Codex Quota Ball 已在运行");
        return;
    };
    let viewport = egui::ViewportBuilder::default()
        .with_title("Codex Quota Ball")
        .with_inner_size([362.0, 140.0])
        .with_position([42.0, 160.0])
        .with_decorations(false)
        .with_resizable(false)
        .with_transparent(true)
        .with_always_on_top()
        .with_taskbar(false);
    let options = NativeOptions {
        viewport,
        persist_window: false,
        ..Default::default()
    };
    if let Err(err) = eframe::run_native(
        "Codex Quota Ball",
        options,
        Box::new(move |cc| Ok(Box::new(OrbApp::new(cc, ctx)))),
    ) {
        eprintln!("悬浮球启动失败: {err}");
    }
}
