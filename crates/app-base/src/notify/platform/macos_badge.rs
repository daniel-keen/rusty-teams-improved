//! Updates the macOS Dock icon's unread badge via `UNUserNotificationCenter` (for
//! macOS 14+ badge authorization & rendering) and `NSApp.dockTile.badgeLabel`.

use std::ffi::CString;
use std::ptr;
use std::sync::Once;
use std::sync::atomic::{AtomicUsize, Ordering};

use block2::RcBlock;
use objc2::msg_send;
use objc2::rc::autoreleasepool;
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2_foundation::NSError;
use objc2_user_notifications::{UNAuthorizationOptions, UNUserNotificationCenter};

static AUTH_REQUESTED: Once = Once::new();
static LATEST_COUNT: AtomicUsize = AtomicUsize::new(0);

pub struct LauncherBadge {
    last: AtomicUsize,
}

impl LauncherBadge {
    pub fn start(initial: usize) -> Self {
        LATEST_COUNT.store(initial, Ordering::Release);
        request_badge_authorization();
        apply(initial);
        Self {
            last: AtomicUsize::new(initial),
        }
    }

    pub fn set_count(&self, count: usize) {
        LATEST_COUNT.store(count, Ordering::Release);
        if self.last.swap(count, Ordering::AcqRel) == count {
            return;
        }
        apply(count);
    }
}

impl Drop for LauncherBadge {
    fn drop(&mut self) {
        LATEST_COUNT.store(0, Ordering::Release);
        if self.last.load(Ordering::Acquire) != 0 {
            apply(0);
        }
    }
}

fn badge_label(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

/// `UNUserNotificationCenter::currentNotificationCenter()` throws an Objective-C
/// `NSInternalInconsistencyException` when called from an unbundled binary (such as
/// `cargo run` or `cargo test`). Guard on both a `.app` bundle path and a non-nil
/// `NSBundle.mainBundle.bundleIdentifier`.
fn has_app_bundle() -> bool {
    let in_bundle = std::env::current_exe()
        .ok()
        .and_then(|exe| crate::updater::macos_app_bundle(&exe))
        .is_some();
    if !in_bundle {
        return false;
    }
    autoreleasepool(|_| unsafe {
        let Some(ns_bundle) = AnyClass::get(c"NSBundle") else {
            return false;
        };
        let main_bundle: *mut AnyObject = msg_send![ns_bundle, mainBundle];
        if main_bundle.is_null() {
            return false;
        }
        let bundle_id: *mut AnyObject = msg_send![main_bundle, bundleIdentifier];
        !bundle_id.is_null()
    })
}

/// Registers the `.app` bundle with macOS `usernoted` so the app appears in
/// **System Settings → Notifications** with **Badge application icon** enabled.
/// On macOS 15+/26, the Dock suppresses visual badge rendering until `.badge`
/// authorization has been requested and granted.
fn request_badge_authorization() {
    if !has_app_bundle() {
        return;
    }
    AUTH_REQUESTED.call_once(|| {
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let options = UNAuthorizationOptions::Badge
            | UNAuthorizationOptions::Alert
            | UNAuthorizationOptions::Sound;
        let handler = RcBlock::new(|granted: Bool, error: *mut NSError| {
            if !error.is_null() {
                log::warn!("macOS notification badge authorization error");
                return;
            }
            log::info!("macOS notification badge authorization granted={}", granted.as_bool());
            if granted.as_bool() {
                let count = LATEST_COUNT.load(Ordering::Acquire);
                apply_user_notifications_badge(count);
            }
        });
        center.requestAuthorizationWithOptions_completionHandler(options, &handler);
    });
}

fn apply_user_notifications_badge(count: usize) {
    if !has_app_bundle() {
        return;
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    let badge_count = count.min(isize::MAX as usize) as isize;
    let handler = RcBlock::new(|error: *mut NSError| {
        if !error.is_null() {
            log::debug!("UNUserNotificationCenter setBadgeCount failed");
        }
    });
    center.setBadgeCount_withCompletionHandler(badge_count, Some(&handler));
}

fn apply(count: usize) {
    apply_user_notifications_badge(count);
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
            let _: () = msg_send![dock_tile, setShowsApplicationBadge: true];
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
    use super::{badge_label, has_app_bundle};

    #[test]
    fn badge_label_formats_counts_and_clears_on_zero() {
        assert_eq!(badge_label(0), None);
        assert_eq!(badge_label(1), Some("1".to_owned()));
        assert_eq!(badge_label(9), Some("9".to_owned()));
        assert_eq!(badge_label(42), Some("42".to_owned()));
        assert_eq!(badge_label(99), Some("99".to_owned()));
        assert_eq!(badge_label(120), Some("120".to_owned()));
    }

    #[test]
    fn test_binary_is_not_treated_as_app_bundle() {
        assert!(!has_app_bundle());
    }
}
