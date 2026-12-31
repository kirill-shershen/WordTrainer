//! "Add to WordTrainer" in the menu of selected text in other apps (macOS Services).

use std::sync::OnceLock;

use objc2::{define_class, msg_send, rc::Retained, runtime::AnyObject, AnyThread, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSPasteboard, NSPasteboardTypeString, NSUpdateDynamicServices};
use objc2_foundation::{ns_string, NSDictionary, NSMutableDictionary, NSNumber, NSObject, NSString, NSUserDefaults};
use tauri::AppHandle;

use crate::system;

static APP: OnceLock<AppHandle> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no rules for subclasses, and the class has no Drop.
    #[unsafe(super(NSObject))]
    struct Provider;

    impl Provider {
        // The name comes from NSMessage in Info.plist.
        #[unsafe(method(addWord:userData:error:))]
        fn add_word(&self, board: &NSPasteboard, _data: *mut AnyObject, _error: *mut *mut AnyObject) {
            let text = board.stringForType(unsafe { NSPasteboardTypeString });
            if let (Some(app), Some(text)) = (APP.get(), text) {
                system::add_selected(app, &text.to_string());
            }
        }
    }
);

/// Starts to receive words and shows the menu item.
pub fn start(app: &AppHandle) {
    let Some(main) = MainThreadMarker::new() else { return };
    let _ = APP.set(app.clone());
    let provider: Retained<Provider> = unsafe { msg_send![Provider::alloc(), init] };
    unsafe { NSApplication::sharedApplication(main).setServicesProvider(Some(&provider)) };
    std::mem::forget(provider); // AppKit does not keep it.
    show_item(app, true);
}

/// Hides the menu item: without this, macOS shows it even when the app is closed.
pub fn stop() {
    if let Some(app) = APP.get() {
        show_item(app, false);
    }
}

/// ponytail: there is no public way to hide an item (`NSSetShowsServicesMenuItem` does nothing on
/// macOS 26), so we write the same setting as System Settings → Keyboard → Services.
/// If it stops working, the item is just always visible, and a click starts the app.
fn show_item(app: &AppHandle, on: bool) {
    let Some(settings) = NSUserDefaults::initWithSuiteName(NSUserDefaults::alloc(), Some(ns_string!("pbs"))) else {
        return;
    };
    let list = ns_string!("NSServicesStatus");
    // The names come from Info.plist.
    let item = &*NSString::from_str(&format!("{} - Add to WordTrainer - addWord", app.config().identifier));
    let copy = |d: Option<Retained<NSDictionary<NSString, AnyObject>>>| match d {
        Some(d) => NSMutableDictionary::dictionaryWithDictionary(&d),
        None => NSMutableDictionary::new(),
    };
    let services = copy(settings.dictionaryForKey(list));
    // Other values stay, for example a keyboard shortcut that the user set for the item.
    let ours = copy(
        services
            .objectForKey(item)
            .and_then(|o| o.downcast::<NSDictionary>().ok())
            .map(|d| unsafe { Retained::cast_unchecked(d) }),
    );
    let no = NSNumber::new_bool(false);
    let nowhere = NSDictionary::from_slices(&[ns_string!("ContextMenu"), ns_string!("ServicesMenu")], &[&*no, &*no]);
    let hidden: [(&NSString, &AnyObject); 3] = [
        (ns_string!("enabled_context_menu"), &no),
        (ns_string!("enabled_services_menu"), &no),
        (ns_string!("presentation_modes"), &nowhere),
    ];
    for (key, value) in hidden {
        if on {
            ours.removeObjectForKey(key);
        } else {
            ours.insert(key, value);
        }
    }
    if ours.count() == 0 {
        services.removeObjectForKey(item);
    } else {
        services.insert(item, &ours);
    }
    unsafe { settings.setObject_forKey(Some(&services), list) };
    settings.synchronize();
    NSUpdateDynamicServices();
}
