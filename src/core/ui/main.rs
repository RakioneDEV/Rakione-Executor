// SPDX-License-Identifier: AGPL-3.0-or-later
mod config;
mod launch;
mod loading;
mod logo;
mod modern;
mod shared;
mod update;

use config::Settings;
use eframe::egui;
use eframe::App as _;

struct App {
    window: modern::ModernApp,
    loading: Option<loading::Loading>,
}

impl App {
    fn new(ctx: &egui::Context) -> Self {
        modern::theme::install_fonts(ctx);
        let settings = Settings::load();
        Self { window: modern::ModernApp::new(ctx, settings), loading: Some(loading::Loading::new(ctx)) }
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let area = ui.max_rect();
        if let Some(loading) = self.loading.as_mut().filter(|l| !l.leaving()) {
            loading.wait(ui);
            return;
        }
        self.window.ui(ui, frame);
        if self.loading.as_ref().is_some_and(|l| l.reveal(&ctx, area)) {
            self.loading = None;
        }
    }
}

fn main() -> eframe::Result<()> {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_some_and(|a| a == launch::SUPERVISE) {
        std::process::exit(args.next().map_or(2, |nightcap| launch::supervise(&nightcap)));
    }
    let session = config::Session::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size(session.window_size.unwrap_or([1180.0, 760.0]))
        .with_min_inner_size([760.0, 480.0])
        .with_app_id("rakione")
        .with_icon(logo::window_icon());
    if let Some(pos) = session.window_pos {
        viewport = viewport.with_position(pos);
    }
    eframe::run_native(
        "Rakione",
        eframe::NativeOptions { viewport, ..Default::default() },
        Box::new(|cc| Ok(Box::new(App::new(&cc.egui_ctx)))),
    )
}
