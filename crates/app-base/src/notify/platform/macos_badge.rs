//! Updates the macOS Dock icon's unread badge via `NSApplication.sharedApplication.dockTile.badgeLabel`.

use std::ffi::CString;
use std::ptr;
use std::sync::atomic::{AtomicUsize, Ordering};

use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::msg_send;

pub struct LauncherBadge {
    last: AtomicUsize,
}

impl LauncherBadge {
    pub fn start(initial: usize) -> Self {
        apply(initial);
        Self {
            last: AtomicUsize::new(initial),
        }
    }

    pub fn set_count(&self, count: usize) {
        if self.last.swap(count, Ordering::AcqRel) == count {
            return;
        }
        apply(count);
    }
}

impl Drop for LauncherBadge {
    fn drop(&mut self) {
        if self.last.load(Ordering::Acquire) != 0 {
            apply(0);
        }
    }
}

fn badge_label(count: usize) -> Option<String> {
    match count {
        0 => None,
        1..=99 => Some(count.to_string()),
        _ => Some("99+".to_owned()),
    }
}

fn apply(count: usize) {
    let label = badge_label(count);
    autoreleasepool(|_| {
        // SAFETY: Guarded to run only on the AppKit main thread with null checks on
        // `NSApplication.sharedApplication` and its `dockTile`. `setBadgeLabel:` copies
        // the autoreleased `NSString` (or clears the badge when passed `nil`).
        unsafe {
            let Some(ns_thread) = AnyClass::get(c"NSThread") else {
                return;
            };
            let is_main: bool = msg_send![ns_thread, isMainThread];
            if !is_main {
                return;
            }
            let Some(ns_app) = AnyClass::get(c"NSApplication") else {
                return;
            };
            let app: *mut AnyObject = msg_send![ns_app, sharedApplication];
            if app.is_null() {
                return;
            }
            let dock_tile: *mut AnyObject = msg_send![app, dockTile];
            if dock_tile.is_null() {
                return;
            }
            let ns_label: *mut AnyObject = match label.and_then(|text| CString::new(text).ok()) {
                Some(cstr) => {
                    let Some(ns_string) = AnyClass::get(c"NSString") else {
                        return;
                    };
                    msg_send![ns_string, stringWithUTF8String: cstr.as_ptr()]
                }
                None => ptr::null_mut(),
            };
            let _: () = msg_send![dock_tile, setBadgeLabel: ns_label];
            let _: () = msg_send![dock_tile, display];
        }
    });
}

#[cfg(test)]
mod tests {
    use super::badge_label;

    #[test]
    fn badge_label_formats_counts_and_clears_on_zero() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1), Some("1".to_owned()));
        assert_eq!(badge_label(9), Some("9".to_owned()));
        assert_eq!(badge_label(42), Some("42".to_owned()));
        assert_eq!(badge_label(99), Some("99".to_owned()));
        assert_eq!(badge_label(100), Some("99+".to_owned()));
        assert_eq!(badge_label(250), Some("99+".to_owned()));
    }
}
