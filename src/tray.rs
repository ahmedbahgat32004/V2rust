//! System tray icon: the app's home while the window is closed.
//! Built defensively. If the tray cannot be created the app says so and the
//! window then closes for real, so a machine can never end up with a running
//! app that has no window and no tray icon to bring it back.

use eframe::egui;
use std::sync::Mutex;

#[derive(Clone, Copy, PartialEq)]
pub enum TrayAction {
    Show,
    Toggle,
    Quit,
}

/// Menu ids, kept here so the event thread can recognise a click without
/// holding a lock on the tray itself.
static IDS: Mutex<Option<(tray_icon::menu::MenuId, tray_icon::menu::MenuId, tray_icon::menu::MenuId)>> =
    Mutex::new(None);

/// Actions waiting for the next frame. The tray thread never touches app state;
/// it only queues and wakes the UI.
static PENDING: Mutex<Vec<TrayAction>> = Mutex::new(Vec::new());

pub fn push(action: TrayAction) {
    if let Ok(mut q) = PENDING.lock() {
        if q.len() < 32 {
            q.push(action);
        }
    }
}

pub fn take_actions() -> Vec<TrayAction> {
    PENDING.lock().map(|mut q| std::mem::take(&mut *q)).unwrap_or_default()
}

/// Ask for the window, from anywhere: queue it and show the OS window now, so
/// the restore does not depend on a frame being painted.
pub fn request_show() {
    push(TrayAction::Show);
    crate::win::show_main_window();
}

/// Owns the tray event receivers for the life of the process. Blocking on the
/// channels is what makes a click or a menu item act immediately instead of
/// waiting for a repaint that may never come while the window is hidden.
pub fn spawn_event_thread(ctx: egui::Context) {
    // One blocking loop per channel. tray-icon has a receiver for the icon's
    // events and another for the menu's, and no way to wait on both, so this
    // used to wait 250 ms on one and look at the other: a thread waking four
    // times a second to find nothing, for the life of the process, which is
    // exactly what keeps an idle app out of its lowest power state. A thread
    // asleep on a channel costs nothing until a click arrives.
    {
        let ctx = ctx.clone();
        v2rayrust::cpuprof::spawn_named("tray", move || loop {
            let Ok(ev) = tray_icon::TrayIconEvent::receiver().recv() else {
                return;
            };
            match ev {
                tray_icon::TrayIconEvent::Click {
                    button: tray_icon::MouseButton::Left,
                    button_state: tray_icon::MouseButtonState::Up,
                    ..
                }
                | tray_icon::TrayIconEvent::DoubleClick { .. } => {
                    request_show();
                    v2rayrust::wakes::request_now_if(true, "tray");
                    ctx.request_repaint();
                }
                _ => {}
            }
        });
    }
    v2rayrust::cpuprof::spawn_named("tray-menu", move || loop {
        let Ok(ev) = tray_icon::menu::MenuEvent::receiver().recv() else {
            return;
        };
        let ids = IDS.lock().ok().and_then(|g| g.clone());
        let Some((show, toggle, quit)) = ids else { continue };
        if ev.id == show {
            request_show();
        } else if ev.id == toggle {
            push(TrayAction::Toggle);
        } else if ev.id == quit {
            push(TrayAction::Quit);
        }
        v2rayrust::wakes::request_now_if(true, "tray");
        ctx.request_repaint();
    });
}

pub struct Tray {
    icon: tray_icon::TrayIcon,
    toggle_item: tray_icon::menu::MenuItem,
    state: Option<bool>,
}

/// 32x32 tray icon: a disc in the state colour with the app's V on it.
/// Green when the tunnel is up, red when it is not, so the tray tells the
/// state without opening the menu.
pub fn state_icon(connected: bool) -> Option<tray_icon::Icon> {
    const S: i32 = 32;
    let (r, g, b) = if connected {
        (0x22u8, 0xc5u8, 0x5eu8)
    } else {
        (0xefu8, 0x44u8, 0x44u8)
    };
    let c = (S as f32 - 1.0) / 2.0;
    let mut px = vec![0u8; (S * S * 4) as usize];
    for y in 0..S {
        for x in 0..S {
            let dx = x as f32 - c;
            let dy = y as f32 - c;
            let d = (dx * dx + dy * dy).sqrt();
            let a = ((15.0 - d).clamp(0.0, 1.0) * 255.0) as u8;
            if a == 0 {
                continue;
            }
            // the V: two arms meeting at the bottom centre
            let t = (y as f32 - 9.0) / 14.0;
            let on_v = (0.0..=1.0).contains(&t)
                && ((x as f32 - (11.0 + 5.0 * t)).abs() < 1.7
                    || (x as f32 - (21.0 - 5.0 * t)).abs() < 1.7);
            let i = ((y * S + x) * 4) as usize;
            if on_v {
                px[i] = 255;
                px[i + 1] = 255;
                px[i + 2] = 255;
            } else {
                px[i] = r;
                px[i + 1] = g;
                px[i + 2] = b;
            }
            px[i + 3] = a;
        }
    }
    tray_icon::Icon::from_rgba(px, S as u32, S as u32).ok()
}

pub fn create() -> Option<Tray> {
    use tray_icon::menu::{Menu, MenuItem, PredefinedMenuItem};

    let menu = Menu::new();
    let show = MenuItem::new("Open V2RayRust", true, None);
    let toggle = MenuItem::new("Connect", true, None);
    let quit = MenuItem::new("Quit and restore network", true, None);
    menu.append(&show).ok()?;
    menu.append(&toggle).ok()?;
    menu.append(&PredefinedMenuItem::separator()).ok()?;
    menu.append(&quit).ok()?;

    let mut b = tray_icon::TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        // left click restores the window, right click opens the menu. Without
        // this the platform shows the menu on a left click too, and the window
        // never comes back.
        .with_menu_on_left_click(false)
        .with_tooltip("V2RayRust - not connected");
    if let Some(ic) = state_icon(false) {
        b = b.with_icon(ic);
    }
    let ti = b.build().ok()?;

    if let Ok(mut g) = IDS.lock() {
        *g = Some((show.id().clone(), toggle.id().clone(), quit.id().clone()));
    }

    Some(Tray {
        icon: ti,
        toggle_item: toggle,
        state: Some(false),
    })
}

impl Tray {
    /// Keep the icon, tooltip and Connect/Disconnect label in step with the
    /// tunnel. Cheap enough to call every frame; it only acts on a change.
    pub fn set_state(&mut self, connected: bool, label: &str) {
        if self.state == Some(connected) {
            return;
        }
        self.state = Some(connected);
        if let Some(ic) = state_icon(connected) {
            let _ = self.icon.set_icon(Some(ic));
        }
        let _ = self
            .icon
            .set_tooltip(Some(format!("V2RayRust - {label}")));
        self.toggle_item
            .set_text(if connected { "Disconnect" } else { "Connect" });
    }

    /// Take the icon out of the notification area. Called on every exit path
    /// so a stopped app never leaves a tray icon behind.
    pub fn remove(&mut self) {
        let _ = self.icon.set_visible(false);
    }

}

/// Bring the window back exactly as it was left.
pub fn show(ctx: &egui::Context) {
    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
}
