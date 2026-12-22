//! The native accessibility adapters share the render thread's AccessKit tree.
//! Their callbacks queue actions so they never re-enter the live document.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use accesskit::{ActionHandler, ActionRequest, ActivationHandler, TreeUpdate};
use solite::Instance;

struct Mailbox {
    active: bool,
    sampled: Option<Instant>,
    document_revision: Option<u64>,
    revision: u64,
    tree: Option<TreeUpdate>,
    actions: Vec<ActionRequest>,
}

static MAILBOX: Mutex<Mailbox> = Mutex::new(Mailbox {
    active: false,
    sampled: None,
    document_revision: None,
    revision: 0,
    tree: None,
    actions: Vec::new(),
});

pub(crate) struct Activate;
impl ActivationHandler for Activate {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        let mut mailbox = MAILBOX.lock().unwrap();
        mailbox.active = true;
        mailbox.document_revision = None;
        mailbox.sampled = None;
        mailbox.tree.clone()
    }
}

pub(crate) struct QueueAction;
impl ActionHandler for QueueAction {
    fn do_action(&mut self, action: ActionRequest) {
        MAILBOX.lock().unwrap().actions.push(action);
    }
}

pub(crate) fn reset() {
    let mut mailbox = MAILBOX.lock().unwrap();
    mailbox.tree = None;
    mailbox.document_revision = None;
    mailbox.sampled = None;
    mailbox.actions.clear();
}

pub(crate) fn drain(instance: &mut Instance) {
    let actions = std::mem::take(&mut MAILBOX.lock().unwrap().actions);
    for action in actions {
        instance.perform_accessibility_action(&action);
    }
}

pub(crate) fn publish(instance: &Instance) {
    let revision = instance.document_revision();
    {
        let mut mailbox = MAILBOX.lock().unwrap();
        if !mailbox.active
            || mailbox.document_revision == Some(revision)
            || mailbox
                .sampled
                .is_some_and(|last| last.elapsed() < Duration::from_millis(60))
        {
            return;
        }
        mailbox.sampled = Some(Instant::now());
        mailbox.document_revision = Some(revision);
    }
    let mut tree = instance.accessibility_tree();
    // The DOM walker visits nodes in document order and emits an unordered map.
    // Canonicalize the update so an unchanged tree can be reused.
    tree.nodes.sort_by_key(|(id, _)| id.0);
    let mut mailbox = MAILBOX.lock().unwrap();
    if mailbox.active
        && mailbox.document_revision == Some(revision)
        && mailbox.tree.as_ref() != Some(&tree)
    {
        mailbox.tree = Some(tree);
        mailbox.revision += 1;
    }
}

pub(crate) fn update(revision: &mut u64, apply: impl FnOnce(TreeUpdate)) {
    let update = {
        let mailbox = MAILBOX.lock().unwrap();
        if mailbox.revision == *revision {
            return;
        }
        *revision = mailbox.revision;
        mailbox.tree.clone()
    };
    if let Some(tree) = update {
        apply(tree);
    }
}

#[cfg(target_os = "ios")]
pub struct IosAccessibility {
    adapter: accesskit_ios::SubclassingAdapter,
    revision: u64,
}

#[cfg(target_os = "ios")]
struct Deactivate;
#[cfg(target_os = "ios")]
impl accesskit::DeactivationHandler for Deactivate {
    fn deactivate_accessibility(&mut self) {
        let mut mailbox = MAILBOX.lock().unwrap();
        mailbox.active = false;
        mailbox.tree = None;
        mailbox.document_revision = None;
        mailbox.sampled = None;
        mailbox.actions.clear();
    }
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn solite_mobile_accessibility_attach(
    view: *mut std::ffi::c_void,
) -> *mut IosAccessibility {
    let adapter =
        unsafe { accesskit_ios::SubclassingAdapter::new(view, Activate, QueueAction, Deactivate) };
    Box::into_raw(Box::new(IosAccessibility {
        adapter,
        revision: 0,
    }))
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn solite_mobile_accessibility_update(handle: *mut IosAccessibility) {
    let handle = unsafe { &mut *handle };
    update(&mut handle.revision, |tree| {
        if let Some(events) = handle.adapter.update_if_active(|| tree) {
            events.raise();
        }
    });
}

#[cfg(target_os = "ios")]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn solite_mobile_accessibility_detach(handle: *mut IosAccessibility) {
    drop(unsafe { Box::from_raw(handle) });
}

#[cfg(target_os = "android")]
pub(crate) struct AndroidAccessibility {
    pub adapter: accesskit_android::InjectingAdapter,
    pub revision: u64,
}
