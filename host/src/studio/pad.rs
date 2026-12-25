// Gamepads, through XInput.
use std::time::{Duration, Instant};

use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::Input::XboxController::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::play::{PAD, PADS};

#[derive(Default)]
pub struct Pads {
    // Asking for a pad that isn't there is slow, so that is done now and then.
    missing: [Option<Instant>; PADS],
}

impl Pads {
    // The keys that are down, by their names in PAD. None while another program is in front.
    pub fn down(&mut self) -> Vec<&'static str> {
        let mut out = Vec::new();
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(GetForegroundWindow(), &mut process);
            if process != GetCurrentProcessId() {
                return out;
            }
            for (i, names) in PAD.iter().enumerate() {
                if self.missing[i].is_some_and(|t| t.elapsed() < Duration::from_secs(2)) {
                    continue;
                }
                let mut s: XINPUT_STATE = std::mem::zeroed();
                self.missing[i] = if XInputGetState(i as u32, &mut s) == 0 { None } else { Some(Instant::now()) };
                if self.missing[i].is_some() {
                    continue;
                }
                let g = s.Gamepad;
                const FAR: i16 = 12000; // of 32767
                let on = |b| g.wButtons & b != 0;
                // In the order of PAD.
                let down = [
                    on(XINPUT_GAMEPAD_DPAD_LEFT) || g.sThumbLX < -FAR, on(XINPUT_GAMEPAD_DPAD_RIGHT) || g.sThumbLX > FAR,
                    on(XINPUT_GAMEPAD_DPAD_UP) || g.sThumbLY > FAR, on(XINPUT_GAMEPAD_DPAD_DOWN) || g.sThumbLY < -FAR,
                    on(XINPUT_GAMEPAD_A), on(XINPUT_GAMEPAD_B), on(XINPUT_GAMEPAD_X) || g.bRightTrigger > 100, on(XINPUT_GAMEPAD_Y),
                    on(XINPUT_GAMEPAD_RIGHT_SHOULDER), on(XINPUT_GAMEPAD_LEFT_SHOULDER), on(XINPUT_GAMEPAD_START), on(XINPUT_GAMEPAD_BACK),
                ];
                out.extend(names.iter().zip(down).filter(|n| n.1).map(|n| *n.0));
            }
        }
        out
    }
}
