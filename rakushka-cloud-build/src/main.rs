#![windows_subsystem = "windows"]
//! Ракушка: стеклянный док и строка меню поверх Windows 11.
mod conf;
mod gfx;
mod icons;
mod panels;
mod sys;

use conf::*;
use gfx::*;
use panels::*;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::time::{Duration, Instant};
use sys::*;
use tiny_skia::Pixmap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Globalization::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::SystemInformation::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

static RU: AtomicBool = AtomicBool::new(true);
pub fn t(ru: &'static str, en: &'static str) -> &'static str {
    if RU.load(Ordering::Relaxed) { ru } else { en }
}
const WM_ICON: u32 = WM_APP + 1;
const WM_SVC: u32 = WM_APP + 2;
const WM_APPS: u32 = WM_APP + 3;
const WM_FILES: u32 = WM_APP + 4;
const WM_BAR: u32 = WM_APP + 5;
const T_SEC: usize = 1;
const T_OUT: usize = 2;
const T_HUD: usize = 3;
const T_HOVER: usize = 4;
pub const TRASH: &str = "::{645FF040-5081-101B-9F08-00AA002F954E}";

#[derive(Clone, Debug)]
pub enum Cmd {
    Nop,
    Run(String, String),
    Focus(isize),
    Min(isize),
    Max(isize),
    Close(isize),
    CloseAll(usize),
    Keys(Vec<u16>),
    Wm(isize, u32),
    Sub(isize, isize, String),
    Launch(usize),
    Pin(usize, bool),
    Ask(Box<Cmd>, String),
    Sleep,
    Lock,
    Power(&'static str),
    KillMenu,
    Kill(u32),
    Quit,
    Open(Pk),
    Tray,
    Dark,
    Wifi,
    Bt,
    Join(String),
    Prev,
    Play,
    Next,
    Mute,
    EmptyTrash,
    Copy(String),
    Month(i32),
    Set(&'static str, i32),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sl {
    Vol,
    Bright,
    App(usize),
    Size,
    Mag,
    Opacity,
    BarH,
}
#[derive(Clone, Debug)]
pub enum Act {
    Cmd(Cmd),
    Slide(Sl),
    Menu(usize),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pk {
    None,
    Menu,
    Controls,
    Wifi,
    Bt,
    Sound,
    Media,
    Clock,
    Search,
    Cards,
    Settings,
}
#[derive(Clone, Default)]
pub struct Item {
    pub key: String,
    pub name: String,
    pub src: String,
    pub pinned: bool,
    pub wins: Vec<isize>,
    bounce: Option<Instant>,
}

pub struct App {
    pub cf: Conf,
    pub s: f32,
    pub sw: i32,
    pub sh: i32,
    pub tx: Text,
    pub wall: Backdrop,
    pub under: Option<Backdrop>,
    pub bar: Surf,
    pub dock: Surf,
    pub panel: Surf,
    hud: Surf,
    pub items: Vec<Item>,
    pub barhits: Vec<(R, Act)>,
    pub hits: Vec<(R, Act)>,
    pub bhover: Option<usize>,
    pub phover: Option<usize>,
    pub kind: Pk,
    pub anchor: R, // экранные пиксели
    pub menu: Vec<Mi>,
    pub open_menu: Option<usize>, // какой пункт строки меню раскрыт
    opened: Option<Instant>,
    pub slide: Option<(Sl, R)>,
    pub fg: isize,
    pub fgp: Proc,
    pub svc: Svc,
    pub vol: (f32, bool),
    pub mix: Vec<(String, f32)>,
    pub raw: HashMap<(String, u32), Option<Pixmap>>,
    pub sty: HashMap<String, Pixmap>,
    want: HashSet<(String, u32)>,
    itx: Sender<(String, u32)>,
    pub stx: Sender<Req>,
    procs: HashMap<isize, Proc>,
    pub apps: Vec<(String, String)>,
    pub files: Vec<Box<str>>,
    indexed: Option<Instant>,
    pub clips: Vec<String>,
    pub query: String,
    pub rows: Vec<Row>,
    pub sel: usize,
    pub cards: Vec<(isize, String, Option<Pixmap>)>,
    pub month: i32,
    pub menuw: f32,
    esc: bool,
    // док
    mx: f32,
    hover: bool,
    mag: f32,
    off: f32,
    dirty: bool,
    press: Option<(usize, f32, bool)>,
    tip: Option<usize>,
    dockw: f32,
    dockh: f32,
    hits_dock: Vec<R>,
    hidden: bool,
    tray: bool,
    old_state: u32,
    hud_till: Option<Instant>,
    last: Instant,
    clock: String,
    icon_px: u32,
    barmsg: u32,
    shellmsg: u32,
    pub light: bool, // тёмный текст на светлых обоях
}

thread_local!(static APP: RefCell<Option<App>> = const { RefCell::new(None) });
fn with<T>(f: impl FnOnce(&mut App) -> T) -> Option<T> {
    APP.with(|a| a.try_borrow_mut().ok().and_then(|mut a| a.as_mut().map(f)))
}

extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    if m == WM_MOUSEACTIVATE {
        return LRESULT(if with(|a| a.kind == Pk::Search && h == a.panel.hwnd).unwrap_or(false) { MA_ACTIVATE } else { MA_NOACTIVATE } as isize);
    }
    if m == WM_DESTROY || m == WM_ENDSESSION && w.0 != 0 {
        show_taskbar(true);
        unsafe { PostQuitMessage(0) };
        return LRESULT(0);
    }
    if let Some(Some(r)) = with(|a| a.msg(h, m, w, l)) {
        return LRESULT(r);
    }
    unsafe { DefWindowProcW(h, m, w, l) }
}

pub fn now() -> SYSTEMTIME {
    unsafe { GetLocalTime() }
}
fn post_box<T>(h: isize, m: u32, v: T) {
    unsafe {
        let p = Box::into_raw(Box::new(v));
        if PostMessageW(hw(h), m, WPARAM(p as usize), LPARAM(0)).is_err() {
            drop(Box::from_raw(p));
        }
    }
}

impl App {
    pub fn glass(&self) -> Glass {
        Glass { tint: GLASS[self.cf.glass], a: if self.cf.glass == 1 { self.cf.opacity.max(0.5) } else { self.cf.opacity }, shadow: 0.28 }
    }
    pub fn ink(&self) -> C {
        // На светлом стекле белый текст не читается.
        if self.cf.glass == 1 { [20, 22, 28, 255] } else { WHITE }
    }
    pub fn icon(&mut self, src: &str, px: u32) -> Option<&Pixmap> {
        let k = (src.to_string(), px);
        if !self.raw.contains_key(&k) {
            if !src.is_empty() && self.want.insert(k.clone()) {
                let _ = self.itx.send(k);
            }
            return None;
        }
        self.raw[&k].as_ref()
    }

    // ---------- размещение ----------
    fn place(&mut self) {
        unsafe {
            self.sw = GetSystemMetrics(SM_CXSCREEN);
            self.sh = GetSystemMetrics(SM_CYSCREEN);
            let mut d = GetDpiForWindow(self.bar.hwnd);
            if d == 0 {
                d = 96
            }
            self.s = d as f32 / 96.;
        }
        self.wall = wallpaper(self.sw, self.sh, 3);
        // Средняя яркость обоев под строкой меню решает цвет текста.
        let n = 60;
        let l: f32 = (0..n).map(|i| { let c = self.wall.at(self.sw as f32 * i as f32 / n as f32, 14.); 0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2] }).sum::<f32>() / n as f32;
        self.light = l > 175.;
        self.icon_px = ((self.cf.size * self.cf.mag * self.s).ceil() as u32).clamp(32, 256);
        self.reserve();
        self.dirty = true;
        self.draw_bar();
    }
    fn dock_glass_h(&self) -> f32 {
        self.cf.size * 1.42
    }
    /// Просим Windows оставить место, чтобы развёрнутые окна не залезали под строку и док.
    fn reserve(&mut self) {
        let hh = [(self.bar.hwnd, ABE_TOP, self.cf.barh, true), (self.dock.hwnd, ABE_BOTTOM, self.dock_glass_h() + 12., !self.cf.autohide)];
        for (h, edge, sz, on) in hh {
            unsafe {
                let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, uCallbackMessage: WM_BAR, uEdge: edge, ..Default::default() };
                if !on {
                    SHAppBarMessage(ABM_REMOVE, &mut d);
                    continue;
                }
                SHAppBarMessage(ABM_NEW, &mut d);
                let px = (sz * self.s).round() as i32;
                d.rc = if edge == ABE_TOP { RECT { left: 0, top: 0, right: self.sw, bottom: px } } else { RECT { left: 0, top: self.sh - px, right: self.sw, bottom: self.sh } };
                SHAppBarMessage(ABM_SETPOS, &mut d);
            }
        }
    }
    fn apply_taskbar(&mut self) {
        if self.cf.hidebar {
            set_taskbar_state(ABS_AUTOHIDE);
            show_taskbar(self.tray);
        } else {
            set_taskbar_state(self.old_state);
            show_taskbar(true);
        }
    }

    // ---------- окна программ ----------
    fn refresh(&mut self) {
        let wins = app_windows();
        self.procs.retain(|h, _| wins.contains(h));
        let me = unsafe { GetCurrentProcessId() };
        let mut g: Vec<Item> = vec![];
        for p in self.cf.pins.iter().flatten() {
            g.push(Item { key: p.key.clone(), name: p.name.clone(), src: p.src.clone(), pinned: true, ..Default::default() });
        }
        for it in self.items.iter().filter(|i| !i.pinned) {
            if !g.iter().any(|x| x.key == it.key) {
                g.push(Item { wins: vec![], ..it.clone() });
            }
        }
        for h in wins {
            let p = self.procs.entry(h).or_insert_with(|| window_proc(h)).clone();
            if p.pid == me {
                continue;
            }
            match g.iter_mut().find(|x| x.key == p.key) {
                Some(x) => x.wins.push(h),
                None => g.push(Item { key: p.key, name: p.name, src: p.src, wins: vec![h], ..Default::default() }),
            }
        }
        g.retain(|i| i.pinned || !i.wins.is_empty());
        for i in &mut g {
            if let Some(o) = self.items.iter().find(|o| o.key == i.key) {
                i.bounce = o.bounce.filter(|b| b.elapsed().as_secs() < 5 && i.wins.len() <= o.wins.len());
                // Порядок окон держим прежним: EnumWindows отдаёт их по высоте.
                let old = &o.wins;
                i.wins.sort_by_key(|h| old.iter().position(|x| x == h).unwrap_or(999));
            }
        }
        let same = g.len() == self.items.len() && g.iter().zip(&self.items).all(|(a, b)| a.key == b.key && a.wins == b.wins && a.pinned == b.pinned);
        if !same {
            self.items = g;
            self.dirty = true;
        }
    }
    fn track_fg(&mut self) {
        let h = unsafe { GetForegroundWindow() }.0 as isize;
        let c = class(h);
        if h != 0 && !is_overlay(&c) {
            let fs = fullscreen(h);
            if fs != self.hidden {
                self.hidden = fs;
                if fs {
                    self.close_panel();
                }
                unsafe {
                    for s in [self.bar.hwnd, self.dock.hwnd] {
                        let _ = ShowWindow(s, if fs { SW_HIDE } else { SW_SHOWNA });
                    }
                }
                self.dirty = true;
            }
            if h != self.fg {
                self.fg = h;
                self.fgp = if is_desktop(&c) {
                    Proc { key: "explorer.exe".into(), name: t("Рабочий стол", "Desktop").into(), ..Default::default() }
                } else {
                    self.procs.get(&h).cloned().unwrap_or_else(|| window_proc(h))
                };
                self.draw_bar();
            }
        }
    }

    // ---------- строка меню ----------
    pub fn menus(&self) -> Vec<String> {
        let mut v = vec![];
        for (n, _) in self.real_menu() {
            v.push(n);
        }
        if v.is_empty() {
            v = [t("Файл", "File"), t("Правка", "Edit"), t("Вид", "View")].map(String::from).to_vec();
        }
        v.truncate(9);
        v.push(t("Окно", "Window").into());
        v
    }
    pub fn real_menu(&self) -> Vec<(String, isize)> {
        unsafe {
            let m = GetMenu(hw(self.fg));
            if m.is_invalid() || class(self.fg) == "CabinetWClass" { vec![] } else { menu_items(m).into_iter().filter(|x| x.2 != 0).map(|x| (x.0, x.2)).collect() }
        }
    }
    pub fn draw_bar(&mut self) {
        if self.hidden {
            return;
        }
        let (w, h) = (self.sw as f32 / self.s, self.cf.barh);
        let mut cv = Cv::new(w, h, self.s);
        let ink: C = if self.cf.barglass { self.ink() } else if self.light { [18, 20, 26, 255] } else { WHITE };
        if self.cf.barglass {
            let g = Glass { shadow: 0., ..self.glass() };
            cv.glass(r(-20., -20., w + 40., h + 20.), 0., &self.wall, 0., 0., g);
        }
        let cy = h / 2.;
        let mut hits: Vec<(R, Act)> = vec![];
        let mut x = 14.;
        let cell = |cv: &mut Cv, hits: &mut Vec<(R, Act)>, q: R, act: Act, hot: bool, i: Option<usize>| {
            if hot || i == Some(hits.len()) {
                cv.rr(q.inset(2.), 7., a(ink, 0.17));
            }
            hits.push((q, act));
        };
        let om = self.open_menu;
        cell(&mut cv, &mut hits, r(x - 8., 0., 34., h), Act::Menu(0), om == Some(0), self.bhover);
        cv.icon("logo", x + 9., cy, 17., ink);
        x += 34.;
        let tx = &mut self.tx;
        let name = tx.fit(&self.fgp.name, 13. * self.s, true, 220. * self.s);
        let nw = cv.tw(tx, &name, 13., true);
        if !name.is_empty() {
            cell(&mut cv, &mut hits, r(x - 8., 0., nw + 16., h), Act::Menu(1), om == Some(1), self.bhover);
            cv.text(tx, &name, x, cy, 13., true, ink);
            x += nw + 18.;
        }
        let menus = self.menus();
        for (i, m) in menus.iter().enumerate() {
            let mw = cv.tw(&mut self.tx, m, 13., false);
            cell(&mut cv, &mut hits, r(x - 8., 0., mw + 16., h), Act::Menu(i + 2), om == Some(i + 2), self.bhover);
            cv.text(&mut self.tx, m, x, cy, 13., false, ink);
            x += mw + 18.;
        }
        // Правая часть
        let k = self.kind;
        let mut x = w - 14.;
        let ck = self.clock_text();
        let cw = cv.tw(&mut self.tx, &ck, 13., false);
        x -= cw;
        cell(&mut cv, &mut hits, r(x - 8., 0., cw + 16., h), Act::Cmd(Cmd::Open(Pk::Clock)), k == Pk::Clock, self.bhover);
        cv.text(&mut self.tx, &ck, x, cy, 13., false, ink);
        self.clock = ck;
        let vi = vol_icon(self.vol);
        let mut list: Vec<(&str, Pk)> = vec![("controls", Pk::Controls), ("search", Pk::Search)];
        x -= 32.;
        for (n, p) in list.drain(..) {
            cell(&mut cv, &mut hits, r(x - 8., 0., 32., h), Act::Cmd(Cmd::Open(p)), k == p, self.bhover);
            cv.icon(n, x + 8., cy, 16., ink);
            x -= 32.;
        }
        let lang = lang_code(self.fg);
        let lw = cv.tw(&mut self.tx, &lang, 11.5, true);
        cell(&mut cv, &mut hits, r(x - 8., 0., 32., h), Act::Cmd(Cmd::Keys(vec![0x5B, 0x20])), false, self.bhover);
        cv.text(&mut self.tx, &lang, x + 8. - lw / 2., cy, 11.5, true, ink);
        x -= 32.;
        let mut list = vec![(vi, Pk::Sound, 1.)];
        if self.svc.bt.is_some() {
            list.push(("bt", Pk::Bt, if self.svc.bt == Some(true) { 1. } else { 0.45 }));
        }
        if self.svc.wifi.is_some() || !self.svc.nets.is_empty() {
            list.push(("wifi", Pk::Wifi, if self.svc.nets.iter().any(|n| n.on) { 1. } else { 0.45 }));
        }
        if self.svc.media.is_some() {
            list.push(("note", Pk::Media, 1.));
        }
        for (n, p, al) in list {
            cell(&mut cv, &mut hits, r(x - 8., 0., 32., h), Act::Cmd(Cmd::Open(p)), k == p, self.bhover);
            cv.icon(n, x + 8., cy, 16., a(ink, al));
            x -= 32.;
        }
        if let Some((pc, ac)) = battery() {
            let s = format!("{pc}%");
            let bw = cv.tw(&mut self.tx, &s, 12., false);
            x -= bw + 16.;
            cell(&mut cv, &mut hits, r(x - 6., 0., bw + 46., h), Act::Cmd(Cmd::Run("ms-settings:batterysaver".into(), String::new())), false, self.bhover);
            cv.text(&mut self.tx, &s, x, cy, 12., false, ink);
            let q = r(x + bw + 6., cy - 5.5, 22., 11.);
            cv.rr_stroke(q, 3.2, 1.2, a(ink, 0.7));
            cv.rr(r(q.x + 23., cy - 2., 1.8, 4.), 0.9, a(ink, 0.7));
            let col = if ac { [60, 200, 100, 255] } else if pc <= 20 { [240, 70, 60, 255] } else { ink };
            cv.rr(r(q.x + 2., q.y + 2., 18. * pc as f32 / 100., 7.), 1.8, col);
            x -= 24.;
        }
        for (on, n, c) in [(self.svc.mic, "mic", [255, 159, 10, 255]), (self.svc.cam, "cam", [52, 199, 89, 255])] {
            if on {
                cv.rr(r(x - 4., cy - 9., 24., 18.), 9., c);
                cv.icon(n, x + 8., cy, 13., WHITE);
                x -= 30.;
            }
        }
        cv.touchable();
        self.barhits = hits;
        self.bar.present(&cv.pm, 0, 0, 255);
    }
    fn clock_text(&self) -> String {
        let n = now();
        let mut s = String::new();
        if self.cf.date {
            let d = [t("Вс", "Sun"), t("Пн", "Mon"), t("Вт", "Tue"), t("Ср", "Wed"), t("Чт", "Thu"), t("Пт", "Fri"), t("Сб", "Sat")][n.wDayOfWeek as usize % 7];
            let m = month_name(n.wMonth, true);
            s = if RU.load(Ordering::Relaxed) { format!("{d} {} {m}  ", n.wDay) } else { format!("{d} {m} {}  ", n.wDay) };
        }
        let h = if self.cf.h24 { n.wHour } else { (n.wHour + 11) % 12 + 1 };
        s += &if self.cf.h24 { format!("{h:02}:{:02}", n.wMinute) } else { format!("{h}:{:02}", n.wMinute) };
        if self.cf.secs {
            s += &format!(":{:02}", n.wSecond);
        }
        if !self.cf.h24 {
            s += if n.wHour < 12 { " AM" } else { " PM" };
        }
        s
    }

    // ---------- док ----------
    fn dock_rest(&self) -> (f32, f32, f32) {
        let cell = self.cf.size * 1.24;
        (cell, self.cf.size * 0.45, cell * (self.items.len() + 1) as f32 + self.cf.size * 0.45)
    }
    fn draw_dock(&mut self) {
        let sz = self.cf.size;
        let (cell, sep, rest) = self.dock_rest();
        let (gh, mar, tiph) = (self.dock_glass_h(), 6., 40.);
        let grow = sz * (self.cf.mag - 1.) * 3.2;
        // Много программ на узком экране: уменьшаем всё сразу.
        let fit = ((self.sw as f32 / self.s - 60.) / (rest + grow + sz * 0.4)).min(1.);
        let w = (rest + grow + sz * 0.4) * fit + 40.;
        let h = tiph + (sz * self.cf.mag + sz * 0.6) * fit + mar + 14.;
        let mut cv = Cv::new(w, h, self.s);
        self.dockw = w;
        self.dockh = h;
        let (sz, cell, sep, rest, gh) = (sz * fit, cell * fit, sep * fit, rest * fit, gh * fit);
        let n = self.items.len() + 1;
        let x0 = (w - rest) / 2.;
        let left = |i: usize| x0 + cell * i as f32 + if i + 1 == n { sep } else { 0. };
        let mut add = vec![0f32; n];
        for i in 0..n {
            let d = (self.mx - (left(i) + cell / 2.)).abs() / (cell * 2.6);
            let f = if d < 1. { (1. + (std::f32::consts::PI * d).cos()) / 2. } else { 0. };
            add[i] = sz * (self.cf.mag - 1.) * f * self.mag;
        }
        let shift: f32 = (0..n).map(|i| add[i] * ((self.mx - left(i)) / cell).clamp(0., 1.)).sum();
        let total: f32 = add.iter().sum();
        let slide = self.off * (gh + mar + 4.);
        let gy = h - mar - gh + slide;
        let pad = sz * 0.1;
        let gx = x0 - shift - pad;
        let (ox, oy) = (((self.sw as f32 - w * self.s) / 2.).round(), self.sh as f32 - (h * self.s).ceil());
        let g = self.glass();
        cv.glass(r(gx, gy, rest + total + pad * 2., gh), gh * 0.34, &self.wall, ox, oy, g);
        self.hits_dock.clear();
        let mut x = x0 - shift;
        let ink = self.ink();
        let ipx = self.icon_px;
        for i in 0..n {
            let last = i + 1 == n;
            if last {
                cv.rr(r(x + sep / 2. - 0.5, gy + gh * 0.2, 1., gh * 0.6), 0.5, a(ink, 0.28));
                x += sep;
            }
            let iw = sz + add[i];
            let cw = cell + add[i];
            let mut by = gy + gh - sz * 0.22;
            if !last {
                if let Some(b) = self.items[i].bounce {
                    let e = b.elapsed().as_secs_f32();
                    if e < 2.4 && self.items[i].wins.is_empty() {
                        by -= (e * std::f32::consts::PI / 0.6).sin().abs() * sz * 0.42;
                    }
                }
            }
            let drag = self.press.filter(|p| p.2 && p.0 == i).is_some();
            let q = r(x + (cw - iw) / 2., by - iw, iw, iw);
            let (key, src) = if last { ("trash".to_string(), TRASH.to_string()) } else { (self.items[i].key.clone(), self.items[i].src.clone()) };
            if !self.sty.contains_key(&key) {
                let over = custom_icon(&key, ipx);
                let ov = over.is_some();
                let raw = over.or_else(|| self.icon(&src, ipx).cloned());
                let failed = self.raw.get(&(src.clone(), ipx)).is_some_and(|x| x.is_none());
                if let Some(p) = raw {
                    let st = if last || ov { 0 } else { self.cf.style };
                    self.sty.insert(key.clone(), icons::style(&p, st, TINTS[self.cf.tint]));
                } else if failed {
                    // Значок не нашёлся: плитка с первой буквой.
                    let f = ipx as f32;
                    let mut c = Cv::new(f, f, 1.);
                    let tc = TINTS[self.cf.tint];
                    c.rr(r(f * 0.02, f * 0.02, f * 0.96, f * 0.96), f * 0.235, [tc[0], tc[1], tc[2], 240]);
                    let ch: String = if last { "×".into() } else { self.items[i].name.chars().take(1).flat_map(|c| c.to_uppercase()).collect() };
                    c.text_c(&mut self.tx, &ch, f / 2., f / 2., f * 0.5, true, WHITE);
                    self.sty.insert(key.clone(), c.pm);
                }
            }
            if let Some(p) = self.sty.get(&key) {
                cv.img(p, q, if drag { 0.6 } else { 1. });
            } else {
                cv.rr(q.inset(iw * 0.02), iw * 0.23, a(ink, 0.12));
            }
            if !last && !self.items[i].wins.is_empty() {
                let k = self.items[i].wins.len().min(3);
                for j in 0..k {
                    cv.dot(q.cx() + (j as f32 - (k as f32 - 1.) / 2.) * 5.5, gy + gh - sz * 0.105, 1.7, a(ink, 0.9));
                }
            }
            self.hits_dock.push(r(x, gy, cw, gh + mar));
            if self.tip == Some(i) && self.mag > 0.6 && self.press.is_none_or(|p| !p.2) {
                let nm = if last { t("Корзина", "Recycle Bin").to_string() } else { self.items[i].name.clone() };
                let nm = self.tx.fit(&nm, 12.5 * self.s, false, 260. * self.s);
                let tw = cv.tw(&mut self.tx, &nm, 12.5, false);
                let tq = r((q.cx() - tw / 2. - 12.).clamp(4., w - tw - 28.), q.y - 34., tw + 24., 25.);
                cv.glass(tq, 12.5, &self.wall, ox, oy, Glass { tint: [238, 242, 248], a: 0.78, shadow: 0.2 });
                cv.text(&mut self.tx, &nm, tq.x + 12., tq.cy(), 12.5, false, [22, 26, 34, 255]);
            }
            x += cw;
        }
        if self.cf.autohide {
            // Невидимая полоска у края ловит мышь, когда док спрятан.
            let hpx = cv.pm.height();
            let wpx = cv.pm.width();
            for p in &mut cv.pm.pixels_mut()[((hpx - 2) * wpx) as usize..] {
                if p.alpha() == 0 {
                    *p = tiny_skia::PremultipliedColorU8::from_rgba(0, 0, 0, 1).unwrap();
                }
            }
        }
        self.dock.present(&cv.pm, ox as i32, oy as i32, 255);
    }
    /// Один шаг анимации. Возвращает true, пока что-то движется.
    fn step(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        let k = 1. - (-dt * 16.).exp();
        let mut mv = false;
        let busy = self.kind == Pk::Menu && self.anchor.y > self.sh as f32 * 0.6 || self.kind == Pk::Cards;
        for (v, to) in [(&mut self.mag, if self.hover { 1. } else { 0. }), (&mut self.off, if self.cf.autohide && !self.hover && !busy { 1. } else { 0. })] {
            if (*v - to).abs() > 0.004 {
                *v += (to - *v) * k;
                mv = true;
            } else if *v != to {
                *v = to;
                self.dirty = true;
            }
        }
        if self.items.iter().any(|i| i.wins.is_empty() && i.bounce.is_some_and(|b| b.elapsed().as_secs_f32() < 2.4)) {
            mv = true;
        }
        if (mv || self.dirty) && !self.hidden {
            self.dirty = false;
            self.draw_dock();
        }
        if let Some(o) = self.opened {
            let e = (o.elapsed().as_secs_f32() / 0.13).min(1.);
            let e2 = 1. - (1. - e).powi(3);
            let dir = if self.anchor.y > self.sh as f32 * 0.6 { 1. } else { -1. };
            let y = self.panel_y() + (dir * (1. - e2) * 8. * self.s) as i32;
            let x = self.panel.x;
            self.panel.shift(x, y, (e2 * 255.) as u8);
            if e >= 1. {
                self.opened = None;
            }
            mv = true;
        }
        mv
    }

    // ---------- панель ----------
    pub fn show_panel(&mut self, k: Pk, anchor: R) {
        let re = self.kind != Pk::None;
        self.close_panel();
        self.kind = k;
        self.esc = true;
        self.anchor = anchor;
        self.phover = None;
        if k == Pk::Search {
            self.query.clear();
            self.sel = 0;
            self.index();
            self.find();
        }
        if matches!(k, Pk::Controls | Pk::Wifi | Pk::Bt | Pk::Sound | Pk::Media) {
            let _ = self.stx.send(Req::Fresh);
            self.vol = volume().unwrap_or(self.vol);
        }
        if k == Pk::Sound {
            self.mix = mixer();
        }
        if k == Pk::Clock {
            self.month = 0;
        }
        let (w, h) = self.panel_size();
        // Снимаем экран с запасом: список поиска растёт, пока набирают текст.
        let hh = if k == Pk::Search { 560. } else { h };
        let (x, y) = self.panel_pos(w, h);
        self.under = grab(x, y, (w * self.s) as i32 + 2, (hh * self.s) as i32 + 2, 3);
        self.panel.x = x;
        self.draw_panel();
        self.opened = (!re).then(Instant::now);
        if self.opened.is_some() {
            let y = self.panel_y();
            self.panel.shift(x, y, 0);
        }
        self.last = Instant::now();
        unsafe {
            let _ = SetWindowPos(self.panel.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            for k in [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON] {
                GetAsyncKeyState(k.0 as i32); // забываем клик, открывший панель
            }
            SetTimer(self.bar.hwnd, T_OUT, 30, None);
            if k == Pk::Search {
                let _ = SetForegroundWindow(self.panel.hwnd);
                let _ = SetFocus(self.panel.hwnd);
            }
        }
        self.draw_bar();
    }
    pub fn close_panel(&mut self) {
        if self.kind == Pk::None {
            return;
        }
        self.kind = Pk::None;
        self.open_menu = None;
        self.slide = None;
        self.opened = None;
        self.menu.clear();
        self.cards.clear();
        self.hits.clear();
        self.under = None;
        unsafe {
            let _ = ShowWindow(self.panel.hwnd, SW_HIDE);
            let _ = KillTimer(self.bar.hwnd, T_OUT);
        }
        self.panel.free();
        self.dirty = true;
        self.draw_bar();
    }
    fn panel_y(&self) -> i32 {
        let (w, h) = self.panel_size();
        self.panel_pos(w, h).1
    }
    fn index(&mut self) {
        if self.indexed.is_some_and(|i| i.elapsed().as_secs() < 300) {
            return;
        }
        self.indexed = Some(Instant::now());
        let h = self.dock.hwnd.0 as isize;
        std::thread::spawn(move || {
            com_init();
            post_box(h, WM_APPS, all_apps());
            post_box(h, WM_FILES, all_files());
        });
    }
    pub fn set_slide(&mut self, s: Sl, v: f32) {
        match s {
            Sl::Vol => {
                self.vol = (v, false);
                set_volume(v, false);
                self.draw_bar();
            }
            Sl::Bright => {
                self.svc.bright = Some((v * 100.) as u8);
                let _ = self.stx.send(Req::Bright((v * 100.) as u8));
            }
            Sl::App(i) => {
                if let Some(m) = self.mix.get_mut(i) {
                    m.1 = v;
                    app_volume(&m.0, |_| v);
                }
            }
            Sl::Size => self.cf.size = (32. + 48. * v).round(),
            Sl::Mag => self.cf.mag = 1. + v,
            Sl::Opacity => self.cf.opacity = v * 0.9,
            Sl::BarH => {
                let n = (24. + 16. * v).round();
                if n != self.cf.barh {
                    self.cf.barh = n;
                    self.draw_bar();
                }
            }
        }
        self.dirty = true;
        self.draw_panel();
    }
    fn restyle(&mut self) {
        self.sty.clear();
        let px = ((self.cf.size * self.cf.mag * self.s).ceil() as u32).clamp(32, 256);
        if px != self.icon_px {
            self.icon_px = px;
            self.raw.retain(|k, _| k.1 == 64);
        }
        self.dirty = true;
    }

    // ---------- команды ----------
    pub fn do_cmd(&mut self, c: Cmd) {
        let stay = matches!(c, Cmd::Nop | Cmd::Sub(..) | Cmd::Ask(..) | Cmd::KillMenu | Cmd::Open(_) | Cmd::Dark | Cmd::Wifi | Cmd::Bt | Cmd::Join(_) | Cmd::Prev | Cmd::Play | Cmd::Next | Cmd::Mute | Cmd::Month(_) | Cmd::Set(..));
        if !stay {
            self.close_panel();
        }
        match c {
            Cmd::Nop => {}
            Cmd::Run(f, x) => run(&f, &x),
            Cmd::Focus(h) => activate(h),
            Cmd::Min(h) => unsafe { let _ = ShowWindowAsync(hw(h), SW_MINIMIZE); },
            Cmd::Max(h) => unsafe { _ = (ShowWindowAsync(hw(h), if IsZoomed(hw(h)).as_bool() { SW_RESTORE } else { SW_MAXIMIZE })) },
            Cmd::Close(h) => unsafe { drop(PostMessageW(hw(h), WM_CLOSE, WPARAM(0), LPARAM(0))) },
            Cmd::CloseAll(i) => {
                for h in self.items.get(i).map(|i| i.wins.clone()).unwrap_or_default() {
                    unsafe { drop(PostMessageW(hw(h), WM_CLOSE, WPARAM(0), LPARAM(0))) }
                }
            }
            Cmd::Keys(k) => {
                if self.fg != 0 && unsafe { GetForegroundWindow() } != hw(self.fg) {
                    activate(self.fg);
                }
                keys(&k)
            }
            Cmd::Wm(h, id) => unsafe { drop(PostMessageW(hw(h), WM_COMMAND, WPARAM(id as usize), LPARAM(0))) },
            Cmd::Sub(h, m, _) => {
                let items = self.native_menu(h, m);
                self.menu = items;
                let a = self.anchor;
                let o = self.open_menu;
                let keep = std::mem::take(&mut self.menu);
                self.show_menu(keep, a);
                self.open_menu = o;
                self.draw_bar();
            }
            Cmd::Launch(i) => self.launch(i),
            Cmd::Pin(i, on) => {
                let Some(it) = self.items.get(i).cloned() else { return };
                let p = self.cf.pins.get_or_insert_with(Vec::new);
                if on {
                    p.push(Pin { key: it.key, name: it.name, src: it.src });
                } else {
                    p.retain(|x| x.key != it.key);
                }
                self.cf.save();
                self.refresh();
                self.dirty = true;
            }
            Cmd::Ask(c, q) => {
                let m = vec![Mi::head(&q), Mi::new(t("Да", "Yes"), *c), Mi::new(t("Отмена", "Cancel"), Cmd::Focus(self.fg))];
                let a = self.anchor;
                self.show_menu(m, a);
            }
            Cmd::Sleep => unsafe {
                std::thread::spawn(|| windows::Win32::System::Power::SetSuspendState(false, false, false));
            },
            Cmd::Lock => unsafe { drop(windows::Win32::System::Shutdown::LockWorkStation()) },
            Cmd::Power(x) => run("shutdown.exe", x),
            Cmd::KillMenu => {
                let mut m = vec![Mi::head(t("Завершить принудительно", "Force quit"))];
                for i in self.items.iter().filter(|i| !i.wins.is_empty() && i.key != "explorer.exe") {
                    let pid = self.procs.get(&i.wins[0]).map(|p| p.pid).unwrap_or(0);
                    m.push(Mi::new(&i.name, Cmd::Kill(pid)));
                }
                if m.len() == 1 {
                    m.push(Mi::off(t("Нет открытых программ", "Nothing is open")));
                }
                let a = self.anchor;
                self.show_menu(m, a);
            }
            Cmd::Kill(pid) => unsafe {
                if let Ok(p) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                    let _ = TerminateProcess(p, 1);
                    let _ = CloseHandle(p);
                }
            },
            Cmd::Quit => unsafe { PostQuitMessage(0) },
            Cmd::Open(k) => {
                if self.kind == k {
                    return self.close_panel();
                }
                let i = self.barhits.iter().find(|h| matches!(&h.1, Act::Cmd(Cmd::Open(p)) if *p == k)).map(|h| h.0);
                let q = i.unwrap_or(r(self.sw as f32 / self.s / 2., 0., 0., self.cf.barh));
                let s = self.s;
                self.show_panel(k, r(q.x * s, q.y * s, q.w * s, q.h * s));
            }
            Cmd::Tray => {
                self.tray = !self.tray;
                show_taskbar(self.tray || !self.cf.hidebar);
            }
            Cmd::Dark => {
                set_dark(!dark());
                self.draw_panel();
            }
            Cmd::Wifi => {
                let on = self.svc.wifi != Some(true);
                let _ = self.stx.send(Req::Wifi(on));
                let _ = self.stx.send(Req::Fresh);
            }
            Cmd::Bt => {
                let on = self.svc.bt != Some(true);
                let _ = self.stx.send(Req::Bt(on));
                let _ = self.stx.send(Req::Fresh);
            }
            Cmd::Join(s) => {
                let _ = self.stx.send(Req::Join(s));
                let _ = self.stx.send(Req::Fresh);
            }
            Cmd::Prev => drop(self.stx.send(Req::Prev)),
            Cmd::Play => drop(self.stx.send(Req::Play)),
            Cmd::Next => drop(self.stx.send(Req::Next)),
            Cmd::Mute => {
                self.vol.1 = !self.vol.1;
                set_volume(self.vol.0, self.vol.1);
                self.draw_bar();
                self.draw_panel();
            }
            Cmd::EmptyTrash => {
                std::thread::spawn(|| unsafe {
                    com_init();
                    let _ = SHEmptyRecycleBinW(None, None, 0);
                });
            }
            Cmd::Copy(s) => clip_set(&s),
            Cmd::Month(d) => {
                self.month = if d == 0 { 0 } else { self.month + d };
                self.draw_panel();
            }
            Cmd::Set(k, v) => self.set(k, v),
        }
    }
    fn set(&mut self, k: &str, v: i32) {
        let c = &mut self.cf;
        match k {
            "ru" => {
                c.ru = v == 1;
                RU.store(c.ru, Ordering::Relaxed);
            }
            "autohide" => {
                c.autohide = !c.autohide;
                self.reserve();
            }
            "secs" => c.secs = !c.secs,
            "h24" => c.h24 = !c.h24,
            "date" => c.date = !c.date,
            "barglass" => c.barglass = !c.barglass,
            "preview" => c.preview = !c.preview,
            "wheel" => c.wheel = !c.wheel,
            "hidebar" => {
                c.hidebar = !c.hidebar;
                self.apply_taskbar();
            }
            "auto" => set_autostart(!autostart()),
            "style" => c.style = v as u8,
            "tint" => c.tint = v as usize,
            "glass" => c.glass = v as usize,
            _ => {}
        }
        self.restyle();
        self.cf.save();
        self.draw_bar();
        self.draw_panel();
    }
    fn launch(&mut self, i: usize) {
        if let Some(it) = self.items.get_mut(i) {
            it.bounce = Some(Instant::now());
            run(&it.src, "");
            self.last = Instant::now();
        }
    }
    fn click_item(&mut self, i: usize) {
        if i == self.items.len() {
            return run("shell:RecycleBinFolder", "");
        }
        let w = self.items[i].wins.clone();
        let shift = unsafe { GetKeyState(VK_SHIFT.0 as i32) } < 0;
        match w.len() {
            _ if shift => self.launch(i),
            0 => self.launch(i),
            1 => {
                if w[0] == self.fg && !unsafe { IsIconic(hw(w[0])) }.as_bool() {
                    unsafe { _ = (ShowWindowAsync(hw(w[0]), SW_MINIMIZE)) }
                } else {
                    activate(w[0]);
                }
            }
            _ => self.show_cards(i),
        }
    }
    fn dock_anchor(&self, i: usize) -> R {
        let q = self.hits_dock.get(i).copied().unwrap_or_default();
        let s = self.s;
        r(self.dock.x as f32 + q.x * s, self.dock.y as f32 + q.y * s, q.w * s, q.h * s)
    }
    fn show_cards(&mut self, i: usize) {
        let (cw, ch) = ((200. * self.s) as i32, (124. * self.s) as i32);
        let max = ((self.sw as f32 / self.s - 80.) / 216.) as usize;
        let c: Vec<_> = self.items[i].wins.iter().take(max.clamp(1, 8)).map(|h| (*h, title(*h), thumb(*h, cw, ch))).collect();
        let an = self.dock_anchor(i);
        self.close_panel();
        // close_panel чистит карточки, поэтому заполняем их после него.
        self.cards = c;
        self.kind = Pk::None;
        self.show_panel(Pk::Cards, an);
    }
    fn dock_menu(&mut self, i: usize) {
        let mut m = vec![];
        if i == self.items.len() {
            m.push(Mi::new(t("Открыть", "Open"), Cmd::Run("shell:RecycleBinFolder".into(), String::new())));
            m.push(Mi::new(t("Очистить корзину…", "Empty Recycle Bin…"), Cmd::EmptyTrash));
        } else {
            let it = self.items[i].clone();
            for h in &it.wins {
                m.push(Mi { chk: *h == self.fg, ..Mi::new(&title(*h), Cmd::Focus(*h)) });
            }
            if !it.wins.is_empty() {
                m.push(Mi::sep());
            }
            m.push(Mi::new(if it.wins.is_empty() { t("Открыть", "Open") } else { t("Новое окно", "New Window") }, Cmd::Launch(i)));
            m.push(Mi::new(if it.pinned { t("Убрать из дока", "Remove from Dock") } else { t("Оставить в доке", "Keep in Dock") }, Cmd::Pin(i, !it.pinned)));
            if !it.src.starts_with("shell:") {
                m.push(Mi::new(t("Показать в папке", "Show in Folder"), Cmd::Run("explorer.exe".into(), format!("/select,\"{}\"", it.src))));
            }
            if !it.wins.is_empty() {
                m.push(Mi::sep());
                m.push(Mi::new(if it.wins.len() > 1 { t("Закрыть все окна", "Close All Windows") } else { t("Закрыть", "Close") }, Cmd::CloseAll(i)));
            }
        }
        let an = self.dock_anchor(i);
        self.show_menu(m, an);
    }
    fn show_hud(&mut self) {
        let mut cv = Cv::new(250., 76., self.s);
        let x = self.sw - (264. * self.s) as i32;
        let y = ((self.cf.barh + 2.) * self.s) as i32;
        let g = self.glass();
        let q = r(12., 12., 226., 50.);
        cv.glass(q, 25., &self.wall, x as f32, y as f32, Glass { a: g.a.max(0.35), ..g });
        let ink = self.ink();
        cv.icon(vol_icon(self.vol), 36., 37., 20., ink);
        let tr = r(56., 34., 160., 6.);
        cv.rr(tr, 3., a(ink, 0.25));
        let v = if self.vol.1 { 0. } else { self.vol.0 };
        cv.rr(r(tr.x, tr.y, (tr.w * v).max(6.), 6.), 3., ink);
        self.hud.present(&cv.pm, x, y, 255);
        unsafe {
            let _ = SetWindowPos(self.hud.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_SHOWWINDOW);
            SetTimer(self.bar.hwnd, T_HUD, 1400, None);
        }
        self.hud_till = Some(Instant::now());
    }
    fn vol_key(&mut self, d: f32) {
        self.vol = volume().unwrap_or(self.vol);
        if d == 0. {
            self.vol.1 = !self.vol.1;
        } else {
            self.vol = ((self.vol.0 + d).clamp(0., 1.), false);
        }
        set_volume(self.vol.0, self.vol.1);
        self.draw_bar();
        if self.kind == Pk::None {
            self.show_hud();
        } else {
            self.draw_panel();
        }
    }

    // ---------- сообщения ----------
    fn msg(&mut self, h: HWND, m: u32, w: WPARAM, l: LPARAM) -> Option<isize> {
        let (x, y) = ((l.0 & 0xffff) as i16 as f32 / self.s, (l.0 >> 16 & 0xffff) as i16 as f32 / self.s);
        let (bar, dock, pan) = (h == self.bar.hwnd, h == self.dock.hwnd, h == self.panel.hwnd);
        match m {
            WM_MOUSEMOVE => {
                let mut e = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
                unsafe { drop(TrackMouseEvent(&mut e)) }
                if bar {
                    let i = self.barhits.iter().position(|q| q.0.has(x, y));
                    if i != self.bhover {
                        self.bhover = i;
                        // Раскрыто одно меню: соседние открываются наведением.
                        if let (Some(o), Some(Act::Menu(k))) = (self.open_menu, i.map(|i| &self.barhits[i].1)) {
                            let k = *k;
                            if k != o {
                                self.bar_menu(k);
                                return Some(0);
                            }
                        }
                        self.draw_bar();
                    }
                } else if dock {
                    if !self.hover {
                        self.hover = true;
                        self.last = Instant::now();
                    }
                    self.mx = x;
                    let i = self.hits_dock.iter().position(|q| x >= q.x && x < q.x + q.w);
                    if i != self.tip {
                        self.tip = i;
                        if self.cf.preview {
                            unsafe { SetTimer(self.bar.hwnd, T_HOVER, 550, None) };
                        }
                    }
                    if let Some(p) = &mut self.press {
                        if (x - p.1).abs() > 10. && p.0 < self.items.len() && self.items[p.0].pinned {
                            p.2 = true;
                        }
                        if let (true, Some(i)) = (p.2, i) {
                            let from = p.0;
                            if i != from && i < self.items.len() && self.items[i].pinned {
                                p.0 = i;
                                let it = self.items.remove(from);
                                self.items.insert(i, it);
                            }
                        }
                    }
                    self.dirty = true;
                } else if pan {
                    if let Some((s, q)) = self.slide {
                        self.set_slide(s, ((x - q.x) / q.w).clamp(0., 1.));
                        return Some(0);
                    }
                    let i = self.hits.iter().rposition(|q| q.0.has(x, y));
                    if i != self.phover {
                        self.phover = i;
                        if self.kind == Pk::Search {
                            if let Some(i) = i {
                                self.sel = i;
                            }
                        }
                        self.draw_panel();
                    }
                }
                Some(0)
            }
            WM_MOUSELEAVE => {
                if bar && self.bhover.take().is_some() {
                    self.draw_bar();
                }
                if dock && self.press.is_none() {
                    self.hover = false;
                    self.tip = None;
                    self.dirty = true;
                    unsafe { drop(KillTimer(self.bar.hwnd, T_HOVER)) }
                }
                if pan && self.kind != Pk::Search && self.phover.take().is_some() {
                    self.draw_panel();
                }
                Some(0)
            }
            WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if bar {
                    match self.barhits.iter().find(|q| q.0.has(x, y)).map(|q| q.1.clone()) {
                        Some(Act::Menu(k)) => {
                            if self.open_menu == Some(k) { self.close_panel() } else { self.bar_menu(k) }
                        }
                        Some(Act::Cmd(c)) => self.do_cmd(c),
                        _ => self.close_panel(),
                    }
                } else if dock {
                    if self.kind != Pk::None {
                        self.close_panel();
                    }
                    self.press = self.hits_dock.iter().position(|q| x >= q.x && x < q.x + q.w).map(|i| (i, x, false));
                    unsafe { SetCapture(h) };
                } else if pan {
                    if let Some((q, act)) = self.hits.iter().rev().find(|q| q.0.has(x, y)).cloned() {
                        if let Act::Slide(s) = act {
                            let q = q.inset(8.);
                            self.slide = Some((s, q));
                            unsafe { SetCapture(h) };
                            self.set_slide(s, ((x - q.x) / q.w).clamp(0., 1.));
                        }
                    }
                }
                Some(0)
            }
            WM_LBUTTONUP => {
                if dock {
                    unsafe { drop(ReleaseCapture()) };
                    if let Some((i, _, drag)) = self.press.take() {
                        if drag {
                            self.cf.pins = Some(self.items.iter().filter(|i| i.pinned).map(|i| Pin { key: i.key.clone(), name: i.name.clone(), src: i.src.clone() }).collect());
                            self.cf.save();
                        } else if self.hits_dock.get(i).is_some_and(|q| x >= q.x && x < q.x + q.w) {
                            self.click_item(i);
                        }
                        self.dirty = true;
                    }
                } else if pan {
                    if let Some((s, _)) = self.slide.take() {
                        unsafe { drop(ReleaseCapture()) };
                        if matches!(s, Sl::Size | Sl::Mag | Sl::Opacity | Sl::BarH) {
                            self.restyle();
                            self.reserve();
                            self.cf.save();
                        }
                    } else if let Some((_, Act::Cmd(c))) = self.hits.iter().rev().find(|q| q.0.has(x, y)).cloned() {
                        self.do_cmd(c);
                    }
                }
                Some(0)
            }
            WM_MBUTTONUP if dock => {
                if let Some(i) = self.hits_dock.iter().position(|q| x >= q.x && x < q.x + q.w) {
                    if i < self.items.len() {
                        self.launch(i);
                    }
                }
                Some(0)
            }
            WM_RBUTTONUP => {
                if dock {
                    if let Some(i) = self.hits_dock.iter().position(|q| x >= q.x && x < q.x + q.w) {
                        self.dock_menu(i);
                    }
                } else if bar {
                    self.do_cmd(Cmd::Open(Pk::Settings));
                }
                Some(0)
            }
            WM_MOUSEWHEEL => {
                let d = (w.0 >> 16) as i16 as f32 / 120. * 0.04;
                if dock && self.cf.wheel {
                    if let Some(it) = self.tip.and_then(|i| self.items.get(i)) {
                        let e = if it.src.starts_with("shell:") { self.wins_exe(it.wins.first().copied()) } else { stem(&it.key) };
                        if let Some(v) = app_volume(&e, |v| v + d) {
                            let keep = self.vol;
                            self.vol = (v, false);
                            self.show_hud();
                            self.vol = keep;
                        }
                    }
                } else if bar {
                    self.vol_key(d);
                }
                Some(0)
            }
            WM_HOTKEY => {
                match w.0 {
                    1 => self.do_cmd(Cmd::Open(Pk::Search)),
                    2 => self.vol_key(0.02),
                    3 => self.vol_key(-0.02),
                    4 => self.vol_key(0.),
                    _ => {}
                }
                Some(0)
            }
            WM_CHAR if pan => {
                self.on_char(char::from_u32(w.0 as u32).unwrap_or(' '));
                Some(0)
            }
            WM_KEYDOWN if pan => {
                self.on_key(w.0 as u16);
                Some(0)
            }
            // Без этого отпущенный Alt включает «режим меню» и съедает первую букву.
            WM_SYSKEYUP | WM_SYSKEYDOWN | WM_SYSCHAR | WM_SYSCOMMAND if pan => Some(0),
            WM_ACTIVATE if pan => {
                if w.0 & 0xffff == 0 && self.kind == Pk::Search {
                    self.close_panel();
                }
                Some(0)
            }
            WM_TIMER => {
                match w.0 {
                    T_SEC => self.second(),
                    T_OUT => self.outside(),
                    T_HUD => unsafe {
                        let _ = KillTimer(self.bar.hwnd, T_HUD);
                        let _ = ShowWindow(self.hud.hwnd, SW_HIDE);
                        self.hud.free();
                        self.hud_till = None;
                    },
                    T_HOVER => {
                        unsafe { drop(KillTimer(self.bar.hwnd, T_HOVER)) };
                        if let Some(i) = self.tip.filter(|i| *i < self.items.len() && !self.items[*i].wins.is_empty()) {
                            if matches!(self.kind, Pk::None | Pk::Cards) && self.press.is_none() {
                                self.show_cards(i);
                            }
                        }
                    }
                    _ => {}
                }
                Some(0)
            }
            WM_CLIPBOARDUPDATE => {
                if let Some(s) = clip_get().filter(|s| !s.trim().is_empty()) {
                    self.clips.retain(|x| *x != s);
                    self.clips.insert(0, s);
                    self.clips.truncate(30);
                }
                Some(0)
            }
            WM_ICON => {
                let (k, p) = *unsafe { Box::from_raw(w.0 as *mut ((String, u32), Option<Pixmap>)) };
                self.want.remove(&k);
                if self.raw.len() > 160 {
                    let live: Vec<String> = self.items.iter().map(|i| i.src.clone()).collect();
                    self.raw.retain(|k, _| live.contains(&k.0) || k.0 == TRASH);
                }
                let small = k.1 == 64;
                self.raw.insert(k, p);
                if small && self.kind == Pk::Search {
                    self.draw_panel();
                } else {
                    self.dirty = true;
                }
                Some(0)
            }
            WM_SVC => {
                let n = *unsafe { Box::from_raw(w.0 as *mut Svc) };
                self.svc = n;
                self.draw_bar();
                if matches!(self.kind, Pk::Controls | Pk::Wifi | Pk::Bt | Pk::Media) && self.slide.is_none() {
                    self.draw_panel();
                }
                Some(0)
            }
            WM_APPS => {
                self.apps = *unsafe { Box::from_raw(w.0 as *mut Vec<(String, String)>) };
                self.refind();
                Some(0)
            }
            WM_FILES => {
                self.files = *unsafe { Box::from_raw(w.0 as *mut Vec<Box<str>>) };
                self.refind();
                Some(0)
            }
            WM_DISPLAYCHANGE | WM_DPICHANGED if bar => {
                self.close_panel();
                self.sty.clear();
                self.place();
                self.restyle();
                None
            }
            WM_SETTINGCHANGE if bar => {
                if w.0 as u32 == SPI_SETDESKWALLPAPER.0 {
                    self.wall = wallpaper(self.sw, self.sh, 3);
                    self.dirty = true;
                    self.draw_bar();
                }
                None
            }
            _ if m == self.shellmsg && bar => {
                self.track_fg();
                self.refresh();
                Some(0)
            }
            _ if m == self.barmsg && bar => {
                // Проводник перезапустился: он забыл и панель задач, и наши полосы.
                self.apply_taskbar();
                self.reserve();
                None
            }
            _ => None,
        }
    }
    fn wins_exe(&self, h: Option<isize>) -> String {
        h.and_then(|h| self.procs.get(&h)).map(|p| stem(&exe_of(p.pid))).unwrap_or_default()
    }
    fn second(&mut self) {
        self.track_fg();
        self.refresh();
        let v = volume().unwrap_or(self.vol);
        let vch = vol_icon(v) != vol_icon(self.vol);
        self.vol = v;
        if vch || self.clock_text() != self.clock {
            self.draw_bar();
        }
        if self.cf.hidebar && !self.tray {
            show_taskbar(false);
        }
    }
    /// Панели не забирают фокус, поэтому клик мимо ловим сами, и только пока панель открыта.
    fn outside(&mut self) {
        unsafe {
            // Закрываем только по новому нажатию: клавишу могли держать ещё до открытия.
            let esc = GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000 != 0;
            if esc && !self.esc {
                return self.close_panel();
            }
            self.esc = esc;
            // Младший бит ловит и клик короче 30 мс.
            let down = [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON].iter().filter(|k| GetAsyncKeyState(k.0 as i32) as u16 & 0x8001 != 0).count() > 0;
            if down && self.opened.is_none() {
                let mut p = POINT::default();
                let _ = GetCursorPos(&mut p);
                let h = WindowFromPoint(p);
                if ![self.bar.hwnd, self.dock.hwnd, self.panel.hwnd].contains(&h) {
                    self.close_panel();
                }
            }
        }
    }
}

pub fn vol_icon(v: (f32, bool)) -> &'static str {
    if v.1 || v.0 < 0.005 { "vol0" } else if v.0 < 0.5 { "vol1" } else { "vol2" }
}
fn battery() -> Option<(u8, bool)> {
    let mut p = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
    unsafe { windows::Win32::System::Power::GetSystemPowerStatus(&mut p).ok()? };
    (p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100).then_some((p.BatteryLifePercent, p.ACLineStatus == 1))
}
fn lang_code(h: isize) -> String {
    unsafe {
        let id = GetKeyboardLayout(GetWindowThreadProcessId(hw(h), None)).0 as usize as u32 & 0xffff;
        let mut b = [0u16; 10];
        let n = GetLocaleInfoW(id, LOCALE_SISO639LANGNAME, Some(&mut b));
        String::from_utf16_lossy(&b[..(n.max(1) - 1) as usize]).to_uppercase()
    }
}
/// Свой набор значков: %APPDATA%\Rakushka\icons\имя.png
fn custom_icon(key: &str, px: u32) -> Option<Pixmap> {
    let f = conf::dir().join("icons").join(format!("{}.png", key.trim_end_matches(".exe").replace(['!', '\\', '/', ':'], "_")));
    if !f.exists() {
        return None;
    }
    to_pm(px, px, &image_file(&f.to_string_lossy(), px, px)?)
}

/// Сторож: ждёт конца программы и возвращает панель задач, даже если программу убили.
fn guard(pid: u32, state: u32) {
    unsafe {
        if let Ok(p) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            WaitForSingleObject(p, INFINITE);
        }
    }
    set_taskbar_state(state);
    show_taskbar(true);
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(|s| s.as_str()) == Some("--guard") {
        return guard(args.get(2).and_then(|x| x.parse().ok()).unwrap_or(0), args.get(3).and_then(|x| x.parse().ok()).unwrap_or(0));
    }
    std::panic::set_hook(Box::new(|i| {
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(conf::dir().join("error.log")) {
            let _ = writeln!(f, "{i}");
        }
    }));
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let _m = CreateMutexW(None, true, w!("RakushkaOnce"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        com_init();
        let ru = GetUserDefaultUILanguage() & 0x3ff == 0x19;
        let mut cf = Conf::load(ru);
        RU.store(cf.ru, Ordering::Relaxed);
        if cf.pins.is_none() {
            cf.pins = Some(taskbar_pins().into_iter().map(|p| Pin { key: p.0, name: p.1, src: p.2 }).collect());
            cf.save();
        }
        let old_state = taskbar_state();
        if let Ok(e) = std::env::current_exe() {
            let _ = std::process::Command::new(e).args(["--guard", &std::process::id().to_string(), &old_state.to_string()]).spawn();
        }
        let hi = GetModuleHandleW(None).unwrap();
        let wc = WNDCLASSW { style: CS_DBLCLKS, lpfnWndProc: Some(wndproc), hInstance: hi.into(), lpszClassName: w!("Rakushka"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let mk = |act: bool| {
            let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | if act { WINDOW_EX_STYLE(0) } else { WS_EX_NOACTIVATE };
            Surf::new(CreateWindowExW(ex, w!("Rakushka"), w!("Rakushka"), WS_POPUP, 0, 0, 1, 1, None, None, hi, None).expect("window"))
        };
        let (bar, dock, panel, hud) = (mk(false), mk(false), mk(true), mk(false));
        SetWindowLongW(hud.hwnd, GWL_EXSTYLE, GetWindowLongW(hud.hwnd, GWL_EXSTYLE) | WS_EX_TRANSPARENT.0 as i32);
        let (bh, dh) = (bar.hwnd.0 as isize, dock.hwnd.0 as isize);
        let (itx, irx) = std::sync::mpsc::channel::<(String, u32)>();
        std::thread::spawn(move || {
            com_init();
            for (s, px) in irx {
                let p = shell_icon(&s, px as i32);
                post_box(dh, WM_ICON, ((s, px), p));
            }
        });
        let (stx, srx) = std::sync::mpsc::channel::<Req>();
        std::thread::spawn(move || service(srx, |v| post_box(bh, WM_SVC, v)));

        let mut app = App {
            cf, s: 1., sw: 0, sh: 0, tx: Text::new(), wall: Backdrop::solid(), under: None, bar, dock, panel, hud, items: vec![], barhits: vec![], hits: vec![], bhover: None, phover: None,
            kind: Pk::None, anchor: R::default(), menu: vec![], open_menu: None, opened: None, slide: None, fg: 0, fgp: Proc::default(), svc: Svc::default(), vol: volume().unwrap_or((0.5, false)), mix: vec![],
            raw: HashMap::new(), sty: HashMap::new(), want: HashSet::new(), itx, stx, procs: HashMap::new(), apps: vec![], files: vec![], indexed: None, clips: vec![], query: String::new(), rows: vec![], sel: 0, cards: vec![], month: 0, menuw: 200., esc: true,
            mx: 0., hover: false, mag: 0., off: 0., dirty: true, press: None, tip: None, dockw: 0., dockh: 0., hits_dock: vec![], hidden: false, tray: false, old_state, hud_till: None, last: Instant::now(), clock: String::new(), icon_px: 64,
            barmsg: RegisterWindowMessageW(w!("TaskbarCreated")), shellmsg: RegisterWindowMessageW(w!("SHELLHOOK")), light: false,
        };
        app.apply_taskbar();
        app.track_fg();
        app.refresh();
        app.place();
        app.draw_dock();
        for h in [app.bar.hwnd, app.dock.hwnd] {
            let _ = ShowWindow(h, SW_SHOWNA);
        }
        let _ = RegisterShellHookWindow(app.bar.hwnd);
        let _ = AddClipboardFormatListener(app.bar.hwnd);
        let _ = RegisterHotKey(app.bar.hwnd, 1, MOD_ALT, VK_SPACE.0 as u32);
        for (i, k) in [(2, VK_VOLUME_UP), (3, VK_VOLUME_DOWN), (4, VK_VOLUME_MUTE)] {
            let _ = RegisterHotKey(app.bar.hwnd, i, HOT_KEY_MODIFIERS(0), k.0 as u32);
        }
        SetTimer(app.bar.hwnd, T_SEC, 1000, None);
        APP.with(|a| *a.borrow_mut() = Some(app));

        let mut m = MSG::default();
        'run: loop {
            while PeekMessageW(&mut m, None, 0, 0, PM_REMOVE).as_bool() {
                if m.message == WM_QUIT {
                    break 'run;
                }
                let _ = TranslateMessage(&m);
                DispatchMessageW(&m);
            }
            let t0 = Instant::now();
            if with(|a| a.step()).unwrap_or(false) {
                let _ = DwmFlush();
                // Не чаще ~140 кадров в секунду, даже на мониторе 240 Гц.
                if let Some(d) = Duration::from_millis(7).checked_sub(t0.elapsed()) {
                    std::thread::sleep(d);
                }
            } else {
                with(|a| a.last = Instant::now());
                let _ = WaitMessage();
            }
        }
        // Возвращаем всё как было.
        with(|a| {
            for h in [a.bar.hwnd, a.dock.hwnd] {
                let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: h, ..Default::default() };
                SHAppBarMessage(ABM_REMOVE, &mut d);
            }
            set_taskbar_state(a.old_state);
            show_taskbar(true);
        });
        std::process::exit(0);
    }
}
