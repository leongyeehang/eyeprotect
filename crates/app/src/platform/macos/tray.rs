//! The menu bar icon and its menu.
use super::Delegate;
use crate::{icon::icon_rgba, menu::Item};
use objc2::{rc::Retained, runtime::ProtocolObject, sel, ClassType};
use objc2_app_kit::{
    NSBitmapImageRep, NSCellImagePosition, NSControlStateValueOn, NSDeviceRGBColorSpace, NSImage,
    NSMenu, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
};
use objc2_foundation::{MainThreadMarker, NSSize, NSString};

/// In points. macOS suggests at most 18 for the menu bar.
const SIZE: u32 = 18;

pub struct Tray {
    mtm: MainThreadMarker,
    item: Retained<NSStatusItem>,
    icons: [Retained<NSImage>; 2],
    /// What is shown now: tooltip, countdown and whether the eye is dimmed.
    shown: Option<(String, String, bool)>,
}

impl Tray {
    pub fn new(mtm: MainThreadMarker, delegate: &Delegate) -> Tray {
        // SAFETY: called on the main thread. The delegate lives as long as the program.
        let item = unsafe {
            let item =
                NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            let menu = NSMenu::new(mtm);
            menu.setAutoenablesItems(false);
            menu.setDelegate(Some(ProtocolObject::from_ref(delegate)));
            item.setMenu(Some(&menu));
            item
        };
        Tray { mtm, item, icons: [make_icon(false), make_icon(true)], shown: None }
    }

    pub fn update(&mut self, tip: String, countdown: String, dimmed: bool) {
        let new = Some((tip, countdown, dimmed));
        if self.shown == new {
            return;
        }
        self.shown = new;
        let Some((tip, countdown, _)) = &self.shown else { return };
        // SAFETY: called on the main thread.
        unsafe {
            let Some(button) = self.item.button(self.mtm) else { return };
            button.setImage(Some(&self.icons[usize::from(dimmed)]));
            button.setImagePosition(NSCellImagePosition::NSImageLeft);
            button.setTitle(&NSString::from_str(countdown));
            button.setToolTip(Some(&NSString::from_str(tip)));
        }
    }
}

fn make_icon(dimmed: bool) -> Retained<NSImage> {
    // Twice as many pixels, for sharp screens.
    let pixels = SIZE * 2;
    let rgba = icon_rgba(pixels, dimmed);
    let size = NSSize::new(SIZE.into(), SIZE.into());
    // SAFETY: with no planes given, the picture makes its own memory with the layout asked for,
    // which is exactly the size of `rgba`.
    unsafe {
        let image = NSImage::initWithSize(NSImage::alloc(), size);
        let side = pixels as isize;
        let picture = NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bitmapFormat_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(),
            std::ptr::null_mut(),
            side,
            side,
            8,
            4,
            true,
            false,
            NSDeviceRGBColorSpace,
            objc2_app_kit::NSBitmapFormat::AlphaNonpremultiplied,
            side * 4,
            32,
        );
        if let Some(picture) = picture {
            std::ptr::copy_nonoverlapping(rgba.as_ptr(), picture.bitmapData(), rgba.len());
            picture.setSize(size);
            image.addRepresentation(&picture);
        }
        image
    }
}

/// Buttons are numbered from 1 across all submenus, as `menu::action_at` counts them.
pub fn fill_menu(
    mtm: MainThreadMarker,
    menu: &NSMenu,
    items: &[Item],
    delegate: &Delegate,
    count: &mut isize,
) {
    for item in items {
        let line = match item {
            Item::Separator => NSMenuItem::separatorItem(mtm),
            Item::Label(text) => {
                let line = new_line(mtm, text);
                // SAFETY: called on the main thread.
                unsafe { line.setEnabled(false) };
                line
            }
            Item::Button { text, checked, .. } => {
                *count += 1;
                let line = new_line(mtm, text);
                // SAFETY: the delegate has this method and lives as long as the program.
                unsafe {
                    line.setTag(*count);
                    line.setTarget(Some(delegate));
                    line.setAction(Some(sel!(chosen:)));
                    if *checked {
                        line.setState(NSControlStateValueOn);
                    }
                }
                line
            }
            Item::Submenu { text, items } => {
                let submenu = NSMenu::new(mtm);
                // SAFETY: called on the main thread.
                unsafe { submenu.setAutoenablesItems(false) };
                fill_menu(mtm, &submenu, items, delegate, count);
                let line = new_line(mtm, text);
                line.setSubmenu(Some(&submenu));
                line
            }
        };
        menu.addItem(&line);
    }
}

fn new_line(mtm: MainThreadMarker, text: &str) -> Retained<NSMenuItem> {
    let line = NSMenuItem::new(mtm);
    // SAFETY: called on the main thread.
    unsafe { line.setTitle(&NSString::from_str(text)) };
    line
}
