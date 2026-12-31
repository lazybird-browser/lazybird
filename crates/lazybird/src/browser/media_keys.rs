//! The media keys of the keyboard, for the commands of extensions. While a page has the system's media controls, the
//! engine leaves the keys to that page.

use gpui::{Context, KeyDownEvent, Window};

use super::Browser;
use crate::engine::MediaKey;

impl Browser {
    /// GPUI gives the media keys of Linux by the names of their X11 keysyms. On macOS, it drops them, and
    /// [`macos::listen`] gets them.
    pub(super) fn media_key_down(
        &mut self,
        event: &KeyDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let key = match event.keystroke.key.as_str() {
            "xf86audioplay" | "xf86audiopause" => MediaKey::PlayPause,
            "xf86audionext" => MediaKey::NextTrack,
            "xf86audioprev" => MediaKey::PreviousTrack,
            "xf86audiostop" => MediaKey::Stop,
            _ => return,
        };
        cx.stop_propagation();
        if !event.is_held && !event.keystroke.modifiers.modified() {
            self.press_media_key(key);
        }
    }

    fn press_media_key(&self, key: MediaKey) {
        if let (Some(engine), Some(tab)) = (&self.engine, self.active_tab) {
            engine.press_media_key(tab, key);
        }
    }
}

#[cfg(target_os = "macos")]
pub mod macos {
    use std::ptr::NonNull;

    use futures::{StreamExt as _, channel::mpsc};
    use gpui::App;
    use objc2::{class, msg_send, rc::Retained, runtime::AnyObject};

    use crate::{engine::MediaKey, hub::Hub};

    // From AppKit's NSEvent.h and IOKit's ev_keymap.h.
    const EVENT_TYPE_SYSTEM_DEFINED: usize = 14;
    const SUBTYPE_AUX_CONTROL_BUTTONS: i16 = 8;
    const KEY_IS_DOWN: isize = 0x0a;
    const KEY_TYPE_PLAY: isize = 16;
    const KEY_TYPE_NEXT: isize = 17;
    const KEY_TYPE_PREVIOUS: isize = 18;
    // The keys of Apple's keyboards, which also seek while the user holds them.
    const KEY_TYPE_FAST: isize = 19;
    const KEY_TYPE_REWIND: isize = 20;

    /// Gives the media keys that come to Lazybird while it is the active app to the focused window.
    pub fn listen(cx: &mut App) {
        let (sender, mut keys) = mpsc::unbounded();
        let handler = block2::RcBlock::new(move |event: NonNull<AnyObject>| -> *mut AnyObject {
            // SAFETY: AppKit gives the monitor a live event of the type that it asked for.
            if let Some(key) = unsafe { media_key(event.as_ref()) } {
                sender.unbounded_send(key).ok();
            }
            event.as_ptr()
        });
        // SAFETY: This runs on the main thread, and AppKit copies the handler. The monitor stays until the app quits.
        let monitor: Option<Retained<AnyObject>> = unsafe {
            msg_send![
                class!(NSEvent),
                addLocalMonitorForEventsMatchingMask: 1_u64 << EVENT_TYPE_SYSTEM_DEFINED,
                handler: &*handler
            ]
        };
        if monitor.is_none() {
            log::warn!("Unable to listen for the media keys");
            return;
        }
        // AppKit calls the monitor inside its handling of an event, where GPUI may already be in an update.
        cx.spawn(async move |cx| {
            while let Some(key) = keys.next().await {
                cx.update(|cx| {
                    let window = cx.global::<Hub>().focused_window();
                    if let Some(window) = window {
                        window
                            .update(cx, |browser, _, _| browser.press_media_key(key))
                            .ok();
                    }
                });
            }
        })
        .detach();
    }

    /// # Safety
    ///
    /// `event` must be a live NSEvent of the type `NSEventTypeSystemDefined`.
    unsafe fn media_key(event: &AnyObject) -> Option<MediaKey> {
        // SAFETY: The caller guarantees the type of the event, which has both properties.
        let (subtype, data): (i16, isize) =
            unsafe { (msg_send![event, subtype], msg_send![event, data1]) };
        let is_repeat = data & 1 != 0;
        if subtype != SUBTYPE_AUX_CONTROL_BUTTONS || (data >> 8) & 0xff != KEY_IS_DOWN || is_repeat
        {
            return None;
        }
        match (data >> 16) & 0xffff {
            KEY_TYPE_PLAY => Some(MediaKey::PlayPause),
            KEY_TYPE_NEXT | KEY_TYPE_FAST => Some(MediaKey::NextTrack),
            KEY_TYPE_PREVIOUS | KEY_TYPE_REWIND => Some(MediaKey::PreviousTrack),
            _ => None,
        }
    }

    /// Puts the events of a key press in the app's own queue, as they come from the system.
    pub fn post(key: &str) -> Result<(), String> {
        let key_type = match key {
            "play" => KEY_TYPE_PLAY,
            "next" => KEY_TYPE_FAST,
            "previous" => KEY_TYPE_REWIND,
            _ => return Err(format!("no media key is named {key}")),
        };
        for state in [KEY_IS_DOWN, KEY_IS_DOWN + 1] {
            // SAFETY: These are documented messages of NSEvent and NSApplication, on the main thread.
            unsafe {
                let event: Option<Retained<AnyObject>> = msg_send![
                    class!(NSEvent),
                    otherEventWithType: EVENT_TYPE_SYSTEM_DEFINED,
                    location: objc2_core_foundation::CGPoint::new(0., 0.),
                    modifierFlags: 0_usize,
                    timestamp: 0_f64,
                    windowNumber: 0_isize,
                    context: std::ptr::null::<AnyObject>(),
                    subtype: SUBTYPE_AUX_CONTROL_BUTTONS,
                    data1: (key_type << 16) | (state << 8),
                    data2: -1_isize
                ];
                let event = event.ok_or("AppKit made no event")?;
                let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
                let _: () = msg_send![&app, postEvent: &*event, atStart: false];
            }
        }
        Ok(())
    }
}
