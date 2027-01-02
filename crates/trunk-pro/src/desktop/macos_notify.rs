//! macOS's notifications (the UserNotifications framework), of which the app has one: a newer release's download.

use std::sync::atomic::{AtomicBool, Ordering};

use block2::{Block, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send};
use objc2_foundation::{NSError, NSObject, NSString};

#[link(name = "UserNotifications", kind = "framework")]
unsafe extern "C" {}

/// Whether what the app is being asked just now (the Apple event it's handling) comes from the system's notifications:
/// a click on one of the app's, for which macOS has the app opened again as a click in the Dock does. (Measured
/// on macOS 27: the reopen's sender is `usernoted` for a notification, the Dock or whoever opened the app otherwise.)
pub fn asked_this() -> bool {
    /// `keySenderPIDAttr`.
    const SENDER: u32 = u32::from_be_bytes(*b"spid");
    // SAFETY: Foundation's classes, and methods of these arguments and results; what there's none of is nil.
    let sender: Option<i32> = unsafe {
        let manager: Retained<NSObject> = msg_send![class!(NSAppleEventManager), sharedAppleEventManager];
        let event: Option<Retained<NSObject>> = msg_send![&manager, currentAppleEvent];
        let pid: Option<Retained<NSObject>> = event.and_then(|e| msg_send![&e, attributeDescriptorForKeyword: SENDER]);
        pid.map(|p| msg_send![&p, int32Value])
    };
    sender.is_some_and(notifies)
}

/// Whether process `pid` is the system's notification service.
fn notifies(pid: i32) -> bool {
    let mut path = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    // SAFETY: a buffer of the length said, which the call fills with the program's path.
    let n = unsafe { libc::proc_pidpath(pid, path.as_mut_ptr().cast(), path.len() as u32) };
    n > 0 && path[..n as usize].ends_with(b"/usernoted")
}

/// `UNAuthorizationOptionAlert`.
const ALERT: usize = 1 << 2;
/// `UNNotificationPresentationOptionList` and `Banner`: shown with the app in front too.
pub const SHOWN: usize = 1 << 3 | 1 << 4;

/// The app's. (Only in the app: macOS ends a program that asks for it without one.)
fn center() -> Retained<NSObject> {
    // SAFETY: a class of the framework linked above, and its method of no arguments.
    unsafe { msg_send![class!(UNUserNotificationCenter), currentNotificationCenter] }
}

/// What's clicked goes to `delegate`, which has to live as long as the process
/// (`userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:`).
pub fn told_to(delegate: &NSObject) {
    // SAFETY: the property takes any object, and asks it what it answers to.
    unsafe { msg_send![&center(), setDelegate: delegate] }
}

/// Show `title` and `text`, and call `shown` once macOS has taken it. The first time, macOS asks the user whether the
/// app may; while it may not, nothing is shown, which is said once.
pub fn show(title: String, text: &'static str, shown: impl Fn() + Send + 'static) {
    static SAID: AtomicBool = AtomicBool::new(false);
    let allowed = RcBlock::new(move |yes: Bool, why: *mut NSError| {
        if yes.as_bool() {
            add(&title, text);
            return shown();
        }
        if !SAID.swap(true, Ordering::Relaxed) {
            // SAFETY: an error, or null, that lives as long as the call.
            match unsafe { why.as_ref() } {
                Some(e) => log::warn!("{title}. macOS didn't show that: {}", e.localizedDescription()),
                None => log::info!("{title}. The app's notifications are off in macOS"),
            }
        }
    });
    // SAFETY: the options, and a block of the arguments the method says, which it copies.
    unsafe { msg_send![&center(), requestAuthorizationWithOptions: ALERT, completionHandler: &*allowed] }
}

/// (From any thread, as all of the framework.)
fn add(title: &str, text: &str) {
    // SAFETY: the framework's classes, made and filled as it says; nothing is kept here.
    unsafe {
        let content: Retained<NSObject> = msg_send![class!(UNMutableNotificationContent), new];
        let _: () = msg_send![&content, setTitle: &*NSString::from_str(title)];
        let _: () = msg_send![&content, setBody: &*NSString::from_str(text)];
        // (By one name: another recorder's here, or an older one still shown, is replaced. No trigger: now.)
        let now: Option<&AnyObject> = None;
        let request: Retained<NSObject> = msg_send![class!(UNNotificationRequest), requestWithIdentifier: &*NSString::from_str("update"), content: &*content, trigger: now];
        let done: Option<&Block<dyn Fn(*mut NSError)>> = None;
        let _: () = msg_send![&center(), addNotificationRequest: &*request, withCompletionHandler: done];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The notification service is told from any other sender, and nothing is being asked outside an event.
    #[test]
    fn a_reopen_from_the_notifications_is_told_from_the_docks() {
        let pid = |name: &str| String::from_utf8(std::process::Command::new("/usr/bin/pgrep").args(["-x", name]).output().unwrap().stdout).unwrap().lines().next().and_then(|p| p.parse::<i32>().ok());
        assert!(!notifies(std::process::id() as i32) && !notifies(-1));
        assert_eq!(pid("Dock").map(notifies), pid("Dock").map(|_| false));
        // (Where somebody is logged in: a build machine may have neither.)
        assert_eq!(pid("usernoted").map(notifies), pid("usernoted").map(|_| true));
        assert!(!asked_this());
    }
}
