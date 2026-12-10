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
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};
use url::Url;
use winit::platform::android::activity::AndroidApp;

#[derive(Serialize, Deserialize)]
struct Server {
    name: String,
    address: String,
    protocol: String,
    raw: String,
    /// Measured through the core, in milliseconds. Zero means not tested yet.
    #[serde(default)]
    latency: u32,
}
#[derive(Serialize, Deserialize)]
#[serde(default)]
struct Settings {
    /// 0 dark, 1 light, 2 follow the device.
    theme: u8,
    selected: usize,
    servers: Vec<Server>,
    /// Off by default: the tunnel refuses IPv6 unless this is on.
    ipv6: bool,
    /// Index into UI_SCALES.
    scale: u8,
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
            latency: 0,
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
        latency: 0,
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

/// Runs `call` against the live activity. Android owns the activity reference, so this
/// borrow is only valid for the duration of the call.
fn with_activity<R>(
    app: &AndroidApp,
    call: impl FnOnce(&mut jni::JNIEnv, &JObject) -> jni::errors::Result<R>,
) -> Option<R> {
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr() as jobject) };
    let result = call(&mut env, &activity);
    if result.is_err() && env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
    }
    result.ok()
}

fn connection_state(app: &AndroidApp) -> i32 {
    with_activity(app, |env, activity| {
        env.call_method(activity, "connectionState", "()I", &[])
            .and_then(|value| value.i())
    })
    .unwrap_or(-1)
}

fn session_bytes(app: &AndroidApp) -> i64 {
    with_activity(app, |env, activity| {
        env.call_method(activity, "sessionBytes", "()J", &[])
            .and_then(|value| value.j())
    })
    .unwrap_or(-1)
}

fn request_vpn(app: &AndroidApp, link: &str, allow_ipv6: bool) {
    let sent = with_activity(app, |env, activity| {
        let link = env.new_string(link)?;
        env.call_method(
            activity,
            "requestVpn",
            "(Ljava/lang/String;Z)V",
            &[(&link).into(), allow_ipv6.into()],
        )
        .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "VPN request bridge failed");
    }
}

fn request_disconnect(app: &AndroidApp) {
    let sent = with_activity(app, |env, activity| {
        env.call_method(activity, "requestDisconnect", "()V", &[])
            .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "VPN stop bridge failed");
    }
}

fn start_latency(app: &AndroidApp, link: &str) {
    let sent = with_activity(app, |env, activity| {
        let link = env.new_string(link)?;
        env.call_method(
            activity,
            "startLatencyTest",
            "(Ljava/lang/String;)V",
            &[(&link).into()],
        )
        .map(|_| ())
    });
    if sent.is_none() {
        crate::android_log_tag(6, "v2rust-phase4", "latency bridge failed");
    }
}

fn latency_result(app: &AndroidApp) -> i32 {
    with_activity(app, |env, activity| {
        env.call_method(activity, "latencyResult", "()I", &[])
            .and_then(|value| value.i())
    })
    .unwrap_or(-1)
}

fn size_text(bytes: i64) -> String {
    let value = bytes.max(0);
    let scaled = value as f64;
    if value < 1000 {
        format!("{value} B")
    } else if scaled < 1_000_000.0 {
        format!("{:.1} KB", scaled / 1000.0)
    } else if scaled < 1_000_000_000.0 {
        format!("{:.1} MB", scaled / 1_000_000.0)
    } else {
        format!("{:.2} GB", scaled / 1_000_000_000.0)
    }
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: 0,
            selected: 0,
            servers: Vec::new(),
            ipv6: false,
            scale: 1,
        }
    }
}

const UI_SCALES: [f32; 3] = [0.85, 1.0, 1.15];
const UI_SCALE_NAMES: [&str; 3] = ["Small", "Normal", "Large"];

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
                bg: c(0xf4f1fa),
                card: c(0xffffff),
                ink: c(0x1d1726),
                quiet: c(0x5b5270),
                line: c(0xddd5ea),
                accent: c(0x5b3fbf),
                on: c(0xffffff),
                tint: c(0xece5fb),
            }
        } else {
            Self {
                bg: c(0x141119),
                card: c(0x221d2b),
                ink: c(0xece7f5),
                quiet: c(0xa79fbb),
                line: c(0x322b3f),
                accent: c(0xb9a6f2),
                on: c(0x1b1526),
                tint: c(0x2c2540),
            }
        }
    }
    fn card(&self) -> Frame {
        Frame::none()
            .fill(self.card)
            .stroke(Stroke::new(1.0_f32, self.line))
            .rounding(18.0)
            .inner_margin(16.0)
    }
}

pub struct Mobile {
    app: AndroidApp,
    file: Option<PathBuf>,
    state: Settings,
    input: String,
    notice: Option<String>,
    connect_note: Option<String>,
    state_code: i32,
    session: i64,
    polled: Instant,
    probe: Option<usize>,
    /// 0 Home, 1 Proxy, 2 Settings.
    tab: u8,
    /// Home shows the per-app list instead of the power button.
    show_apps: bool,
    apps: Vec<AppUse>,
    apps_ok: bool,
    apps_polled: Instant,
    form: Option<Form>,
    dark_system: bool,
    bottom_inset: f32,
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
        #[cfg(all(feature = "ui-ci", not(feature = "vpn-ci")))]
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
                    latency: 0,
                });
            }
        }
        #[cfg(feature = "vpn-ci")]
        if state.servers.is_empty() {
            // A disposable endpoint for the CI connection test. Nothing listens on it, so
            // this proves the tunnel and the service, never a working server.
            state.servers.push(Server {
                name: "CI test endpoint".into(),
                address: "127.0.0.1:9".into(),
                protocol: "VLESS".into(),
                raw: concat!(
                    "vless://11111111-2222-3333-4444-555555555555@127.0.0.1:9",
                    "?type=tcp&security=none&encryption=none#CI%20test%20endpoint"
                )
                .into(),
                latency: 0,
            });
            state.servers.push(Server {
                name: "Sample / Amsterdam".into(),
                address: "ams.example:443".into(),
                protocol: "VLESS".into(),
                raw: String::new(),
                latency: 0,
            });
        }
        let dark_system = system_dark(&app);
        let bottom_inset = bottom_inset(&app);
        let ui = Self {
            app,
            file,
            state,
            input: String::new(),
            notice: None,
            connect_note: None,
            state_code: 0,
            session: -1,
            polled: Instant::now() - Duration::from_secs(1),
            probe: None,
            tab: 0,
            show_apps: false,
            apps: Vec::new(),
            apps_ok: true,
            apps_polled: Instant::now(),
            form: None,
            dark_system,
            bottom_inset,
        };
        ui.apply_system_theme();
        crate::android_log_tag(
            4,
            "v2rust-phase4",
            &format!("mobile UI bottom inset {:.0} dp", bottom_inset),
        );
        ui
    }
    fn apply_system_theme(&self) {
        let result = (|| -> jni::errors::Result<()> {
            // Android owns this JNI reference; `self.app` keeps it valid for the call.
            let vm = unsafe { JavaVM::from_raw(self.app.vm_as_ptr().cast())? };
            let mut env = vm.attach_current_thread()?;
            let activity = unsafe { JObject::from_raw(self.app.activity_as_ptr() as jobject) };
            let color = Palette::new(self.is_light()).bg;
            let argb = u32::from_be_bytes([255, color.r(), color.g(), color.b()]) as i32;
            let result = env.call_method(
                &activity,
                "applySystemTheme",
                "(ZI)V",
                &[self.is_light().into(), argb.into()],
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
            let blob = serde_json::to_vec(&serde_json::json!({
                "theme": self.state.theme,
                "ipv6": self.state.ipv6,
                "scale": self.state.scale,
                "selected": selected,
                "servers": real,
            }))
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
    fn status_text(&self) -> &'static str {
        match self.state_code {
            1 => "Connecting",
            2 => "Connected",
            3 => "Connection failed",
            4 => "Disconnecting",
            _ => "Disconnected",
        }
    }
    fn session_text(&self) -> String {
        if self.state_code == 2 {
            format!("Session data: {}", size_text(self.session))
        } else if self.state_code == 1 {
            "Starting the tunnel".into()
        } else {
            "No active session".into()
        }
    }
    fn poll(&mut self, context: &egui::Context) {
        if self.polled.elapsed() < Duration::from_millis(400) {
            return;
        }
        self.polled = Instant::now();
        let code = connection_state(&self.app);
        if code >= 0 && code != self.state_code {
            self.state_code = code;
            #[cfg(feature = "ui-ci")]
            crate::android_log_tag(
                4,
                "v2rust-phase4",
                match code {
                    1 => "mobile UI state connecting",
                    2 => "mobile UI state connected",
                    3 => "mobile UI state failed",
                    4 => "mobile UI state disconnecting",
                    _ => "mobile UI state disconnected",
                },
            );
        }
        if self.state_code == 2 {
            let bytes = session_bytes(&self.app);
            if bytes >= 0 {
                self.session = bytes;
            }
        } else {
            self.session = -1;
        }
        if self.show_apps && self.state_code == 2 && self.apps_polled.elapsed() >= Duration::from_secs(2) {
            self.apps_polled = Instant::now();
            match app_usage(&self.app) {
                Some(mut apps) => {
                    apps.sort_by(|a, b| b.bytes.cmp(&a.bytes));
                    self.apps = apps;
                    self.apps_ok = true;
                }
                None => self.apps_ok = false,
            }
        }
        self.dark_system = system_dark(&self.app);
        if let Some(index) = self.probe {
            let result = latency_result(&self.app);
            if result != -3 {
                self.probe = None;
                if result > 0 {
                    if let Some(server) = self.state.servers.get_mut(index) {
                        server.latency = result as u32;
                    }
                    self.connect_note = Some(format!("Latency: {result} ms"));
                    self.save();
                } else {
                    self.connect_note = Some(if result == -2 {
                        "Disconnect first, then test.".into()
                    } else {
                        "The latency test failed for that server.".into()
                    });
                }
            }
        }
        context.request_repaint_after(Duration::from_millis(
            if self.state_code == 1 || self.state_code == 4 || self.probe.is_some() {
                250
            } else {
                700
            },
        ));
    }
    fn toggle(&mut self) {
        match self.state_code {
            2 => {
                request_disconnect(&self.app);
                self.connect_note = Some("Disconnecting.".into());
            }
            0 | 3 => {
                let link = self
                    .state
                    .servers
                    .get(self.state.selected)
                    .map(|s| s.raw.clone())
                    .unwrap_or_default();
                if link.is_empty() {
                    self.connect_note = Some(
                        if self.state.servers.is_empty() {
                            "Add a server link first."
                        } else {
                            "That entry is a sample. Add your own link first."
                        }
                        .into(),
                    );
                    return;
                }
                request_vpn(&self.app, &link, self.state.ipv6);
                self.connect_note = None;
                #[cfg(feature = "ui-ci")]
                crate::android_log_tag(4, "v2rust-phase4", "mobile UI connect requested");
            }
            _ => {}
        }
    }
    fn test_latency(&mut self, index: usize) {
        let link = self
            .state
            .servers
            .get(index)
            .map(|s| s.raw.clone())
            .unwrap_or_default();
        if link.is_empty() {
            self.connect_note = Some("Sample entries have no link to test.".into());
            return;
        }
        if self.state_code != 0 {
            self.connect_note = Some("Disconnect first, then test.".into());
            return;
        }
        self.state.selected = index;
        start_latency(&self.app, &link);
        self.probe = Some(index);
        self.connect_note = None;
        self.save();
    }
    fn is_light(&self) -> bool {
        match self.state.theme {
            1 => true,
            2 => !self.dark_system,
            _ => false,
        }
    }
    fn cycle_theme(&mut self, context: &egui::Context) {
        self.state.theme = (self.state.theme + 1) % 3;
        self.apply_theme(context);
    }
    fn apply_theme(&mut self, context: &egui::Context) {
        self.apply_system_theme();
        self.save();
        context.request_repaint();
        #[cfg(feature = "ui-ci")]
        crate::android_log(
            4,
            if self.is_light() {
                "mobile UI theme light"
            } else {
                "mobile UI theme dark"
            },
        );
    }
    fn save_form(&mut self) {
        let Some(form) = self.form.clone() else { return };
        let link = match form.link() {
            Ok(link) => link,
            Err(problem) => {
                self.notice = Some(problem.into());
                return;
            }
        };
        let server = match server_from_link(&link) {
            Ok(server) => server,
            Err(problem) => {
                self.notice = Some(problem.into());
                return;
            }
        };
        match form.editing {
            Some(index) if index < self.state.servers.len() => {
                self.state.servers[index] = server;
                self.state.selected = index;
            }
            _ if self.state.servers.len() >= 128 => {
                self.notice = Some("The server list is full.".into());
                return;
            }
            _ => {
                self.state.selected = self.state.servers.len();
                self.state.servers.push(server);
            }
        }
        self.form = None;
        self.notice = Some("Server saved.".into());
        self.save();
        #[cfg(feature = "ui-ci")]
        crate::android_log_tag(4, "v2rust-phase4", "mobile UI server saved");
    }
    fn delete_server(&mut self, index: usize) {
        if index >= self.state.servers.len() {
            return;
        }
        self.state.servers.remove(index);
        if self.state.selected >= self.state.servers.len() {
            self.state.selected = 0;
        }
        self.form = None;
        self.notice = Some("Server removed.".into());
        self.save();
    }
}

#[derive(Deserialize, Clone, Default)]
#[serde(default)]
struct AppUse {
    bytes: i64,
    label: String,
}

fn app_usage(app: &AndroidApp) -> Option<Vec<AppUse>> {
    let raw = with_activity(app, |env, activity| {
        let value = env
            .call_method(activity, "appUsageJson", "()Ljava/lang/String;", &[])?
            .l()?;
        if value.is_null() {
            return Ok(String::new());
        }
        let text = JString::from(value);
        let out: String = env.get_string(&text)?.into();
        Ok(out)
    })?;
    if raw.is_empty() {
        return None;
    }
    serde_json::from_str(&raw).ok()
}

fn bottom_inset(app: &AndroidApp) -> f32 {
    with_activity(app, |env, activity| {
        env.call_method(activity, "bottomInsetDp", "()F", &[])
            .and_then(|value| value.f())
    })
    .unwrap_or(0.0)
    .clamp(0.0, 96.0)
}

fn system_dark(app: &AndroidApp) -> bool {
    with_activity(app, |env, activity| {
        env.call_method(activity, "systemDark", "()Z", &[])
            .and_then(|value| value.z())
    })
    .unwrap_or(false)
}

/// A hand-typed server. It becomes the same link an import produces, so one parser
/// and one core config path handle both.
#[derive(Clone, Default)]
struct Form {
    editing: Option<usize>,
    name: String,
    address: String,
    port: String,
    uuid: String,
    /// 0 VLESS, 1 VMess.
    protocol: u8,
    /// 0 TCP, 1 WebSocket.
    transport: u8,
    path: String,
    host: String,
    tls: bool,
    sni: String,
    fingerprint: String,
    alpn: String,
}

impl Form {
    fn from_server(server: &Server, index: usize) -> Self {
        let mut form = Form {
            editing: Some(index),
            name: server.name.clone(),
            ..Default::default()
        };
        let raw = server.raw.trim();
        if let Some(rest) = raw.strip_prefix("vmess://") {
            form.protocol = 1;
            let decoded = [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD]
                .into_iter()
                .find_map(|engine| engine.decode(rest).ok());
            if let Some(bytes) = decoded {
                if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes) {
                    let text = |key: &str| value[key].as_str().unwrap_or("").to_string();
                    form.address = text("add");
                    form.port = value["port"]
                        .as_u64()
                        .map(|p| p.to_string())
                        .or_else(|| value["port"].as_str().map(str::to_string))
                        .unwrap_or_default();
                    form.uuid = text("id");
                    form.transport = u8::from(text("net") == "ws");
                    form.path = text("path");
                    form.host = text("host");
                    form.tls = text("tls") == "tls";
                    form.sni = text("sni");
                    form.fingerprint = text("fp");
                    form.alpn = text("alpn");
                }
            }
            return form;
        }
        if let Ok(url) = Url::parse(raw) {
            form.address = url.host_str().unwrap_or("").to_string();
            form.port = url.port().map(|p| p.to_string()).unwrap_or_default();
            form.uuid = url.username().to_string();
            for (key, value) in url.query_pairs() {
                match key.as_ref() {
                    "type" => form.transport = u8::from(value == "ws"),
                    "security" => form.tls = value == "tls" || value == "reality",
                    "path" => form.path = value.to_string(),
                    "host" => form.host = value.to_string(),
                    "sni" => form.sni = value.to_string(),
                    "fp" => form.fingerprint = value.to_string(),
                    "alpn" => form.alpn = value.to_string(),
                    _ => {}
                }
            }
        }
        form
    }
    fn link(&self) -> Result<String, &'static str> {
        let address = self.address.trim();
        if address.is_empty() || address.chars().any(char::is_whitespace) || address.len() > 253 {
            return Err("Enter the server address.");
        }
        let port: u16 = self
            .port
            .trim()
            .parse()
            .map_err(|_| "Enter a port between 1 and 65535.")?;
        if port == 0 {
            return Err("Enter a port between 1 and 65535.");
        }
        let uuid = self.uuid.trim();
        if uuid.is_empty() || uuid.chars().any(char::is_whitespace) || uuid.len() > 128 {
            return Err("Enter the user ID (UUID).");
        }
        let name = if self.name.trim().is_empty() {
            address.to_string()
        } else {
            self.name.trim().chars().take(72).collect()
        };
        if self.protocol == 1 {
            let value = serde_json::json!({
                "v": "2",
                "ps": name,
                "add": address,
                "port": port.to_string(),
                "id": uuid,
                "aid": "0",
                "scy": "auto",
                "net": if self.transport == 1 { "ws" } else { "tcp" },
                "type": "none",
                "host": self.host.trim(),
                "path": self.path.trim(),
                "tls": if self.tls { "tls" } else { "" },
                "sni": self.sni.trim(),
                "fp": self.fingerprint.trim(),
                "alpn": self.alpn.trim(),
            });
            let bytes = serde_json::to_vec(&value).map_err(|_| "Could not build the link.")?;
            return Ok(format!("vmess://{}", STANDARD_NO_PAD.encode(bytes)));
        }
        let mut parts = vec![
            format!("type={}", if self.transport == 1 { "ws" } else { "tcp" }),
            format!("security={}", if self.tls { "tls" } else { "none" }),
            "encryption=none".to_string(),
        ];
        for (key, value) in [
            ("path", self.path.trim()),
            ("host", self.host.trim()),
            ("sni", self.sni.trim()),
            ("fp", self.fingerprint.trim()),
            ("alpn", self.alpn.trim()),
        ] {
            if !value.is_empty() {
                parts.push(format!("{key}={}", encode_component(value)));
            }
        }
        Ok(format!(
            "vless://{uuid}@{address}:{port}?{}#{}",
            parts.join("&"),
            encode_component(&name)
        ))
    }
}

fn encode_component(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => {
                out.push(byte as char)
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn text_field(ui: &mut egui::Ui, caption: &str, value: &mut String, hint: &str, p: &Palette) {
    ui.label(label(caption, 12.0, p.quiet).strong());
    ui.add_sized(
        [ui.available_width(), 38.0],
        egui::TextEdit::singleline(value).hint_text(hint).char_limit(512),
    );
}

fn toggle_row(ui: &mut egui::Ui, caption: &str, on: &mut bool, p: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label(caption, 14.0, p.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let text = if *on { "On" } else { "Off" };
            if ui
                .add(egui::Button::new(label(text, 13.0, p.ink)).fill(p.tint).rounding(10.0))
                .clicked()
            {
                *on = !*on;
                changed = true;
            }
        });
    });
    changed
}

fn segment(ui: &mut egui::Ui, caption: &str, names: &[&str], value: &mut u8, p: &Palette) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.label(label(caption, 14.0, p.ink));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for index in (0..names.len()).rev() {
                let chosen = *value as usize == index;
                let button =
                    egui::Button::new(label(names[index], 12.0, if chosen { p.on } else { p.ink }))
                        .fill(if chosen { p.accent } else { p.tint })
                        .rounding(10.0);
                if ui.add(button).clicked() && !chosen {
                    *value = index as u8;
                    changed = true;
                }
            }
        });
    });
    changed
}

fn label(text: impl Into<String>, size: f32, color: Color) -> RichText {

    RichText::new(text).size(size).color(color)
}
impl eframe::App for Mobile {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        let light = self.is_light();
        let mut visual = if light {
            egui::Visuals::light()
        } else {
            egui::Visuals::dark()
        };
        let p = Palette::new(light);
        visual.override_text_color = Some(p.ink);
        let scale = UI_SCALES[(self.state.scale as usize).min(UI_SCALES.len() - 1)];
        if (ctx.zoom_factor() - scale).abs() > f32::EPSILON {
            ctx.set_zoom_factor(scale);
        }
        self.poll(ctx);
        visual.extreme_bg_color = p.bg;
        visual.selection.bg_fill = p.tint;
        visual.selection.stroke = Stroke::new(1.0_f32, p.ink);
        ctx.set_visuals(visual);
        #[cfg(feature = "ui-ci")]
        if ctx.input(|i| i.key_pressed(egui::Key::F2)) {
            self.cycle_theme(ctx);
        }
        egui::TopBottomPanel::bottom("v2rust-tabs")
            .frame(Frame::none().fill(p.bg).inner_margin(10.0))
            .show(ctx, |ui| {
                self.tab_bar(ui, &p);
                if self.bottom_inset > 0.5 {
                    ui.add_space(self.bottom_inset);
                }
            });
        egui::CentralPanel::default()
            .frame(Frame::none().fill(p.bg).inner_margin(18.0))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(9.0, 9.0);
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        1 => self.proxy_view(ui, &p),
                        2 => self.settings_view(ui, ctx, &p),
                        _ => self.home_view(ui, ctx, &p),
                    });
            });
    }
}

impl Mobile {
    fn tab_bar(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        ui.horizontal(|ui| {
            let width = ((ui.available_width() - 16.0) / 3.0).max(60.0);
            for (index, name) in ["Home", "Proxy", "Settings"].iter().enumerate() {
                let chosen = self.tab as usize == index;
                let button = egui::Button::new(label(*name, 14.0, if chosen { p.on } else { p.quiet }))
                    .fill(if chosen { p.accent } else { p.card })
                    .rounding(12.0);
                if ui.add_sized([width, 46.0], button).clicked() {
                    self.tab = index as u8;
                    self.show_apps = false;
                    crate::android_log_tag(
                        4,
                        "v2rust-phase4",
                        ["mobile UI tab home", "mobile UI tab proxy", "mobile UI tab settings"][index],
                    );
                }
            }
        });
    }

    fn home_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        let width = ui.available_width();
        ui.horizontal(|ui| {
            ui.allocate_ui(Vec2::new((width - 100.0).max(80.0), 42.0), |ui| {
                ui.label(label("v2rust", 32.0, p.ink).strong());
            });
            let caption = ["Dark", "Light", "System"][(self.state.theme as usize).min(2)];
            if ui
                .add_sized(
                    [92.0, 42.0],
                    egui::Button::new(label(caption, 13.0, p.ink))
                        .fill(p.tint)
                        .rounding(12.0),
                )
                .clicked()
            {
                self.cycle_theme(ctx);
            }
        });
        if self.show_apps {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                self.apps_panel(ui, p);
            });
            return;
        }
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("CONNECTION", 12.0, p.quiet).strong());
            ui.label(label(self.status_text(), 29.0, p.ink).strong());
            let sub = self
                .state
                .servers
                .get(self.state.selected)
                .map(|s| s.name.clone())
                .unwrap_or_else(|| "No server selected".into());
            ui.add(egui::Label::new(label(sub, 15.0, p.quiet)).truncate());
            if let Some(note) = self.connect_note.clone() {
                ui.label(label(note, 13.0, p.quiet));
            }
            ui.add_space(6.0);
            self.power_button(ui, p);
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("DATA USAGE", 12.0, p.quiet).strong());
            ui.horizontal(|ui| {
                ui.label(label(self.session_text(), 17.0, p.ink).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(label("By app", 13.0, p.ink))
                                .fill(p.tint)
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        self.show_apps = true;
                        self.apps_polled = Instant::now() - Duration::from_secs(5);
                    }
                });
            });
            ui.label(label(
                if self.state_code == 2 {
                    "Session total, counted by the core"
                } else {
                    "Starts when you connect"
                },
                12.0,
                p.quiet,
            ));
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("SELECTED SERVER", 12.0, p.quiet).strong());
            let (name, detail) = match self.state.servers.get(self.state.selected) {
                Some(server) => (
                    server.name.clone(),
                    format!("{}  /  {}", server.protocol, server.address),
                ),
                None => ("Nothing selected".into(), "Add one in Proxy".into()),
            };
            ui.add(egui::Label::new(label(name, 17.0, p.ink).strong()).truncate());
            ui.add(egui::Label::new(label(detail, 13.0, p.quiet)).truncate());
        });
    }

    fn power_button(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.vertical_centered(|ui| {
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(150.0, 150.0), egui::Sense::click());
            let center = rect.center();
            let active = self.state_code == 2;
            let painter = ui.painter();
            painter.circle_filled(center, 64.0, if active { p.accent } else { p.tint });
            painter.circle_stroke(center, 72.0, Stroke::new(1.5_f32, p.line));
            let glyph = if active { p.on } else { p.ink };
            let mut arc = Vec::new();
            for step in 0..=24 {
                let angle = -std::f32::consts::FRAC_PI_2
                    + 0.62
                    + (step as f32) * ((std::f32::consts::TAU - 1.24) / 24.0);
                arc.push(center + Vec2::new(angle.cos(), angle.sin()) * 27.0);
            }
            painter.add(egui::Shape::line(arc, Stroke::new(4.0_f32, glyph)));
            painter.line_segment(
                [
                    center + Vec2::new(0.0, -36.0),
                    center + Vec2::new(0.0, -8.0),
                ],
                Stroke::new(4.0_f32, glyph),
            );
            if response.clicked() {
                self.toggle();
            }
            ui.label(label(
                if active { "Tap to disconnect" } else { "Tap to connect" },
                12.0,
                p.quiet,
            ));
        });
    }

    fn apps_panel(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            if ui
                .add(
                    egui::Button::new(label("Back", 13.0, p.ink))
                        .fill(p.tint)
                        .rounding(10.0),
                )
                .clicked()
            {
                self.show_apps = false;
            }
            ui.label(label("Data by app", 19.0, p.ink).strong());
        });
        if self.apps.is_empty() {
            ui.label(label(
                if !self.apps_ok {
                    "Couldn't read per-app usage on this device."
                } else if self.state_code == 2 {
                    "Measuring. Nothing has moved yet."
                } else {
                    "Connect first: this counts one session."
                },
                14.0,
                p.quiet,
            ));
            return;
        }
        let total: i64 = self.apps.iter().map(|a| a.bytes).sum();
        for app in self.apps.iter().take(30) {
            let share = if total > 0 {
                app.bytes as f64 * 100.0 / total as f64
            } else {
                0.0
            };
            ui.add(egui::Label::new(label(&app.label, 14.0, p.ink)).truncate());
            ui.label(label(
                format!("{}   {share:.0}%", size_text(app.bytes)),
                12.0,
                p.quiet,
            ));
            ui.separator();
        }
        ui.label(label(
            "Counted by the system per app, from connect until now",
            11.0,
            p.quiet,
        ));
    }

    fn proxy_view(&mut self, ui: &mut egui::Ui, p: &Palette) {
        ui.horizontal(|ui| {
            ui.label(label("Servers", 25.0, p.ink).strong());
            ui.label(label(format!("{}", self.state.servers.len()), 14.0, p.quiet));
        });
        let mut action = 0;
        if let Some(form) = self.form.as_mut() {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(
                    label(
                        if form.editing.is_some() {
                            "EDIT SERVER"
                        } else {
                            "NEW SERVER"
                        },
                        12.0,
                        p.quiet,
                    )
                    .strong(),
                );
                text_field(ui, "Name", &mut form.name, "Work", p);
                text_field(ui, "Address", &mut form.address, "example.com", p);
                text_field(ui, "Port", &mut form.port, "443", p);
                text_field(ui, "UUID", &mut form.uuid, "00000000-0000-0000-0000-000000000000", p);
                segment(ui, "Protocol", &["VLESS", "VMess"], &mut form.protocol, p);
                segment(ui, "Transport", &["TCP", "WebSocket"], &mut form.transport, p);
                if form.transport == 1 {
                    text_field(ui, "Path", &mut form.path, "/ws", p);
                    text_field(ui, "Host header", &mut form.host, "example.com", p);
                }
                toggle_row(ui, "TLS", &mut form.tls, p);
                if form.tls {
                    text_field(ui, "SNI", &mut form.sni, "example.com", p);
                    text_field(ui, "Fingerprint", &mut form.fingerprint, "chrome", p);
                    text_field(ui, "ALPN", &mut form.alpn, "h2,http/1.1", p);
                }
                ui.horizontal(|ui| {
                    let width = (ui.available_width() - 18.0) / 3.0;
                    if ui
                        .add_sized(
                            [width, 42.0],
                            egui::Button::new(label("Save", 15.0, p.on).strong())
                                .fill(p.accent)
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        action = 1;
                    }
                    if ui
                        .add_sized(
                            [width, 42.0],
                            egui::Button::new(label("Cancel", 15.0, p.ink))
                                .fill(p.tint)
                                .rounding(10.0),
                        )
                        .clicked()
                    {
                        action = 2;
                    }
                    if form.editing.is_some()
                        && ui
                            .add_sized(
                                [width, 42.0],
                                egui::Button::new(label("Delete", 15.0, p.ink))
                                    .fill(p.tint)
                                    .rounding(10.0),
                            )
                            .clicked()
                    {
                        action = 3;
                    }
                });
            });
        }
        let editing = self.form.as_ref().and_then(|form| form.editing);
        match action {
            1 => self.save_form(),
            2 => self.form = None,
            3 => {
                if let Some(index) = editing {
                    self.delete_server(index);
                }
            }
            _ => {}
        }
        if self.form.is_some() {
            return;
        }
        let mut picked = None;
        let mut tested = None;
        let mut edit = None;
        for (index, server) in self.state.servers.iter().enumerate() {
            let selected = self.state.selected == index;
            let probe_here = self.probe == Some(index);
            let title = format!("{}\n{}  /  {}", server.name, server.protocol, server.address);
            let row = p
                .card()
                .inner_margin(10.0)
                .fill(if selected { p.tint } else { p.card });
            row.show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    let name_width = (ui.available_width() - 118.0).max(80.0);
                    let button = egui::Button::new(label(title, 15.0, p.ink)).wrap().frame(false);
                    if ui.add_sized([name_width, 44.0], button).clicked() {
                        picked = Some(index);
                    }
                    ui.vertical(|ui| {
                        let latency = if server.latency > 0 {
                            format!("{} ms", server.latency)
                        } else if server.raw.is_empty() {
                            "Sample".to_string()
                        } else {
                            "Not tested".to_string()
                        };
                        ui.label(label(latency, 13.0, if selected { p.ink } else { p.quiet }).strong());
                        if !server.raw.is_empty() {
                            let (rect, response) = ui
                                .allocate_exact_size(Vec2::new(44.0, 22.0), egui::Sense::click());
                            let bolt = if probe_here { p.accent } else { p.quiet };
                            let c = rect.center();
                            let painter = ui.painter();
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    c + Vec2::new(4.0, -10.0),
                                    c + Vec2::new(-5.0, 1.5),
                                    c + Vec2::new(0.5, 1.5),
                                ],
                                bolt,
                                Stroke::NONE,
                            ));
                            painter.add(egui::Shape::convex_polygon(
                                vec![
                                    c + Vec2::new(-3.0, 10.0),
                                    c + Vec2::new(6.0, -1.5),
                                    c + Vec2::new(0.5, -1.5),
                                ],
                                bolt,
                                Stroke::NONE,
                            ));
                            if response.clicked() {
                                tested = Some(index);
                            }
                        }
                    });
                    if !server.raw.is_empty()
                        && ui
                            .add(
                                egui::Button::new(label("Edit", 12.0, p.ink))
                                    .fill(p.card)
                                    .rounding(9.0),
                            )
                            .clicked()
                    {
                        edit = Some(index);
                    }
                });
            });
        }
        if let Some(index) = picked {
            self.state.selected = index;
            self.save();
        }
        if let Some(index) = tested {
            self.test_latency(index);
        }
        if let Some(index) = edit {
            if let Some(server) = self.state.servers.get(index) {
                self.form = Some(Form::from_server(server, index));
                self.notice = None;
            }
        }
        if self.state.servers.is_empty() {
            p.card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.label(label(
                    "No servers yet. Paste a link or add one below.",
                    15.0,
                    p.quiet,
                ));
            });
        }
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("Paste a link", 18.0, p.ink).strong());
            ui.add_sized(
                [ui.available_width(), 41.0],
                egui::TextEdit::singleline(&mut self.input)
                    .hint_text("vless:// or vmess://")
                    .password(true)
                    .char_limit(16384),
            );
            ui.horizontal(|ui| {
                let width = (ui.available_width() - 9.0) * 0.5;
                if ui
                    .add_sized(
                        [width, 43.0],
                        egui::Button::new(label("Paste from clipboard", 14.0, p.ink))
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
                        _ => self.notice = Some("No server link on the clipboard.".into()),
                    }
                }
                if ui
                    .add_sized(
                        [width, 43.0],
                        egui::Button::new(label("Add server", 14.0, p.on).strong())
                            .fill(p.accent)
                            .rounding(10.0),
                    )
                    .clicked()
                {
                    self.add();
                }
            });
            if ui
                .add_sized(
                    [ui.available_width(), 43.0],
                    egui::Button::new(label("Add new server", 14.0, p.ink))
                        .fill(p.tint)
                        .rounding(10.0),
                )
                .clicked()
            {
                self.form = Some(Form::default());
                self.notice = None;
            }
            if let Some(notice) = &self.notice {
                ui.label(label(notice, 13.0, p.quiet));
            }
        });
    }

    fn settings_view(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, p: &Palette) {
        ui.label(label("Settings", 25.0, p.ink).strong());
        let mut theme = self.state.theme;
        let mut scale = self.state.scale;
        let mut ipv6 = self.state.ipv6;
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("APPEARANCE", 12.0, p.quiet).strong());
            segment(ui, "Theme", &["Dark", "Light", "System"], &mut theme, p);
            segment(ui, "UI scale", &UI_SCALE_NAMES, &mut scale, p);
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("NETWORK", 12.0, p.quiet).strong());
            toggle_row(ui, "Allow IPv6", &mut ipv6, p);
            ui.label(label(
                if ipv6 { "IPv6 traffic is allowed through the tunnel." } else { "IPv6 is blocked." },
                12.0,
                p.quiet,
            ));
            ui.label(label(
                "Blocked by default: the tunnel drops IPv6 until you allow it.",
                12.0,
                p.quiet,
            ));
        });
        ui.add_space(3.0);
        p.card().show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(label("ABOUT", 12.0, p.quiet).strong());
            ui.label(label("v2rust 0.1.0", 15.0, p.ink));
            ui.label(label(
                "Core: sing-box (GPLv3). Source and licence: github.com/ahmedbahgat32004/V2rust",
                12.0,
                p.quiet,
            ));
        });
        if theme != self.state.theme {
            self.state.theme = theme;
            self.apply_theme(ctx);
        }
        if scale != self.state.scale {
            self.state.scale = scale;
            self.save();
        }
        if ipv6 != self.state.ipv6 {
            self.state.ipv6 = ipv6;
            self.save();
        }
    }
}
