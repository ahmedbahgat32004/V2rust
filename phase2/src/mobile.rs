use base64::{
    engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD},
    Engine,
};
use eframe::egui::{self, Color32 as Color, Frame, RichText, Stroke, Vec2};
use jni::{
    objects::{JObject, JString},
    sys::jobject,
    JavaVM,
};
use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
use url::Url;
use winit::platform::android::activity::AndroidApp;

#[derive(Serialize, Deserialize)]
struct Server {
    name: String,
    address: String,
    protocol: String,
    raw: String,
}
#[derive(Default, Serialize, Deserialize)]
struct Settings {
    light: bool,
    selected: usize,
    servers: Vec<Server>,
}

fn server_from_link(input: &str) -> Result<Server, &'static str> {
    let raw = input.trim();
    if raw.is_empty() || raw.len() > 16384 || raw.chars().any(char::is_whitespace) {
        return Err("Paste one valid VLESS or VMess link.");
    }
    if let Some(rest) = raw.strip_prefix("vmess://") {
        let bytes = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
            .into_iter()
            .find_map(|e| e.decode(rest).ok())
            .ok_or("Invalid VMess link encoding.")?;
        let value: serde_json::Value =
            serde_json::from_slice(&bytes).map_err(|_| "Invalid VMess link data.")?;
        let host = value["add"]
            .as_str()
            .filter(|s| !s.is_empty() && !s.chars().any(char::is_whitespace) && s.len() <= 253)
            .ok_or("VMess link is missing a valid host.")?;
        let port = value["port"]
            .as_u64()
            .or_else(|| value["port"].as_str().and_then(|s| s.parse().ok()))
            .filter(|p| (1..=65535).contains(p))
            .ok_or("VMess link is missing a valid port.")?;
        if value["id"].as_str().is_none_or(str::is_empty) {
            return Err("VMess link is missing its user ID.");
        }
        let name = value["ps"]
            .as_str()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or(host);
        return Ok(Server {
            name: name.chars().take(72).collect(),
            address: format!("{host}:{port}"),
            protocol: "VMess".into(),
            raw: raw.into(),
        });
    }
    if !raw.starts_with("vless://") {
        return Err("Only VLESS and VMess links are supported here.");
    }
    let url = Url::parse(raw).map_err(|_| "Invalid VLESS link.")?;
    let host = url
        .host_str()
        .filter(|s| !s.is_empty())
        .ok_or("VLESS link is missing a host.")?;
    let port = url
        .port()
        .filter(|&p| p > 0)
        .ok_or("VLESS link is missing a valid port.")?;
    if url.username().is_empty() {
        return Err("VLESS link is missing its user ID.");
    }
    let name = url
        .fragment()
        .map(|s| s.replace("%20", " "))
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| host.into());
    Ok(Server {
        name: name.chars().take(72).collect(),
        address: format!("{host}:{port}"),
        protocol: "VLESS".into(),
        raw: raw.into(),
    })
}

fn clipboard(app: &AndroidApp) -> Result<Option<String>, jni::errors::Error> {
    // The activity reference is owned by Android. The AndroidApp borrow outlives all JNI calls.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast())? };
    let mut env = vm.attach_current_thread()?;
    let result = env.with_local_frame(16, |env| {
        let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jobject) };
        let key = env.new_string("clipboard")?;
        let manager = env
            .call_method(
                &activity,
                "getSystemService",
                "(Ljava/lang/String;)Ljava/lang/Object;",
                &[(&key).into()],
            )?
            .l()?;
        if manager.is_null() {
            return Ok(None);
        }
        let clip = env
            .call_method(
                &manager,
                "getPrimaryClip",
                "()Landroid/content/ClipData;",
                &[],
            )?
            .l()?;
        if clip.is_null() || env.call_method(&clip, "getItemCount", "()I", &[])?.i()? < 1 {
            return Ok(None);
        }
        let item = env
            .call_method(
                &clip,
                "getItemAt",
                "(I)Landroid/content/ClipData$Item;",
                &[0.into()],
            )?
            .l()?;
        let text = env
            .call_method(&item, "getText", "()Ljava/lang/CharSequence;", &[])?
            .l()?;
        if text.is_null() {
            return Ok(None);
        }
        let string = JString::from(
            env.call_method(&text, "toString", "()Ljava/lang/String;", &[])?
                .l()?,
        );
        let value: String = env.get_string(&string)?.into();
        Ok(Some(value))
    });
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result
}

struct Palette {
    bg: Color,
    card: Color,
    ink: Color,
    quiet: Color,
    line: Color,
    accent: Color,
    on: Color,
    tint: Color,
}
impl Palette {
    fn new(light: bool) -> Self {
        let c = |hex: u32| Color::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8);
        if light {
            Self {
                bg: c(0xf2f5f2),
                card: c(0xffffff),
                ink: c(0x12251d),
                quiet: c(0x465d50),
                line: c(0xd4dfd7),
                accent: c(0x006843),
                on: c(0xffffff),
                tint: c(0xd9f3e4),
            }
        } else {
            Self {
                bg: c(0x101815),
                card: c(0x1a2821),
                ink: c(0xf2faf4),
                quiet: c(0xb0c5b9),
                line: c(0x334b3e),
                accent: c(0xa0edbd),
                on: c(0x103b26),
                tint: c(0x284437),
            }
        }
    }
    fn card(&self) -> Frame {
        Frame::none()
            .fill(self.card)
            .stroke(Stroke::new(1.0_f32, self.line))
            .rounding(16.0)
            .inner_margin(14.0)
    }
}

pub struct Mobile {
    app: AndroidApp,
    file: Option<PathBuf>,
    state: Settings,
    input: String,
    notice: Option<String>,
}
impl Mobile {
    pub fn new(app: AndroidApp) -> Self {
        let file = app.internal_data_path().map(|p| p.join("phase3-ui.json"));
        let mut state: Settings = file
            .as_ref()
            .and_then(|p| fs::read(p).ok())
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        if state.selected >= state.servers.len() {
            state.selected = 0;
        }
        #[cfg(feature = "ui-ci")]
        if state.servers.is_empty() {
            for (name, host, protocol) in [
                ("Sample / Amsterdam", "ams.example", "VLESS"),
                ("Sample / Stockholm", "sto.example", "VMess"),
                ("Sample / Singapore", "sin.example", "VLESS"),
            ] {
                state.servers.push(Server {
                    name: name.into(),
                    address: format!("{host}:443"),
                    protocol: protocol.into(),
                    raw: String::new(),
                });
            }
        }
        let ui = Self {
            app,
            file,
            state,
            input: String::new(),
            notice: None,
        };
        ui.apply_system_theme();
        ui
    }
    fn apply_system_theme(&self) {
        let result = (|| -> jni::errors::Result<()> {
            // Android owns this JNI reference; `self.app` keeps it valid for the call.
            let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast())? };
            let mut env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(self.app.activity_as_ptr() as jobject) };
            let color = Palette::new(self.state.light).bg;
            let argb = u32::from_be_bytes([255, color.r(), color.g(), color.b()]) as i32;
            let result = env.call_method(
                &activity,
                "applySystemTheme",
                "(ZI)V",
                &[self.state.light.into(), argb.into()],
            );
            if result.is_err() && env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
            result.map(|_| ())
        })();
        if result.is_err() {
            crate::android_log(6, "system bar theme hook failed");
        }
    }
    fn save(&mut self) {
        let result = (|| -> Option<()> {
            let path = self.file.as_ref()?;
            // Example-only rows are never persisted or eligible for a VPN connection.
            let selected = self
                .state
                .servers
                .iter()
                .take(self.state.selected)
                .filter(|s| !s.raw.is_empty())
                .count();
            let real: Vec<_> = self
                .state
                .servers
                .iter()
                .filter(|s| !s.raw.is_empty())
                .collect();
            let blob = serde_json::to_vec(
                &serde_json::json!({"light":self.state.light,"selected":selected,"servers":real}),
            )
            .ok()?;
            let temp = path.with_extension("tmp");
            use std::io::Write;
            use std::os::unix::fs::OpenOptionsExt;
            let mut out = fs::OpenOptions::new()
                .write(true)
                .create(true)
                .truncate(true)
                .mode(0o600)
                .open(&temp)
                .ok()?;
            out.write_all(&blob).ok()?;
            out.sync_all().ok()?;
            fs::rename(temp, path).ok()?;
            Some(())
        })();
        if result.is_none() {
            self.notice = Some("Couldn't save changes on this device.".into());
        }
    }
    fn add(&mut self) {
        match server_from_link(&self.input) {
            Err(e) => self.notice = Some(e.into()),
            Ok(server) => {
                if let Some(i) = self.state.servers.iter().position(|s| s.raw == server.raw) {
                    self.state.selected = i;
                } else if self.state.servers.len() >= 128 {
                    self.notice = Some("The server list is full.".into());
                    return;
                } else {
                    self.state.selected = self.state.servers.len();
                    self.state.servers.push(server);
                }
                self.input.clear();
                self.notice = Some("Server selected.".into());
                self.save();
                #[cfg(feature = "ui-ci")]
                crate::android_log(4, "mobile UI link added");
            }
        }
    }
    fn set_theme(&mut self, context: &egui::Context) {
        self.state.light = !self.state.light;
        self.apply_system_theme();
        self.save();
        context.request_repaint();
        #[cfg(feature = "ui-ci")]
        crate::android_log(
            4,
            if self.state.light {
                "mobile UI theme light"
            } else {
                "mobile UI theme dark"
            },
        );
    }
}

fn label(text: impl Into<String>, size: f32, color: Color) -> RichText {
    RichText::new(text).size(size).color(color)
}
impl eframe::App for Mobile {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let mut visual = if self.state.light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let p = Palette::new(self.state.light);
        visual.override_text_color = Some(p.ink);
        visual.extreme_bg_color = p.bg;
        visual.selection.bg_fill = p.tint;
        visual.selection.stroke = Stroke::new(1.0_f32, p.ink);
        ctx.set_visuals(visual);
        #[cfg(feature = "ui-ci")]
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.set_theme(ctx);
        }
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.bg).inner_margin(18.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(9.0, 9.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let width = ui.available_width();
                        ui.horizontal(|ui| {
                            let title_w = (width - 100.0).max(80.0);
                            ui.allocate_ui(Vec2::new(title_w, 42.0), |ui| {
                                ui.label(label("v2rust", 32.0, p.ink).strong());
                            });
                            let theme = if self.state.light {
                                "Dark mode"
                            } else {
                                "Light mode"
                            };
                            if ui
                                .add_sized(
                                    [90.0, 42.0],
                                    egui::Button::new(label(theme, 13.0, p.ink))
                                        .fill(p.tint)
                                        .rounding(12.0),
                                )
                                .clicked()
                            {
                                self.set_theme(ctx);
                            }
                        });
                        p.card().show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(label("CONNECTION", 12.0, p.quiet).strong());
                            ui.label(label("Disconnected", 29.0, p.ink).strong());
                            let active = self.state.servers.get(self.state.selected);
                            let sub = active
                                .map(|s| s.name.as_str())
                                .unwrap_or("No server selected");
                            ui.add(egui::Label::new(label(sub, 15.0, p.quiet)).truncate());
                            ui.add_space(2.0);
                            if ui
                                .add_sized(
                                    [ui.available_width(), 54.0],
                                    egui::Button::new(label("Connect", 20.0, p.on).strong())
                                        .fill(p.accent)
                                        .rounding(12.0),
                                )
                                .clicked()
                            {
                                self.notice =
                                    Some("Connection testing comes in the next phase.".into());
                            }
                        });
                        ui.add_space(3.0);
                        ui.horizontal(|ui| {
                            ui.label(label("Servers", 23.0, p.ink).strong());
                            let count = self.state.servers.len();
                            ui.label(label(format!("{count}"), 14.0, p.quiet));
                        });
                        let mut picked = None;
                        for (index, server) in self.state.servers.iter().enumerate() {
                            let selected = self.state.selected == index;
                            let title = format!(
                                "{}\n{}  /  {}",
                                server.name, server.protocol, server.address
                            );
                            let row = p.card().inner_margin(10.0).fill(if selected {
                                p.tint
                            } else {
                                p.card
                            });
                            row.show(ui, |ui| {
                                let name_width = (ui.available_width() - 79.0).max(90.0);
                                let color = if selected { p.ink } else { p.quiet };
                                let button = egui::Button::new(label(title, 15.0, p.ink))
                                    .wrap()
                                    .frame(false);
                                ui.horizontal(|ui| {
                                    if ui.add_sized([name_width, 40.0], button).clicked() {
                                        picked = Some(index);
                                    }
                                    ui.vertical(|ui| {
                                        let latency = if server.raw.is_empty() {
                                            match index {
                                                0 => "42 ms",
                                                1 => "67 ms",
                                                _ => "134 ms",
                                            }
                                        } else {
                                            "Not tested"
                                        };
                                        ui.label(label(latency, 13.0, color).strong());
                                        ui.label(label(
                                            if selected {
                                                "Selected"
                                            } else if server.raw.is_empty() {
                                                "Sample"
                                            } else {
                                                "Latency"
                                            },
                                            11.0,
                                            p.quiet,
                                        ));
                                    });
                                });
                            });
                        }
                        if let Some(index) = picked {
                            self.state.selected = index;
                            self.save();
                        }
                        if self.state.servers.is_empty() {
                            p.card().show(ui, |ui| {
                                ui.set_min_width(ui.available_width());
                                ui.label(label("No servers yet. Add a link below.", 15.0, p.quiet));
                            });
                        }
                        ui.add_space(3.0);
                        p.card().show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.label(label("Add a server", 18.0, p.ink).strong());
                            ui.add_sized(
                                [ui.available_width(), 41.0],
                                egui::TextEdit::singleline(&mut self.input)
                                    .hint_text("vless:// or vmess://")
                                    .password(true)
                                    .char_limit(16384),
                            );
                            ui.horizontal(|ui| {
                                let button_w = (ui.available_width() - 9.0) * 0.5;
                                if ui
                                    .add_sized(
                                        [button_w, 43.0],
                                        egui::Button::new(label("Paste link", 15.0, p.ink))
                                            .fill(p.tint)
                                            .rounding(10.0),
                                    )
                                    .clicked()
                                {
                                    match clipboard(&self.app) {
                                        Ok(Some(text)) if text.len() <= 16384 => {
                                            self.input = text;
                                            self.notice = None;
                                        }
                                        _ => {
                                            self.notice =
                                                Some("No server link on the clipboard.".into());
                                        }
                                    }
                                }
                                if ui
                                    .add_sized(
                                        [button_w, 43.0],
                                        egui::Button::new(label("Add server", 15.0, p.on).strong())
                                            .fill(p.accent)
                                            .rounding(10.0),
                                    )
                                    .clicked()
                                {
                                    self.add();
                                }
                            });
                            if let Some(notice) = &self.notice {
                                ui.label(label(notice, 13.0, p.quiet));
                            }
                        });
                        ui.label(label("Core: sing-box (GPLv3) · UI preview", 12.0, p.quiet));
                    });
            });
    }
}
