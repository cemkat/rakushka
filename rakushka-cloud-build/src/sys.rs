//! Всё, что спрашивает у Windows.
use crate::gfx::{dib, Backdrop};
use std::collections::HashMap;
use std::ffi::c_void;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};
use tiny_skia::{Pixmap, PremultipliedColorU8};
use windows::core::*;
use windows::Devices::Radios::*;
use windows::Media::Control::*;
use windows::Storage::Streams::*;
use windows::Win32::Devices::Display::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::Media::Audio::Endpoints::*;
use windows::Win32::Media::Audio::*;
use windows::Win32::NetworkManagement::WiFi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::Storage::Xps::*;
use windows::Win32::Storage::Packaging::Appx::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Threading::*;
use windows::Win32::System::IO::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn hw(h: isize) -> HWND {
    HWND(h as *mut c_void)
}
pub fn hs(s: &str) -> HSTRING {
    HSTRING::from(s)
}
fn wz(b: &[u16]) -> String {
    String::from_utf16_lossy(&b[..b.iter().position(|c| *c == 0).unwrap_or(b.len())])
}
unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as *const c_void));
    s
}
pub fn com_init() {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE);
    }
}

// ---------- окна ----------
#[derive(Clone, Default, Debug)]
pub struct Proc {
    pub key: String,  // имя exe или AUMID, в нижнем регистре
    pub name: String,
    pub src: String,  // откуда брать значок и что запускать
    pub pid: u32,
}
const PKEY_AUMID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };
const PKEY_FILE_DESC: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x0cef7d53_fa64_11d1_a203_0000f81fedee), pid: 3 };

pub fn title(h: isize) -> String {
    let mut b = [0u16; 256];
    let n = unsafe { GetWindowTextW(hw(h), &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
pub fn class(h: isize) -> String {
    let mut b = [0u16; 128];
    let n = unsafe { GetClassNameW(hw(h), &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
pub fn app_windows() -> Vec<isize> {
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        let v = &mut *(l.0 as *mut Vec<isize>);
        let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
        if !IsWindowVisible(h).as_bool() || ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 {
            return TRUE;
        }
        let own = GetWindow(h, GW_OWNER).unwrap_or_default();
        if !own.is_invalid() && ex & WS_EX_APPWINDOW.0 == 0 || GetWindowTextLengthW(h) == 0 {
            return TRUE;
        }
        let mut cl = 0u32;
        let _ = DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cl as *mut _ as *mut c_void, 4);
        if cl != 0 {
            return TRUE;
        }
        let c = class(h.0 as isize);
        if c != "Progman" && c != "Windows.UI.Core.CoreWindow" {
            v.push(h.0 as isize);
        }
        TRUE
    }
    let mut v: Vec<isize> = vec![];
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut v as *mut _ as isize));
    }
    v
}
pub fn stem(p: &str) -> String {
    let f = p.rsplit(['\\', '/']).next().unwrap_or(p);
    f.rsplit_once('.').map(|x| x.0).unwrap_or(f).to_string()
}
fn shell_name(src: &str) -> Option<String> {
    unsafe {
        let it: IShellItem2 = SHCreateItemFromParsingName(&hs(src), None).ok()?;
        if !src.starts_with("shell:") {
            if let Ok(p) = it.GetString(&PKEY_FILE_DESC) {
                let s = take(p);
                if !s.trim().is_empty() {
                    return Some(s.trim().to_string());
                }
            }
            return None;
        }
        it.GetDisplayName(SIGDN_NORMALDISPLAY).ok().map(|p| take(p))
    }
}
pub fn window_proc(h: isize) -> Proc {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hw(h), Some(&mut pid));
        let mut path = String::new();
        let mut aumid = String::new();
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let mut b = [0u16; 1024];
            let mut n = b.len() as u32;
            if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok() {
                path = String::from_utf16_lossy(&b[..n as usize]);
            }
            let mut n = b.len() as u32;
            #[cfg(not(feature = "dump"))]
            if GetApplicationUserModelId(p, &mut n, PWSTR(b.as_mut_ptr())) == ERROR_SUCCESS {
                aumid = wz(&b[..n as usize]);
            }
            let _ = CloseHandle(p);
        }
        if stem(&path).eq_ignore_ascii_case("ApplicationFrameHost") {
            if let Ok(st) = SHGetPropertyStoreForWindow::<_, IPropertyStore>(hw(h)) {
                if let Ok(v) = st.GetValue(&PKEY_AUMID) {
                    let s = v.to_string();
                    if s.contains('!') {
                        aumid = s;
                    }
                }
            }
        }
        if !aumid.is_empty() {
            let src = format!("shell:AppsFolder\\{aumid}");
            let name = shell_name(&src).unwrap_or_else(|| title(h));
            return Proc { key: aumid.to_lowercase(), name, src, pid };
        }
        if path.is_empty() {
            let t = title(h);
            return Proc { key: format!("?{}", class(h)), name: t, src: String::new(), pid };
        }
        let name = shell_name(&path).unwrap_or_else(|| stem(&path));
        Proc { key: format!("{}.exe", stem(&path).to_lowercase()), name, src: path, pid }
    }
}
pub fn activate(h: isize) {
    unsafe {
        if IsIconic(hw(h)).as_bool() {
            let _ = ShowWindowAsync(hw(h), SW_RESTORE);
        }
        // Нажатие «пустой» клавиши даёт право менять активное окно.
        keys(&[0xE8]);
        let _ = SetForegroundWindow(hw(h));
    }
}
pub fn keys(v: &[u16]) {
    unsafe {
        let mk = |k: u16, up: bool| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: VIRTUAL_KEY(k), wScan: 0, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, time: 0, dwExtraInfo: 0 } },
        };
        let mut i: Vec<INPUT> = v.iter().map(|k| mk(*k, false)).collect();
        i.extend(v.iter().rev().map(|k| mk(*k, true)));
        SendInput(&i, std::mem::size_of::<INPUT>() as i32);
    }
}
pub fn run(file: &str, args: &str) {
    let (f, a) = (file.to_string(), args.to_string());
    std::thread::spawn(move || unsafe {
        com_init();
        let (f, a) = (hs(&f), hs(&a));
        ShellExecuteW(None, None, &f, if a.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) }, None, SW_SHOWNORMAL);
    });
}
pub fn is_desktop(c: &str) -> bool {
    ["Progman", "WorkerW", "#32769", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].contains(&c)
}
/// Системные слои во весь экран: Alt+Tab, «Пуск», обзор окон. Это не игры и не программы.
pub fn is_overlay(c: &str) -> bool {
    c.starts_with("Rakushka") || ["ForegroundStaging", "XamlExplorerHostIslandWindow", "MultitaskingViewFrame", "TaskSwitcherWnd", "Windows.UI.Core.CoreWindow", "TopLevelWindowForOverflowXamlIsland"].contains(&c)
}
pub fn fullscreen(h: isize) -> bool {
    unsafe {
        let c = class(h);
        if h == 0 || is_desktop(&c) || is_overlay(&c) || !IsWindowVisible(hw(h)).as_bool() {
            return false;
        }
        let mut w = RECT::default();
        let mut mi = MONITORINFO { cbSize: 40, ..Default::default() };
        let m = MonitorFromWindow(hw(h), MONITOR_DEFAULTTONEAREST);
        let _ = GetMonitorInfoW(m, &mut mi);
        let _ = GetWindowRect(hw(h), &mut w);
        let r = mi.rcMonitor;
        mi.dwFlags & 1 == 1 && w.left <= r.left && w.top <= r.top && w.right >= r.right && w.bottom >= r.bottom
    }
}

// ---------- панель задач Windows ----------
fn trays() -> Vec<HWND> {
    let mut v = vec![];
    unsafe {
        for c in [w!("Shell_TrayWnd"), w!("Shell_SecondaryTrayWnd")] {
            let mut p = HWND::default();
            while let Ok(h) = FindWindowExW(None, p, c, None) {
                if h.is_invalid() {
                    break;
                }
                v.push(h);
                p = h;
            }
        }
    }
    v
}
pub fn taskbar_state() -> u32 {
    unsafe {
        let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, ..Default::default() };
        SHAppBarMessage(ABM_GETSTATE, &mut d) as u32
    }
}
pub fn set_taskbar_state(s: u32) {
    unsafe {
        let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, lParam: LPARAM(s as isize), ..Default::default() };
        d.hWnd = trays().first().copied().unwrap_or_default();
        SHAppBarMessage(ABM_SETSTATE, &mut d);
    }
}
pub fn show_taskbar(on: bool) {
    for h in trays() {
        unsafe {
            if IsWindowVisible(h).as_bool() != on {
                let _ = ShowWindow(h, if on { SW_SHOWNA } else { SW_HIDE });
            }
        }
    }
}

// ---------- картинки ----------
unsafe fn bmp_px(b: HBITMAP, w: i32, h: i32) -> Vec<[u8; 4]> {
    let dc = GetDC(None);
    let mut v = vec![[0u8; 4]; (w * h) as usize];
    let mut bi = dib(w, h);
    GetDIBits(dc, b, 0, h as u32, Some(v.as_mut_ptr() as *mut c_void), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    v
}
pub fn to_pm(w: u32, h: u32, v: &[[u8; 4]]) -> Option<Pixmap> {
    let mut p = Pixmap::new(w, h)?;
    let opaque = v.iter().all(|c| c[3] == 0);
    for (d, c) in p.pixels_mut().iter_mut().zip(v) {
        let al = if opaque { 255 } else { c[3] };
        *d = PremultipliedColorU8::from_rgba(c[2].min(al), c[1].min(al), c[0].min(al), al).unwrap();
    }
    Some(p)
}
pub fn shell_icon(src: &str, px: i32) -> Option<Pixmap> {
    factory_icon(src, px).filter(|p| p.width() >= 16).or_else(|| exe_icon(src, px))
}
/// Запасной путь: достать значок прямо из exe.
fn exe_icon(src: &str, px: i32) -> Option<Pixmap> {
    unsafe {
        let mut f = [0u16; 260];
        for (d, c) in f.iter_mut().take(259).zip(src.encode_utf16()) {
            *d = c;
        }
        let mut ic = [HICON::default()];
        let n = PrivateExtractIconsW(&f, 0, px, px, Some(&mut ic), None, 0);
        if n == 0 || n == u32::MAX || ic[0].is_invalid() {
            return None;
        }
        let mut ii = ICONINFO::default();
        GetIconInfo(ic[0], &mut ii).ok()?;
        let v = bmp_px(ii.hbmColor, px, px);
        let _ = DeleteObject(ii.hbmColor);
        let _ = DeleteObject(ii.hbmMask);
        let _ = DestroyIcon(ic[0]);
        // Здесь цвета ещё не умножены на прозрачность.
        let has = v.iter().any(|c| c[3] != 0);
        let v: Vec<[u8; 4]> = v.iter().map(|c| if has { let k = |x: u8| (x as u32 * c[3] as u32 / 255) as u8; [k(c[0]), k(c[1]), k(c[2]), c[3]] } else { *c }).collect();
        to_pm(px as u32, px as u32, &v)
    }
}
fn factory_icon(src: &str, px: i32) -> Option<Pixmap> {
    unsafe {
        let f: IShellItemImageFactory = SHCreateItemFromParsingName(&hs(src), None).ok()?;
        let b = f.GetImage(SIZE { cx: px, cy: px }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut m = BITMAP::default();
        GetObjectW(b, std::mem::size_of::<BITMAP>() as i32, Some(&mut m as *mut _ as *mut c_void));
        let (w, h) = (m.bmWidth, m.bmHeight.abs());
        let v = bmp_px(b, w, h);
        let _ = DeleteObject(b);
        let big = to_pm(w as u32, h as u32, &v)?;
        if w <= px {
            return Some(big);
        }
        Some(shrink(&big, px as u32))
    }
}
/// Уменьшение усреднением: без «песка» на мелких значках.
pub fn shrink(p: &Pixmap, n: u32) -> Pixmap {
    let mut o = Pixmap::new(n, n).unwrap();
    let (w, h) = (p.width(), p.height());
    let src = p.pixels();
    for y in 0..n {
        for x in 0..n {
            let (x0, x1) = (x * w / n, ((x + 1) * w).div_ceil(n).min(w));
            let (y0, y1) = (y * h / n, ((y + 1) * h).div_ceil(n).min(h));
            let mut t = [0u32; 4];
            for j in y0..y1 {
                for i in x0..x1 {
                    let c = src[(j * w + i) as usize];
                    t[0] += c.red() as u32;
                    t[1] += c.green() as u32;
                    t[2] += c.blue() as u32;
                    t[3] += c.alpha() as u32;
                }
            }
            let k = ((x1 - x0) * (y1 - y0)).max(1);
            o.pixels_mut()[(y * n + x) as usize] = PremultipliedColorU8::from_rgba((t[0] / k) as u8, (t[1] / k) as u8, (t[2] / k) as u8, (t[3] / k) as u8).unwrap();
        }
    }
    o
}
unsafe fn wic_out(f: &IWICImagingFactory, d: &IWICBitmapDecoder, w: u32, h: u32) -> Result<Vec<[u8; 4]>> {
    let fr = d.GetFrame(0)?;
    let c = f.CreateFormatConverter()?;
    c.Initialize(&fr, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
    // Масштаб по меньшей стороне с обрезкой, как «Заполнение» у обоев.
    let (mut iw, mut ih) = (0, 0);
    c.GetSize(&mut iw, &mut ih)?;
    let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
    let (sw, sh) = (((iw as f32 * k).round() as u32).max(w), ((ih as f32 * k).round() as u32).max(h));
    let s = f.CreateBitmapScaler()?;
    s.Initialize(&c, sw, sh, WICBitmapInterpolationModeFant)?;
    let rc = WICRect { X: ((sw - w) / 2) as i32, Y: ((sh - h) / 2) as i32, Width: w as i32, Height: h as i32 };
    let mut v = vec![[0u8; 4]; (w * h) as usize];
    s.CopyPixels(&rc, w * 4, std::slice::from_raw_parts_mut(v.as_mut_ptr() as *mut u8, v.len() * 4))?;
    Ok(v)
}
pub fn image_file(path: &str, w: u32, h: u32) -> Option<Vec<[u8; 4]>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let d = f.CreateDecoderFromFilename(&hs(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        wic_out(&f, &d, w, h).ok()
    }
}
fn image_mem(b: &[u8], w: u32, h: u32) -> Option<Vec<[u8; 4]>> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let s = f.CreateStream().ok()?;
        s.InitializeFromMemory(b).ok()?;
        let d = f.CreateDecoderFromStream(&s, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
        wic_out(&f, &d, w, h).ok()
    }
}
pub fn wallpaper(sw: i32, sh: i32, blur: usize) -> Backdrop {
    const K: i32 = 5;
    let (w, h) = ((sw / K).max(1) as u32, (sh / K).max(1) as u32);
    let mut b = [0u16; 520];
    unsafe {
        let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, b.len() as u32, Some(b.as_mut_ptr() as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0));
    }
    let tr = format!("{}\\Microsoft\\Windows\\Themes\\TranscodedWallpaper", std::env::var("APPDATA").unwrap_or_default());
    for p in [wz(&b), tr] {
        if p.is_empty() {
            continue;
        }
        if let Some(v) = image_file(&p, w, h) {
            let mut bd = Backdrop { w: w as usize, h: h as usize, px: v.iter().map(|c| [c[2], c[1], c[0]]).collect(), ox: 0., oy: 0., k: K as f32 };
            bd.blur(blur);
            return bd;
        }
    }
    let c = unsafe { GetSysColor(COLOR_DESKTOP) };
    let mut bd = Backdrop::solid();
    if c != 0 {
        for (i, p) in bd.px.iter_mut().enumerate() {
            let k = 0.85 + 0.3 * (i as f32 / 2304.);
            *p = [((c & 255) as f32 * k).min(255.) as u8, ((c >> 8 & 255) as f32 * k).min(255.) as u8, ((c >> 16 & 255) as f32 * k).min(255.) as u8];
        }
    }
    bd
}
/// Снимок экрана под панелью. Делается один раз, при открытии.
pub fn grab(x: i32, y: i32, w: i32, h: i32, blur: usize) -> Option<Backdrop> {
    const K: i32 = 3;
    let (sw, sh) = ((w / K).max(2), (h / K).max(2));
    unsafe {
        let scr = GetDC(None);
        let dc = CreateCompatibleDC(scr);
        let mut bits: *mut c_void = std::ptr::null_mut();
        let bi = dib(sw, sh);
        let b = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let old = SelectObject(dc, b);
        SetStretchBltMode(dc, HALFTONE);
        let ok = StretchBlt(dc, 0, 0, sw, sh, scr, x, y, w, h, SRCCOPY).as_bool();
        let _ = GdiFlush();
        let px: Vec<[u8; 3]> = std::slice::from_raw_parts(bits as *const [u8; 4], (sw * sh) as usize).iter().map(|c| [c[2], c[1], c[0]]).collect();
        SelectObject(dc, old);
        let _ = DeleteObject(b);
        let _ = DeleteDC(dc);
        ReleaseDC(None, scr);
        if !ok {
            return None;
        }
        let mut bd = Backdrop { w: sw as usize, h: sh as usize, px, ox: x as f32, oy: y as f32, k: K as f32 };
        bd.blur(blur);
        Some(bd)
    }
}
/// Миниатюра окна для карточек.
pub fn thumb(h: isize, w: i32, hh: i32) -> Option<Pixmap> {
    unsafe {
        if IsIconic(hw(h)).as_bool() || IsHungAppWindow(hw(h)).as_bool() {
            return None;
        }
        let mut q = RECT::default();
        GetWindowRect(hw(h), &mut q).ok()?;
        let (ww, wh) = (q.right - q.left, q.bottom - q.top);
        if ww < 8 || wh < 8 {
            return None;
        }
        let scr = GetDC(None);
        let (d1, d2) = (CreateCompatibleDC(scr), CreateCompatibleDC(scr));
        let full = CreateCompatibleBitmap(scr, ww, wh);
        let small = CreateCompatibleBitmap(scr, w, hh);
        let (o1, o2) = (SelectObject(d1, full), SelectObject(d2, small));
        let ok = PrintWindow(hw(h), d1, PRINT_WINDOW_FLAGS(2)).as_bool();
        SetStretchBltMode(d2, HALFTONE);
        let k = (w as f32 / ww as f32).max(hh as f32 / wh as f32);
        let (cw, ch) = ((w as f32 / k) as i32, (hh as f32 / k) as i32);
        let _ = StretchBlt(d2, 0, 0, w, hh, d1, (ww - cw) / 2, 0, cw, ch, SRCCOPY);
        SelectObject(d1, o1);
        SelectObject(d2, o2);
        let mut v = bmp_px(small, w, hh);
        for c in v.iter_mut() {
            c[3] = 255;
        }
        let _ = DeleteObject(full);
        let _ = DeleteObject(small);
        let _ = DeleteDC(d1);
        let _ = DeleteDC(d2);
        ReleaseDC(None, scr);
        if ok { to_pm(w as u32, hh as u32, &v) } else { None }
    }
}

// ---------- реестр ----------
pub fn reg_u32(path: &str, name: &str) -> Option<u32> {
    let mut v = 0u32;
    let mut n = 4;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, &hs(path), &hs(name), RRF_RT_REG_DWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut n)) };
    (ok == ERROR_SUCCESS).then_some(v)
}
pub fn reg_set_u32(path: &str, name: &str, v: u32) {
    unsafe {
        let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &hs(path), &hs(name), REG_DWORD.0, Some(&v as *const _ as *const c_void), 4);
    }
}
const RUNKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, &hs(RUNKEY), w!("Rakushka"), RRF_RT_REG_SZ, None, None, None) == ERROR_SUCCESS }
}
pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let p = format!("\"{}\"", std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default());
            let v: Vec<u16> = p.encode_utf16().chain([0]).collect();
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, &hs(RUNKEY), w!("Rakushka"), REG_SZ.0, Some(v.as_ptr() as *const c_void), v.len() as u32 * 2);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, &hs(RUNKEY), w!("Rakushka"));
        }
    }
}
const THEME: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize";
pub fn dark() -> bool {
    reg_u32(THEME, "AppsUseLightTheme") == Some(0)
}
pub fn set_dark(on: bool) {
    reg_set_u32(THEME, "AppsUseLightTheme", !on as u32);
    reg_set_u32(THEME, "SystemUsesLightTheme", !on as u32);
    unsafe {
        let _ = SendNotifyMessageW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(w!("ImmersiveColorSet").as_ptr() as isize));
    }
}
fn in_use(kind: &str) -> bool {
    // Windows ставит LastUsedTimeStop = 0, пока программа держит микрофон или камеру.
    unsafe fn scan(path: &str, deep: bool) -> bool {
        let mut k = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, &hs(path), 0, KEY_READ, &mut k) != ERROR_SUCCESS {
            return false;
        }
        let mut hit = false;
        for i in 0..400 {
            let mut b = [0u16; 260];
            let mut n = 260;
            if RegEnumKeyExW(k, i, PWSTR(b.as_mut_ptr()), &mut n, None, PWSTR::null(), None, None) != ERROR_SUCCESS {
                break;
            }
            let nm = wz(&b);
            let sub = format!("{path}\\{nm}");
            if nm == "NonPackaged" {
                if deep && scan(&sub, false) {
                    hit = true;
                    break;
                }
                continue;
            }
            let (mut v, mut z) = (1u64, 8u32);
            if RegGetValueW(HKEY_CURRENT_USER, &hs(&sub), w!("LastUsedTimeStop"), RRF_RT_REG_QWORD, None, Some(&mut v as *mut _ as *mut c_void), Some(&mut z)) == ERROR_SUCCESS && v == 0 {
                hit = true;
                break;
            }
        }
        let _ = RegCloseKey(k);
        hit
    }
    unsafe { scan(&format!("Software\\Microsoft\\Windows\\CurrentVersion\\CapabilityAccessManager\\ConsentStore\\{kind}"), true) }
}

// ---------- звук ----------
fn endpoint() -> Option<IMMDevice> {
    unsafe {
        let e: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        e.GetDefaultAudioEndpoint(eRender, eMultimedia).ok()
    }
}
fn master() -> Option<IAudioEndpointVolume> {
    unsafe { endpoint()?.Activate(CLSCTX_ALL, None).ok() }
}
pub fn volume() -> Option<(f32, bool)> {
    let m = master()?;
    unsafe { Some((m.GetMasterVolumeLevelScalar().ok()?, m.GetMute().ok()?.as_bool())) }
}
pub fn set_volume(v: f32, mute: bool) {
    if let Some(m) = master() {
        unsafe {
            let _ = m.SetMasterVolumeLevelScalar(v.clamp(0., 1.), std::ptr::null());
            let _ = m.SetMute(mute, std::ptr::null());
        }
    }
}
/// Громкость отдельных программ: (pid, имя, уровень).
pub fn sessions(mut f: impl FnMut(u32, &ISimpleAudioVolume)) {
    unsafe {
        let go = || -> Option<IAudioSessionEnumerator> { endpoint()?.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None).ok()?.GetSessionEnumerator().ok() };
        let Some(e) = go() else { return };
        for i in 0..e.GetCount().unwrap_or(0) {
            if let Ok(s) = e.GetSession(i) {
                if let (Ok(c), Ok(v)) = (s.cast::<IAudioSessionControl2>(), s.cast::<ISimpleAudioVolume>()) {
                    f(c.GetProcessId().unwrap_or(0), &v);
                }
            }
        }
    }
}
pub fn exe_of(pid: u32) -> String {
    unsafe {
        let mut b = [0u16; 1024];
        let mut n = b.len() as u32;
        if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) {
            let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(b.as_mut_ptr()), &mut n).is_ok();
            let _ = CloseHandle(p);
            if ok {
                return String::from_utf16_lossy(&b[..n as usize]);
            }
        }
        String::new()
    }
}
pub fn mixer() -> Vec<(String, f32)> {
    let mut m: Vec<(String, f32)> = vec![];
    sessions(|pid, v| {
        let e = stem(&exe_of(pid));
        if pid != 0 && !e.is_empty() && !m.iter().any(|x| x.0 == e) {
            m.push((e, unsafe { v.GetMasterVolume().unwrap_or(1.) }));
        }
    });
    m
}
/// `f` получает старый уровень и возвращает новый.
pub fn app_volume(exe: &str, f: impl Fn(f32) -> f32) -> Option<f32> {
    let mut o = None;
    sessions(|pid, v| unsafe {
        if stem(&exe_of(pid)).eq_ignore_ascii_case(exe) {
            let n = f(v.GetMasterVolume().unwrap_or(1.)).clamp(0., 1.);
            let _ = v.SetMasterVolume(n, std::ptr::null());
            o = Some(n);
        }
    });
    o
}

// ---------- буфер обмена ----------
pub fn clip_get() -> Option<String> {
    unsafe {
        OpenClipboard(None).ok()?;
        // Менеджеры паролей просят не запоминать скопированное. Слушаемся.
        let secret = ["ExcludeClipboardContentFromMonitorProcessing", "Clipboard Viewer Ignore"].iter().any(|n| IsClipboardFormatAvailable(RegisterClipboardFormatW(&hs(n))).is_ok());
        let r = if secret { None } else { GetClipboardData(13).ok() }.and_then(|h| {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if p.is_null() {
                return None;
            }
            let n = (GlobalSize(g) / 2).min(4000);
            let s = wz(std::slice::from_raw_parts(p, n));
            let _ = GlobalUnlock(g);
            Some(s)
        });
        let _ = CloseClipboard();
        r
    }
}
pub fn clip_set(s: &str) {
    unsafe {
        if OpenClipboard(None).is_err() {
            return;
        }
        let _ = EmptyClipboard();
        let u: Vec<u16> = s.encode_utf16().chain([0]).collect();
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, u.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            std::ptr::copy_nonoverlapping(u.as_ptr(), p, u.len());
            let _ = GlobalUnlock(g);
            let _ = SetClipboardData(13, HANDLE(g.0));
        }
        let _ = CloseClipboard();
    }
}

// ---------- программы и файлы для поиска ----------
pub fn all_apps() -> Vec<(String, String)> {
    let mut v = vec![];
    unsafe {
        if let Ok(f) = SHCreateItemFromParsingName::<_, _, IShellItem>(w!("shell:AppsFolder"), None) {
            if let Ok(e) = f.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) {
                loop {
                    let mut it = [None];
                    let mut n = 0;
                    if e.Next(&mut it, Some(&mut n)).is_err() || n == 0 {
                        break;
                    }
                    let Some(i) = it[0].take() else { break };
                    if let (Ok(a), Ok(b)) = (i.GetDisplayName(SIGDN_NORMALDISPLAY), i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING)) {
                        v.push((take(a), format!("shell:AppsFolder\\{}", take(b))));
                    }
                }
            }
        }
    }
    v
}
pub fn all_files() -> Vec<Box<str>> {
    let mut v = vec![];
    let home = std::env::var("USERPROFILE").unwrap_or_default();
    let mut q: std::collections::VecDeque<(std::path::PathBuf, u8)> = ["Desktop", "OneDrive\\Desktop", "Documents", "OneDrive\\Documents", "Downloads", "Pictures", "Videos", "Music"].iter().map(|d| (format!("{home}\\{d}").into(), 0)).collect();
    while let Some((d, n)) = q.pop_front() {
        let Ok(rd) = std::fs::read_dir(d) else { continue };
        for e in rd.flatten() {
            let nm = e.file_name().to_string_lossy().to_string();
            let Ok(t) = e.file_type() else { continue };
            if nm.starts_with(['.', '~', '$']) || t.is_symlink() || nm == "desktop.ini" || nm == "node_modules" {
                continue;
            }
            v.push(e.path().to_string_lossy().into());
            if v.len() > 30000 {
                return v;
            }
            if t.is_dir() && n < 6 {
                q.push_back((e.path(), n + 1));
            }
        }
    }
    v
}
/// То, что закреплено на панели задач Windows: первый набор для дока.
pub fn taskbar_pins() -> Vec<(String, String, String)> {
    let dir = format!("{}\\Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar", std::env::var("APPDATA").unwrap_or_default());
    let win = std::env::var("WINDIR").unwrap_or("C:\\Windows".into());
    let mut v = vec![("explorer.exe".to_string(), crate::t("Проводник", "File Explorer").to_string(), format!("{win}\\explorer.exe"))];
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let p = e.path().to_string_lossy().to_string();
            if !p.to_lowercase().ends_with(".lnk") {
                continue;
            }
            if let Some((t, args)) = link(&p) {
                let mut key = format!("{}.exe", stem(&t).to_lowercase());
                let mut src = t.clone();
                if key == "update.exe" {
                    if let Some(x) = args.split("--processStart").nth(1) {
                        key = x.trim().split_whitespace().next().unwrap_or("").trim_matches('"').to_lowercase();
                        src = p.clone();
                    }
                }
                if !args.is_empty() {
                    src = p.clone();
                }
                if t.to_lowercase().ends_with(".exe") && !v.iter().any(|x| x.0 == key) {
                    v.push((key, stem(&p), src));
                }
            }
        }
    }
    v
}
fn link(p: &str) -> Option<(String, String)> {
    unsafe {
        let l: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        l.cast::<IPersistFile>().ok()?.Load(&hs(p), STGM_READ).ok()?;
        let mut b = [0u16; 1024];
        l.GetPath(&mut b, std::ptr::null_mut(), 0).ok()?;
        let t = wz(&b);
        let mut b = [0u16; 1024];
        let _ = l.GetArguments(&mut b);
        (!t.is_empty()).then(|| (t, wz(&b)))
    }
}

// ---------- фоновый наблюдатель ----------
#[derive(Clone, Default, PartialEq)]
pub struct Net {
    pub ssid: String,
    pub sig: u32,
    pub lock: bool,
    pub known: bool,
    pub on: bool,
}
#[derive(Clone, Default, PartialEq)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub playing: bool,
    pub art: Option<std::sync::Arc<Vec<[u8; 4]>>>,
}
#[derive(Clone, Default, PartialEq)]
pub struct Svc {
    pub media: Option<Media>,
    pub wifi: Option<bool>,
    pub bt: Option<bool>,
    pub nets: Vec<Net>,
    pub mic: bool,
    pub cam: bool,
    pub bright: Option<u8>,
}
pub enum Req {
    Wifi(bool),
    Bt(bool),
    Join(String),
    Prev,
    Play,
    Next,
    Bright(u8),
    Fresh,
}
pub const ART: u32 = 160;

fn radios() -> HashMap<i32, Radio> {
    let mut m = HashMap::new();
    if let Ok(l) = Radio::GetRadiosAsync().and_then(|x| x.get()) {
        for x in l {
            if let Ok(k) = x.Kind() {
                m.entry(k.0).or_insert(x);
            }
        }
    }
    m
}
struct Wlan(HANDLE);
impl Wlan {
    fn open() -> Option<Self> {
        let (mut v, mut h) = (0, HANDLE::default());
        (unsafe { WlanOpenHandle(2, None, &mut v, &mut h) } == 0).then_some(Wlan(h))
    }
    fn guid(&self) -> Option<GUID> {
        unsafe {
            let mut l: *mut WLAN_INTERFACE_INFO_LIST = std::ptr::null_mut();
            if WlanEnumInterfaces(self.0, None, &mut l) != 0 || l.is_null() {
                return None;
            }
            let g = ((*l).dwNumberOfItems > 0).then(|| (*l).InterfaceInfo[0].InterfaceGuid);
            WlanFreeMemory(l as *const c_void);
            g
        }
    }
    fn nets(&self) -> Vec<Net> {
        let mut o: Vec<Net> = vec![];
        unsafe {
            let Some(g) = self.guid() else { return o };
            let mut l: *mut WLAN_AVAILABLE_NETWORK_LIST = std::ptr::null_mut();
            if WlanGetAvailableNetworkList(self.0, &g, 0, None, &mut l) != 0 || l.is_null() {
                return o;
            }
            for n in std::slice::from_raw_parts((*l).Network.as_ptr(), (*l).dwNumberOfItems as usize) {
                let s = &n.dot11Ssid;
                let ssid = String::from_utf8_lossy(&s.ucSSID[..(s.uSSIDLength as usize).min(32)]).to_string();
                if ssid.is_empty() {
                    continue;
                }
                let x = Net { ssid, sig: n.wlanSignalQuality, lock: n.bSecurityEnabled.as_bool(), known: n.dwFlags & 2 != 0, on: n.dwFlags & 1 != 0 };
                match o.iter_mut().find(|y| y.ssid == x.ssid) {
                    Some(y) => {
                        y.on |= x.on;
                        y.known |= x.known;
                        y.sig = y.sig.max(x.sig)
                    }
                    None => o.push(x),
                }
            }
            WlanFreeMemory(l as *const c_void);
        }
        o.sort_by_key(|n| (!n.on, !n.known, 100 - n.sig.min(100)));
        o
    }
    fn join(&self, ssid: &str) {
        unsafe {
            if let Some(g) = self.guid() {
                let p = hs(ssid);
                let c = WLAN_CONNECTION_PARAMETERS { wlanConnectionMode: wlan_connection_mode_profile, strProfile: PCWSTR(p.as_ptr()), dot11BssType: dot11_BSS_type_any, ..Default::default() };
                WlanConnect(self.0, &g, &c, None);
            }
        }
    }
}
fn lcd<T>(f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let h = CreateFileW(w!("\\\\.\\LCD"), GENERIC_READ.0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None).ok()?;
        let o = f(h);
        let _ = CloseHandle(h);
        o
    }
}
fn ddc<T>(f: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    unsafe {
        let m = MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY);
        let mut p = [PHYSICAL_MONITOR::default()];
        GetPhysicalMonitorsFromHMONITOR(m, &mut p).ok()?;
        let o = f(p[0].hPhysicalMonitor);
        let _ = DestroyPhysicalMonitors(&p);
        o
    }
}
fn bright_get() -> Option<u8> {
    lcd(|h| unsafe {
        let mut b = [0u8; 3];
        let mut n = 0;
        DeviceIoControl(h, 0x230498, None, 0, Some(b.as_mut_ptr() as *mut c_void), 3, Some(&mut n), None).ok()?;
        (n >= 3).then_some(b[1])
    })
    .or_else(|| {
        ddc(|h| unsafe {
            let (mut a, mut c, mut z) = (0, 0, 0);
            (GetMonitorBrightness(h, &mut a, &mut c, &mut z) != 0 && z > a).then(|| ((c - a) * 100 / (z - a)) as u8)
        })
    })
}
fn bright_set(v: u8) {
    let ok = lcd(|h| unsafe {
        let b = [3u8, v, v];
        DeviceIoControl(h, 0x23049C, Some(b.as_ptr() as *const c_void), 3, None, 0, None, None).ok()
    });
    if ok.is_none() {
        ddc(|h| unsafe {
            let (mut a, mut c, mut z) = (0, 0, 0);
            if GetMonitorBrightness(h, &mut a, &mut c, &mut z) != 0 {
                SetMonitorBrightness(h, a + (z - a) * v as u32 / 100);
            }
            Some(())
        });
    }
}

/// Один поток, просыпается раз в 2 секунды и сообщает интерфейсу только об изменениях.
pub fn service(rx: Receiver<Req>, post: impl Fn(Svc)) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let mgr = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|x| x.get()).ok();
    let wlan = Wlan::open();
    let mut rad = radios();
    let mut cur = Svc { bright: bright_get(), ..Default::default() };
    let mut sent: Option<Svc> = None;
    let mut tag = String::new();
    let mut n = 0u32;
    let session = || mgr.as_ref().and_then(|m| m.GetCurrentSession().ok());
    let mut again = Instant::now();
    loop {
        let wait = if again > Instant::now() { 400 } else { 2000 };
        let first = if n == 0 { Err(RecvTimeoutError::Timeout) } else { rx.recv_timeout(Duration::from_millis(wait)) };
        let mut q = vec![];
        match first {
            Ok(x) => q.push(x),
            Err(RecvTimeoutError::Disconnected) => return,
            _ => {}
        }
        q.extend(rx.try_iter());
        let mut fresh = n % 8 == 0;
        n += 1;
        let mut br = None;
        for x in q {
            again = Instant::now() + Duration::from_secs(2);
            let set = |k: RadioKind, on: bool| {
                if let Some(r) = rad.get(&k.0) {
                    let _ = Radio::RequestAccessAsync().and_then(|x| x.get());
                    let _ = r.SetStateAsync(if on { RadioState::On } else { RadioState::Off }).and_then(|x| x.get());
                }
            };
            match x {
                Req::Wifi(on) => set(RadioKind::WiFi, on),
                Req::Bt(on) => set(RadioKind::Bluetooth, on),
                Req::Join(s) => {
                    if let Some(w) = &wlan {
                        w.join(&s)
                    }
                }
                Req::Prev => drop(session().map(|s| s.TrySkipPreviousAsync())),
                Req::Next => drop(session().map(|s| s.TrySkipNextAsync())),
                Req::Play => drop(session().map(|s| s.TryTogglePlayPauseAsync())),
                Req::Bright(v) => br = Some(v),
                Req::Fresh => fresh = true,
            }
        }
        if let Some(v) = br {
            bright_set(v);
            cur.bright = Some(v);
        }
        if fresh {
            if n % 64 == 1 || rad.is_empty() {
                rad = radios();
            }
            let on = |k: RadioKind| rad.get(&k.0).and_then(|r| r.State().ok()).map(|s| s == RadioState::On);
            cur.wifi = on(RadioKind::WiFi);
            cur.bt = on(RadioKind::Bluetooth);
            cur.nets = wlan.as_ref().map(|w| w.nets()).unwrap_or_default();
            // Сила сигнала всё время дрожит. Округляем, чтобы не перерисовывать зря.
            for x in &mut cur.nets {
                x.sig = x.sig / 25 * 25;
            }
        }
        cur.mic = in_use("microphone");
        cur.cam = in_use("webcam");
        cur.media = (|| {
            let s = session()?;
            let p = s.TryGetMediaPropertiesAsync().ok()?.get().ok()?;
            let title = p.Title().ok()?.to_string();
            if title.is_empty() {
                return None;
            }
            let artist = p.Artist().map(|x| x.to_string()).unwrap_or_default();
            let playing = s.GetPlaybackInfo().ok()?.PlaybackStatus().ok()? == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing;
            let k = format!("{title}\n{artist}");
            let mut art = cur.media.as_ref().and_then(|m| m.art.clone());
            if k != tag || art.is_none() && n % 2 == 0 {
                art = (|| {
                    let st = p.Thumbnail().ok()?.OpenReadAsync().ok()?.get().ok()?;
                    let z = st.Size().ok()?.min(8 << 20) as u32;
                    let rd = DataReader::CreateDataReader(&st).ok()?;
                    rd.LoadAsync(z).ok()?.get().ok()?;
                    let mut b = vec![0u8; z as usize];
                    rd.ReadBytes(&mut b).ok()?;
                    image_mem(&b, ART, ART).map(std::sync::Arc::new)
                })();
                tag = k;
            }
            Some(Media { title, artist, playing, art })
        })();
        #[cfg(feature = "dump")]
        {
            let nn = |s: &str, on, sig| Net { ssid: s.into(), sig, lock: true, known: true, on };
            cur.wifi = Some(true);
            cur.bt = Some(true);
            cur.bright = Some(70);
            cur.mic = true;
            cur.nets = vec![nn("Demo-5G", true, 100), nn("Кафе", false, 50), nn("Office", false, 25)];
            let art = (0..ART * ART).map(|i| [(90 + i % ART / 2) as u8, (i / ART) as u8, 230, 255]).collect();
            cur.media = Some(Media { title: "Demo Track".into(), artist: "Test Artist".into(), playing: true, art: cur.media.and_then(|m| m.art).or(Some(std::sync::Arc::new(art))) });
        }
        if sent.as_ref() != Some(&cur) {
            post(cur.clone());
            sent = Some(cur.clone());
        }
    }
}
