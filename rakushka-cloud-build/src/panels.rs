//! Содержимое панелей: меню, пункт управления, сети, звук, плеер, календарь, поиск, настройки.
use crate::conf::*;
use crate::gfx::*;
use crate::sys::*;
use crate::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const M: f32 = 16.; // поле под тень

#[derive(Clone, Debug)]
pub struct Mi {
    pub label: String,
    pub short: String,
    pub icon: &'static str,
    pub cmd: Cmd,
    pub on: bool,
    pub chk: bool,
    pub kind: u8, // 0 пункт, 1 черта, 2 заголовок, 3 подменю
}
impl Mi {
    pub fn new(l: &str, c: Cmd) -> Self {
        Mi { label: l.into(), short: String::new(), icon: "", cmd: c, on: true, chk: false, kind: 0 }
    }
    fn k(l: &str, short: &str, keys: &[u16]) -> Self {
        Mi { short: short.into(), ..Mi::new(l, Cmd::Keys(keys.to_vec())) }
    }
    fn i(l: &str, icon: &'static str, c: Cmd) -> Self {
        Mi { icon, ..Mi::new(l, c) }
    }
    pub fn sep() -> Self {
        Mi { kind: 1, on: false, ..Mi::new("", Cmd::Nop) }
    }
    pub fn head(l: &str) -> Self {
        Mi { kind: 2, on: false, ..Mi::new(l, Cmd::Nop) }
    }
    pub fn off(l: &str) -> Self {
        Mi { on: false, ..Mi::new(l, Cmd::Nop) }
    }
    fn h(&self) -> f32 {
        if self.kind == 1 { 11. } else { 25. }
    }
}
#[derive(Clone)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub src: String,
    pub icon: &'static str,
    pub cmd: Cmd,
}

pub fn month_name(m: u16, short: bool) -> &'static str {
    let ru = ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    let rs = ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
    let rn = ["Январь", "Февраль", "Март", "Апрель", "Май", "Июнь", "Июль", "Август", "Сентябрь", "Октябрь", "Ноябрь", "Декабрь"];
    let en = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let es = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let i = (m as usize + 11) % 12;
    let _ = ru;
    if short { t(rs[i], es[i]) } else { t(rn[i], en[i]) }
}

/// Пункты настоящего меню программы: (текст, id, подменю, состояние).
pub fn menu_items(m: HMENU) -> Vec<(String, u32, isize, u32)> {
    let mut v = vec![];
    unsafe {
        for i in 0..GetMenuItemCount(m).clamp(0, 60) {
            let mut b = [0u16; 160];
            let n = GetMenuStringW(m, i as u32, Some(&mut b), MF_BYPOSITION);
            let st = GetMenuState(m, i as u32, MF_BYPOSITION);
            if st == u32::MAX {
                continue;
            }
            let s = String::from_utf16_lossy(&b[..n.max(0) as usize]).replace("&&", "\u{1}").replace('&', "").replace('\u{1}', "&");
            let sub = GetSubMenu(m, i).0 as isize;
            let sep = st & MF_SEPARATOR.0 != 0 && sub == 0;
            if s.is_empty() && !sep {
                continue;
            }
            v.push((s, if sep { 0 } else { GetMenuItemID(m, i) }, sub, st));
        }
    }
    v
}

const SETTINGS: &[(&str, &str, &str)] = &[
    ("Экран", "Display", "ms-settings:display"), ("Ночной свет", "Night light", "ms-settings:nightlight"), ("Звук", "Sound", "ms-settings:sound"), ("Уведомления", "Notifications", "ms-settings:notifications"),
    ("Не беспокоить", "Focus", "ms-settings:quiethours"), ("Питание и батарея", "Power & battery", "ms-settings:powersleep"), ("Память устройства", "Storage", "ms-settings:storagesense"), ("Bluetooth и устройства", "Bluetooth & devices", "ms-settings:bluetooth"),
    ("Мышь", "Mouse", "ms-settings:mousetouchpad"), ("Принтеры", "Printers", "ms-settings:printers"), ("Wi-Fi", "Wi-Fi", "ms-settings:network-wifi"), ("Сеть и интернет", "Network & internet", "ms-settings:network-status"), ("VPN", "VPN", "ms-settings:network-vpn"),
    ("Мобильный хот-спот", "Mobile hotspot", "ms-settings:network-mobilehotspot"), ("Фон рабочего стола", "Background", "ms-settings:personalization-background"), ("Цвета и тёмная тема", "Colors & dark mode", "ms-settings:colors"), ("Экран блокировки", "Lock screen", "ms-settings:lockscreen"),
    ("Панель задач", "Taskbar", "ms-settings:taskbar"), ("Установленные приложения", "Installed apps", "ms-settings:appsfeatures"), ("Автозагрузка", "Startup apps", "ms-settings:startupapps"), ("Приложения по умолчанию", "Default apps", "ms-settings:defaultapps"),
    ("Учётная запись", "Your account", "ms-settings:yourinfo"), ("Дата и время", "Date & time", "ms-settings:dateandtime"), ("Язык и раскладка", "Language & region", "ms-settings:regionlanguage"), ("Микрофон: доступ", "Microphone privacy", "ms-settings:privacy-microphone"),
    ("Камера: доступ", "Camera privacy", "ms-settings:privacy-webcam"), ("Центр обновления Windows", "Windows Update", "ms-settings:windowsupdate"), ("О системе", "About", "ms-settings:about"), ("Специальные возможности", "Accessibility", "ms-settings:easeofaccess"),
];

impl App {
    // ---------- меню ----------
    pub fn show_menu(&mut self, m: Vec<Mi>, an: R) {
        self.close_panel();
        let z = self.s;
        let mut w = 170f32;
        for i in &m {
            let sh = if i.short.is_empty() { 0. } else { 22. + self.tx.width(&i.short, 12. * z, false) / z };
            w = w.max(self.tx.width(&i.label, 13. * z, i.kind == 2) / z + sh + if i.kind == 3 { 16. } else { 0. });
        }
        self.menuw = w.min(380.) + 62.;
        self.menu = m;
        self.show_panel_menu(an);
    }
    fn show_panel_menu(&mut self, an: R) {
        // show_panel закрывает прошлую панель и чистит меню; прошлой уже нет.
        self.show_panel(Pk::Menu, an);
    }
    pub fn native_menu(&self, h: isize, m: isize) -> Vec<Mi> {
        // Даём программе обновить галочки и доступность пунктов.
        unsafe {
            let _ = SendMessageTimeoutW(hw(h), WM_INITMENUPOPUP, WPARAM(m as usize), LPARAM(0), SMTO_ABORTIFHUNG, 200, None);
        }
        menu_items(HMENU(m as *mut _))
            .into_iter()
            .map(|(s, id, sub, st)| {
                if id == 0 && sub == 0 {
                    return Mi::sep();
                }
                let (l, k) = s.split_once('\t').map(|x| (x.0.to_string(), x.1.to_string())).unwrap_or((s, String::new()));
                let on = st & (MF_GRAYED.0 | MF_DISABLED.0) == 0;
                let sub = if sub != 0 && on { sub } else { 0 };
                Mi { short: k, on, chk: sub == 0 && st & MF_CHECKED.0 != 0, kind: if sub != 0 { 3 } else { 0 }, ..Mi::new(&l, if sub != 0 { Cmd::Sub(h, sub, l.clone()) } else { Cmd::Wm(h, id) }) }
            })
            .collect()
    }
    pub fn bar_menu(&mut self, k: usize) {
        const C: u16 = 0x11;
        const S: u16 = 0x10;
        const ALT: u16 = 0x12;
        const WIN: u16 = 0x5B;
        let fg = self.fg;
        let real = self.real_menu();
        let std_n = if real.is_empty() { 3 } else { real.len().min(9) };
        let m = match k {
            0 => {
                let ask = |c: Cmd, q: &str| Cmd::Ask(Box::new(c), q.into());
                vec![
                    Mi::i(t("Параметры Windows…", "Windows Settings…"), "gear", Cmd::Run("ms-settings:".into(), "".into())),
                    Mi::i(t("Настройки Ракушки…", "Rakushka Settings…"), "logo", Cmd::Open(Pk::Settings)),
                    Mi::sep(),
                    Mi { chk: unsafe { IsWindowVisible(FindWindowW(w!("Shell_TrayWnd"), None).unwrap_or_default()) }.as_bool(), ..Mi::new(t("Панель задач Windows", "Windows Taskbar"), Cmd::Tray) },
                    Mi::new(t("Диспетчер задач", "Task Manager"), Cmd::Run("taskmgr.exe".into(), "".into())),
                    Mi::new(t("Завершить принудительно…", "Force Quit…"), Cmd::KillMenu),
                    Mi::sep(),
                    Mi::new(t("Сон", "Sleep"), Cmd::Sleep),
                    Mi::new(t("Перезагрузить…", "Restart…"), ask(Cmd::Power("/r /t 0"), t("Перезагрузить компьютер?", "Restart the computer?"))),
                    Mi::new(t("Выключить…", "Shut Down…"), ask(Cmd::Power("/s /t 0"), t("Выключить компьютер?", "Shut down the computer?"))),
                    Mi::sep(),
                    Mi::i(t("Заблокировать", "Lock Screen"), "lock", Cmd::Lock),
                    Mi::new(t("Выйти из системы…", "Log Out…"), ask(Cmd::Power("/l"), t("Выйти из системы?", "Log out?"))),
                    Mi::sep(),
                    Mi::new(t("Закрыть Ракушку", "Quit Rakushka"), Cmd::Quit),
                ]
            }
            1 => vec![
                Mi::head(&self.fgp.name),
                Mi::new(t("Свернуть", "Hide"), Cmd::Min(fg)),
                Mi::k(t("Свернуть всё", "Show Desktop"), "Win+D", &[WIN, 0x44]),
                Mi::sep(),
                Mi { short: "Alt+F4".into(), ..Mi::new(t("Закрыть", "Quit"), Cmd::Close(fg)) },
            ],
            _ if k - 2 < std_n && !real.is_empty() => self.native_menu(fg, real[k - 2].1),
            2 if real.is_empty() => vec![
                Mi::k(t("Новый", "New"), "Ctrl+N", &[C, 0x4E]),
                Mi::k(t("Открыть…", "Open…"), "Ctrl+O", &[C, 0x4F]),
                Mi::sep(),
                Mi::k(t("Сохранить", "Save"), "Ctrl+S", &[C, 0x53]),
                Mi::k(t("Сохранить как…", "Save As…"), "Ctrl+Shift+S", &[C, S, 0x53]),
                Mi::k(t("Печать…", "Print…"), "Ctrl+P", &[C, 0x50]),
                Mi::sep(),
                Mi::k(t("Закрыть вкладку", "Close Tab"), "Ctrl+W", &[C, 0x57]),
            ],
            3 if real.is_empty() => vec![
                Mi::k(t("Отменить", "Undo"), "Ctrl+Z", &[C, 0x5A]),
                Mi::k(t("Повторить", "Redo"), "Ctrl+Y", &[C, 0x59]),
                Mi::sep(),
                Mi::k(t("Вырезать", "Cut"), "Ctrl+X", &[C, 0x58]),
                Mi::k(t("Копировать", "Copy"), "Ctrl+C", &[C, 0x43]),
                Mi::k(t("Вставить", "Paste"), "Ctrl+V", &[C, 0x56]),
                Mi::k(t("Выделить всё", "Select All"), "Ctrl+A", &[C, 0x41]),
                Mi::sep(),
                Mi::k(t("Найти…", "Find…"), "Ctrl+F", &[C, 0x46]),
                Mi::k(t("Эмодзи", "Emoji"), "Win+.", &[WIN, 0xBE]),
            ],
            4 if real.is_empty() => vec![
                Mi::k(t("Обновить", "Reload"), "F5", &[0x74]),
                Mi::sep(),
                Mi::k(t("Крупнее", "Zoom In"), "Ctrl++", &[C, 0xBB]),
                Mi::k(t("Мельче", "Zoom Out"), "Ctrl+−", &[C, 0xBD]),
                Mi::k(t("Обычный размер", "Actual Size"), "Ctrl+0", &[C, 0x30]),
                Mi::sep(),
                Mi::k(t("Во весь экран", "Full Screen"), "F11", &[0x7A]),
            ],
            _ => {
                let mut v = vec![
                    Mi::new(t("Свернуть", "Minimize"), Cmd::Min(fg)),
                    Mi::new(t("Развернуть", "Zoom"), Cmd::Max(fg)),
                    Mi::sep(),
                    Mi::k(t("В левую половину", "Tile Left"), "Win+←", &[WIN, 0x25]),
                    Mi::k(t("В правую половину", "Tile Right"), "Win+→", &[WIN, 0x27]),
                    Mi::k(t("Все окна", "Task View"), "Win+Tab", &[WIN, 0x09]),
                ];
                let w: Vec<isize> = self.items.iter().find(|i| i.key == self.fgp.key).map(|i| i.wins.clone()).unwrap_or_default();
                if !w.is_empty() {
                    v.push(Mi::sep());
                }
                for h in w {
                    v.push(Mi { chk: h == fg, ..Mi::new(&title(h), Cmd::Focus(h)) });
                }
                let _ = ALT;
                v
            }
        };
        let Some(q) = self.barhits.iter().find(|h| matches!(h.1, Act::Menu(j) if j == k)).map(|h| h.0) else { return };
        let s = self.s;
        self.show_menu(m, r(q.x * s, q.y * s, q.w * s, q.h * s));
        self.open_menu = Some(k);
        self.draw_bar();
    }

    // ---------- размеры ----------
    pub fn panel_size(&self) -> (f32, f32) {
        let (w, h) = match self.kind {
            Pk::Menu => {
                (self.menuw, self.menu.iter().map(|m| m.h()).sum::<f32>() + 12.)
            }
            Pk::Controls => (312., 426.),
            Pk::Wifi => (300., 98. + 34. * self.svc.nets.len().clamp(1, 8) as f32 + if self.svc.nets.is_empty() { 20. } else { 0. }),
            Pk::Bt => (280., 90.),
            Pk::Sound => (300., 122. + 44. * self.mix.len().min(7) as f32),
            Pk::Media => (320., 150.),
            Pk::Clock => (276., 300.),
            Pk::Search => (640., 58. + if self.rows.is_empty() { 0. } else { 14. + 46. * self.rows.len() as f32 }),
            Pk::Cards => (self.cards.len().max(1) as f32 * 212. + 12., 172.),
            Pk::Settings => (520., 634.),
            Pk::None => (10., 10.),
        };
        (w + 2. * M, h + 2. * M)
    }
    pub fn panel_pos(&self, w: f32, h: f32) -> (i32, i32) {
        let s = self.s;
        let (sw, sh) = (self.sw as f32, self.sh as f32);
        let (pw, ph, m) = (w * s, h * s, M * s);
        let an = self.anchor;
        let (x, y) = match self.kind {
            Pk::Search => ((sw - pw) / 2., sh * 0.2),
            Pk::Settings => ((sw - pw) / 2., (self.cf.barh * s).max((sh - ph) / 2.2)),
            _ if an.y > sh * 0.6 => (an.cx() - pw / 2., an.y - ph + m - 10. * s),
            Pk::Menu => (an.x - m, an.y + an.h - m + 3. * s),
            Pk::Controls | Pk::Clock => (sw - pw + m - 8. * s, an.y + an.h - m + 5. * s),
            _ => (an.cx() - pw / 2., an.y + an.h - m + 5. * s),
        };
        (x.clamp(-m + 6. * s, (sw - pw + m - 6. * s).max(0.)).round() as i32, y.max(-m).round() as i32)
    }

    // ---------- рисование ----------
    pub fn draw_panel(&mut self) {
        if self.kind == Pk::None {
            return;
        }
        let (w, h) = self.panel_size();
        let (px, py) = self.panel_pos(w, h);
        let mut cv = Cv::new(w, h, self.s);
        let bd = self.under.take().unwrap_or_else(Backdrop::solid);
        let mut u = Ui { cv: &mut cv, bd: &bd, ox: px as f32, oy: py as f32, g: self.glass(), ink: self.ink(), hits: vec![], hov: self.phover };
        let b = r(M, M, w - 2. * M, h - 2. * M);
        match self.kind {
            Pk::Menu => self.d_menu(&mut u, b),
            Pk::Controls => self.d_controls(&mut u, b),
            Pk::Wifi => self.d_wifi(&mut u, b),
            Pk::Bt => self.d_bt(&mut u, b),
            Pk::Sound => self.d_sound(&mut u, b),
            Pk::Media => self.d_media(&mut u, b),
            Pk::Clock => self.d_clock(&mut u, b),
            Pk::Search => self.d_search(&mut u, b),
            Pk::Cards => self.d_cards(&mut u, b),
            Pk::Settings => self.d_settings(&mut u, b),
            Pk::None => {}
        }
        self.hits = u.hits;
        self.under = Some(bd);
        self.panel.present(&cv.pm, px, py, 255);
    }
    fn d_menu(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 14., 0.18);
        let mut y = b.y + 6.;
        let icons = self.menu.iter().any(|m| !m.icon.is_empty() || m.chk);
        let dx = if icons { 24. } else { 0. };
        for m in self.menu.clone() {
            let q = r(b.x + 6., y, b.w - 12., m.h());
            y += m.h();
            if m.kind == 1 {
                u.cv.rr(r(q.x + 8., q.cy() - 0.5, q.w - 16., 1.), 0.5, a(u.ink, 0.2));
                continue;
            }
            let mut c = if m.on { u.ink } else { a(u.ink, 0.5) };
            if m.on {
                let hot = u.hot();
                u.hits.push((q, Act::Cmd(m.cmd.clone())));
                if hot {
                    u.cv.rr(q, 8., [45, 125, 246, 235]);
                    c = WHITE;
                }
            }
            if m.chk {
                u.cv.icon("check", q.x + 15., q.cy(), 13., c);
            } else if !m.icon.is_empty() {
                u.cv.icon(m.icon, q.x + 16., q.cy(), 15., c);
            }
            let sw = u.cv.tw(&mut self.tx, &m.short, 12., false);
            let max = q.w - 20. - dx - if m.short.is_empty() { 0. } else { sw + 14. } - if m.kind == 3 { 14. } else { 0. };
            let l = self.tx.fit(&m.label, 13. * u.cv.s, m.kind == 2, max * u.cv.s);
            u.cv.text(&mut self.tx, &l, q.x + 9. + dx, q.cy(), 13., m.kind == 2, c);
            u.cv.text(&mut self.tx, &m.short, q.x + q.w - 9. - sw, q.cy(), 12., false, a(c, 0.55));
            if m.kind == 3 {
                u.cv.icon("chev", q.x + q.w - 13., q.cy(), 12., a(c, 0.7));
            }
        }
    }
    fn d_controls(&mut self, u: &mut Ui, b: R) {
        let g = 10.;
        let hw = (b.w - g) / 2.;
        let (th, rr) = (58., 29.);
        let sv = self.svc.clone();
        let tx = &mut self.tx;
        // Сети
        let net = sv.nets.iter().find(|n| n.on).map(|n| n.ssid.clone());
        let st = |o: Option<bool>| match o {
            Some(true) => t("Включено", "On"),
            Some(false) => t("Выключено", "Off"),
            None => t("Нет адаптера", "Not available"),
        };
        for (i, (ic, nm, sub, on, c, p)) in [("wifi", "Wi-Fi", net.unwrap_or(st(sv.wifi).into()), sv.wifi == Some(true), Cmd::Wifi, Pk::Wifi), ("bt", "Bluetooth", st(sv.bt).to_string(), sv.bt == Some(true), Cmd::Bt, Pk::Bt)].into_iter().enumerate() {
            let q = r(b.x, b.y + (th + g) * i as f32, hw, th);
            u.glass(q, rr, 0.);
            u.hits.push((q, Act::Cmd(Cmd::Open(p))));
            u.round(q.x + 29., q.cy(), 19., ic, on, c);
            u.cv.text(tx, nm, q.x + 56., q.cy() - 9., 13., true, u.ink);
            let s = tx.fit(&sub, 11.5 * u.cv.s, false, (hw - 66.) * u.cv.s);
            u.cv.text(tx, &s, q.x + 56., q.cy() + 8., 11.5, false, a(u.ink, 0.75));
        }
        // Плеер
        let q = r(b.x + hw + g, b.y, hw, th * 2. + g);
        u.glass(q, 26., 0.);
        u.hits.push((q, Act::Cmd(Cmd::Open(Pk::Media))));
        self.cover(u, r(q.x + 14., q.y + 13., 40., 40.), 9.);
        let (ti, ar, pl) = sv.media.as_ref().map(|m| (m.title.clone(), m.artist.clone(), m.playing)).unwrap_or((t("Ничего не играет", "Not playing").into(), String::new(), false));
        let tx = &mut self.tx;
        let mw = (q.w - 28.) * u.cv.s;
        let f = tx.fit(&ti, 12.5 * u.cv.s, true, mw);
        u.cv.text(tx, &f, q.x + 14., q.y + 65., 12.5, true, u.ink);
        let f = tx.fit(&ar, 11.5 * u.cv.s, false, mw);
        u.cv.text(tx, &f, q.x + 14., q.y + 81., 11.5, false, a(u.ink, 0.7));
        let on = if sv.media.is_some() { 1. } else { 0.35 };
        for (dx, ic, c, z) in [(-40., "prev", Cmd::Prev, 19.), (0., if pl { "pause" } else { "play" }, Cmd::Play, 21.), (40., "next", Cmd::Next, 19.)] {
            u.btn(q.cx() + dx, q.y + 106., 16., ic, z, c, on);
        }
        // Кнопки
        let y = b.y + (th + g) * 2.;
        let r2 = th / 2.;
        let step = hw - th; // второй круг прижат к середине
        for (i, (ic, on, c)) in [("contrast", dark(), Cmd::Dark), ("sun", false, Cmd::Run("ms-settings:nightlight".into(), "".into())), ("shot", false, Cmd::Keys(vec![0x5B, 0x10, 0x53])), ("rec", false, Cmd::Keys(vec![0x5B, 0x10, 0x52]))].into_iter().enumerate() {
            let q = r(b.x + step * (i % 2) as f32, y + (th + g) * (i / 2) as f32, th, th);
            if on {
                u.cv.rr(q, r2, [255, 255, 255, 240]);
            } else {
                u.glass(q, r2, 0.);
                if u.hot() {
                    u.cv.rr(q, r2, a(u.ink, 0.12));
                }
            }
            u.hits.push((q, Act::Cmd(c)));
            u.cv.icon(ic, q.cx(), q.cy(), 23., if on { [18, 20, 26, 255] } else { u.ink });
        }
        for (i, (ic, nm, c)) in [("moon", t("Фокус", "Focus"), "ms-settings:quiethours"), ("calc", t("Калькулятор", "Calculator"), "calc.exe")].into_iter().enumerate() {
            let q = r(b.x + hw + g, y + (th + g) * i as f32, hw, th);
            u.glass(q, rr, 0.);
            let c = Cmd::Run(c.into(), String::new());
            u.hits.push((q, Act::Cmd(c.clone())));
            u.round(q.x + 29., q.cy(), 19., ic, false, c);
            u.cv.text(&mut self.tx, nm, q.x + 55., q.cy(), 12.5, true, u.ink);
        }
        // Ползунки
        let y = y + (th + g) * 2.;
        let br = self.svc.bright;
        for (i, (nm, l, rr2, v, s)) in [(t("Экран", "Display"), "sun", "sun", br.map(|b| b as f32 / 100.), Sl::Bright), (t("Звук", "Sound"), "vol0", "vol2", Some(if self.vol.1 { 0. } else { self.vol.0 }), Sl::Vol)].into_iter().enumerate() {
            let q = r(b.x, y + 72. * i as f32, b.w, 62.);
            u.glass(q, 24., 0.);
            u.cv.text(&mut self.tx, nm, q.x + 18., q.y + 18., 13., true, u.ink);
            u.cv.icon(l, q.x + 26., q.y + 41., if i == 0 { 14. } else { 17. }, u.ink);
            u.cv.icon(rr2, q.x + q.w - 26., q.y + 41., 18., u.ink);
            if i == 1 {
                u.hits.push((r(q.x + 14., q.y + 29., 26., 24.), Act::Cmd(Cmd::Mute)));
            }
            match v {
                Some(v) => u.slider(r(q.x + 42., q.y + 41., q.w - 84., 5.), v, s),
                None => {
                    u.cv.rr(r(q.x + 42., q.y + 38.5, q.w - 84., 5.), 2.5, a(u.ink, 0.15));
                    let s = t("монитор не поддерживает", "not supported by this display");
                    let w = u.cv.tw(&mut self.tx, s, 11., false);
                    u.cv.text(&mut self.tx, s, q.x + q.w - 18. - w, q.y + 18., 11., false, a(u.ink, 0.6));
                }
            }
        }
    }
    fn cover(&mut self, u: &mut Ui, q: R, rad: f32) {
        if let Some(p) = self.svc.media.as_ref().and_then(|m| m.art.as_ref()).and_then(|v| to_pm(ART, ART, v)) {
            let mut p = p;
            let f = ART as f32;
            let mut m = tiny_skia::Mask::new(ART, ART).unwrap();
            m.fill_path(&rr_path(r(0., 0., f, f), rad / q.w * f).unwrap(), tiny_skia::FillRule::Winding, true, tiny_skia::Transform::identity());
            p.apply_mask(&m);
            u.cv.img(&p, q, 1.);
        } else {
            u.cv.rr(q, rad, a(u.ink, 0.16));
            u.cv.icon("note", q.cx(), q.cy(), q.w * 0.5, a(u.ink, 0.75));
        }
    }
    fn d_wifi(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 20., 0.12);
        self.head(u, b, "Wi-Fi", self.svc.wifi, Cmd::Wifi);
        let mut y = b.y + 52.;
        if self.svc.nets.is_empty() {
            let (l1, l2) = if self.svc.wifi == Some(false) { (t("Wi-Fi выключен", "Wi-Fi is off"), "") } else { (t("Список сетей недоступен", "Network list unavailable"), t("Windows просит доступ к местоположению", "Windows wants location access for it")) };
            u.cv.text(&mut self.tx, l1, b.x + 18., y + 16., 13., false, a(u.ink, 0.8));
            u.cv.text(&mut self.tx, l2, b.x + 18., y + 35., 11.5, false, a(u.ink, 0.6));
            y += 54.;
        }
        for n in self.svc.nets.clone().into_iter().take(8) {
            let q = r(b.x + 8., y, b.w - 16., 34.);
            if u.hot() {
                u.cv.rr(q, 10., a(u.ink, 0.12));
            }
            let c = if n.on { Cmd::Nop } else if n.known { Cmd::Join(n.ssid.clone()) } else { Cmd::Run("ms-availablenetworks:".into(), String::new()) };
            u.hits.push((q, Act::Cmd(c)));
            u.cv.dot(q.x + 21., q.cy(), 13., if n.on { [45, 125, 246, 255] } else { a(u.ink, 0.14) });
            u.cv.icon("wifi", q.x + 21., q.cy(), 15., a(if n.on { WHITE } else { u.ink }, 0.45 + n.sig as f32 / 180.));
            let f = self.tx.fit(&n.ssid, 13. * u.cv.s, n.on, (q.w - 90.) * u.cv.s);
            u.cv.text(&mut self.tx, &f, q.x + 44., q.cy(), 13., n.on, u.ink);
            if n.lock {
                u.cv.icon("lock", q.x + q.w - 16., q.cy(), 13., a(u.ink, 0.7));
            }
            y += 34.;
        }
        self.foot(u, b, t("Настройки Wi-Fi…", "Wi-Fi Settings…"), "ms-settings:network-wifi");
    }
    fn d_bt(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 20., 0.12);
        self.head(u, b, "Bluetooth", self.svc.bt, Cmd::Bt);
        self.foot(u, b, t("Устройства Bluetooth…", "Bluetooth Devices…"), "ms-settings:bluetooth");
    }
    fn head(&mut self, u: &mut Ui, b: R, nm: &str, on: Option<bool>, c: Cmd) {
        u.cv.text(&mut self.tx, nm, b.x + 18., b.y + 25., 14.5, true, u.ink);
        if let Some(on) = on {
            u.toggle(b.x + b.w - 58., b.y + 13., on, c);
        }
        u.cv.rr(r(b.x + 16., b.y + 47., b.w - 32., 1.), 0.5, a(u.ink, 0.18));
    }
    fn foot(&mut self, u: &mut Ui, b: R, nm: &str, to: &str) {
        let q = r(b.x + 8., b.y + b.h - 38., b.w - 16., 30.);
        if u.hot() {
            u.cv.rr(q, 10., a(u.ink, 0.12));
        }
        u.hits.push((q, Act::Cmd(Cmd::Run(to.into(), String::new()))));
        u.cv.text(&mut self.tx, nm, q.x + 10., q.cy(), 13., false, u.ink);
    }
    fn d_sound(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 20., 0.12);
        u.cv.text(&mut self.tx, t("Звук", "Sound"), b.x + 18., b.y + 22., 14.5, true, u.ink);
        let v = if self.vol.1 { 0. } else { self.vol.0 };
        let s = format!("{}%", (v * 100.).round());
        let w = u.cv.tw(&mut self.tx, &s, 12., false);
        u.cv.text(&mut self.tx, &s, b.x + b.w - 18. - w, b.y + 22., 12., false, a(u.ink, 0.7));
        u.btn(b.x + 27., b.y + 52., 14., vol_icon(self.vol), 18., Cmd::Mute, 1.);
        u.slider(r(b.x + 46., b.y + 52., b.w - 66., 6.), v, Sl::Vol);
        u.cv.rr(r(b.x + 16., b.y + 74., b.w - 32., 1.), 0.5, a(u.ink, 0.18));
        let mut y = b.y + 80.;
        for (i, (n, v)) in self.mix.clone().into_iter().take(7).enumerate() {
            let f = self.tx.fit(&n, 12. * u.cv.s, false, (b.w - 40.) * u.cv.s);
            u.cv.text(&mut self.tx, &f, b.x + 18., y + 12., 12., false, a(u.ink, 0.85));
            u.slider(r(b.x + 18., y + 31., b.w - 38., 4.), v, Sl::App(i));
            y += 44.;
        }
        self.foot(u, b, t("Настройки звука…", "Sound Settings…"), "ms-settings:sound");
    }
    fn d_media(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 24., 0.12);
        self.cover(u, r(b.x + 18., b.y + 18., 68., 68.), 13.);
        let (ti, ar, pl) = self.svc.media.as_ref().map(|m| (m.title.clone(), m.artist.clone(), m.playing)).unwrap_or((t("Ничего не играет", "Not playing").into(), String::new(), false));
        let mw = (b.w - 118.) * u.cv.s;
        let f = self.tx.fit(&ti, 14.5 * u.cv.s, true, mw);
        u.cv.text(&mut self.tx, &f, b.x + 100., b.y + 42., 14.5, true, u.ink);
        let f = self.tx.fit(&ar, 12.5 * u.cv.s, false, mw);
        u.cv.text(&mut self.tx, &f, b.x + 100., b.y + 63., 12.5, false, a(u.ink, 0.7));
        for (dx, ic, c, z) in [(-62., "prev", Cmd::Prev, 24.), (0., if pl { "pause" } else { "play" }, Cmd::Play, 28.), (62., "next", Cmd::Next, 24.)] {
            u.btn(b.cx() + dx, b.y + 118., 21., ic, z, c, 1.);
        }
    }
    fn d_clock(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 20., 0.14);
        let n = now();
        let tot = n.wYear as i32 * 12 + n.wMonth as i32 - 1 + self.month;
        let (y, m) = (tot.div_euclid(12), tot.rem_euclid(12) + 1);
        u.cv.text(&mut self.tx, &format!("{} {y}", month_name(m as u16, false)), b.x + 18., b.y + 26., 15., true, u.ink);
        u.btn(b.x + b.w - 26., b.y + 26., 14., "chev", 15., Cmd::Month(1), 1.);
        // Стрелка назад: та же, но зеркальная.
        let q = r(b.x + b.w - 70., b.y + 12., 28., 28.);
        if u.hot() {
            u.cv.rr(q, 14., a(u.ink, 0.14));
        }
        u.hits.push((q, Act::Cmd(Cmd::Month(-1))));
        u.cv.icon("chevl", q.cx(), q.cy(), 15., u.ink);
        let days = if m == 2 { if y % 4 == 0 && y % 100 != 0 || y % 400 == 0 { 29 } else { 28 } } else if [4, 6, 9, 11].contains(&m) { 30 } else { 31 };
        // День недели первого числа (Зеллер), понедельник = 0.
        let (yy, mm) = if m < 3 { (y - 1, m + 12) } else { (y, m) };
        let first = (1 + (13 * (mm + 1)) / 5 + yy + yy / 4 - yy / 100 + yy / 400 + 5).rem_euclid(7);
        let c = (b.w - 28.) / 7.;
        for (i, d) in [t("Пн", "Mo"), t("Вт", "Tu"), t("Ср", "We"), t("Чт", "Th"), t("Пт", "Fr"), t("Сб", "Sa"), t("Вс", "Su")].iter().enumerate() {
            u.cv.text_c(&mut self.tx, d, b.x + 14. + c * (i as f32 + 0.5), b.y + 62., 11.5, true, a(u.ink, 0.55));
        }
        for d in 1..=days {
            let p = first + d - 1;
            let (cx, cy) = (b.x + 14. + c * ((p % 7) as f32 + 0.5), b.y + 92. + 34. * (p / 7) as f32);
            let today = self.month == 0 && d == n.wDay as i32;
            if today {
                u.cv.dot(cx, cy, 15., [45, 125, 246, 255]);
            }
            u.cv.text_c(&mut self.tx, &d.to_string(), cx, cy, 13., today, if today { WHITE } else { a(u.ink, if p % 7 > 4 { 0.65 } else { 1. }) });
        }
    }
    fn d_cards(&mut self, u: &mut Ui, b: R) {
        u.glass(b, 22., 0.1);
        for (i, (h, nm, p)) in self.cards.iter().enumerate() {
            let q = r(b.x + 12. + 212. * i as f32, b.y + 12., 200., 124.);
            if u.hov == Some(u.hits.len()) || u.hov == Some(u.hits.len() + 1) {
                u.cv.rr(r(q.x - 6., q.y - 6., 212., 160.), 16., a(u.ink, 0.18));
            }
            u.hits.push((r(q.x - 6., q.y - 6., 212., 160.), Act::Cmd(Cmd::Focus(*h))));
            let x = r(q.x + 174., q.y + 4., 22., 22.);
            match p {
                Some(p) => u.cv.img(p, q, 1.),
                None => {
                    u.cv.rr(q, 10., a(u.ink, 0.1));
                    let s = t("Свёрнуто", "Minimized");
                    u.cv.text_c(&mut self.tx, s, q.cx(), q.cy(), 12.5, false, a(u.ink, 0.6));
                }
            }
            if u.hov == Some(u.hits.len()) || u.hov == Some(u.hits.len() - 1) {
                u.cv.dot(x.cx(), x.cy(), 11., [20, 22, 28, 200]);
                u.cv.icon("x", x.cx(), x.cy(), 13., WHITE);
            }
            u.hits.push((x, Act::Cmd(Cmd::Close(*h))));
            let f = self.tx.fit(nm, 12. * u.cv.s, false, 190. * u.cv.s);
            u.cv.text_c(&mut self.tx, &f, q.cx(), q.y + 138., 12., false, u.ink);
        }
    }

    // ---------- поиск ----------
    pub fn refind(&mut self) {
        if self.kind == Pk::Search {
            self.find();
            self.draw_panel();
        }
    }
    pub fn find(&mut self) {
        let q = self.query.trim().to_lowercase();
        let mut v: Vec<(i32, Row)> = vec![];
        if !q.is_empty() {
            let score = |n: &str| -> Option<i32> {
                let n = n.to_lowercase();
                if n == q {
                    return Some(0);
                }
                if n.starts_with(&q) {
                    return Some(1);
                }
                let i = n.find(&q)?;
                let before = n[..i].chars().last();
                Some(if before.is_some_and(|c| !c.is_alphanumeric()) { 2 } else { 4 })
            };
            for (n, s) in &self.apps {
                if let Some(k) = score(n) {
                    v.push((k * 10 + n.len() as i32 / 12, Row { title: n.clone(), sub: t("Программа", "App").into(), src: s.clone(), icon: "apps", cmd: Cmd::Run(s.clone(), String::new()) }));
                }
            }
            v.sort_by_key(|x| x.0);
            v.truncate(5);
            let mut s2 = vec![];
            for (ru, en, uri) in SETTINGS {
                if let Some(k) = score(ru).into_iter().chain(score(en)).min() {
                    s2.push((k * 10 + 5, Row { title: t(ru, en).into(), sub: t("Параметры Windows", "Windows Settings").into(), src: String::new(), icon: "gear", cmd: Cmd::Run(uri.to_string(), String::new()) }));
                }
            }
            s2.sort_by_key(|x| x.0);
            s2.truncate(3);
            v.extend(s2);
            if q.chars().count() >= 2 {
                let mut f2 = vec![];
                for p in &self.files {
                    let n = p.rsplit('\\').next().unwrap_or(p);
                    if let Some(k) = score(n) {
                        f2.push((k * 10 + 7 + p.matches('\\').count() as i32 / 3, p));
                    }
                }
                f2.sort_by_key(|x| x.0);
                for (k, p) in f2.into_iter().take(5) {
                    let (d, n) = p.rsplit_once('\\').unwrap_or(("", p));
                    v.push((k, Row { title: n.into(), sub: d.into(), src: p.to_string(), icon: "file", cmd: Cmd::Run(p.to_string(), String::new()) }));
                }
                for c in self.clips.iter().filter(|c| c.to_lowercase().contains(&q)).take(2) {
                    v.push((38, Row { title: c.trim().chars().take(120).collect(), sub: t("Буфер обмена", "Clipboard").into(), src: String::new(), icon: "clip", cmd: Cmd::Copy(c.clone()) }));
                }
            }
            v.sort_by_key(|x| x.0);
            v.truncate(7);
            let enc: String = self.query.trim().bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
            v.push((99, Row { title: format!("{} «{}»", t("Искать в интернете", "Search the web for"), self.query.trim()), sub: "Google".into(), src: String::new(), icon: "globe", cmd: Cmd::Run(format!("https://www.google.com/search?q={enc}"), String::new()) }));
        } else {
            for c in self.clips.iter().take(4) {
                v.push((0, Row { title: c.trim().chars().take(120).collect(), sub: t("Буфер обмена", "Clipboard").into(), src: String::new(), icon: "clip", cmd: Cmd::Copy(c.clone()) }));
            }
        }
        self.rows = v.into_iter().map(|x| x.1).collect();
        self.sel = self.sel.min(self.rows.len().saturating_sub(1));
    }
    fn d_search(&mut self, u: &mut Ui, b: R) {
        u.g.a = u.g.a.max(0.42);
        u.glass(b, 28., 0.1);
        u.cv.icon("search", b.x + 30., b.y + 29., 22., a(u.ink, 0.85));
        let ph = self.query.is_empty();
        let s = if ph { t("Поиск программ, файлов и настроек", "Search apps, files and settings").to_string() } else { self.query.clone() };
        // Длинный запрос показываем с конца.
        let mut s2 = s.clone();
        while u.cv.tw(&mut self.tx, &s2, 20., false) > b.w - 90. {
            s2.remove(0);
        }
        let w = u.cv.tw(&mut self.tx, &s2, 20., false);
        u.cv.text(&mut self.tx, &s2, b.x + 54., b.y + 28., 20., false, a(u.ink, if ph { 0.5 } else { 1. }));
        u.cv.rr(r(b.x + 54. + if ph { -2. } else { w + 1. }, b.y + 17., 1.8, 24.), 0.9, [70, 145, 255, 255]);
        if self.rows.is_empty() {
            return;
        }
        u.cv.rr(r(b.x + 18., b.y + 57., b.w - 36., 1.), 0.5, a(u.ink, 0.16));
        for (i, row) in self.rows.clone().into_iter().enumerate() {
            let q = r(b.x + 8., b.y + 64. + 46. * i as f32, b.w - 16., 46.);
            let on = i == self.sel;
            if on {
                u.cv.rr(q, 14., [45, 125, 246, 225]);
            }
            let c = if on { WHITE } else { u.ink };
            u.hits.push((q, Act::Cmd(row.cmd.clone())));
            let pic = if row.src.is_empty() { None } else { self.icon(&row.src, 64).cloned() };
            match pic {
                Some(p) => u.cv.img(&p, r(q.x + 10., q.cy() - 15., 30., 30.), 1.),
                None => u.cv.icon(row.icon, q.x + 25., q.cy(), 21., a(c, 0.85)),
            }
            let f = self.tx.fit(&row.title, 14. * u.cv.s, false, (q.w - 70.) * u.cv.s);
            u.cv.text(&mut self.tx, &f, q.x + 52., q.cy() - 8., 14., false, c);
            let f = self.tx.fit(&row.sub, 11.5 * u.cv.s, false, (q.w - 70.) * u.cv.s);
            u.cv.text(&mut self.tx, &f, q.x + 52., q.cy() + 10., 11.5, false, a(c, 0.6));
        }
    }
    pub fn on_char(&mut self, c: char) {
        if self.kind != Pk::Search {
            return;
        }
        match c {
            '\u{8}' => {
                self.query.pop();
            }
            '\u{7f}' => {
                let s = self.query.trim_end();
                self.query = s.rsplit_once(' ').map(|x| x.0.to_string() + " ").unwrap_or_default();
            }
            '\u{16}' => {
                if let Some(s) = clip_get() {
                    self.query.extend(s.chars().filter(|c| !c.is_control()).take(200));
                }
            }
            c if c.is_control() => return,
            c => self.query.push(c),
        }
        self.sel = 0;
        self.find();
        self.draw_panel();
    }
    pub fn on_key(&mut self, k: u16) {
        if self.kind != Pk::Search {
            return;
        }
        let n = self.rows.len().max(1);
        match k {
            0x28 => self.sel = (self.sel + 1) % n,
            0x26 => self.sel = (self.sel + n - 1) % n,
            0x0D => {
                if let Some(r) = self.rows.get(self.sel).cloned() {
                    self.do_cmd(r.cmd);
                }
                return;
            }
            0x1B => return self.close_panel(),
            _ => return,
        }
        self.draw_panel();
    }

    // ---------- настройки ----------
    fn d_settings(&mut self, u: &mut Ui, b: R) {
        u.g.a = u.g.a.max(0.5);
        u.glass(b, 26., 0.16);
        u.cv.icon("logo", b.x + 32., b.y + 30., 22., u.ink);
        u.cv.text(&mut self.tx, t("Настройки Ракушки", "Rakushka Settings"), b.x + 52., b.y + 30., 17., true, u.ink);
        u.btn(b.x + b.w - 30., b.y + 30., 14., "x", 16., Cmd::Open(Pk::Settings), 1.);
        let c = self.cf.clone();
        let mut y = b.y + 58.;
        let x = b.x + 24.;
        let rx = b.x + b.w - 24.;
        let lab = |u: &mut Ui, tx: &mut Text, s: &str, y: f32| u.cv.text(tx, s, x, y + 14., 13., false, u.ink);
        // Стиль значков
        lab(u, &mut self.tx, t("Значки", "Icons"), y);
        let st = [t("Исходные", "Original"), t("Обычные", "Default"), t("Тёмные", "Dark"), t("Прозрачные", "Clear"), t("Цветные", "Tinted")];
        let sw = 74.;
        let bx = rx - sw * 5.;
        u.cv.rr(r(bx, y, sw * 5., 28.), 14., a(u.ink, 0.12));
        for (i, s) in st.iter().enumerate() {
            let q = r(bx + sw * i as f32, y, sw, 28.);
            if c.style == i as u8 {
                u.cv.rr(q.inset(2.), 12., [45, 125, 246, 240]);
            }
            u.cv.text_c(&mut self.tx, s, q.cx(), q.cy(), 11.5, c.style == i as u8, if c.style == i as u8 { WHITE } else { u.ink });
            u.hits.push((q, Act::Cmd(Cmd::Set("style", i as i32))));
        }
        y += 38.;
        for (nm, k, cur, pal) in [(t("Цвет значков", "Icon tint"), "tint", c.tint, &TINTS), (t("Цвет стекла", "Glass color"), "glass", c.glass, &GLASS)] {
            lab(u, &mut self.tx, nm, y);
            for (i, p) in pal.iter().enumerate() {
                let cx = rx - 12. - 32. * (6 - i) as f32;
                u.cv.dot(cx, y + 14., 10.5, [p[0], p[1], p[2], 255]);
                u.cv.rr_stroke(r(cx - 10.5, y + 3.5, 21., 21.), 10.5, 1., a(u.ink, 0.35));
                if i == cur {
                    u.cv.rr_stroke(r(cx - 13.5, y + 0.5, 27., 27.), 13.5, 2., u.ink);
                }
                u.hits.push((r(cx - 15., y - 1., 30., 30.), Act::Cmd(Cmd::Set(k, i as i32))));
            }
            y += 34.;
        }
        for (nm, v, s, tail) in [
            (t("Плотность стекла", "Glass opacity"), c.opacity / 0.9, Sl::Opacity, format!("{}%", (c.opacity * 100.).round())),
            (t("Размер дока", "Dock size"), (c.size - 32.) / 48., Sl::Size, format!("{}", c.size)),
            (t("Увеличение", "Magnification"), c.mag - 1., Sl::Mag, format!("{}%", (c.mag * 100.).round())),
            (t("Высота строки меню", "Menu bar height"), (c.barh - 24.) / 16., Sl::BarH, format!("{}", c.barh)),
        ] {
            lab(u, &mut self.tx, nm, y);
            u.slider(r(rx - 270., y + 14., 218., 5.), v, s);
            let w = u.cv.tw(&mut self.tx, &tail, 12., false);
            u.cv.text(&mut self.tx, &tail, rx - w, y + 14., 12., false, a(u.ink, 0.7));
            y += 32.;
        }
        for (nm, on, k) in [
            (t("Прятать док", "Hide the dock automatically"), c.autohide, "autohide"),
            (t("Показывать окна при наведении на значок", "Window previews on hover"), c.preview, "preview"),
            (t("Колёсико над значком меняет громкость программы", "Wheel over an icon changes app volume"), c.wheel, "wheel"),
            (t("Стеклянная строка меню", "Glass menu bar"), c.barglass, "barglass"),
            (t("Дата рядом с часами", "Show the date"), c.date, "date"),
            (t("Секунды", "Show seconds"), c.secs, "secs"),
            (t("24-часовой формат", "24-hour clock"), c.h24, "h24"),
            (t("Скрывать панель задач Windows", "Hide the Windows taskbar"), c.hidebar, "hidebar"),
            (t("Запускать вместе с Windows", "Start with Windows"), autostart(), "auto"),
        ] {
            lab(u, &mut self.tx, nm, y);
            u.toggle(rx - 42., y + 2., on, Cmd::Set(k, 0));
            y += 32.;
        }
        lab(u, &mut self.tx, t("Язык", "Language"), y);
        for (i, (s, v)) in [("Русский", 1), ("English", 0)].iter().enumerate() {
            let q = r(rx - 172. + 88. * i as f32, y, 84., 28.);
            let on = c.ru == (*v == 1);
            u.cv.rr(q, 14., if on { [45, 125, 246, 240] } else { a(u.ink, 0.12) });
            u.cv.text_c(&mut self.tx, s, q.cx(), q.cy(), 12.5, on, if on { WHITE } else { u.ink });
            u.hits.push((q, Act::Cmd(Cmd::Set("ru", *v))));
        }
    }
}

/// Помощник рисования: сам копит области нажатий.
struct Ui<'a> {
    cv: &'a mut Cv,
    bd: &'a Backdrop,
    ox: f32,
    oy: f32,
    g: Glass,
    ink: C,
    hits: Vec<(R, Act)>,
    hov: Option<usize>,
}
impl Ui<'_> {
    /// Наведён ли курсор на область, которую сейчас добавим.
    fn hot(&self) -> bool {
        self.hov == Some(self.hits.len())
    }
    fn glass(&mut self, q: R, rad: f32, more: f32) {
        let g = Glass { a: (self.g.a + more).min(0.95), ..self.g };
        self.cv.glass(q, rad, self.bd, self.ox, self.oy, g);
    }
    fn round(&mut self, cx: f32, cy: f32, rad: f32, ic: &str, on: bool, c: Cmd) {
        self.cv.dot(cx, cy, rad, if on { WHITE } else { a(self.ink, 0.16) });
        self.cv.icon(ic, cx, cy, rad * 1.08, if on { [30, 110, 240, 255] } else { self.ink });
        self.hits.push((r(cx - rad, cy - rad, rad * 2., rad * 2.), Act::Cmd(c)));
    }
    fn btn(&mut self, cx: f32, cy: f32, rad: f32, ic: &str, z: f32, c: Cmd, al: f32) {
        if self.hot() {
            self.cv.dot(cx, cy, rad, a(self.ink, 0.14));
        }
        self.cv.icon(ic, cx, cy, z, a(self.ink, al));
        self.hits.push((r(cx - rad, cy - rad, rad * 2., rad * 2.), Act::Cmd(c)));
    }
    fn toggle(&mut self, x: f32, y: f32, on: bool, c: Cmd) {
        self.cv.rr(r(x, y, 42., 24.), 12., if on { [45, 125, 246, 255] } else { a(self.ink, 0.22) });
        self.cv.rr(r(if on { x + 16. } else { x + 2. }, y + 2., 24., 20.), 10., WHITE);
        self.hits.push((r(x - 4., y - 4., 50., 32.), Act::Cmd(c)));
    }
    fn slider(&mut self, q: R, v: f32, s: Sl) {
        let y = q.y - q.h / 2.;
        let v = v.clamp(0., 1.);
        self.cv.rr(r(q.x, y, q.w, q.h), q.h / 2., a(self.ink, 0.24));
        self.cv.rr(r(q.x, y, (q.w * v).max(q.h), q.h), q.h / 2., self.ink);
        self.cv.dot(q.x + q.w * v, q.y, q.h * 1.35, WHITE);
        self.hits.push((r(q.x - 8., q.y - 12., q.w + 16., 24.), Act::Slide(s)));
    }
}
