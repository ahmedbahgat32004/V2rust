#[cfg(not(feature = "mobile-ui"))]
use eframe::egui;
use eframe::glow::HasContext as _;
use std::ffi::{c_char, c_int, CString};
#[cfg(not(feature = "mobile-ui"))]
use std::time::Duration;
mod arabic;
mod arabic_table;
mod motion;
mod palette;
#[cfg(feature = "mobile-ui")]
mod store;
#[cfg(feature = "mobile-ui")]
mod subscription;
#[cfg(feature = "mobile-ui")]
mod mobile;
use winit::platform::android::{activity::AndroidApp, EventLoopBuilderExtAndroid};

#[link(name = "log")]
extern "C" {
    fn __android_log_write(priority: c_int, tag: *const c_char, message: *const c_char) -> c_int;
}

fn android_log(priority: c_int, message: &str) {
    android_log_tag(priority, "v2rust-phase2", message);
}

pub(crate) fn android_log_tag(priority: c_int, tag: &str, message: &str) {
    let tag = CString::new(tag).expect("log tag without NUL");
    let message = CString::new(message).expect("log message without NUL");
    // Both strings remain valid and NUL-terminated while Android copies them.
    unsafe { __android_log_write(priority, tag.as_ptr(), message.as_ptr()) };
}

#[no_mangle]
fn android_main(app: AndroidApp) {
    android_log(4, "android_main entered");
    #[cfg(feature = "mobile-ui")]
    let ui_app = app.clone();
    let options = eframe::NativeOptions {
        renderer: eframe::Renderer::Glow,
        shader_version: Some(eframe::egui_glow::ShaderVersion::Es300),
        event_loop_builder: Some(Box::new(move |builder| {
            builder.with_android_app(app);
        })),
        ..Default::default()
    };
    let result = eframe::run_native(
        "v2rust",
        options,
        Box::new(move |ctx| {
            let gl = ctx.gl.as_ref().expect("Glow requires an active GL context");
            // eframe has already made the context current on this thread.
            let version = unsafe { gl.get_parameter_string(eframe::glow::VERSION) };
            android_log(4, &format!("GL surface ready: {version}"));
            #[cfg(feature = "mobile-ui")]
            {
                android_log(4, "mobile UI ready");
                Ok(Box::new(mobile::Mobile::new(ui_app, ctx.egui_ctx.clone())))
            }
            #[cfg(not(feature = "mobile-ui"))]
            {
                ctx.egui_ctx.set_visuals(egui::Visuals::dark());
                Ok(Box::new(Bootstrap { frames: 0 }))
            }
        }),
    );
    // The other half of the ordering: the activity's teardown waits for this thread to
    // acknowledge the destroy, so a run that hangs has to say whether the loop ever got
    // here. net-ci86's log had neither of these lines, which is how the hang was found.
    android_log(4, "android_main returning");
    match result {
        Ok(()) => android_log(4, "event loop exited"),
        Err(e) => android_log(6, &format!("event loop failed: {e}")),
    }
}

#[cfg(not(feature = "mobile-ui"))]
struct Bootstrap {
    frames: u32,
}
#[cfg(not(feature = "mobile-ui"))]
impl eframe::App for Bootstrap {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        self.frames = self.frames.saturating_add(1);
        if self.frames == 3 {
            android_log(4, "egui frame loop active");
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(80.0);
                // The stub screen takes no colour of its own: the palette owns them all.
                ui.heading(egui::RichText::new("v2rust").size(42.0));
                ui.add_space(16.0);
                ui.label(egui::RichText::new("Phase 2: Rust / OpenGL").size(20.0));
                ui.add_space(8.0);
                ui.label(format!("Frame {}", self.frames));
            });
        });
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}
