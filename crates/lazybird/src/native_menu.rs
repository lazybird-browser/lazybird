//! On macOS, the menus that open at the pointer, such as the page's context menu, are AppKit's menus, as in Ladybird's
//! and Firefox's Mac frontends.
//!
//! AppKit tracks a menu in a run loop of its own until the menu closes. GPUI's foreground tasks run as blocks of the main
//! dispatch queue, and the main queue runs no other block while one is running. So the menu opens from a block of the
//! main run loop instead. Then GPUI keeps running while the menu is open, as it does while the user resizes a window.

use std::{
    cell::{Cell, RefCell},
    ffi::{CString, c_void},
    ptr,
    rc::Rc,
    sync::Arc,
};

use futures::channel::oneshot;
use gpui::{Image, Modifiers, Pixels, Point, SharedString, Window};
use objc2::{
    AnyThread, DefinedClass, class, define_class, msg_send,
    rc::Retained,
    runtime::{AnyObject, Bool, NSObject},
    sel,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

// NSControlStateValue
const STATE_ON: isize = 1;
const STATE_OFF: isize = 0;

/// The longer side of an item's image, in points.
const IMAGE_SIZE: f64 = 16.;

unsafe extern "C" {
    static NSRunLoopCommonModes: &'static AnyObject;
    fn CFRunLoopGetMain() -> *mut c_void;
    fn CFRunLoopWakeUp(run_loop: *mut c_void);
}

#[derive(PartialEq)]
pub enum MenuItem {
    /// The menu reports `index` when the user chooses the item.
    Action {
        title: SharedString,
        enabled: bool,
        checked: bool,
        image: Option<Arc<Image>>,
        index: usize,
    },
    Submenu {
        title: SharedString,
        image: Option<Arc<Image>>,
        items: Vec<MenuItem>,
    },
    Header(SharedString),
    Separator,
}

impl MenuItem {
    fn image(&self) -> Option<&Arc<Image>> {
        match self {
            Self::Action { image, .. } | Self::Submenu { image, .. } => image.as_ref(),
            Self::Header(_) | Self::Separator => None,
        }
    }

    fn differs_at_most_in_images(&self, other: &Self) -> bool {
        match (self, other) {
            (
                Self::Action {
                    title,
                    enabled,
                    checked,
                    image: _,
                    index,
                },
                Self::Action {
                    title: other_title,
                    enabled: other_enabled,
                    checked: other_checked,
                    image: _,
                    index: other_index,
                },
            ) => {
                (title, enabled, checked, index)
                    == (other_title, other_enabled, other_checked, other_index)
            }
            (
                Self::Submenu { title, items, .. },
                Self::Submenu {
                    title: other_title,
                    items: other_items,
                    ..
                },
            ) => title == other_title && all_differ_at_most_in_images(items, other_items),
            _ => self == other,
        }
    }
}

fn all_differ_at_most_in_images(items: &[MenuItem], others: &[MenuItem]) -> bool {
    items.len() == others.len()
        && items
            .iter()
            .zip(others)
            .all(|(item, other)| item.differs_at_most_in_images(other))
}

define_class!(
    // SAFETY: NSObject has no requirements for subclasses, and this class does not implement `Drop`.
    #[unsafe(super(NSObject))]
    #[name = "LazybirdMenuTarget"]
    #[ivars = Cell<Option<isize>>]
    struct MenuTarget;

    impl MenuTarget {
        #[unsafe(method(chooseItem:))]
        fn choose_item(&self, item: &AnyObject) {
            // SAFETY: Only the menu's items have this action, and each sends itself.
            let tag: isize = unsafe { msg_send![item, tag] };
            self.ivars().set(Some(tag));
        }
    }
);

impl MenuTarget {
    fn new() -> Retained<Self> {
        let this = Self::alloc().set_ivars(Cell::new(None));
        // SAFETY: NSObject's `init` takes no arguments.
        unsafe { msg_send![super(this), init] }
    }
}

/// The modifier keys that the user holds now. GPUI hears of no change to them while AppKit tracks a menu, so
/// `Window::modifiers` can be out of date when the user chose an item.
pub fn held_modifiers() -> Option<Modifiers> {
    // SAFETY: The class method takes no arguments and returns NSEventModifierFlags.
    let flags: usize = unsafe { msg_send![class!(NSEvent), modifierFlags] };
    Some(Modifiers {
        shift: flags & (1 << 17) != 0,
        control: flags & (1 << 18) != 0,
        alt: flags & (1 << 19) != 0,
        platform: flags & (1 << 20) != 0,
        function: flags & (1 << 23) != 0,
    })
}

/// The menu closes when this is dropped.
pub struct NativeMenu {
    menu: Retained<AnyObject>,
    items: Vec<MenuItem>,
    target: Retained<MenuTarget>,
    closed: Rc<Cell<bool>>,
}

impl NativeMenu {
    /// Opens the menu with its top left corner at `position`, in window coordinates. The receiver gets the `index` of
    /// the chosen item, or `None` when the menu closes without a choice. Returns `None` when the window has no AppKit
    /// view.
    pub fn show(
        window: &Window,
        items: Vec<MenuItem>,
        position: Point<Pixels>,
        is_dark: bool,
    ) -> Option<(Self, oneshot::Receiver<Option<usize>>)> {
        let handle = HasWindowHandle::window_handle(window).ok()?;
        let RawWindowHandle::AppKit(handle) = handle.as_raw() else {
            return None;
        };
        // SAFETY: The pointer is the window's live NSView.
        let view = unsafe { Retained::retain(handle.ns_view.as_ptr().cast::<AnyObject>()) }?;
        let target = MenuTarget::new();
        // SAFETY: Windows exist only on the main thread, so this code runs there. The view is live.
        let (menu, location) = unsafe {
            let menu = build_menu(&items, &target);
            let appearance_name = ns_string(if is_dark {
                "NSAppearanceNameDarkAqua"
            } else {
                "NSAppearanceNameAqua"
            });
            let appearance: *mut AnyObject =
                msg_send![class!(NSAppearance), appearanceNamed: &*appearance_name];
            let _: () = msg_send![&*menu, setAppearance: appearance];
            // AppKit adds the Services and Writing Tools items for the focused text input of the window. The menu is
            // not about that input.
            let _: () = msg_send![&*menu, setAllowsContextMenuPlugIns: false];
            let writing_tools: Bool = msg_send![
                &*menu,
                respondsToSelector: sel!(setAutomaticallyInsertsWritingToolsItems:)
            ];
            if writing_tools.as_bool() {
                let _: () = msg_send![&*menu, setAutomaticallyInsertsWritingToolsItems: false];
            }
            (menu, location_in_view(&view, position))
        };

        let (sender, receiver) = oneshot::channel();
        let sender = RefCell::new(Some(sender));
        let closed = Rc::new(Cell::new(false));
        let block = block2::RcBlock::new({
            let menu = menu.clone();
            let closed = closed.clone();
            let target = target.clone();
            move || {
                let Some(sender) = sender.borrow_mut().take() else {
                    return;
                };
                if !closed.get() {
                    // SAFETY: The block runs on the main thread. The menu and the view are live while the block holds
                    // them, and the target is live while the block holds it.
                    let _: Bool = unsafe {
                        msg_send![
                            &*menu,
                            popUpMenuPositioningItem: ptr::null::<AnyObject>(),
                            atLocation: location,
                            inView: &*view
                        ]
                    };
                }
                let chosen = target
                    .ivars()
                    .get()
                    .and_then(|tag| usize::try_from(tag).ok());
                sender.send(chosen).ok();
            }
        });
        // SAFETY: This runs on the main thread. The run loop copies the block. `NSRunLoopCommonModes` is a constant
        // string.
        unsafe {
            let run_loop: *mut AnyObject = msg_send![class!(NSRunLoop), mainRunLoop];
            let modes: *mut AnyObject =
                msg_send![class!(NSArray), arrayWithObject: NSRunLoopCommonModes];
            let _: () = msg_send![run_loop, performInModes: modes, block: &*block];
            CFRunLoopWakeUp(CFRunLoopGetMain());
        }
        let menu = Self {
            menu,
            items,
            target,
            closed,
        };
        Some((menu, receiver))
    }

    /// Changes the items of the open menu. New images join the items that show already, and an open submenu stays open.
    /// The items at either end that stay the same are left alone, so a submenu that
    /// is open there stays open. Returns `false`, and changes nothing, when the user already chose an item: its index is
    /// that of the old items.
    pub fn update(&mut self, items: Vec<MenuItem>) -> bool {
        if self.target.ivars().get().is_some() {
            return false;
        }
        if all_differ_at_most_in_images(&self.items, &items) {
            // SAFETY: This runs on the main thread, where the menu was made. Its items are those of `self.items`, which
            // `items` are too, apart from their images.
            unsafe { update_images(&self.menu, &self.items, &items) };
            self.items = items;
            return true;
        }
        let same_at_start = self
            .items
            .iter()
            .zip(&items)
            .take_while(|(old, new)| old == new)
            .count();
        let same_at_end = self.items[same_at_start..]
            .iter()
            .rev()
            .zip(items[same_at_start..].iter().rev())
            .take_while(|(old, new)| old == new)
            .count();
        // SAFETY: This runs on the main thread, where the menu was made. Its items are those of `self.items`.
        unsafe {
            for _ in same_at_start..self.items.len() - same_at_end {
                let _: () = msg_send![&*self.menu, removeItemAtIndex: same_at_start as isize];
            }
            let new_items = &items[same_at_start..items.len() - same_at_end];
            for (index, item) in (same_at_start..).zip(new_items) {
                let item = build_item(item, &self.target);
                let _: () = msg_send![&*self.menu, insertItem: &*item, atIndex: index as isize];
            }
        }
        self.items = items;
        true
    }
}

impl Drop for NativeMenu {
    fn drop(&mut self) {
        if !self.closed.replace(true) {
            // SAFETY: This runs on the main thread, where the menu was made. A menu that is not open ignores this.
            unsafe {
                let _: () = msg_send![&*self.menu, cancelTrackingWithoutAnimation];
            }
        }
    }
}

/// # Safety
///
/// The caller must be on the main thread.
unsafe fn build_menu(items: &[MenuItem], target: &MenuTarget) -> Retained<AnyObject> {
    // SAFETY: The caller is on the main thread. Each message matches its AppKit method. The menu keeps its items.
    unsafe {
        let menu: *mut AnyObject = msg_send![class!(NSMenu), alloc];
        let menu: *mut AnyObject = msg_send![menu, initWithTitle: &*ns_string("")];
        let menu = Retained::from_raw(menu).expect("a new NSMenu");
        // Without this, AppKit enables each item by whether its target answers its action.
        let _: () = msg_send![&*menu, setAutoenablesItems: false];
        for item in items {
            let item = build_item(item, target);
            let _: () = msg_send![&*menu, addItem: &*item];
        }
        menu
    }
}

/// # Safety
///
/// The caller must be on the main thread.
unsafe fn build_item(item: &MenuItem, target: &MenuTarget) -> Retained<AnyObject> {
    // SAFETY: The caller is on the main thread. Each message matches its AppKit method.
    unsafe {
        match item {
            MenuItem::Separator => {
                let item: *mut AnyObject = msg_send![class!(NSMenuItem), separatorItem];
                Retained::retain(item).expect("a separator item")
            }
            MenuItem::Header(title) => header_item(title),
            MenuItem::Action {
                title,
                enabled,
                checked,
                image,
                index,
            } => {
                let item = new_item(title, Some(sel!(chooseItem:)));
                let _: () = msg_send![&*item, setTarget: target];
                let _: () = msg_send![&*item, setTag: *index as isize];
                let _: () = msg_send![&*item, setEnabled: *enabled];
                let state = if *checked { STATE_ON } else { STATE_OFF };
                let _: () = msg_send![&*item, setState: state];
                set_image(&item, image.as_deref());
                item
            }
            MenuItem::Submenu {
                title,
                image,
                items,
            } => {
                let item = new_item(title, None);
                let submenu = build_menu(items, target);
                let _: () = msg_send![&*submenu, setTitle: &*ns_string(title)];
                let _: () = msg_send![&*item, setSubmenu: &*submenu];
                set_image(&item, image.as_deref());
                item
            }
        }
    }
}

/// # Safety
///
/// The caller must be on the main thread. `old` are the items of the menu, and `new` differ from them only in images.
unsafe fn update_images(menu: &AnyObject, old: &[MenuItem], new: &[MenuItem]) {
    for (index, (old, new)) in old.iter().zip(new).enumerate() {
        if old == new {
            continue;
        }
        // SAFETY: The caller is on the main thread, and the menu has an item for each of `old`.
        unsafe {
            let item: *mut AnyObject = msg_send![menu, itemAtIndex: index as isize];
            let item = Retained::retain(item).expect("the item of the menu");
            if old.image() != new.image() {
                set_image(&item, new.image().map(|image| &**image));
            }
            if let (MenuItem::Submenu { items: old, .. }, MenuItem::Submenu { items: new, .. }) =
                (old, new)
            {
                let submenu: *mut AnyObject = msg_send![&*item, submenu];
                let submenu = Retained::retain(submenu).expect("the submenu of the item");
                update_images(&submenu, old, new);
            }
        }
    }
}

/// # Safety
///
/// `item` must be an NSMenuItem, and the caller must be on the main thread.
unsafe fn set_image(item: &AnyObject, image: Option<&Image>) {
    let Some(image) = image else {
        return;
    };
    // SAFETY: The caller is on the main thread. NSData copies the bytes. NSImage is null when it cannot read them.
    unsafe {
        let data: *mut AnyObject = msg_send![
            class!(NSData),
            dataWithBytes: image.bytes.as_ptr().cast::<c_void>(),
            length: image.bytes.len()
        ];
        let ns_image: *mut AnyObject = msg_send![class!(NSImage), alloc];
        let ns_image: *mut AnyObject = msg_send![ns_image, initWithData: data];
        let Some(ns_image) = Retained::from_raw(ns_image) else {
            return;
        };
        let size: CGSize = msg_send![&*ns_image, size];
        let scale = IMAGE_SIZE / size.width.max(size.height).max(1.);
        let size = CGSize::new(size.width * scale, size.height * scale);
        let _: () = msg_send![&*ns_image, setSize: size];
        let _: () = msg_send![item, setImage: &*ns_image];
    }
}

/// # Safety
///
/// The caller must be on the main thread.
unsafe fn new_item(title: &str, action: Option<objc2::runtime::Sel>) -> Retained<AnyObject> {
    // SAFETY: The caller is on the main thread. A null action makes an item that sends nothing.
    unsafe {
        let item: *mut AnyObject = msg_send![class!(NSMenuItem), alloc];
        let item: *mut AnyObject = msg_send![
            item,
            initWithTitle: &*ns_string(title),
            action: action,
            keyEquivalent: &*ns_string("")
        ];
        Retained::from_raw(item).expect("a new NSMenuItem")
    }
}

/// # Safety
///
/// The caller must be on the main thread.
unsafe fn header_item(title: &str) -> Retained<AnyObject> {
    // SAFETY: The caller is on the main thread. macOS 14 added section headers. Before that, a disabled item stands in.
    unsafe {
        let has_headers: Bool = msg_send![
            class!(NSMenuItem),
            respondsToSelector: sel!(sectionHeaderWithTitle:)
        ];
        if has_headers.as_bool() {
            let item: *mut AnyObject =
                msg_send![class!(NSMenuItem), sectionHeaderWithTitle: &*ns_string(title)];
            if let Some(item) = Retained::retain(item) {
                return item;
            }
        }
        let item = new_item(title, None);
        let _: () = msg_send![&*item, setEnabled: false];
        item
    }
}

/// # Safety
///
/// `view` must be a live NSView, and the caller must be on the main thread.
unsafe fn location_in_view(view: &AnyObject, position: Point<Pixels>) -> CGPoint {
    // SAFETY: The caller passes a live view on the main thread.
    let (is_flipped, bounds) = unsafe {
        let is_flipped: Bool = msg_send![view, isFlipped];
        let bounds: CGRect = msg_send![view, bounds];
        (is_flipped.as_bool(), bounds)
    };
    let x = f64::from(position.x.as_f32());
    let y = f64::from(position.y.as_f32());
    if is_flipped {
        CGPoint::new(x, y)
    } else {
        CGPoint::new(x, bounds.size.height - y)
    }
}

fn ns_string(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text).unwrap_or_default();
    // SAFETY: NSString copies the C string and returns an object that the caller owns.
    unsafe {
        let string: *mut AnyObject = msg_send![class!(NSString), alloc];
        let string: *mut AnyObject = msg_send![string, initWithUTF8String: text.as_ptr()];
        Retained::from_raw(string).expect("NSString of a C string")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG of one pixel.
    const PNG: &[u8] = &[
        0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 13, b'I', b'H', b'D', b'R', 0, 0,
        0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 13, b'I', b'D', b'A',
        b'T', 0x78, 0x9c, 0x63, 0xf8, 0xcf, 0xc0, 0xf0, 0x1f, 0, 5, 0, 1, 0xff, 0x89, 0x99, 0x3d,
        0x1d, 0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82,
    ];

    fn items(image: Option<Arc<Image>>) -> Vec<MenuItem> {
        let action = |title: &'static str, image, index| MenuItem::Action {
            title: title.into(),
            enabled: true,
            checked: false,
            image,
            index,
        };
        vec![
            action("Reload", None, 0),
            MenuItem::Submenu {
                title: "Group".into(),
                image: image.clone(),
                items: vec![action("Child", image, 1)],
            },
        ]
    }

    /// The size of the image of the item, or `None` without one.
    fn image_size(menu: &AnyObject, index: isize) -> Option<(f64, f64)> {
        // SAFETY: The menu has an item at the index.
        unsafe {
            let item: *mut AnyObject = msg_send![menu, itemAtIndex: index];
            let image: *mut AnyObject = msg_send![item, image];
            let image = Retained::retain(image)?;
            let size: CGSize = msg_send![&*image, size];
            Some((size.width, size.height))
        }
    }

    #[test]
    fn new_images_join_the_items_of_the_menu() {
        let target = MenuTarget::new();
        let old = items(None);
        // SAFETY: Only this thread uses the menu, which never opens.
        let menu = unsafe { build_menu(&old, &target) };
        // SAFETY: The second item has a submenu.
        let submenu = unsafe {
            let item: *mut AnyObject = msg_send![&*menu, itemAtIndex: 1isize];
            let submenu: *mut AnyObject = msg_send![item, submenu];
            Retained::retain(submenu).expect("the submenu")
        };
        assert_eq!(image_size(&menu, 1), None);

        let image = Arc::new(Image::from_bytes(gpui::ImageFormat::PNG, PNG.to_vec()));
        let mut menu = NativeMenu {
            menu,
            items: old,
            target,
            closed: Rc::new(Cell::new(true)),
        };
        assert!(menu.update(items(Some(image))));
        assert_eq!(image_size(&menu.menu, 0), None);
        assert_eq!(image_size(&menu.menu, 1), Some((IMAGE_SIZE, IMAGE_SIZE)));
        assert_eq!(
            image_size(&submenu, 0),
            Some((IMAGE_SIZE, IMAGE_SIZE)),
            "the item is in the submenu that was there, so it stays open"
        );
    }
}
