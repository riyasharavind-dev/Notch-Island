use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager};
use windows::Win32::Foundation::POINT;
use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

const VK_LBUTTON: i32 = 0x01;
const VK_RBUTTON: i32 = 0x02;
const POLL_INTERVAL_MS: u64 = 24;

#[derive(Clone, Copy, Debug)]
pub struct InteractiveRegion {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub dismissible: bool,
}

impl Default for InteractiveRegion {
    fn default() -> Self {
        Self {
            x: 205.0,
            y: 4.0,
            width: 30.0,
            height: 30.0,
            dismissible: false,
        }
    }
}

pub struct WindowInteractionState {
    region: Arc<Mutex<InteractiveRegion>>,
}

impl WindowInteractionState {
    pub fn new() -> Self {
        Self {
            region: Arc::new(Mutex::new(InteractiveRegion::default())),
        }
    }

    pub fn update_region(&self, next: InteractiveRegion) {
        if let Ok(mut guard) = self.region.lock() {
            *guard = next;
        }
    }

    pub fn region_handle(&self) -> Arc<Mutex<InteractiveRegion>> {
        Arc::clone(&self.region)
    }
}

pub fn start_cursor_hit_test(app: AppHandle, region_handle: Arc<Mutex<InteractiveRegion>>) {
    thread::Builder::new()
        .name("cursor-hit-test".to_string())
        .spawn(move || {
            let mut prev_inside: Option<bool> = None;
            let mut prev_dismissible = false;
            let mut prev_l_down = false;
            let mut prev_r_down = false;

            loop {
                thread::sleep(Duration::from_millis(POLL_INTERVAL_MS));

                let Some(window) = app.get_webview_window("main") else {
                    continue;
                };

                let region = match region_handle.lock() {
                    Ok(g) => *g,
                    Err(_) => continue,
                };

                let mut pt = POINT::default();
                let cursor_ok = unsafe { GetCursorPos(&mut pt).is_ok() };
                let Ok(win_pos) = window.outer_position() else {
                    continue;
                };

                let inside = if cursor_ok && region.width > 0.0 && region.height > 0.0 {
                    let rx = f64::from(win_pos.x) + region.x;
                    let ry = f64::from(win_pos.y) + region.y;
                    let px = f64::from(pt.x);
                    let py = f64::from(pt.y);
                    px >= rx && px <= rx + region.width && py >= ry && py <= ry + region.height
                } else {
                    false
                };

                if prev_inside != Some(inside) {
                    let _ = window.set_ignore_cursor_events(!inside);
                    prev_inside = Some(inside);
                }

                let l_down = unsafe { (GetAsyncKeyState(VK_LBUTTON) as u16 & 0x8000) != 0 };
                let r_down = unsafe { (GetAsyncKeyState(VK_RBUTTON) as u16 & 0x8000) != 0 };

                if region.dismissible && !prev_dismissible {
                    // Reset edge detection when a dismissible panel just opened.
                    prev_l_down = l_down;
                    prev_r_down = r_down;
                    prev_dismissible = true;
                    continue;
                }

                if region.dismissible {
                    let l_pressed = l_down && !prev_l_down;
                    let r_pressed = r_down && !prev_r_down;
                    if !inside && (l_pressed || r_pressed) {
                        let _ = app.emit("outside-click", ());
                    }
                }

                prev_dismissible = region.dismissible;
                prev_l_down = l_down;
                prev_r_down = r_down;
            }
        })
        .ok();
}
