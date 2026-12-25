//! The settings window. Runs in a process of its own, so it only uses memory while open.
//! Each control saves its own value to the settings file and tells the background app.
use super::{login, settings_layout::*, settings_path, show_message};
use crate::{
    history,
    settings_form::{self as form, message_texts, MESSAGES},
    settings_store::SettingsStore,
};
use eyeprotect_core::settings::{BreakStyle, Change, MESSAGE_LIMIT, PATH_LIMIT};
use objc2::{
    declare_class, msg_send, msg_send_id,
    mutability::MainThreadOnly,
    rc::Retained,
    runtime::{AnyObject, ProtocolObject, Sel},
    sel, ClassType, DeclaredClass,
};
use objc2_app_kit::*;
use objc2_foundation::{
    ns_string, MainThreadMarker, NSDistributedNotificationCenter, NSIndexSet, NSInteger,
    NSNotification, NSNotificationSuspensionBehavior, NSObject, NSObjectProtocol, NSPoint, NSRect,
    NSSize, NSString, NSTimer,
};
use std::{
    cell::RefCell,
    ops::RangeInclusive,
    process::{Child, Command, ExitCode},
    time::Duration,
};

const SAVED: &str = "Changes are saved as you make them.";
const SAVE_DELAY: f64 = 0.5;
/// Numbers wait longer, so that "4" is not used while someone is typing "45".
const NUMBER_DELAY: f64 = 2.0;

/// Height of a name in the list of pages.
const PAGE_ROW: f64 = 30.0;
const CARD_LEFT: f64 = SIDE + 20.0;
const CARD_WIDTH: f64 = SIZE.0 - CARD_LEFT - 24.0;
const LEFT: f64 = CARD_LEFT + 16.0;
const RIGHT: f64 = CARD_LEFT + CARD_WIDTH - 16.0;

/// What a number box accepts, what it changes, and what to say about other numbers.
type NumberBox = (RangeInclusive<u64>, fn(u64) -> Change, &'static str);
const EVERY_NOTE: &str = "Small notes can come every 1 to 120 minutes.";

fn number_box(field: Field) -> Option<NumberBox> {
    Some(match field {
        Field::Every => (
            form::EVERY_MINUTES,
            |n| Change::BreakEvery(Duration::from_secs(n * 60)),
            "Breaks can come every 1 to 240 minutes.",
        ),
        Field::Length => (
            form::LENGTH_SECONDS,
            |n| Change::BreakLength(Duration::from_secs(n)),
            "Breaks can last 5 to 1800 seconds.",
        ),
        Field::Snoozes => {
            (0..=10, |n| Change::SnoozeLimit(n as u32), "The limit can be 0 to 10. 0 means none.")
        }
        Field::BlinkEvery => {
            (1..=120, |n| Change::BlinkEvery(Duration::from_secs(n * 60)), EVERY_NOTE)
        }
        Field::PostureEvery => {
            (1..=120, |n| Change::PostureEvery(Duration::from_secs(n * 60)), EVERY_NOTE)
        }
        _ => return None,
    })
}

struct Form {
    store: SettingsStore,
    pages: Vec<Retained<NSView>>,
    fields: Vec<(Field, Retained<NSTextField>)>,
    sliders: Vec<(Field, Retained<NSSlider>)>,
    switches: Vec<(Switch, Retained<NSSwitch>)>,
    /// The explanations that show the values in use.
    abouts: Vec<(Switch, Retained<NSTextField>)>,
    counts: Vec<Retained<NSTextField>>,
    style: Option<Retained<NSPopUpButton>>,
    status: Retained<NSTextField>,
    /// Edited, but not saved yet.
    pending: Vec<Field>,
}

thread_local! {
    static FORM: RefCell<Option<Form>> = const { RefCell::new(None) };
    static TIMER: RefCell<Option<Retained<NSTimer>>> = const { RefCell::new(None) };
    /// In the background app: the window's process.
    static OPEN: RefCell<Option<Child>> = const { RefCell::new(None) };
}

/// Opens the window, or brings an open one to the front.
pub fn open() {
    tidy();
    if let Some(id) = OPEN.with_borrow(|child| child.as_ref().map(Child::id)) {
        // SAFETY: no preconditions.
        unsafe {
            if let Some(app) =
                NSRunningApplication::runningApplicationWithProcessIdentifier(id as i32)
            {
                #[allow(deprecated)] // the new way does not come to the front by itself
                app.activateWithOptions(
                    NSApplicationActivationOptions::NSApplicationActivateIgnoringOtherApps,
                );
            }
        }
        return;
    }
    let started =
        std::env::current_exe().and_then(|exe| Command::new(exe).arg("--settings").spawn());
    match started {
        Ok(child) => OPEN.set(Some(child)),
        Err(e) => show_message(&format!("The settings window could not open: {e}")),
    }
}

/// Lets go of the window's process once it has closed.
pub fn tidy() {
    OPEN.with_borrow_mut(|child| child.take_if(|c| !matches!(c.try_wait(), Ok(None))));
}

fn saved_message() -> &'static NSString {
    ns_string!("io.github.leongyeehang.eyeprotect.saved")
}

/// Calls `method` in the background app whenever the window saves something.
///
/// # Safety
/// `observer` must have that method, with one argument, and live until the process ends.
pub unsafe fn listen(observer: &AnyObject, method: Sel) {
    // SAFETY: promised by the caller.
    unsafe {
        NSDistributedNotificationCenter::defaultCenter()
            .addObserver_selector_name_object_suspensionBehavior(
                observer,
                method,
                Some(saved_message()),
                None,
                NSNotificationSuspensionBehavior::DeliverImmediately,
            );
    }
}

declare_class!(
    /// Counts from the top, like the layout.
    struct Page;

    // SAFETY: NSView has no rules that this breaks, and there are no fields or Drop.
    unsafe impl ClassType for Page {
        type Super = NSView;
        type Mutability = MainThreadOnly;
        const NAME: &'static str = "EyeprotectPage";
    }

    impl DeclaredClass for Page {}

    unsafe impl Page {
        #[method(isFlipped)]
        fn is_flipped(&self) -> bool {
            true
        }
    }
);

declare_class!(
    /// Receives everything the user does in the window.
    struct Actions;

    // SAFETY: NSObject has no rules for subclasses, and this one has no fields or Drop.
    unsafe impl ClassType for Actions {
        type Super = NSObject;
        type Mutability = MainThreadOnly;
        const NAME: &'static str = "EyeprotectSettings";
    }

    impl DeclaredClass for Actions {}

    unsafe impl NSObjectProtocol for Actions {}

    unsafe impl NSControlTextEditingDelegate for Actions {
        #[method(controlTextDidChange:)]
        fn text_changed(&self, notification: &NSNotification) {
            if let Some(field) = sender(notification) {
                with_form(|f| f.typed(&field, self));
            }
        }

        #[method(controlTextDidEndEditing:)]
        fn text_ended(&self, _notification: &NSNotification) {
            with_form(|f| f.save_pending(true));
        }
    }

    unsafe impl NSTextFieldDelegate for Actions {}

    unsafe impl NSTableViewDataSource for Actions {
        #[method(numberOfRowsInTableView:)]
        fn rows(&self, _table: &NSTableView) -> NSInteger {
            pages().len() as NSInteger
        }
    }

    unsafe impl NSTableViewDelegate for Actions {
        #[method_id(tableView:viewForTableColumn:row:)]
        fn title(
            &self,
            _table: &NSTableView,
            _column: Option<&NSTableColumn>,
            row: NSInteger,
        ) -> Option<Retained<NSView>> {
            let mtm = MainThreadMarker::from(self);
            let pages = pages();
            let page = usize::try_from(row).ok().and_then(|row| pages.get(row));
            page.map(|page| page_name(page.title, mtm))
        }

        #[method(tableViewSelectionDidChange:)]
        fn page_chosen(&self, notification: &NSNotification) {
            // SAFETY: only the list of pages has this delegate.
            let row = unsafe {
                let Some(table) = notification.object() else { return };
                Retained::cast::<NSTableView>(table).selectedRow()
            };
            // Hiding a text box ends its editing, which needs the form.
            let pages = with_form(|f| f.pages.clone()).unwrap_or_default();
            for (n, page) in pages.iter().enumerate() {
                page.setHidden(n as NSInteger != row);
            }
        }
    }

    unsafe impl NSWindowDelegate for Actions {
        /// Coming back to the window: the file may have changed.
        #[method(windowDidBecomeKey:)]
        fn came_back(&self, _notification: &NSNotification) {
            with_form(|f| {
                f.load();
                f.save_pending(false); // retries what could not be saved before
            });
        }

        #[method(windowDidResignKey:)]
        fn left(&self, _notification: &NSNotification) {
            with_form(|f| f.save_pending(true));
        }

        #[method(windowWillClose:)]
        fn closing(&self, _notification: &NSNotification) {
            with_form(|f| f.save_pending(true));
            // SAFETY: called on the main thread.
            unsafe { NSApplication::sharedApplication(MainThreadMarker::from(self)).terminate(None) };
        }
    }

    unsafe impl Actions {
        #[method(switched:)]
        fn switched(&self, switch: &NSSwitch) {
            with_form(|f| f.switched(switch));
        }

        #[method(slid:)]
        fn slid(&self, slider: &NSSlider) {
            with_form(|f| f.slid(slider, self));
        }

        #[method(styleChosen:)]
        fn style_chosen(&self, choice: &NSPopUpButton) {
            // SAFETY: called on the main thread.
            let style = match unsafe { choice.indexOfSelectedItem() } {
                0 => BreakStyle::Fullscreen,
                _ => BreakStyle::Popup,
            };
            with_form(|f| f.change(Change::BreakStyle(style)));
        }

        #[method(clearHistory:)]
        fn clear_history(&self, _sender: Option<&AnyObject>) {
            // No borrow is held while the question is open.
            if confirm(MainThreadMarker::from(self), "Delete the history of your breaks?", "Delete") {
                with_form(Form::clear_history);
            }
        }

        #[method(openFile:)]
        fn open_file(&self, _sender: Option<&AnyObject>) {
            with_form(|f| {
                let file = f.store.path();
                let opened = Command::new("/usr/bin/open").arg("-t").arg(file).status();
                if !opened.is_ok_and(|s| s.success()) {
                    set_text(&f.status, "The settings file could not be opened.");
                }
            });
        }

        #[method(saveNow:)]
        fn save_now(&self, _timer: &NSTimer) {
            with_form(|f| f.save_pending(false));
        }
    }
);

fn with_form<R>(f: impl FnOnce(&mut Form) -> R) -> Option<R> {
    FORM.with(|form| form.try_borrow_mut().ok()?.as_mut().map(f))
}

fn sender(notification: &NSNotification) -> Option<Retained<NSTextField>> {
    // SAFETY: only text boxes have this delegate.
    unsafe { notification.object().map(|o| Retained::cast(o)) }
}

fn text_of(field: &NSTextField) -> String {
    // SAFETY: called on the main thread. Includes what is being typed.
    unsafe { field.stringValue() }.to_string()
}

/// Leaves equal text alone, so the typing position does not jump.
fn set_text(field: &NSTextField, text: &str) {
    if text_of(field) != text {
        // SAFETY: called on the main thread.
        unsafe { field.setStringValue(&NSString::from_str(text)) };
    }
}

impl Form {
    fn field(&self, field: Field) -> Option<&NSTextField> {
        self.fields.iter().find(|(f, _)| *f == field).map(|(_, view)| &**view)
    }

    /// Shows the file as it is now, including edits made elsewhere.
    fn load(&mut self) {
        self.store.reload();
        self.show();
    }

    /// Puts the current settings into every control the user is not editing.
    fn show(&mut self) {
        let s = self.store.settings();
        let words = message_texts(s);
        let minutes = |d: Duration| (d.as_secs() / 60).to_string();
        for (field, view) in &self.fields {
            if self.pending.contains(field) {
                continue;
            }
            let text = match *field {
                Field::Every => minutes(s.break_every),
                Field::Length => s.break_length.as_secs().to_string(),
                Field::Snoozes => s.snooze_limit.to_string(),
                Field::BlinkEvery => minutes(s.blink_reminders.every),
                Field::PostureEvery => minutes(s.posture_reminders.every),
                Field::Words(n) => words[n].into(),
                Field::StartScript => s.scripts.break_starts.clone(),
                Field::EndScript => s.scripts.break_ends.clone(),
            };
            set_text(view, &text);
            if let Some((_, slider)) = self.sliders.iter().find(|(f, _)| f == field) {
                move_slider(slider, &text);
            }
        }
        for (switch, view) in &self.switches {
            let on = match switch {
                Switch::Long => s.long_breaks.enabled,
                Switch::Exercises => s.long_breaks.exercises,
                Switch::Strict => s.strict,
                Switch::Hours => s.working_hours.enabled,
                Switch::Hold => s.hold_during_fullscreen,
                Switch::Sound => s.sound,
                Switch::Blink => s.blink_reminders.enabled,
                Switch::Posture => s.posture_reminders.enabled,
                Switch::History => s.keep_history,
                Switch::Login => login::enabled(),
            };
            // SAFETY: called on the main thread.
            unsafe {
                view.setState(if on { NSControlStateValueOn } else { NSControlStateValueOff });
                view.setEnabled(*switch != Switch::Exercises || s.long_breaks.enabled);
            }
        }
        for (switch, view) in &self.abouts {
            let label = match switch {
                Switch::Long => form::long_breaks_label(s),
                _ => form::working_hours_label(s),
            };
            // The first line is the name, which is always there.
            set_text(view, label.split_once('\n').map_or("", |(_, about)| about));
        }
        if let Some(style) = &self.style {
            let index = if s.break_style == BreakStyle::Fullscreen { 0 } else { 1 };
            // SAFETY: called on the main thread, and there are two entries.
            unsafe { style.selectItemAtIndex(index) };
        }
        let counts = history::last_week(&history::path(self.store.path()));
        for (view, n) in self.counts.iter().zip([counts.taken, counts.skipped, counts.snoozed]) {
            set_text(view, &n.to_string());
        }
        let status = match self.store.error() {
            Some(e) => format!("Settings problem: {e}. Fix it in the settings file."),
            None => SAVED.into(),
        };
        set_text(&self.status, &status);
    }

    /// Saves one value and returns whether that worked.
    fn change(&mut self, change: Change) -> bool {
        // A failure is kept by the store and shown in the status line.
        let saved = self.store.change(&change).is_ok();
        if saved {
            // SAFETY: no preconditions. Nobody listening is fine.
            unsafe {
                NSDistributedNotificationCenter::defaultCenter()
                    .postNotificationName_object_userInfo_deliverImmediately(
                        saved_message(),
                        None,
                        None,
                        true,
                    );
            }
        }
        self.show();
        saved
    }

    /// Saves text and numbers. With `finished`, a number that cannot be used is put back.
    fn save_pending(&mut self, finished: bool) {
        let mut problem = None;
        // Boxes stay in `pending` until their own turn, so saving one keeps what is typed in others.
        for field in self.pending.clone() {
            let Some(text) = self.field(field).map(text_of) else { continue };
            let change = match (field, number_box(field)) {
                (_, Some((range, change, problem))) => {
                    form::number(&text, range).map(change).ok_or(problem)
                }
                (Field::StartScript, _) => Ok(Change::StartScript(form::message(&text))),
                (Field::EndScript, _) => Ok(Change::EndScript(form::message(&text))),
                (Field::Words(n), _) => Ok(Change::Message(MESSAGES[n], form::message(&text))),
                _ => continue,
            };
            match change {
                // The box stays as typed until it is saved and the user leaves it.
                Ok(change) => {
                    if self.change(change) {
                        self.pending.retain(|p| *p != field);
                    }
                    if finished {
                        self.show();
                    }
                }
                Err(_) if finished => {
                    self.pending.retain(|p| *p != field);
                    self.show();
                }
                Err(text) => problem = Some(text),
            }
        }
        if let Some(text) = problem {
            set_text(&self.status, text);
        }
    }

    fn typed(&mut self, view: &NSTextField, actions: &Actions) {
        let is_view = |other: &NSTextField| std::ptr::eq(other, view);
        let Some(field) = self.fields.iter().find(|(_, v)| is_view(v)).map(|(f, _)| *f) else {
            return;
        };
        let limit = match field {
            Field::Words(_) => MESSAGE_LIMIT,
            Field::StartScript | Field::EndScript => PATH_LIMIT,
            _ => 4,
        };
        let text = text_of(view);
        if text.chars().count() > limit {
            set_text(view, &text.chars().take(limit).collect::<String>());
        }
        if let Some((_, slider)) = self.sliders.iter().find(|(f, _)| *f == field) {
            move_slider(slider, &text);
        }
        let quick = matches!(field, Field::Words(_));
        self.edited(field, if quick { SAVE_DELAY } else { NUMBER_DELAY }, actions);
    }

    fn slid(&mut self, slider: &NSSlider, actions: &Actions) {
        let is_slider = |other: &NSSlider| std::ptr::eq(other, slider);
        let Some(field) = self.sliders.iter().find(|(_, s)| is_slider(s)).map(|(f, _)| *f) else {
            return;
        };
        // SAFETY: called on the main thread.
        let value = unsafe { slider.doubleValue() }.round() as u64;
        if let Some(view) = self.field(field) {
            set_text(view, &value.to_string());
        }
        self.edited(field, SAVE_DELAY, actions);
    }

    /// Saves soon, unless more changes follow.
    fn edited(&mut self, field: Field, delay: f64, actions: &Actions) {
        if !self.pending.contains(&field) {
            self.pending.push(field);
        }
        // SAFETY: the target has this method and lives as long as the program.
        let timer = unsafe {
            NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                delay,
                actions,
                sel!(saveNow:),
                None,
                false,
            )
        };
        if let Some(old) = TIMER.replace(Some(timer)) {
            // SAFETY: made on this thread.
            unsafe { old.invalidate() };
        }
    }

    fn switched(&mut self, view: &NSSwitch) {
        let is_view = |other: &NSSwitch| std::ptr::eq(other, view);
        let Some(switch) = self.switches.iter().find(|(_, v)| is_view(v)).map(|(s, _)| *s) else {
            return;
        };
        // SAFETY: called on the main thread.
        let on = unsafe { view.state() } == NSControlStateValueOn;
        let change = match switch {
            Switch::Long => Change::LongBreaks(on),
            Switch::Exercises => Change::Exercises(on),
            Switch::Strict => Change::Strict(on),
            Switch::Hours => Change::WorkingHours(on),
            Switch::Hold => Change::HoldDuringFullscreen(on),
            Switch::Sound => Change::Sound(on),
            Switch::Blink => Change::BlinkReminders(on),
            Switch::Posture => Change::PostureReminders(on),
            Switch::History => Change::KeepHistory(on),
            Switch::Login => {
                let result = login::set(on);
                self.show();
                if let Err(e) = result {
                    set_text(&self.status, &format!("Could not change the start at sign-in: {e}"));
                }
                return;
            }
        };
        self.change(change);
    }

    fn clear_history(&mut self) {
        let result = std::fs::remove_file(history::path(self.store.path()));
        self.show();
        match result {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                set_text(&self.status, &format!("The history could not be deleted: {e}"));
            }
            _ => set_text(&self.status, "History deleted."),
        }
    }
}

/// The slider stops at its own ends when the number is outside them.
fn move_slider(slider: &NSSlider, text: &str) {
    if let Ok(value) = text.trim().parse() {
        // SAFETY: called on the main thread.
        unsafe { slider.setDoubleValue(value) };
    }
}

fn confirm(mtm: MainThreadMarker, question: &str, yes: &str) -> bool {
    // SAFETY: called on the main thread.
    unsafe {
        let alert = NSAlert::new(mtm);
        alert.setMessageText(&NSString::from_str(question));
        alert.addButtonWithTitle(ns_string!("Cancel"));
        alert.addButtonWithTitle(&NSString::from_str(yes));
        alert.runModal() == NSAlertSecondButtonReturn
    }
}

fn rect(x: f64, y: f64, width: f64, height: f64) -> NSRect {
    NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
}

/// Puts the controls on their pages and collects them in the form.
struct Builder<'a> {
    mtm: MainThreadMarker,
    actions: &'a Actions,
    form: Form,
}

impl Builder<'_> {
    fn label(
        &self,
        page: &NSView,
        text: &str,
        font: &NSFont,
        frame: NSRect,
    ) -> Retained<NSTextField> {
        // SAFETY: called on the main thread.
        unsafe {
            let label = NSTextField::labelWithString(&NSString::from_str(text), self.mtm);
            label.setFont(Some(font));
            label.setFrame(frame);
            page.addSubview(&label);
            label
        }
    }

    fn page(&mut self, content: &NSView, page: &super::settings_layout::Page) {
        let area = rect(0.0, 0.0, SIZE.0, STATUS_TOP);
        // SAFETY: called on the main thread.
        let view: Retained<Page> =
            unsafe { msg_send_id![self.mtm.alloc::<Page>(), initWithFrame: area] };
        // SAFETY: plain fonts and colours, on the main thread.
        let (title, heading) = unsafe {
            (
                NSFont::systemFontOfSize_weight(22.0, NSFontWeightSemibold),
                NSFont::systemFontOfSize_weight(13.0, NSFontWeightSemibold),
            )
        };
        self.label(&view, page.title, &title, rect(CARD_LEFT - 2.0, 16.0, CARD_WIDTH, 30.0));
        let mut y = TOP;
        for card in &page.cards {
            if !card.heading.is_empty() {
                let frame = rect(CARD_LEFT - 2.0, y + 4.0, CARD_WIDTH, 18.0);
                self.label(&view, card.heading, &heading, frame);
                y += HEADING;
            }
            let height = card.rows.iter().map(Row::height).sum();
            // SAFETY: called on the main thread.
            unsafe {
                let back =
                    NSBox::initWithFrame(self.mtm.alloc(), rect(CARD_LEFT, y, CARD_WIDTH, height));
                back.setBoxType(NSBoxType::NSBoxCustom);
                back.setTitlePosition(NSTitlePosition::NSNoTitle);
                back.setCornerRadius(8.0);
                back.setBorderColor(&NSColor::separatorColor());
                back.setFillColor(&NSColor::controlBackgroundColor());
                view.addSubview(&back);
            }
            for (n, row) in card.rows.iter().enumerate() {
                if n > 0 {
                    // SAFETY: called on the main thread.
                    unsafe {
                        let line = NSBox::initWithFrame(
                            self.mtm.alloc(),
                            rect(LEFT, y, RIGHT - LEFT, 1.0),
                        );
                        line.setBoxType(NSBoxType::NSBoxSeparator);
                        view.addSubview(&line);
                    }
                }
                self.row(&view, row, y);
                y += row.height();
            }
            y += GAP;
        }
        view.setHidden(!self.form.pages.is_empty());
        // SAFETY: called on the main thread.
        unsafe { content.addSubview(&view) };
        self.form.pages.push(Retained::into_super(view));
    }

    fn row(&mut self, page: &NSView, row: &Row, y: f64) {
        // SAFETY: plain fonts and colours, on the main thread.
        let (font, small) =
            unsafe { (NSFont::systemFontOfSize(13.0), NSFont::systemFontOfSize(11.0)) };
        let middle = y + row.height() / 2.0;
        let wide = if let Value::Switch(_) = row.value { 420.0 } else { 170.0 };
        let wide = if let Value::Button(..) = row.value { 320.0 } else { wide };
        if row.height() > 44.0 {
            self.label(page, row.name, &font, rect(LEFT - 2.0, y + 10.0, wide, 18.0));
            let about = self.label(page, row.about, &small, rect(LEFT - 2.0, y + 30.0, wide, 16.0));
            // SAFETY: called on the main thread.
            unsafe { about.setTextColor(Some(&NSColor::secondaryLabelColor())) };
            if let (true, Value::Switch(switch)) = (row.explains_itself(), row.value) {
                self.form.abouts.push((switch, about));
            }
        } else {
            self.label(page, row.name, &font, rect(LEFT - 2.0, middle - 9.0, wide, 18.0));
        }
        match row.value {
            Value::Switch(switch) => {
                // SAFETY: the target has this method and lives as long as the program.
                let view = unsafe {
                    let view = NSSwitch::new(self.mtm);
                    view.sizeToFit();
                    let size = view.frame().size;
                    view.setFrameOrigin(NSPoint::new(
                        RIGHT - size.width,
                        middle - size.height / 2.0,
                    ));
                    view.setTarget(Some(self.actions));
                    view.setAction(Some(sel!(switched:)));
                    view
                };
                self.place(page, &view, row.name);
                self.form.switches.push((switch, view));
            }
            Value::Number(field, unit) => self.number(page, row.name, field, unit, middle),
            Value::Slider(field, unit, (least, most)) => {
                // SAFETY: as above.
                let slider = unsafe {
                    let slider = NSSlider::new(self.mtm);
                    slider.setMinValue(least);
                    slider.setMaxValue(most);
                    slider.setContinuous(true);
                    slider.setFrame(rect(LEFT + 164.0, middle - 12.0, 200.0, 24.0));
                    slider.setTarget(Some(self.actions));
                    slider.setAction(Some(sel!(slid:)));
                    slider
                };
                self.place(page, &slider, row.name);
                self.form.sliders.push((field, slider));
                self.number(page, row.name, field, unit, middle);
            }
            Value::Text(field) => {
                let width = if let Field::Words(_) = field { 330.0 } else { 300.0 };
                self.edit(page, row.name, field, rect(RIGHT - width, middle - 11.0, width, 22.0));
            }
            Value::Style => {
                // SAFETY: as above.
                let choice = unsafe {
                    let choice = NSPopUpButton::initWithFrame_pullsDown(
                        self.mtm.alloc(),
                        rect(RIGHT - 137.0, middle - 13.0, 140.0, 26.0),
                        false,
                    );
                    choice.addItemWithTitle(ns_string!("Full screen"));
                    choice.addItemWithTitle(ns_string!("Popup"));
                    choice.setTarget(Some(self.actions));
                    choice.setAction(Some(sel!(styleChosen:)));
                    choice
                };
                self.place(page, &choice, row.name);
                self.form.style = Some(choice);
            }
            Value::Count(_) => {
                let frame = rect(RIGHT - 100.0, middle - 9.0, 102.0, 18.0);
                let count = self.label(page, "", &font, frame);
                // SAFETY: called on the main thread.
                unsafe { count.setAlignment(NSTextAlignment::Right) };
                self.form.counts.push(count);
            }
            Value::Button(which, title) => {
                let method = match which {
                    Button::ClearHistory => sel!(clearHistory:),
                    Button::OpenFile => sel!(openFile:),
                };
                // SAFETY: as above.
                unsafe {
                    let button = NSButton::buttonWithTitle_target_action(
                        &NSString::from_str(title),
                        Some(self.actions),
                        Some(method),
                        self.mtm,
                    );
                    button.sizeToFit();
                    let size = button.frame().size;
                    let at = NSPoint::new(RIGHT - size.width, middle - size.height / 2.0);
                    button.setFrameOrigin(at);
                    page.addSubview(&button);
                }
            }
        }
    }

    /// Adds a control, with the name of its row for screen readers.
    fn place(&self, page: &NSView, view: &NSView, name: &str) {
        // SAFETY: called on the main thread. Every view has this method.
        unsafe {
            let name = NSString::from_str(name);
            let _: () = msg_send![view, setAccessibilityLabel: &*name];
            page.addSubview(view);
        }
    }

    /// A number box, with its unit at the right end of the row.
    fn number(&mut self, page: &NSView, name: &str, field: Field, unit: &str, middle: f64) {
        let right = if unit.is_empty() { RIGHT } else { RIGHT - 60.0 };
        let box_ = self.edit(page, name, field, rect(right - 52.0, middle - 11.0, 52.0, 22.0));
        // SAFETY: called on the main thread.
        unsafe { box_.setAlignment(NSTextAlignment::Right) };
        if !unit.is_empty() {
            // SAFETY: as above.
            let font = unsafe { NSFont::systemFontOfSize(13.0) };
            self.label(page, unit, &font, rect(right + 6.0, middle - 9.0, 58.0, 18.0));
        }
    }

    fn edit(
        &mut self,
        page: &NSView,
        name: &str,
        field: Field,
        frame: NSRect,
    ) -> Retained<NSTextField> {
        // SAFETY: called on the main thread. The delegate lives as long as the program.
        let view = unsafe {
            let view = NSTextField::initWithFrame(self.mtm.alloc(), frame);
            view.setDelegate(Some(ProtocolObject::from_ref(self.actions)));
            view.setUsesSingleLineMode(true);
            if let Some(cell) = view.cell() {
                cell.setScrollable(true);
            }
            view
        };
        self.place(page, &view, name);
        self.form.fields.push((field, view.clone()));
        view
    }
}

/// Without these, the usual keys such as Cmd+C and Cmd+W would do nothing.
fn add_menus(application: &NSApplication, mtm: MainThreadMarker) {
    let bar = NSMenu::new(mtm);
    let edit = [
        ("Undo", sel!(undo:), "z"),
        ("Cut", sel!(cut:), "x"),
        ("Copy", sel!(copy:), "c"),
        ("Paste", sel!(paste:), "v"),
        ("Select All", sel!(selectAll:), "a"),
    ];
    let own = [("Close", sel!(performClose:), "w"), ("Close Settings", sel!(performClose:), "q")];
    for (title, items) in [("eyeprotect", &own[..]), ("Edit", &edit[..])] {
        // SAFETY: standard methods, which go to whatever has the focus.
        unsafe {
            let menu = NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str(title));
            for (name, method, key) in items {
                menu.addItemWithTitle_action_keyEquivalent(
                    &NSString::from_str(name),
                    Some(*method),
                    &NSString::from_str(key),
                );
            }
            let holder = NSMenuItem::new(mtm);
            holder.setSubmenu(Some(&menu));
            bar.addItem(&holder);
        }
    }
    application.setMainMenu(Some(&bar));
}

/// One name in the list of pages, in the middle of its row.
fn page_name(title: &str, mtm: MainThreadMarker) -> Retained<NSView> {
    // SAFETY: called on the main thread.
    unsafe {
        let holder = NSView::initWithFrame(mtm.alloc(), rect(0.0, 0.0, SIDE, PAGE_ROW));
        let label = NSTextField::labelWithString(&NSString::from_str(title), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize(13.0)));
        label.setFrame(rect(4.0, (PAGE_ROW - 17.0) / 2.0, SIDE - 50.0, 17.0));
        holder.addSubview(&label);
        holder
    }
}

fn add_page_list(content: &NSView, actions: &Actions, mtm: MainThreadMarker) {
    // SAFETY: called on the main thread. The delegate lives as long as the program.
    unsafe {
        let frame = rect(10.0, 12.0, SIDE - 20.0, SIZE.1 - 24.0);
        let list = NSTableView::initWithFrame(mtm.alloc(), frame);
        let column = NSTableColumn::initWithIdentifier(mtm.alloc(), ns_string!("page"));
        column.setEditable(false);
        column.setWidth(SIDE - 40.0);
        list.addTableColumn(&column);
        list.setHeaderView(None);
        list.setRowHeight(PAGE_ROW);
        list.setBackgroundColor(&NSColor::clearColor());
        list.setStyle(NSTableViewStyle::SourceList);
        list.setAllowsEmptySelection(false);
        list.setDataSource(Some(ProtocolObject::from_ref(actions)));
        list.setDelegate(Some(ProtocolObject::from_ref(actions)));
        let _: () = msg_send![&list, setAccessibilityLabel: ns_string!("Pages")];
        list.selectRowIndexes_byExtendingSelection(&NSIndexSet::indexSetWithIndex(0), false);
        content.addSubview(&list);
    }
}

pub fn run() -> ExitCode {
    let Some(mtm) = MainThreadMarker::new() else { return ExitCode::FAILURE };
    let application = NSApplication::sharedApplication(mtm);
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let Some(path) = settings_path() else {
        show_message("eyeprotect could not find your settings folder (HOME is not set).");
        return ExitCode::FAILURE;
    };
    add_menus(&application, mtm);

    // SAFETY: plain creation of an object without fields.
    let actions: Retained<Actions> = unsafe { msg_send_id![mtm.alloc::<Actions>(), init] };
    let area = rect(0.0, 0.0, SIZE.0, SIZE.1);
    let style =
        NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Miniaturizable;
    // SAFETY: called on the main thread. The window is kept until the process ends.
    let (window, content) = unsafe {
        let window = NSWindow::initWithContentRect_styleMask_backing_defer(
            mtm.alloc(),
            area,
            style,
            NSBackingStoreType::NSBackingStoreBuffered,
            false,
        );
        window.setReleasedWhenClosed(false);
        window.setTitle(ns_string!("eyeprotect settings"));
        let content: Retained<Page> = msg_send_id![mtm.alloc::<Page>(), initWithFrame: area];
        window.setContentView(Some(&content));
        (window, content)
    };
    // SAFETY: plain fonts and colours, on the main thread.
    let status = unsafe {
        let status = NSTextField::labelWithString(ns_string!(""), mtm);
        status.setFont(Some(&NSFont::systemFontOfSize(11.0)));
        status.setTextColor(Some(&NSColor::secondaryLabelColor()));
        status.setFrame(rect(CARD_LEFT - 2.0, STATUS_TOP, CARD_WIDTH, 32.0));
        status.setMaximumNumberOfLines(2);
        content.addSubview(&status);
        status
    };
    let form = Form {
        store: SettingsStore::open(path),
        pages: vec![],
        fields: vec![],
        sliders: vec![],
        switches: vec![],
        abouts: vec![],
        counts: vec![],
        style: None,
        status,
        pending: vec![],
    };
    let mut builder = Builder { mtm, actions: &actions, form };
    for page in pages() {
        builder.page(&content, &page);
    }
    let mut form = builder.form;
    form.show();
    FORM.set(Some(form));
    add_page_list(&content, &actions, mtm);

    window.setDelegate(Some(ProtocolObject::from_ref(&*actions)));
    window.center();
    #[allow(deprecated)] // the new way does not come to the front by itself
    application.activateIgnoringOtherApps(true);
    window.makeKeyAndOrderFront(None);
    // SAFETY: called on the main thread. Returns only when the window closes.
    unsafe { application.run() };
    ExitCode::SUCCESS
}
