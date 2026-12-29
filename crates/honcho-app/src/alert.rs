//! What a notification does outside the window: a sound, a count on the
//! app icon, and the icon asking for attention while the app is behind.

use gpui::Window;

const CHIME: &[u8] = include_bytes!("../../../assets/sounds/notify.wav");

/// The unseen count on the Dock icon; zero takes it off. Only macOS has one.
pub(crate) fn badge(count: usize) {
    if cfg!(test) {
        return;
    }
    #[cfg(target_os = "macos")]
    mac::badge(count);
    #[cfg(not(target_os = "macos"))]
    let _ = count;
}

pub(crate) fn chime() {
    if cfg!(test) {
        return;
    }
    #[cfg(target_os = "macos")]
    mac::chime();
    #[cfg(target_os = "windows")]
    win::chime();
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    linux::chime();
}

/// Bounces the Dock icon, or flashes the taskbar entry, until the app is
/// looked at. `urgent` keeps the Dock icon bouncing instead of once.
pub(crate) fn attention(window: &Window, urgent: bool) {
    if cfg!(test) || window.is_window_active() {
        return;
    }
    #[cfg(target_os = "macos")]
    mac::attention(urgent);
    #[cfg(not(target_os = "macos"))]
    let _ = urgent;
    #[cfg(target_os = "windows")]
    win::attention(window);
    #[cfg(any(target_os = "linux", target_os = "freebsd"))]
    linux::attention(window);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::cell::RefCell;

    use objc2::rc::Retained;
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSRequestUserAttentionType, NSSound};
    use objc2_foundation::{NSData, NSString};

    thread_local! {
        // kept, or it stops as soon as it's dropped
        static SOUND: RefCell<Option<Retained<NSSound>>> = const { RefCell::new(None) };
    }

    pub fn badge(count: usize) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let label = (count > 0).then(|| NSString::from_str(&count.to_string()));
        NSApplication::sharedApplication(mtm)
            .dockTile()
            .setBadgeLabel(label.as_deref());
    }

    pub fn chime() {
        SOUND.with(|s| {
            let mut s = s.borrow_mut();
            if s.is_none() {
                let data = NSData::with_bytes(super::CHIME);
                *s = NSSound::initWithData(NSSound::alloc(), &data);
            }
            if let Some(sound) = s.as_ref() {
                sound.stop();
                sound.play();
            }
        });
    }

    pub fn attention(urgent: bool) {
        let Some(mtm) = MainThreadMarker::new() else {
            return;
        };
        let kind = if urgent {
            NSRequestUserAttentionType::CriticalRequest
        } else {
            NSRequestUserAttentionType::InformationalRequest
        };
        NSApplication::sharedApplication(mtm).requestUserAttention(kind);
    }
}

#[cfg(target_os = "windows")]
mod win {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};
    use windows::Win32::UI::WindowsAndMessaging::{
        FlashWindowEx, FLASHWINFO, FLASHW_TIMERNOFG, FLASHW_TRAY,
    };

    pub fn chime() {
        // the bytes are static, so playing on after this returns is fine
        unsafe {
            let _ = PlaySoundW(
                PCWSTR(super::CHIME.as_ptr().cast()),
                None,
                SND_MEMORY | SND_ASYNC | SND_NODEFAULT,
            );
        }
    }

    pub fn attention(window: &gpui::Window) {
        let Ok(handle) = HasWindowHandle::window_handle(window) else {
            return;
        };
        let RawWindowHandle::Win32(h) = handle.as_raw() else {
            return;
        };
        let info = FLASHWINFO {
            cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
            hwnd: HWND(h.hwnd.get() as *mut _),
            dwFlags: FLASHW_TRAY | FLASHW_TIMERNOFG,
            uCount: 0,
            dwTimeout: 0,
        };
        unsafe {
            let _ = FlashWindowEx(&info);
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "freebsd"))]
mod linux {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    use x11rb::connection::Connection;
    use x11rb::protocol::xproto::{
        AtomEnum, ClientMessageEvent, ConnectionExt, EventMask, CLIENT_MESSAGE_EVENT,
    };

    /// Whichever player the desktop has; there's no sound API to link.
    pub fn chime() {
        std::thread::spawn(|| {
            let path = std::env::temp_dir().join("sql-honcho-notify.wav");
            if std::fs::read(&path).ok().as_deref() != Some(super::CHIME)
                && std::fs::write(&path, super::CHIME).is_err()
            {
                return;
            }
            for (player, args) in [
                ("pw-play", &[][..]),
                ("paplay", &[][..]),
                ("aplay", &["-q"][..]),
            ] {
                if play(player, args, &path) {
                    return;
                }
            }
        });
    }

    fn play(player: &str, args: &[&str], path: &PathBuf) -> bool {
        Command::new(player)
            .args(args)
            .arg(path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success())
    }

    /// Asks the window manager to mark our windows, as `_NET_WM_STATE`
    /// says. gpui's X11 window has no raw handle, so they're found by pid.
    /// Under Wayland there's nothing of ours on the X server to find.
    pub fn attention(_: &gpui::Window) {
        std::thread::spawn(|| {
            let _ = demand_attention();
        });
    }

    fn demand_attention() -> Result<(), Box<dyn std::error::Error>> {
        let (conn, screen) = x11rb::connect(None)?;
        let root = conn.setup().roots[screen].root;
        let atom = |name: &[u8]| -> Result<u32, Box<dyn std::error::Error>> {
            Ok(conn.intern_atom(false, name)?.reply()?.atom)
        };
        let state = atom(b"_NET_WM_STATE")?;
        let attention = atom(b"_NET_WM_STATE_DEMANDS_ATTENTION")?;
        let pid_atom = atom(b"_NET_WM_PID")?;
        let list = conn
            .get_property(
                false,
                root,
                atom(b"_NET_CLIENT_LIST")?,
                AtomEnum::WINDOW,
                0,
                1024,
            )?
            .reply()?;
        let me = std::process::id();
        for id in list.value32().into_iter().flatten() {
            let pid = conn
                .get_property(false, id, pid_atom, AtomEnum::CARDINAL, 0, 1)?
                .reply()?;
            if pid.value32().and_then(|mut v| v.next()) != Some(me) {
                continue;
            }
            const ADD: u32 = 1;
            let event = ClientMessageEvent {
                response_type: CLIENT_MESSAGE_EVENT,
                format: 32,
                sequence: 0,
                window: id,
                type_: state,
                data: [ADD, attention, 0, 1, 0].into(),
            };
            conn.send_event(
                false,
                root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?;
        }
        conn.flush()?;
        Ok(())
    }
}
