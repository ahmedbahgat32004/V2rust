//! The Log panel.
//!
//! The page itself lives in the library, in `v2rayrust::page::log`, so it can be
//! drawn without a window: the build box has an offscreen renderer and no
//! Windows, and a page that only exists in the window crate can only be looked
//! at by shipping it. What is left here is the half the window owns - which
//! palette, which rows, and what the buttons do.

use crate::*;
use v2rayrust::logrows::LogRow;
use v2rayrust::page::log::LogHost;

impl LogHost for App {
    fn pal(&self) -> v2rayrust::theme::Pal {
        self.pal
    }

    fn rows(&mut self, level: u8, search: &str) -> std::sync::Arc<Vec<LogRow>> {
        let guard = self.logs.lock();
        let mut built = self.log_rows.borrow_mut();
        match guard.as_ref() {
            Ok(g) => built.sync(&g.lines, g.pushed, level, search),
            Err(_) => built.rows(),
        }
    }

    fn log_text(&self) -> String {
        self.logs
            .lock()
            .map(|g| g.iter().cloned().collect::<Vec<_>>().join("\n"))
            .unwrap_or_default()
    }

    fn clear_log(&mut self) {
        if let Ok(mut g) = self.logs.lock() {
            g.clear();
        }
    }

    fn log(&mut self, line: String) {
        App::log(self, line);
    }

    fn open_data_folder(&mut self) {
        App::open_data_folder(self);
    }

    fn start_preflight(&mut self) {
        App::start_preflight(self);
    }

    fn save_diagnostics(&mut self, scale: f32) {
        // gathered here, written there: the bundle probes the core for its
        // version, which is a process started and waited on, and this button is
        // pressed when something has gone wrong
        let job = self.diagnostics_job(scale);
        let logs = self.logs.clone();
        v2rayrust::cpuprof::spawn_named("diagnostics", move || {
            let line = match job.write() {
                Ok(path) => format!("Diagnostics saved to {}", path.display()),
                Err(e) => format!("warning: could not save the diagnostics: {e}"),
            };
            v2rayrust::core_proc::push(&logs, format!("{} {}", crate::ui::clock(), line));
        });
    }
}

impl App {
    pub(crate) fn draw_log_panel(&mut self, ui: &mut egui::Ui) {
        v2rayrust::page::log::draw_log_page(self, ui);
    }
}
