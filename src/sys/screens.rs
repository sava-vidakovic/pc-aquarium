//! Bağlı ekranlar ve akvaryumun hangisinde (ya da hepsinde) gösterileceği.
//!
//! Ekranlar her yerde aynı sırayla numaralanır: 1 ana ekrandır, ötekiler soldan sağa, sonra
//! yukarıdan aşağıya gelir. Komut satırı (`--monitor N`), simge menüsü ve ayar dosyası bu sırayı
//! kullanır.

use crate::lang::{self, Lang, Msg};
#[cfg(windows)]
use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
#[cfg(windows)]
use windows_sys::Win32::Graphics::Gdi::{EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO};

/// Dikdörtgen: (x, y, genişlik, yükseklik).
pub type Rect = (i32, i32, i32, i32);

/// Bir ekranın sanal masaüstündeki yeri (fiziksel piksel).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub primary: bool,
}

impl Screen {
    pub fn rect(&self) -> Rect {
        (self.x, self.y, self.w, self.h)
    }
}

/// Akvaryum hangi ekranda gösterilsin?
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// Tek ekran; numara `list()` sırasındadır (1 = ana ekran).
    One(usize),
    /// Bütün ekranlara yayılmış tek geniş akvaryum.
    All,
}

impl Default for Choice {
    fn default() -> Self {
        Choice::One(1)
    }
}

impl Choice {
    /// Ayar dosyasındaki yazılışı: "all" ya da ekran numarası.
    pub fn parse(text: &str) -> Option<Choice> {
        match text.trim().to_lowercase().as_str() {
            "all" => Some(Choice::All),
            n => n.parse::<usize>().ok().filter(|n| (1..=64).contains(n)).map(Choice::One),
        }
    }

    pub fn to_text(self) -> String {
        match self {
            Choice::All => "all".to_string(),
            Choice::One(n) => n.to_string(),
        }
    }

    /// Simge menüsüyle paylaşılan kod: 255 hepsi, öteki değerler ekran numarası.
    pub fn code(self) -> u8 {
        match self {
            Choice::All => 255,
            Choice::One(n) => n.clamp(1, 254) as u8,
        }
    }

    pub fn from_code(code: u8) -> Choice {
        match code {
            255 => Choice::All,
            n => Choice::One(n.max(1) as usize),
        }
    }

    /// Sıradaki seçim: 1, 2, …, hepsi, yine 1 (tek ekran varsa hep 1).
    pub fn next(self, count: usize) -> Choice {
        if count < 2 {
            return Choice::One(1);
        }
        match self {
            Choice::One(n) if n < count => Choice::One(n + 1),
            Choice::One(_) => Choice::All,
            Choice::All => Choice::One(1),
        }
    }

    /// Bağlı ekran sayısına göre geçerli hâli: olmayan bir ekran seçiliyse ana ekran, tek ekran
    /// varken "hepsi" de ana ekrandır.
    pub fn effective(self, count: usize) -> Choice {
        match self {
            Choice::All if count >= 2 => Choice::All,
            Choice::One(n) if n >= 1 && n <= count => Choice::One(n),
            _ => Choice::One(1),
        }
    }
}

/// Sıra: ana ekran başta, ötekiler soldan sağa, sonra yukarıdan aşağıya.
pub fn order(screens: &mut [Screen]) {
    screens.sort_by_key(|s| (!s.primary, s.x, s.y));
}

#[cfg(windows)]
const MONITORINFOF_PRIMARY: u32 = 1;

#[cfg(windows)]
unsafe extern "system" fn each(monitor: HMONITOR, _dc: HDC, _clip: *mut RECT, data: LPARAM) -> BOOL {
    let out = &mut *(data as *mut Vec<Screen>);
    let mut info: MONITORINFO = std::mem::zeroed();
    info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    if GetMonitorInfoW(monitor, &mut info) != 0 {
        let r = info.rcMonitor;
        if r.right > r.left && r.bottom > r.top {
            out.push(Screen { x: r.left, y: r.top, w: r.right - r.left, h: r.bottom - r.top, primary: info.dwFlags & MONITORINFOF_PRIMARY != 0 });
        }
    }
    1
}

/// Bağlı ekranlar, numara sırasıyla.
pub fn list() -> Vec<Screen> {
    #[cfg(windows)]
    let mut screens: Vec<Screen> = Vec::new();
    #[cfg(windows)]
    unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(each), &mut screens as *mut Vec<Screen> as LPARAM) };
    #[cfg(target_os = "macos")]
    let mut screens = crate::sys::mac::screens_list::list();
    order(&mut screens);
    screens
}

/// Seçime göre akvaryumun yerleşimi.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Layout {
    /// Pencerenin kaplayacağı dikdörtgen (ekran koordinatı).
    pub rect: Rect,
    /// İçindeki ekranlar (ekran koordinatı).
    pub parts: Vec<Rect>,
    /// Panelin, bildirimlerin ve yardım satırının yerleşeceği alan (pencere içi koordinat).
    /// Yayılmış akvaryumda ana ekrandır: yazılar iki ekranın birleşim yerine ya da hiçbir ekranın
    /// göstermediği bir köşeye (boyları farklı ekranlarda) düşmesin.
    pub hud: Rect,
    /// Hangi seçim uygulandı (istenen ekran yoksa ana ekrana dönülür).
    pub choice: Choice,
}

pub fn layout(screens: &[Screen], choice: Choice) -> Option<Layout> {
    let first = screens.first()?;
    let choice = choice.effective(screens.len());
    match choice {
        Choice::All => {
            // Bütün ekranları kaplayan en küçük dikdörtgen.
            let x0 = screens.iter().map(|s| s.x).min()?;
            let y0 = screens.iter().map(|s| s.y).min()?;
            let x1 = screens.iter().map(|s| s.x + s.w).max()?;
            let y1 = screens.iter().map(|s| s.y + s.h).max()?;
            Some(Layout { rect: (x0, y0, x1 - x0, y1 - y0), parts: screens.iter().map(|s| s.rect()).collect(), hud: (first.x - x0, first.y - y0, first.w, first.h), choice })
        }
        Choice::One(n) => {
            let s = screens.get(n - 1).unwrap_or(first);
            Some(Layout { rect: s.rect(), parts: vec![s.rect()], hud: (0, 0, s.w, s.h), choice })
        }
    }
}

/// Menüde ve bildirimde görünen ad: "Ana ekran (1920×1080)", "2. ekran, sağda (1920×1080)".
pub fn describe(screens: &[Screen], index: usize, lang: Lang) -> String {
    let Some(s) = screens.get(index) else { return String::new() };
    let size = format!("{}×{}", s.w, s.h);
    let t = |m: Msg| lang::in_lang(m, lang);
    if s.primary {
        return lang::fill(t(Msg::MainScreen), &[size.as_str()]);
    }
    let number = (index + 1).to_string();
    // Ana ekrana göre nerede durduğu: numaradan daha kolay tanınır.
    let side = screens.iter().find(|p| p.primary).map(|p| {
        let (dx, dy) = ((s.x + s.w / 2) - (p.x + p.w / 2), (s.y + s.h / 2) - (p.y + p.h / 2));
        match (dx.abs() >= dy.abs(), dx > 0, dy > 0) {
            (true, true, _) => Msg::SideRight,
            (true, false, _) => Msg::SideLeft,
            (false, _, true) => Msg::SideBelow,
            (false, _, false) => Msg::SideAbove,
        }
    });
    match side {
        Some(side) => lang::fill(t(Msg::ScreenNumberSide), &[number.as_str(), t(side), size.as_str()]),
        None => lang::fill(t(Msg::ScreenNumber), &[number.as_str(), size.as_str()]),
    }
}

/// Seçimin adı (bildirim için).
pub fn choice_name(screens: &[Screen], choice: Choice, lang: Lang) -> String {
    match choice.effective(screens.len()) {
        Choice::All => lang::in_lang(Msg::AllScreens, lang).to_string(),
        Choice::One(n) => describe(screens, n - 1, lang),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: i32, h: i32, primary: bool) -> Screen {
        Screen { x, y, w, h, primary }
    }

    /// Bu bilgisayardaki düzen: ana ekran solda, ikincisi sağda ve 4 piksel aşağıda.
    fn pair() -> Vec<Screen> {
        let mut v = vec![screen(1920, 4, 1920, 1080, false), screen(0, 0, 1920, 1080, true)];
        order(&mut v);
        v
    }

    #[test]
    fn the_main_screen_is_number_one() {
        let v = pair();
        assert!(v[0].primary && v[0].x == 0);
        assert_eq!(v[1].x, 1920);
        // Ana ekran ortada da olsa başa gelir; ötekiler soldan sağa.
        let mut three = vec![screen(1920, 0, 1920, 1080, false), screen(-1920, 0, 1920, 1080, false), screen(0, 0, 1920, 1080, true)];
        order(&mut three);
        assert_eq!(three.iter().map(|s| s.x).collect::<Vec<_>>(), vec![0, -1920, 1920]);
    }

    #[test]
    fn one_screen_or_all_of_them() {
        let v = pair();
        let one = layout(&v, Choice::One(1)).unwrap();
        assert_eq!((one.rect, one.parts.len(), one.hud), ((0, 0, 1920, 1080), 1, (0, 0, 1920, 1080)));
        let two = layout(&v, Choice::One(2)).unwrap();
        assert_eq!((two.rect, two.hud), ((1920, 4, 1920, 1080), (0, 0, 1920, 1080)));
        // Hepsi: iki ekranı kaplayan dikdörtgen; yazılar ana ekranda kalır.
        let all = layout(&v, Choice::All).unwrap();
        assert_eq!(all.rect, (0, 0, 3840, 1084));
        assert_eq!(all.parts, vec![(0, 0, 1920, 1080), (1920, 4, 1920, 1080)]);
        assert_eq!(all.hud, (0, 0, 1920, 1080));
        // Ana ekran sağdaysa yazı alanı pencerenin sağ yarısıdır.
        let mut flipped = vec![screen(-2560, 0, 2560, 1440, false), screen(0, 0, 1920, 1080, true)];
        order(&mut flipped);
        let all = layout(&flipped, Choice::All).unwrap();
        assert_eq!(all.rect, (-2560, 0, 4480, 1440));
        assert_eq!(all.hud, (2560, 0, 1920, 1080));
    }

    #[test]
    fn a_missing_screen_falls_back_to_the_main_one() {
        let v = pair();
        assert_eq!(layout(&v, Choice::One(5)).unwrap().choice, Choice::One(1));
        // İkinci ekran çıkarılınca "hepsi" de tek ekrandır.
        let single = vec![screen(0, 0, 1920, 1080, true)];
        let l = layout(&single, Choice::All).unwrap();
        assert_eq!((l.rect, l.choice), ((0, 0, 1920, 1080), Choice::One(1)));
        assert_eq!(layout(&single, Choice::One(2)).unwrap().rect, (0, 0, 1920, 1080));
        assert!(layout(&[], Choice::All).is_none());
    }

    #[test]
    fn choices_cycle_and_survive_a_round_trip() {
        assert_eq!(Choice::One(1).next(2), Choice::One(2));
        assert_eq!(Choice::One(2).next(2), Choice::All);
        assert_eq!(Choice::All.next(2), Choice::One(1));
        assert_eq!(Choice::All.next(1), Choice::One(1));
        for c in [Choice::One(1), Choice::One(3), Choice::All] {
            assert_eq!(Choice::parse(&c.to_text()), Some(c));
            assert_eq!(Choice::from_code(c.code()), c);
        }
        assert_eq!(Choice::parse("0"), None);
        assert_eq!(Choice::parse("iki"), None);
        assert_eq!(Choice::parse(" ALL "), Some(Choice::All));
    }

    #[test]
    fn screens_are_named_by_where_they_are() {
        let v = pair();
        assert_eq!(describe(&v, 0, Lang::Tr), "Ana ekran (1920×1080)");
        assert_eq!(describe(&v, 1, Lang::Tr), "2. ekran, sağda (1920×1080)");
        assert_eq!(describe(&v, 1, Lang::En), "Screen 2, right (1920×1080)");
        assert_eq!(describe(&v, 0, Lang::De), "Hauptbildschirm (1920×1080)");
        assert_eq!(describe(&v, 1, Lang::De), "Bildschirm 2, rechts (1920×1080)");
        assert_eq!(describe(&v, 1, Lang::Ru), "Экран 2, справа (1920×1080)");
        let mut stacked = vec![screen(0, -1080, 1920, 1080, false), screen(0, 0, 1920, 1080, true)];
        order(&mut stacked);
        assert_eq!(describe(&stacked, 1, Lang::Tr), "2. ekran, üstte (1920×1080)");
        assert_eq!(describe(&stacked, 1, Lang::Fr), "Écran 2, en haut (1920×1080)");
        assert_eq!(choice_name(&v, Choice::All, Lang::En), "All screens");
        assert_eq!(choice_name(&v, Choice::All, Lang::Es), "Todas las pantallas");
        assert_eq!(choice_name(&v, Choice::One(7), Lang::Tr), "Ana ekran (1920×1080)");
    }

    #[test]
    fn this_computer_has_a_main_screen() {
        // Ekransız bir oturumda (hizmet) liste boş olabilir; doluysa ilk sıradaki ana ekrandır.
        let v = list();
        if let Some(first) = v.first() {
            assert!(first.primary, "ilk sıradaki ekran ana ekran olmalı: {v:?}");
            assert!(v.iter().all(|s| s.w > 0 && s.h > 0));
            assert_eq!(v.iter().filter(|s| s.primary).count(), 1);
        }
    }
}
