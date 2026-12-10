//! macOS: zamene za Windows-only module. Prozor i fullscreen rade; wallpaper, tray i
//! vsync ticker su za sada prazni (vraćaju None / false).

pub mod screens_list {
    use crate::sys::screens::Screen;

    use std::ffi::c_void;

    /// Pravougaonik u tačkama (points), CoreGraphics koordinate: (0,0) gore levo na glavnom ekranu.
    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    pub struct CGRect {
        pub x: f64,
        pub y: f64,
        pub w: f64,
        pub h: f64,
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGGetActiveDisplayList(max: u32, displays: *mut u32, count: *mut u32) -> i32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGDisplayCopyDisplayMode(display: u32) -> *mut c_void;
        fn CGDisplayModeGetPixelWidth(mode: *mut c_void) -> usize;
        fn CGDisplayModeRelease(mode: *mut c_void);
    }

    /// Svaki ekran: (u fizičkim pikselima, u tačkama). Poreklo u pikselima = tačke × skala tog ekrana.
    // ponytail: ekrani različite skale nemaju zajednički pikselni koordinatni sistem; "span" preko njih je približan.
    pub fn displays() -> Vec<(Screen, CGRect)> {
        let mut ids = [0u32; 16];
        let mut n = 0u32;
        unsafe { CGGetActiveDisplayList(16, ids.as_mut_ptr(), &mut n) };
        let main = unsafe { CGMainDisplayID() };
        ids[..n as usize]
            .iter()
            .map(|&id| {
                let b = unsafe { CGDisplayBounds(id) };
                let mode = unsafe { CGDisplayCopyDisplayMode(id) };
                let px = if mode.is_null() { b.w } else { unsafe { CGDisplayModeGetPixelWidth(mode) as f64 } };
                if !mode.is_null() {
                    unsafe { CGDisplayModeRelease(mode) };
                }
                let s = px / b.w.max(1.0);
                (Screen { x: (b.x * s) as i32, y: (b.y * s) as i32, w: (b.w * s) as i32, h: (b.h * s) as i32, primary: id == main }, b)
            })
            .collect()
    }

    pub fn list() -> Vec<Screen> {
        displays().into_iter().map(|d| d.0).collect()
    }

    /// Visina glavnog ekrana u tačkama (za prevod u Cocoa koordinate, gde y raste nagore).
    pub fn main_height() -> f64 {
        unsafe { CGDisplayBounds(CGMainDisplayID()) }.h
    }
}

/// Uspostavljene TCP konekcije po procesu, preko libproc. Bez root-a vidi samo procese
/// trenutnog korisnika (sistemski demoni ostaju bez mehurića).
pub mod net {
    use crate::sys::geo::Geo;
    use std::ffi::c_void;
    use std::net::{Ipv4Addr, Ipv6Addr};

    pub struct Conn {
        pub pid: u32,
        pub code: u16,
        pub key: u64,
    }

    extern "C" {
        fn proc_listallpids(buf: *mut c_void, size: i32) -> i32;
        fn proc_pidinfo(pid: i32, flavor: i32, arg: u64, buf: *mut c_void, size: i32) -> i32;
        fn proc_pidfdinfo(pid: i32, fd: i32, flavor: i32, buf: *mut c_void, size: i32) -> i32;
    }

    // Vrednosti iz <sys/proc_info.h> (MacOSX27.2 SDK, offsetof preko clang -S).
    const PROC_PIDLISTFDS: i32 = 1;
    const PROC_PIDFDSOCKETINFO: i32 = 3;
    const PROX_FDTYPE_SOCKET: u32 = 2;
    const SOCKINFO_TCP: i32 = 2;
    const TSI_S_ESTABLISHED: i32 = 4;
    const INI_IPV4: u8 = 1;
    const INI_IPV6: u8 = 2;
    const SOCKET_FDINFO_SIZE: usize = 792;
    const OFF_KIND: usize = 256;
    const OFF_FPORT: usize = 264;
    const OFF_LPORT: usize = 268;
    const OFF_VFLAG: usize = 288;
    const OFF_FADDR6: usize = 296;
    const OFF_FADDR4: usize = 308;
    const OFF_STATE: usize = 344;

    fn i32_at(b: &[u8], o: usize) -> i32 {
        i32::from_ne_bytes(b[o..o + 4].try_into().unwrap())
    }

    fn fnv(parts: &[&[u8]]) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for b in parts.iter().flat_map(|p| p.iter()) {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h
    }

    fn pids() -> Vec<i32> {
        let n = unsafe { proc_listallpids(std::ptr::null_mut(), 0) }.max(0) as usize + 64;
        let mut buf = vec![0i32; n];
        let got = unsafe { proc_listallpids(buf.as_mut_ptr() as *mut c_void, (n * 4) as i32) }.max(0) as usize;
        buf.truncate(got.min(n));
        buf
    }

    /// (fd, tip) parovi otvorenih fajl deskriptora procesa.
    fn fds(pid: i32) -> Vec<(i32, u32)> {
        let size = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        if size <= 0 {
            return Vec::new();
        }
        let mut buf = vec![0u32; size as usize / 4 + 32];
        let got = unsafe { proc_pidinfo(pid, PROC_PIDLISTFDS, 0, buf.as_mut_ptr() as *mut c_void, (buf.len() * 4) as i32) };
        buf[..(got.max(0) as usize / 4).min(buf.len())].chunks_exact(2).map(|c| (c[0] as i32, c[1])).collect()
    }

    pub fn connections(geo: &Geo) -> Vec<Conn> {
        let mut out = Vec::new();
        let mut info = vec![0u8; SOCKET_FDINFO_SIZE];
        for pid in pids() {
            for (fd, kind) in fds(pid) {
                if kind != PROX_FDTYPE_SOCKET {
                    continue;
                }
                let got = unsafe { proc_pidfdinfo(pid, fd, PROC_PIDFDSOCKETINFO, info.as_mut_ptr() as *mut c_void, SOCKET_FDINFO_SIZE as i32) };
                if got as usize != SOCKET_FDINFO_SIZE || i32_at(&info, OFF_KIND) != SOCKINFO_TCP || i32_at(&info, OFF_STATE) != TSI_S_ESTABLISHED {
                    continue;
                }
                let vflag = info[OFF_VFLAG];
                let code = if vflag & INI_IPV4 != 0 {
                    let a = &info[OFF_FADDR4..OFF_FADDR4 + 4];
                    geo.v4(Ipv4Addr::new(a[0], a[1], a[2], a[3]))
                } else if vflag & INI_IPV6 != 0 {
                    let a: [u8; 16] = info[OFF_FADDR6..OFF_FADDR6 + 16].try_into().unwrap();
                    geo.v6(Ipv6Addr::from(a))
                } else {
                    None
                };
                let Some(code) = code else { continue };
                let key = fnv(&[&[vflag], &info[OFF_LPORT..OFF_LPORT + 4], &info[OFF_FADDR6..OFF_FADDR6 + 16], &info[OFF_FPORT..OFF_FPORT + 4]]);
                out.push(Conn { pid: pid as u32, code, key });
            }
        }
        out
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn sees_own_outgoing_connection() {
            let addr = "1.1.1.1:443".parse().unwrap();
            let Ok(_s) = std::net::TcpStream::connect_timeout(&addr, std::time::Duration::from_secs(3)) else { return }; // bez mreže: preskoči
            let geo = crate::sys::geo::Geo::load().expect("geo table");
            let me = std::process::id();
            assert!(super::connections(&geo).iter().any(|c| c.pid == me && c.code != 0), "own connection to 1.1.1.1 not found");
        }
    }
}

pub mod vsync {
    use std::time::Instant;

    pub struct Timing {
        pub vblank: i64,
        pub period: i64,
        pub hz: f32,
    }

    pub fn qpc() -> i64 {
        thread_local!(static START: Instant = Instant::now());
        START.with(|s| s.elapsed().as_nanos() as i64)
    }

    pub fn qpc_frequency() -> i64 {
        1_000_000_000
    }

    pub fn timing() -> Option<Timing> {
        None
    }

    pub fn divisor(_refresh_hz: f32, _target_fps: f32) -> Option<u32> {
        None
    }

    pub struct Ticker;

    impl Ticker {
        pub fn spawn(_wake: impl Fn() + Send + 'static) -> Option<Ticker> {
            None
        }
        pub fn set_step(&self, _step: u32) {}
        pub fn hz(&self) -> Option<f32> {
            None
        }
        pub fn healthy(&self) -> bool {
            false
        }
        pub fn ack(&self) {}
    }
}

/// Live wallpaper: NSWindow odmah iznad slike desktopa a ispod Finder ikonica, na svim Spaces,
/// bez miša. Klikovi na desktop idu Finder-u; ovde se samo poluje NSEvent (bez Accessibility dozvole).
pub mod wallpaper {
    use super::screens_list;
    use objc2::encode::{Encode, Encoding};
    use objc2::runtime::{AnyClass, AnyObject, Bool};
    use objc2::{class, msg_send};
    use std::ffi::c_void;
    pub type HWND = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSPoint {
        x: f64,
        y: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSSize {
        w: f64,
        h: f64,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct NSRect {
        o: NSPoint,
        s: NSSize,
    }
    unsafe impl Encode for NSPoint {
        const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for NSSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }
    unsafe impl Encode for NSRect {
        const ENCODING: Encoding = Encoding::Struct("CGRect", &[NSPoint::ENCODING, NSSize::ENCODING]);
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGWindowLevelForKey(key: i32) -> i32;
        fn CGWindowListCreate(option: u32, relative_to: u32) -> *const c_void;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFArrayGetCount(a: *const c_void) -> isize;
        fn CFArrayGetValueAtIndex(a: *const c_void, i: isize) -> *const c_void;
        fn CFRelease(p: *const c_void);
    }
    const K_CG_DESKTOP_WINDOW_LEVEL_KEY: i32 = 2;
    const ON_SCREEN_ONLY: u32 = 1;
    const EXCLUDE_DESKTOP_ELEMENTS: u32 = 16;
    // canJoinAllSpaces | stationary | ignoresCycle
    const BEHAVIOR: usize = 1 | 16 | 64;

    /// NSWindow iz NSView pokazivača koji daje winit.
    unsafe fn window_of(view: HWND) -> Option<&'static AnyObject> {
        let view = (view as *const AnyObject).as_ref()?;
        let w: *mut AnyObject = msg_send![view, window];
        w.as_ref()
    }

    /// Pikselni pravougaonik ekrana → Cocoa okvir u tačkama (poreklo dole levo).
    fn cocoa_frame(rect: (i32, i32, i32, i32)) -> NSRect {
        let ds = screens_list::displays();
        let b = ds.iter().find(|d| d.0.rect() == rect).map(|d| d.1).unwrap_or_else(|| {
            // Span preko više ekrana: približno, skalom glavnog ekrana.
            let s = ds.iter().find(|d| d.0.primary).map(|d| d.0.w as f64 / d.1.w).unwrap_or(1.0);
            screens_list::CGRect { x: rect.0 as f64 / s, y: rect.1 as f64 / s, w: rect.2 as f64 / s, h: rect.3 as f64 / s }
        });
        NSRect { o: NSPoint { x: b.x, y: screens_list::main_height() - (b.y + b.h) }, s: NSSize { w: b.w, h: b.h } }
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Strategy {
        WorkerW,
        Progman,
    }

    #[derive(Clone, Copy, PartialEq, Eq, Debug)]
    pub enum Restore {
        Redraw,
        Notify,
        Reload,
    }

    pub struct Desktop {
        pub progman: HWND,
        pub def_view: HWND,
        pub workerw: HWND,
        pub nested: bool,
    }

    pub struct Attached {
        pub strategy: Strategy,
        pub nested: bool,
    }

    pub fn find_desktop() -> Option<Desktop> {
        None
    }
    pub fn attach(hwnd: HWND, rect: (i32, i32, i32, i32), _prefer: Option<Strategy>) -> Result<Attached, String> {
        let win = unsafe { window_of(hwnd) }.ok_or("No NSWindow for the aquarium view.")?;
        let frame = cocoa_frame(rect);
        unsafe {
            // +1: iznad slike desktopa (isti nivo, crta je Dock), ispod ikonica (desktop + 20).
            let level = CGWindowLevelForKey(K_CG_DESKTOP_WINDOW_LEVEL_KEY) as isize + 1;
            let _: () = msg_send![win, setLevel: level];
            let _: () = msg_send![win, setCollectionBehavior: BEHAVIOR];
            let _: () = msg_send![win, setIgnoresMouseEvents: Bool::YES];
            let _: () = msg_send![win, setHasShadow: Bool::NO];
            let _: () = msg_send![win, setFrame: frame, display: Bool::YES];
            let _: () = msg_send![win, orderFrontRegardless];
        }
        Ok(Attached { strategy: Strategy::WorkerW, nested: false })
    }

    pub fn detach(hwnd: HWND) {
        if let Some(win) = unsafe { window_of(hwnd) } {
            unsafe {
                let _: () = msg_send![win, setLevel: 0isize];
                let _: () = msg_send![win, setCollectionBehavior: 0usize];
                let _: () = msg_send![win, setIgnoresMouseEvents: Bool::NO];
            }
        }
    }

    fn pressed(bit: usize) -> bool {
        let buttons: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        buttons & bit != 0
    }

    /// Da li je prozor sa datim brojem obična aplikacija (a ne desktop: slika, Finder ikonice, mi).
    fn is_app_window(number: isize) -> bool {
        unsafe {
            let list = CGWindowListCreate(ON_SCREEN_ONLY | EXCLUDE_DESKTOP_ELEMENTS, 0);
            if list.is_null() {
                return false;
            }
            let found = (0..CFArrayGetCount(list)).any(|i| CFArrayGetValueAtIndex(list, i) as isize == number);
            CFRelease(list);
            found
        }
    }
    pub fn restore_desktop(_how: Restore) {}
    pub fn probe_mean(_region: (i32, i32, i32, i32)) -> Option<(u32, u32, u32)> {
        None
    }
    /// Kursor u pikselima akvarijuma, ako je iznad desktopa (a ne iznad nekog prozora ili Dock-a).
    pub fn cursor_on_desktop(own: HWND) -> Option<(i32, i32)> {
        let win = unsafe { window_of(own) }?;
        let nsevent: &AnyClass = class!(NSEvent);
        let nswindow: &AnyClass = class!(NSWindow);
        let m: NSPoint = unsafe { msg_send![nsevent, mouseLocation] };
        let under: isize = unsafe { msg_send![nswindow, windowNumberAtPoint: m, belowWindowWithWindowNumber: 0isize] };
        if is_app_window(under) {
            return None;
        }
        let f: NSRect = unsafe { msg_send![win, frame] };
        let s: f64 = unsafe { msg_send![win, backingScaleFactor] };
        Some((((m.x - f.o.x) * s) as i32, ((f.o.y + f.s.h - m.y) * s) as i32))
    }
    pub fn left_button_down() -> bool {
        pressed(1)
    }
    pub fn middle_button_down() -> bool {
        pressed(4)
    }
    pub fn covered_screens(_own: HWND, screens: &[(i32, i32, i32, i32)]) -> Vec<bool> {
        vec![false; screens.len()]
    }
    pub fn desktop_covered(_own: HWND, _screens: &[(i32, i32, i32, i32)]) -> bool {
        false
    }
    pub fn describe(_hwnd: HWND) -> String {
        String::new()
    }
    pub fn capture_region(_root: HWND, _region: (i32, i32, i32, i32)) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
    pub fn root_of(hwnd: HWND) -> HWND {
        hwnd
    }
}

/// Menu bar ikonica (NSStatusItem). Meni se pravi iznova pri svakom otvaranju, kao na Windows-u.
pub mod tray {
    use crate::lang::{self, Lang, Msg};
    use crate::sys::screens::{self, Choice};
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, NSObject, Sel};
    use objc2::{class, declare_class, msg_send, msg_send_id, mutability, sel, ClassType, DeclaredClass};
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex};

    // ponytail: kopija TrayCmd, F_* i numeracije iz tray.rs; drži ih u sinhronu.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum TrayCmd {
        ToggleWallpaper,
        Fullscreen,
        Labels,
        Panel,
        TimeOfDay,
        Demo,
        Screenshot,
        Autostart,
        Language(u8),
        Screen(u8),
        DisplaysChanged,
        Quit,
    }

    pub const F_WALLPAPER: u32 = 1;
    pub const F_PANEL: u32 = 2;
    pub const F_DEMO: u32 = 4;
    pub const F_AUTOSTART: u32 = 8;
    pub const F_LANG_SHIFT: u32 = 16;
    pub const F_SCREEN_SHIFT: u32 = 8;

    const SCREEN_ID: isize = 100;
    const LANG_ID: isize = 200;

    struct State {
        send: Box<dyn Fn(TrayCmd) + Send>,
        flags: Arc<AtomicU32>,
        screen_count: usize,
    }
    static STATE: Mutex<Option<State>> = Mutex::new(None);

    fn command_for(id: isize, screen_count: isize) -> Option<TrayCmd> {
        match id {
            1 => Some(TrayCmd::ToggleWallpaper),
            2 => Some(TrayCmd::Fullscreen),
            3 => Some(TrayCmd::Labels),
            4 => Some(TrayCmd::Panel),
            5 => Some(TrayCmd::TimeOfDay),
            6 => Some(TrayCmd::Demo),
            7 => Some(TrayCmd::Screenshot),
            9 => Some(TrayCmd::Quit),
            n if (LANG_ID..=LANG_ID + lang::COUNT as isize).contains(&n) => Some(TrayCmd::Language((n - LANG_ID) as u8)),
            n if screen_count >= 2 && n > SCREEN_ID && n <= SCREEN_ID + screen_count + 1 => {
                let k = n - SCREEN_ID;
                Some(TrayCmd::Screen(if k > screen_count { Choice::All.code() } else { k as u8 }))
            }
            _ => None,
        }
    }

    fn ns_string(s: &str) -> Retained<AnyObject> {
        // NSUTF8StringEncoding = 4
        unsafe { msg_send_id![msg_send_id![class!(NSString), alloc], initWithBytes: s.as_ptr() as *const std::ffi::c_void, length: s.len(), encoding: 4usize] }
    }

    declare_class!(
        struct Target;

        unsafe impl ClassType for Target {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "PcAquariumMenuTarget";
        }

        impl DeclaredClass for Target {}

        unsafe impl Target {
            #[method(pick:)]
            fn pick(&self, item: &AnyObject) {
                let tag: isize = unsafe { msg_send![item, tag] };
                if let Some(st) = STATE.lock().unwrap().as_ref() {
                    if let Some(cmd) = command_for(tag, st.screen_count as isize) {
                        (st.send)(cmd);
                    }
                }
            }

            #[method(menuNeedsUpdate:)]
            fn menu_needs_update(&self, menu: &AnyObject) {
                self.rebuild(menu);
            }
        }
    );

    impl Target {
        fn item(&self, menu: &AnyObject, title: &str, tag: isize, checked: bool) {
            let action: Sel = sel!(pick:);
            unsafe {
                let it: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSMenuItem), alloc], initWithTitle: &*ns_string(title), action: action, keyEquivalent: &*ns_string("")];
                let _: () = msg_send![&it, setTarget: self];
                let _: () = msg_send![&it, setTag: tag];
                let _: () = msg_send![&it, setState: checked as isize];
                let _: () = msg_send![menu, addItem: &*it];
            }
        }

        fn separator(menu: &AnyObject) {
            unsafe {
                let sep: Retained<AnyObject> = msg_send_id![class!(NSMenuItem), separatorItem];
                let _: () = msg_send![menu, addItem: &*sep];
            }
        }

        fn submenu(menu: &AnyObject, title: &str) -> Retained<AnyObject> {
            unsafe {
                let sub: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSMenu), alloc], init];
                let parent: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSMenuItem), alloc], initWithTitle: &*ns_string(title), action: Option::<Sel>::None, keyEquivalent: &*ns_string("")];
                let _: () = msg_send![&parent, setSubmenu: &*sub];
                let _: () = msg_send![menu, addItem: &*parent];
                sub
            }
        }

        fn rebuild(&self, menu: &AnyObject) {
            let _: () = unsafe { msg_send![menu, removeAllItems] };
            let screens = screens::list();
            let flags = {
                let mut st = STATE.lock().unwrap();
                let Some(st) = st.as_mut() else { return };
                st.screen_count = screens.len();
                st.flags.load(Ordering::Relaxed)
            };
            let l = lang::current();
            let t = |m: Msg| lang::in_lang(m, l);
            let on = |bit: u32| flags & bit != 0;
            self.item(menu, t(Msg::MenuWallpaper), 1, on(F_WALLPAPER));
            self.item(menu, t(Msg::MenuFullscreen), 2, false);
            if screens.len() >= 2 {
                let sub = Self::submenu(menu, t(Msg::MenuScreen));
                let checked = match Choice::from_code((flags >> F_SCREEN_SHIFT) as u8).effective(screens.len()) {
                    Choice::One(n) => n,
                    Choice::All => screens.len() + 1,
                };
                for i in 0..screens.len() {
                    self.item(&sub, &screens::describe(&screens, i, l), SCREEN_ID + 1 + i as isize, checked == i + 1);
                }
                self.item(&sub, t(Msg::MenuAllScreens), SCREEN_ID + 1 + screens.len() as isize, checked == screens.len() + 1);
            }
            Self::separator(menu);
            self.item(menu, t(Msg::MenuPanel), 4, on(F_PANEL));
            self.item(menu, t(Msg::MenuLabels), 3, false);
            self.item(menu, t(Msg::MenuTime), 5, false);
            self.item(menu, t(Msg::MenuDemo), 6, on(F_DEMO));
            self.item(menu, t(Msg::MenuScreenshot), 7, false);
            Self::separator(menu);
            let title = if l == Lang::En { "Language".to_string() } else { format!("{} / Language", lang::in_lang(Msg::MenuLanguage, l)) };
            let langs = Self::submenu(menu, &title);
            let chosen = ((flags >> F_LANG_SHIFT) & 0xF).min(lang::COUNT as u32) as isize;
            self.item(&langs, t(Msg::MenuLanguageAuto), LANG_ID, chosen == 0);
            for x in lang::ALL {
                self.item(&langs, x.native_name(), LANG_ID + 1 + x.index() as isize, chosen == 1 + x.index() as isize);
            }
            Self::separator(menu);
            self.item(menu, t(Msg::MenuQuit), 9, false);
        }
    }

    pub struct Tray {
        item: Retained<AnyObject>,
        _menu: Retained<AnyObject>,
        _target: Retained<Target>,
    }

    impl Tray {
        /// Mora se zvati na glavnoj niti (AppKit). `send` se zove na glavnoj niti pri izboru stavke.
        pub fn spawn(flags: Arc<AtomicU32>, send: Box<dyn Fn(TrayCmd) + Send>) -> Option<Tray> {
            *STATE.lock().unwrap() = Some(State { send, flags, screen_count: 1 });
            unsafe {
                let target: Retained<Target> = msg_send_id![Target::alloc(), init];
                let menu: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSMenu), alloc], init];
                let _: () = msg_send![&menu, setDelegate: &*target];
                let bar: *mut AnyObject = msg_send![class!(NSStatusBar), systemStatusBar];
                // NSVariableStatusItemLength = -1
                let item: Retained<AnyObject> = msg_send_id![bar.as_ref()?, statusItemWithLength: -1.0f64];
                let button: *mut AnyObject = msg_send![&item, button];
                let _: () = msg_send![button.as_ref()?, setTitle: &*ns_string("🐠")];
                let _: () = msg_send![&item, setMenu: &*menu];
                let visible: Bool = msg_send![&item, isVisible];
                eprintln!("menu bar item: added (visible: {})", visible.as_bool());
                Some(Tray { item, _menu: menu, _target: target })
            }
        }
    }

    impl Drop for Tray {
        fn drop(&mut self) {
            unsafe {
                let bar: *mut AnyObject = msg_send![class!(NSStatusBar), systemStatusBar];
                if let Some(bar) = bar.as_ref() {
                    let _: () = msg_send![bar, removeStatusItem: &*self.item];
                }
            }
            *STATE.lock().unwrap() = None;
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn menu_ids_map_to_commands() {
            assert_eq!(command_for(1, 1), Some(TrayCmd::ToggleWallpaper));
            assert_eq!(command_for(9, 1), Some(TrayCmd::Quit));
            assert_eq!(command_for(LANG_ID, 1), Some(TrayCmd::Language(0)));
            assert_eq!(command_for(SCREEN_ID + 2, 3), Some(TrayCmd::Screen(2)));
            assert_eq!(command_for(SCREEN_ID + 4, 3), Some(TrayCmd::Screen(Choice::All.code())));
            assert_eq!(command_for(SCREEN_ID + 2, 1), None);
        }
    }
}
