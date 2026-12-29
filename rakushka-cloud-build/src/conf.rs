//! Настройки: простой текстовый файл %APPDATA%\Rakushka\config.txt
use std::collections::HashMap;
use std::path::PathBuf;

#[derive(Clone, PartialEq, Debug)]
pub struct Pin {
    pub key: String,
    pub name: String,
    pub src: String,
}
#[derive(Clone)]
pub struct Conf {
    pub ru: bool,
    pub size: f32,
    pub mag: f32,
    pub autohide: bool,
    pub secs: bool,
    pub h24: bool,
    pub date: bool,
    pub style: u8, // 0 исходные, 1 обычные, 2 тёмные, 3 прозрачные, 4 цветные
    pub tint: usize,
    pub glass: usize,
    pub opacity: f32,
    pub barh: f32,
    pub barglass: bool,
    pub preview: bool,
    pub wheel: bool,
    pub hidebar: bool,
    pub pins: Option<Vec<Pin>>,
}
pub const TINTS: [[u8; 3]; 7] = [[45, 125, 246], [120, 86, 238], [232, 72, 140], [240, 78, 66], [245, 146, 34], [52, 178, 96], [110, 118, 130]];
pub const GLASS: [[u8; 3]; 7] = [[16, 20, 28], [235, 240, 248], [20, 60, 130], [70, 36, 120], [120, 28, 60], [20, 90, 70], [120, 80, 30]];

pub fn dir() -> PathBuf {
    let d = PathBuf::from(std::env::var("APPDATA").unwrap_or(".".into())).join("Rakushka");
    let _ = std::fs::create_dir_all(&d);
    d
}
impl Conf {
    pub fn load(ru: bool) -> Self {
        let s = std::fs::read_to_string(dir().join("config.txt")).unwrap_or_default();
        let m: HashMap<&str, &str> = s.lines().filter_map(|l| l.split_once('=')).filter(|x| x.0 != "pin").collect();
        let b = |k: &str, d: bool| m.get(k).map(|v| *v == "1").unwrap_or(d);
        let f = |k: &str, d: f32, lo: f32, hi: f32| m.get(k).and_then(|v| v.parse::<f32>().ok()).filter(|v| v.is_finite()).unwrap_or(d).clamp(lo, hi);
        let mut pins = vec![];
        for l in s.lines() {
            if let Some(p) = l.strip_prefix("pin=") {
                let v: Vec<&str> = p.split('\t').collect();
                if let [k, n, s] = v[..] {
                    pins.push(Pin { key: k.into(), name: n.into(), src: s.into() });
                }
            }
        }
        Conf {
            ru: m.get("lang").map(|v| *v == "ru").unwrap_or(ru),
            size: f("size", 48., 32., 80.),
            mag: f("mag", 1.45, 1., 2.),
            autohide: b("autohide", false),
            secs: b("secs", false),
            h24: b("h24", true),
            date: b("date", true),
            style: f("style", 4., 0., 4.) as u8,
            tint: f("tint", 0., 0., 6.) as usize,
            glass: f("glass", 0., 0., 6.) as usize,
            opacity: f("opacity", 0.3, 0., 0.9),
            barh: f("barh", 28., 24., 40.),
            barglass: b("barglass", false),
            preview: b("preview", false),
            wheel: b("wheel", false),
            hidebar: b("hidebar", true),
            pins: s.contains("pins=1").then_some(pins),
        }
    }
    pub fn save(&self) {
        let b = |v: bool| if v { "1" } else { "0" };
        let mut s = format!(
            "lang={}\nsize={}\nmag={}\nautohide={}\nsecs={}\nh24={}\ndate={}\nstyle={}\ntint={}\nglass={}\nopacity={}\nbarh={}\nbarglass={}\npreview={}\nwheel={}\nhidebar={}\n",
            if self.ru { "ru" } else { "en" }, self.size, self.mag, b(self.autohide), b(self.secs), b(self.h24), b(self.date), self.style, self.tint, self.glass, self.opacity, self.barh, b(self.barglass), b(self.preview), b(self.wheel), b(self.hidebar)
        );
        if let Some(p) = &self.pins {
            s += "pins=1\n";
            for p in p {
                s += &format!("pin={}\t{}\t{}\n", p.key, p.name.replace(['\t', '\n'], " "), p.src);
            }
        }
        let f = dir().join("config.txt");
        let t = dir().join("config.tmp");
        if std::fs::write(&t, s).is_ok() {
            let _ = std::fs::rename(t, f);
        }
    }
}
