//! Kalıcı ayarlar ve Windows açılışında başlatma.
//!
//! Ayarlar `%APPDATA%\PC Aquarium\settings.txt` dosyasında, `anahtar=değer` satırları olarak durur.
//! Açılışta başlatma, Windows'un bu iş için ayırdığı kullanıcıya özel kayıt anahtarına
//! (HKCU\...\Run) tek bir değer yazar; yönetici izni gerekmez.

use crate::hud::Labels;
use crate::lang::Lang;
use crate::sys::screens::Choice;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub labels: Labels,
    pub panel: bool,
    /// Elle seçilmiş gün saati (0 sabah .. 3 gece); `None` = bilgisayarın saati.
    pub tod: Option<usize>,
    /// Elle seçilmiş dil; `None` = Windows'un dili.
    pub lang: Option<Lang>,
    /// Duvar kâğıdının ve tam ekranın gösterileceği ekran: biri ya da hepsi.
    pub screen: Choice,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { labels: Labels::Big, panel: true, tod: None, lang: None, screen: Choice::default() }
    }
}

fn path() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|p| PathBuf::from(p).join("PC Aquarium").join("settings.txt"))
}

impl Settings {
    pub fn parse(text: &str) -> Settings {
        let mut s = Settings::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "labels" => {
                    s.labels = match value {
                        "all" => Labels::All,
                        "off" => Labels::Off,
                        _ => Labels::Big,
                    }
                }
                "panel" => s.panel = value != "0",
                "time" => s.tod = value.parse::<usize>().ok().filter(|i| *i < 4),
                "lang" => s.lang = Lang::from_code(value),
                "screen" => s.screen = Choice::parse(value).unwrap_or_default(),
                _ => {}
            }
        }
        s
    }

    pub fn to_text(&self) -> String {
        let labels = match self.labels {
            Labels::Big => "big",
            Labels::All => "all",
            Labels::Off => "off",
        };
        let tod = self.tod.map(|i| i.to_string()).unwrap_or_else(|| "auto".to_string());
        let lang = self.lang.map(|l| l.code()).unwrap_or("auto");
        format!("labels={labels}\npanel={}\ntime={tod}\nlang={lang}\nscreen={}\n", if self.panel { 1 } else { 0 }, self.screen.to_text())
    }

    /// Dosya yoksa ya da okunamıyorsa varsayılanlar.
    pub fn load() -> Settings {
        path().and_then(|p| std::fs::read_to_string(p).ok()).map(|t| Settings::parse(&t)).unwrap_or_default()
    }

    pub fn save(&self) {
        if let Some(p) = path() {
            if let Some(dir) = p.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(p, self.to_text());
        }
    }
}

#[cfg(windows)]
mod reg {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::System::Registry::*;

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }

    pub fn read(subkey: &str, name: &str) -> Option<String> {
        let mut buf = vec![0u16; 1024];
        let mut bytes = (buf.len() * 2) as u32;
        let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(subkey).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as *mut _, &mut bytes) };
        if r != 0 {
            return None;
        }
        let len = (bytes as usize / 2).min(buf.len());
        let text = String::from_utf16_lossy(&buf[..len]);
        Some(text.trim_end_matches('\0').to_string())
    }

    pub fn write(subkey: &str, name: &str, value: &str) -> Result<(), String> {
        unsafe {
            let mut key: HKEY = null_mut();
            let r = RegCreateKeyExW(HKEY_CURRENT_USER, wide(subkey).as_ptr(), 0, null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, null(), &mut key, null_mut());
            if r != 0 {
                return Err(text2!("kayıt anahtarı açılamadı (hata {})", "could not open the registry key (error {})", r));
            }
            let data = wide(value);
            let r = RegSetValueExW(key, wide(name).as_ptr(), 0, REG_SZ, data.as_ptr() as *const u8, (data.len() * 2) as u32);
            RegCloseKey(key);
            if r != 0 {
                return Err(text2!("kayıt değeri yazılamadı (hata {})", "could not write the registry value (error {})", r));
            }
        }
        Ok(())
    }

    pub fn delete(subkey: &str, name: &str) -> Result<(), String> {
        unsafe {
            let mut key: HKEY = null_mut();
            let r = RegOpenKeyExW(HKEY_CURRENT_USER, wide(subkey).as_ptr(), 0, KEY_SET_VALUE, &mut key);
            if r != 0 {
                // Anahtar yoksa silinecek bir şey de yoktur.
                return if r == 2 { Ok(()) } else { Err(text2!("kayıt anahtarı açılamadı (hata {})", "could not open the registry key (error {})", r)) };
            }
            let r = RegDeleteValueW(key, wide(name).as_ptr());
            RegCloseKey(key);
            if r != 0 && r != 2 {
                return Err(text2!("kayıt değeri silinemedi (hata {})", "could not delete the registry value (error {})", r));
            }
        }
        Ok(())
    }

    pub fn delete_key(subkey: &str) {
        unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(subkey).as_ptr()) };
    }
}

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "PC Aquarium";

/// Windows açılışında (duvar kâğıdı olarak) başlatılıyor mu?
#[cfg(windows)]
pub fn autostart_enabled() -> bool {
    reg::read(RUN_KEY, RUN_NAME).is_some()
}

/// Açılışta başlatmayı açar ya da kapatır. Kayıt, uygulamanın o anki konumunu gösterir.
#[cfg(windows)]
pub fn set_autostart(on: bool) -> Result<(), String> {
    if on {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        reg::write(RUN_KEY, RUN_NAME, &format!("\"{}\" --wallpaper", exe.display()))
    } else {
        reg::delete(RUN_KEY, RUN_NAME)
    }
}

/// Tanılama: kayıt defteri okuma/yazma/silme zinciri, atılacak ayrı bir anahtar üstünde denenir.
#[cfg(windows)]
pub fn registry_selftest() -> Result<(), String> {
    const KEY: &str = "Software\\PcAquariumSelfTest";
    let value = "\"C:\\Örnek Klasör\\pc-aquarium.exe\" --wallpaper";
    reg::write(KEY, "deneme", value)?;
    let back = reg::read(KEY, "deneme");
    reg::delete(KEY, "deneme")?;
    let gone = reg::read(KEY, "deneme").is_none();
    reg::delete_key(KEY);
    if back.as_deref() != Some(value) {
        return Err(text2!("yazılan değer geri okunamadı: {:?}", "the written value could not be read back: {:?}", back));
    }
    if !gone {
        return Err(super::tr("değer silinmedi", "the value was not deleted").to_string());
    }
    // Olmayan bir değeri silmek hata sayılmamalı.
    reg::delete(KEY, "deneme")
}

#[cfg(not(windows))]
pub fn autostart_enabled() -> bool {
    false
}

#[cfg(not(windows))]
pub fn registry_selftest() -> Result<(), String> {
    Err(super::tr("yalnızca Windows'ta", "Windows only").to_string())
}

#[cfg(not(windows))]
pub fn set_autostart(_on: bool) -> Result<(), String> {
    Err(super::tr("yalnızca Windows'ta", "Windows only").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip() {
        for s in [
            Settings::default(),
            Settings { labels: Labels::All, panel: false, tod: Some(3), lang: Some(Lang::En), screen: Choice::All },
            Settings { labels: Labels::Off, panel: true, tod: Some(0), lang: Some(Lang::Tr), screen: Choice::One(2) },
        ] {
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
        // Her dil kendi koduyla yazılıp okunur.
        for lang in crate::lang::ALL {
            let s = Settings { lang: Some(lang), ..Settings::default() };
            assert!(s.to_text().contains(&format!("lang={}", lang.code())));
            assert_eq!(Settings::parse(&s.to_text()), s);
        }
        // Eski sürümün yazdığı dosyada ekran satırı yoktur: ana ekran.
        assert_eq!(Settings::parse("labels=off\npanel=1\ntime=0\nlang=en\n").screen, Choice::One(1));
    }

    #[test]
    fn damaged_settings_fall_back_to_defaults() {
        assert_eq!(Settings::parse(""), Settings::default());
        assert_eq!(Settings::parse("labels\ntime=99\npanel=yes\nlang=xx\nscreen=sol\nunknown=1"), Settings::default());
        // Tanınan satırlar, bozuk satırların yanında da okunur.
        assert_eq!(Settings::parse("çöp\npanel=0\n").panel, false);
    }
}
