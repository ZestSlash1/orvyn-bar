//! Windows, displays and news. Handlers only write down what happened; `app` acts on it afterwards, on the main
//! queue, so no handler ever runs inside another. Between two pieces of news the program sleeps.
use crate::draw::api::{Visual, HWND, RECT};
use block2::RcBlock;
use dispatch2::{DispatchQueue, DispatchTime};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Sel};
use objc2::{define_class, msg_send, sel, AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::*;
use objc2_core_foundation::{CFDictionary, CFNumber, CFRetained, CFString, CFType, CGAffineTransform, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{kCGWindowLayer, CGWindowListCopyWindowInfo, CGWindowListOption};
use objc2_foundation::*;
use objc2_quartz_core::CALayer;
use std::cell::{Cell, RefCell};
use std::ptr::NonNull;

/// Things that happen once, some time from now.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Timer {
    /// Look at what announces nothing: the settings file, the wallpaper.
    Poll,
    Second,
    Closed,
    Rearrange,
    Quiet,
    Tidy,
    /// Ask once more for the menus of an app that was still starting.
    Menus,
    /// See whether the person is done with the Mac's own menu bar.
    Peek,
    /// The bar is back in its place.
    Back,
    /// The caret in the settings blinks.
    Caret,
    #[cfg(feature = "demo")]
    Demo,
}

pub enum Event {
    /// A worker changed something; `state::take_changes` says what.
    Changed,
    /// Another app came to the front.
    Front,
    /// An app started or ended.
    Running,
    Displays,
    /// Transparency, motion, colours, language or power saving may have changed.
    Look,
    /// The displays went dark or came back.
    Dark(bool),
    Timer(Timer),
    /// The wallpaper behind a bar is ready.
    Wall(usize, Option<crate::image::Wall>),
    Move(HWND, f32, f32),
    Leave(HWND),
    Press(HWND, f32, f32),
    /// The other button, or a click with control held.
    Other(HWND),
    Release(HWND, f32, f32),
    Wheel(HWND, f32, f32),
    Key(Stroke),
    /// Letters, as the keyboard and the input method make them.
    Text(String),
    /// Another app's window was pressed (true), or the panel lost the keyboard.
    Away(bool),
}

/// A key that was pressed, and the ones held down with it.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Stroke {
    pub code: u16,
    /// What the key is called on this keyboard, whatever is held down.
    pub letter: Option<char>,
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
    pub cmd: bool,
}

impl Stroke {
    fn of(e: &NSEvent) -> Stroke {
        let held = |flag| e.modifierFlags().contains(flag);
        Stroke {
            code: e.keyCode(),
            letter: e.charactersIgnoringModifiers().and_then(|s| s.to_string().to_lowercase().chars().next()),
            shift: held(NSEventModifierFlags::Shift),
            ctrl: held(NSEventModifierFlags::Control),
            alt: held(NSEventModifierFlags::Option),
            cmd: held(NSEventModifierFlags::Command),
        }
    }
}

thread_local! {
    /// Where the caret is in the panel's window, in points from its top left, while letters go into a field.
    static CARET: Cell<Option<CGRect>> = const { Cell::new(None) };
    /// How many letters the input method is still working on, such as an accent that waits for its letter.
    static MARKED: Cell<usize> = const { Cell::new(0) };
    /// The input method had no use for the key.
    static PASSED: Cell<bool> = const { Cell::new(false) };
    static OVER_TEXT: Cell<bool> = const { Cell::new(false) };
}

/// Says where letters are written, or that they are not.
pub fn write_at(caret: Option<CGRect>) {
    CARET.set(caret);
    if caret.is_none() {
        MARKED.set(0);
    }
}

/// Whether the pointer in the panel is the one for text.
pub fn point_at_text(on: bool) {
    if OVER_TEXT.replace(on) != on {
        if on { NSCursor::IBeamCursor() } else { NSCursor::arrowCursor() }.set();
    }
}

fn letters(text: &AnyObject) -> String {
    let plain = text.downcast_ref::<NSString>().map(|s| s.to_string());
    plain.or_else(|| text.downcast_ref::<NSAttributedString>().map(|s| s.string().to_string())).unwrap_or_default()
}

thread_local! {
    static INBOX: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static COMING: Cell<bool> = const { Cell::new(false) };
    /// Counts up whenever a timer is set or stopped, so an older one that fires is known to be stale.
    static TIMERS: RefCell<Vec<(Timer, u32)>> = const { RefCell::new(Vec::new()) };
    static WINDOWS: RefCell<Vec<Option<Window>>> = const { RefCell::new(Vec::new()) };
}

/// Writes down something that happened on the main thread.
pub fn push(event: Event) {
    INBOX.with_borrow_mut(|all| {
        // Only the last of several pointer moves matters.
        if let (Event::Move(a, ..), Some(Event::Move(b, ..))) = (&event, all.last()) {
            if a == b {
                all.pop();
            }
        }
        all.push(event);
    });
    if !COMING.replace(true) {
        DispatchQueue::main().exec_async(|| {
            COMING.set(false);
            crate::app::act_on(INBOX.take());
        });
    }
}

/// The same from any thread.
pub fn post(event: impl FnOnce() -> Event + Send + 'static) {
    DispatchQueue::main().exec_async(move || push(event()));
}

/// Lets the window thread know that the state changed. Called from any thread.
pub fn wake() {
    post(|| Event::Changed);
}

fn count(t: Timer) -> u32 {
    TIMERS.with_borrow_mut(|all| {
        let i = all.iter().position(|(other, _)| *other == t).unwrap_or_else(|| {
            all.push((t, 0));
            all.len() - 1
        });
        all[i].1 = all[i].1.wrapping_add(1);
        all[i].1
    })
}

/// Sets a timer, again from the start if it was already running.
pub fn after(t: Timer, ms: u32) {
    let n = count(t);
    let when = DispatchTime::NOW.time(ms as i64 * 1_000_000);
    let _ = DispatchQueue::main().after(when, move || {
        if TIMERS.with_borrow(|all| all.contains(&(t, n))) {
            push(Event::Timer(t));
        }
    });
}

pub fn stop(t: Timer) {
    count(t);
}

// ---------- Displays ----------
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Display {
    /// The display in device pixels, starting at its own top left corner.
    pub screen: RECT,
    pub k: f32,
    /// Its number, which stays the same while it is connected.
    pub monitor: u32,
    /// Where it is among the others, in points from the bottom left, as windows are placed.
    pub frame: CGRect,
    /// The height of the Mac's menu bar here, which this bar covers exactly.
    pub tall: f32,
    /// Where the camera's housing starts and ends, on displays that have one.
    pub notch: Option<(f32, f32)>,
}

fn number(screen: &NSScreen) -> u32 {
    let id = screen.deviceDescription().objectForKey(ns_string!("NSScreenNumber"));
    id.and_then(|n| n.downcast::<NSNumber>().ok()).map_or(0, |n| n.as_u32())
}

fn describe(s: &NSScreen, bar: f64) -> Display {
    let (frame, seen, k) = (s.frame(), s.visibleFrame(), s.backingScaleFactor());
    let top = |r: CGRect| r.origin.y + r.size.height;
    let (mut tall, mut notch) = ((top(frame) - top(seen)).max(bar), None);
    // Both came with macOS 12, and the first Macs with a notch.
    if s.respondsToSelector(sel!(safeAreaInsets)) {
        tall = tall.max(s.safeAreaInsets().top);
        let (left, right) = (s.auxiliaryTopLeftArea(), s.auxiliaryTopRightArea());
        if left.size.width > 0.0 && right.size.width > 0.0 {
            notch = Some(((left.origin.x + left.size.width - frame.origin.x) as f32, (right.origin.x - frame.origin.x) as f32));
        }
    }
    let device = |v: f64| (v * k).round() as i32;
    Display {
        screen: RECT { left: 0, top: 0, right: device(frame.size.width), bottom: device(frame.size.height) },
        k: k as f32,
        monitor: number(s),
        frame,
        tall: tall.clamp(22.0, 46.0).round() as f32,
        notch,
    }
}

/// Every display, the main one first.
pub fn displays(mtm: MainThreadMarker) -> Vec<Display> {
    let bar = NSStatusBar::systemStatusBar().thickness();
    let mut all: Vec<Display> = NSScreen::screens(mtm).iter().map(|s| describe(&s, bar)).collect();
    // Mirrored displays share one number's place; one bar is enough there.
    all.dedup_by(|b, a| a.frame == b.frame);
    // With "Displays have separate Spaces" off, only the main display has a menu bar whose place this one can take.
    if !NSScreen::screensHaveSeparateSpaces(mtm) {
        all.truncate(1);
    }
    all
}

pub fn screen(mtm: MainThreadMarker, monitor: u32) -> Option<Retained<NSScreen>> {
    NSScreen::screens(mtm).iter().find(|s| number(s) == monitor)
}

/// The display that the person is working on.
pub fn front_display(mtm: MainThreadMarker) -> u32 {
    NSScreen::mainScreen(mtm).map_or(0, |s| number(&s))
}

// ---------- Windows ----------
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Lies dark over the Mac's menu bar, and takes the pointer there without ever becoming the active window.
    Strip,
    /// Shows the bar and its light. Clicks pass through.
    View,
    /// Shows the open panel and takes the keyboard.
    Sheet,
}

define_class!(
    // SAFETY: NSPanel may be subclassed, and nothing here breaks what it promises.
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "OrvynBarPanel"]
    #[ivars = Kind]
    struct Panel;

    impl Panel {
        /// A window without a title bar otherwise never gets the keyboard.
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            *self.ivars() == Kind::Sheet
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }

        #[unsafe(method(resignKeyWindow))]
        fn resign_key(&self) {
            let _: () = unsafe { msg_send![super(self), resignKeyWindow] };
            push(Event::Away(false));
        }

        /// macOS would move a window that touches the menu bar down below it.
        #[unsafe(method(constrainFrameRect:toScreen:))]
        fn constrain(&self, frame: NSRect, _: Option<&NSScreen>) -> NSRect {
            frame
        }
    }
);

define_class!(
    // SAFETY: NSView may be subclassed, and nothing here breaks what it promises.
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "OrvynBarView"]
    #[ivars = HWND]
    struct Surface;

    impl Surface {
        #[unsafe(method(acceptsFirstMouse:))]
        fn first_mouse(&self, _: Option<&NSEvent>) -> bool {
            true
        }

        /// Everything in the window is this view's business. The views inside it would swallow the first click.
        #[unsafe(method(hitTest:))]
        fn hit(&self, at: NSPoint) -> *const NSView {
            let frame = self.frame();
            let inside = |at: f64, from: f64, long: f64| (from..from + long).contains(&at);
            let hit = inside(at.x, frame.origin.x, frame.size.width) && inside(at.y, frame.origin.y, frame.size.height);
            if hit {
                &**self
            } else {
                std::ptr::null()
            }
        }

        #[unsafe(method(acceptsFirstResponder))]
        fn first_responder(&self) -> bool {
            true
        }

        #[unsafe(method(mouseMoved:))]
        fn moved(&self, e: &NSEvent) {
            self.at(e, Event::Move);
        }

        #[unsafe(method(mouseEntered:))]
        fn entered(&self, e: &NSEvent) {
            self.at(e, Event::Move);
        }

        #[unsafe(method(mouseDragged:))]
        fn dragged(&self, e: &NSEvent) {
            self.at(e, Event::Move);
        }

        #[unsafe(method(mouseExited:))]
        fn exited(&self, _: &NSEvent) {
            push(Event::Leave(*self.ivars()));
        }

        #[unsafe(method(mouseDown:))]
        fn down(&self, e: &NSEvent) {
            if e.modifierFlags().contains(NSEventModifierFlags::Control) {
                push(Event::Other(*self.ivars()));
            } else {
                self.at(e, Event::Press);
            }
        }

        #[unsafe(method(mouseUp:))]
        fn up(&self, e: &NSEvent) {
            self.at(e, Event::Release);
        }

        #[unsafe(method(rightMouseDown:))]
        fn other(&self, _: &NSEvent) {
            push(Event::Other(*self.ivars()));
        }

        #[unsafe(method(scrollWheel:))]
        fn wheel(&self, e: &NSEvent) {
            // A finger on a trackpad moves the panel as far as itself; a wheel moves it by notches of 84 points.
            let by = e.scrollingDeltaY() as f32;
            let notches = if e.hasPreciseScrollingDeltas() { by / 84.0 } else { by.clamp(-3.0, 3.0) };
            if notches != 0.0 {
                let x = self.convertPoint_fromView(e.locationInWindow(), None).x as f32;
                push(Event::Wheel(*self.ivars(), x, notches));
            }
        }

        #[unsafe(method(keyDown:))]
        fn key(&self, e: &NSEvent) {
            let stroke = Stroke::of(e);
            if CARET.get().is_none() || stroke.cmd || stroke.ctrl {
                return push(Event::Key(stroke));
            }
            // The keyboard's input method goes first. What it has no use for comes back as a command.
            PASSED.set(false);
            self.interpretKeyEvents(&NSArray::from_slice(&[e]));
            if PASSED.get() {
                push(Event::Key(stroke));
            }
        }

        /// Shortcuts with Command never become a `keyDown:` if anything else wants them.
        #[unsafe(method(performKeyEquivalent:))]
        fn shortcut(&self, e: &NSEvent) -> bool {
            let stroke = Stroke::of(e);
            if stroke.cmd {
                push(Event::Key(stroke));
            }
            stroke.cmd
        }
    }

    // SAFETY: the text belongs to `app`; here only the letters that come in and the place of the caret are known, and
    // everything that asks for more is told that there is nothing.
    unsafe impl NSTextInputClient for Surface {
        #[unsafe(method(insertText:replacementRange:))]
        fn insert(&self, text: &AnyObject, _: NSRange) {
            MARKED.set(0);
            push(Event::Text(letters(text)));
        }

        #[unsafe(method(doCommandBySelector:))]
        fn command(&self, _: Sel) {
            PASSED.set(true);
        }

        #[unsafe(method(setMarkedText:selectedRange:replacementRange:))]
        fn mark(&self, text: &AnyObject, _: NSRange, _: NSRange) {
            MARKED.set(letters(text).encode_utf16().count());
        }

        #[unsafe(method(unmarkText))]
        fn unmark(&self) {
            MARKED.set(0);
        }

        #[unsafe(method(selectedRange))]
        fn selected(&self) -> NSRange {
            NSRange::new(MARKED.get(), 0)
        }

        #[unsafe(method(markedRange))]
        fn marked(&self) -> NSRange {
            if MARKED.get() > 0 {
                NSRange::new(0, MARKED.get())
            } else {
                NSRange::new(NSNotFound as usize, 0)
            }
        }

        #[unsafe(method(hasMarkedText))]
        fn has_marked(&self) -> bool {
            MARKED.get() > 0
        }

        #[unsafe(method_id(attributedSubstringForProposedRange:actualRange:))]
        fn part(&self, _: NSRange, _: NSRangePointer) -> Option<Retained<NSAttributedString>> {
            None
        }

        #[unsafe(method_id(validAttributesForMarkedText))]
        fn attributes(&self) -> Retained<NSArray<NSAttributedStringKey>> {
            NSArray::new()
        }

        /// Where the list of an input method opens: under the caret.
        #[unsafe(method(firstRectForCharacterRange:actualRange:))]
        fn first_rect(&self, _: NSRange, _: NSRangePointer) -> NSRect {
            let (c, tall) = (CARET.get().unwrap_or(CGRect::ZERO), self.bounds().size.height);
            let at = CGRect::new(CGPoint::new(c.origin.x, tall - c.origin.y - c.size.height), c.size);
            self.window().map_or(at, |w| w.convertRectToScreen(self.convertRect_toView(at, None)))
        }

        #[unsafe(method(characterIndexForPoint:))]
        fn index(&self, _: NSPoint) -> usize {
            0
        }
    }
);

impl Surface {
    /// Writes down where the pointer is, in points from the top left.
    fn at(&self, e: &NSEvent, what: fn(HWND, f32, f32) -> Event) {
        let p = self.convertPoint_fromView(e.locationInWindow(), None);
        push(what(*self.ivars(), p.x as f32, (self.bounds().size.height - p.y) as f32));
    }
}

struct Window {
    panel: Retained<Panel>,
    /// Turns the coordinates over, so that everything in it counts from the top left.
    top: Retained<CALayer>,
    stage: Visual,
    kind: Kind,
}

fn with<T>(hwnd: HWND, f: impl FnOnce(&Window) -> T) -> Option<T> {
    WINDOWS.with_borrow(|all| all.get(hwnd.0)?.as_ref().map(f))
}

pub fn create(mtm: MainThreadMarker, kind: Kind) -> HWND {
    let hwnd = HWND(WINDOWS.with_borrow(Vec::len));
    let style = NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel;
    let empty = CGRect::new(CGPoint::ZERO, CGSize::new(10.0, 10.0));
    let panel = Panel::alloc(mtm).set_ivars(kind);
    let panel: Retained<Panel> = unsafe {
        msg_send![super(panel), initWithContentRect: empty, styleMask: style, backing: NSBackingStoreType::Buffered, defer: false]
    };
    unsafe { panel.setReleasedWhenClosed(false) };
    // Above the Mac's menu bar and the icons in it, below any menu that opens.
    panel.setLevel(NSStatusWindowLevel + if kind == Kind::Strip { 1 } else { 2 });
    let everywhere = NSWindowCollectionBehavior::CanJoinAllSpaces | NSWindowCollectionBehavior::Stationary;
    panel.setCollectionBehavior(everywhere | NSWindowCollectionBehavior::IgnoresCycle | NSWindowCollectionBehavior::FullScreenNone);
    panel.setHasShadow(false);
    panel.setHidesOnDeactivate(false);
    panel.setCanHide(false);
    panel.setMovable(false);
    panel.setExcludedFromWindowsMenu(true);
    panel.setAnimationBehavior(NSWindowAnimationBehavior::None);
    panel.setOpaque(kind == Kind::Strip);
    let dark = NSColor::colorWithSRGBRed_green_blue_alpha(0.055, 0.059, 0.075, 1.0);
    panel.setBackgroundColor(Some(&*if kind == Kind::Strip { dark } else { NSColor::clearColor() }));
    // Said outright, so that see-through places of the panel's window take clicks too.
    panel.setIgnoresMouseEvents(kind == Kind::View);
    panel.setAcceptsMouseMovedEvents(kind != Kind::View);

    let surface = Surface::alloc(mtm).set_ivars(hwnd);
    let surface: Retained<Surface> = unsafe { msg_send![super(surface), initWithFrame: empty] };
    if kind != Kind::View {
        let options = NSTrackingAreaOptions::MouseMoved
            | NSTrackingAreaOptions::MouseEnteredAndExited
            | NSTrackingAreaOptions::ActiveAlways
            | NSTrackingAreaOptions::InVisibleRect;
        let owner: &AnyObject = surface.as_ref();
        let area =
            unsafe { NSTrackingArea::initWithRect_options_owner_userInfo(NSTrackingArea::alloc(), empty, options, Some(owner), None) };
        surface.addTrackingArea(&area);
    }
    let (top, stage) = (CALayer::layer(), Visual::new());
    if kind != Kind::Strip {
        surface.setWantsLayer(true);
        let host = NSView::initWithFrame(NSView::alloc(mtm), empty);
        let layer = CALayer::layer();
        host.setLayer(Some(&layer));
        host.setWantsLayer(true);
        host.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
        surface.addSubview(&host);
        top.setAnchorPoint(CGPoint::ZERO);
        top.setGeometryFlipped(true);
        top.addSublayer(stage.layer());
        layer.addSublayer(&top);
    }
    panel.setContentView(Some(&surface));
    WINDOWS.with_borrow_mut(|all| all.push(Some(Window { panel, top, stage, kind })));
    hwnd
}

/// The top of a window's tree, and for the panel's window the view that its glass goes into.
pub fn stage(hwnd: HWND) -> (Visual, Option<Retained<NSView>>) {
    let found = with(hwnd, |w| (w.stage.clone(), if w.kind == Kind::Sheet { w.panel.contentView() } else { None }));
    found.unwrap_or_else(|| (Visual::new(), None))
}

/// Moves a window, in points. One unit of its tree is one device pixel.
pub fn place(hwnd: HWND, frame: CGRect, k: f32) {
    with(hwnd, |w| {
        w.panel.setFrame_display(frame, false);
        let one = 1.0 / k as f64;
        w.top.setBounds(CGRect::new(CGPoint::ZERO, frame.size));
        w.stage.layer().setAffineTransform(CGAffineTransform { a: one, b: 0.0, c: 0.0, d: one, tx: 0.0, ty: 0.0 });
    });
}

pub fn show(hwnd: HWND, on: bool) {
    with(hwnd, |w| {
        if !on {
            w.panel.orderOut(None);
        } else if w.kind == Kind::Sheet && !cfg!(feature = "demo") {
            // The panel gets the keyboard while the app below it stays the active one, as with the Mac's own menus.
            w.panel.makeKeyAndOrderFront(None);
        } else {
            w.panel.orderFrontRegardless();
        }
    });
}

pub fn has_keys(hwnd: HWND) -> bool {
    with(hwnd, |w| w.panel.isKeyWindow()).unwrap_or(false)
}

/// Takes a window away for good.
pub fn destroy(hwnd: HWND) {
    show(hwnd, false);
    let gone = WINDOWS.with_borrow_mut(|all| all.get_mut(hwnd.0).and_then(Option::take));
    if let Some(w) = gone {
        w.panel.close();
    }
}

/// The pointer, in points from the bottom left of the main display.
pub fn pointer() -> CGPoint {
    NSEvent::mouseLocation()
}

/// Whether any app has a menu open. Only where windows are is looked at, which needs no permission.
pub fn menu_is_open() -> bool {
    const MENUS: i32 = 101;
    let Some(all) = CGWindowListCopyWindowInfo(CGWindowListOption::OptionOnScreenOnly, 0) else { return false };
    // SAFETY: this list holds one dictionary for each window, with texts as its keys.
    let all = unsafe { all.cast_unchecked::<CFDictionary<CFString, CFType>>() };
    let level = |w: CFRetained<CFDictionary<CFString, CFType>>| w.get(unsafe { kCGWindowLayer })?.downcast::<CFNumber>().ok()?.as_i32();
    all.iter().any(|w| level(w) == Some(MENUS))
}

// ---------- News from the system ----------
/// Listens for as long as the program runs.
fn listen(center: &NSNotificationCenter, name: &NSNotificationName, event: fn() -> Event) {
    let block = RcBlock::new(move |_: NonNull<NSNotification>| push(event()));
    let queue = NSOperationQueue::mainQueue();
    let kept = unsafe { center.addObserverForName_object_queue_usingBlock(Some(name), None, Some(&queue), &block) };
    std::mem::forget(kept);
}

pub fn watch() {
    let (own, apps) = (NSNotificationCenter::defaultCenter(), NSWorkspace::sharedWorkspace().notificationCenter());
    unsafe {
        listen(&own, NSApplicationDidChangeScreenParametersNotification, || Event::Displays);
        listen(&own, NSCurrentLocaleDidChangeNotification, || Event::Look);
        listen(&own, NSSystemTimeZoneDidChangeNotification, || Event::Look);
        listen(&own, NSSystemClockDidChangeNotification, || Event::Look);
        if cfg!(target_arch = "aarch64") || NSProcessInfo::processInfo().operatingSystemVersion().majorVersion >= 12 {
            listen(&own, ns_string!("NSProcessInfoPowerStateDidChangeNotification"), || Event::Look);
        }
        listen(&apps, NSWorkspaceAccessibilityDisplayOptionsDidChangeNotification, || Event::Look);
        listen(&apps, NSWorkspaceDidActivateApplicationNotification, || Event::Front);
        listen(&apps, NSWorkspaceActiveSpaceDidChangeNotification, || Event::Front);
        listen(&apps, NSWorkspaceDidLaunchApplicationNotification, || Event::Running);
        listen(&apps, NSWorkspaceDidTerminateApplicationNotification, || Event::Running);
        listen(&apps, NSWorkspaceScreensDidSleepNotification, || Event::Dark(true));
        listen(&apps, NSWorkspaceScreensDidWakeNotification, || Event::Dark(false));
    }
}

thread_local! {
    static ELSEWHERE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
}

/// While a panel is open, a press in any other app's window closes it.
pub fn watch_elsewhere(on: bool) {
    ELSEWHERE.with_borrow_mut(|monitor| match (on, monitor.is_some()) {
        (true, false) => {
            let mask = NSEventMask::LeftMouseDown | NSEventMask::RightMouseDown | NSEventMask::OtherMouseDown;
            let block = RcBlock::new(|_: NonNull<NSEvent>| push(Event::Away(true)));
            *monitor = NSEvent::addGlobalMonitorForEventsMatchingMask_handler(mask, &block);
        }
        (false, true) => {
            if let Some(m) = monitor.take() {
                unsafe { NSEvent::removeMonitor(&m) };
            }
        }
        _ => {}
    });
}
