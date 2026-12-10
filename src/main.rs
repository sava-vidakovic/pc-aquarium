//! PC Aquarium — bilgisayarının akvaryumu.
//!
//! Çalışan her program bir balıktır: belleği boyunu, işlemci kullanımı hızını belirler.
//! Ağ bağlantıları, gittikleri ülkenin bayrağını taşıyan baloncuklar olarak yüzeye çıkar.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Tanılama çıktıları ve hata iletileri için iki dilli metin makroları. Her biri önce Türkçe,
// sonra İngilizce kalıbı alır: dil Türkçeyse Türkçesi, öteki bütün dillerde İngilizcesi yazılır.
// Arayüzün kendisi (panel, kartlar, bildirimler, simge menüsü) sekiz dildedir ve metinleri
// `lang` modülündeki çeviri tablosundan alır. Makrolar modüllerden önce tanımlanır ki bütün
// modüller kullanabilsin.

/// Tanılama satırı (stderr).
macro_rules! note {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::sys::is_turkish() { eprintln!($tr $(, $arg)*) } else { eprintln!($en $(, $arg)*) }
    };
}

/// Çıktı satırı (stdout).
macro_rules! tell {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::sys::is_turkish() { println!($tr $(, $arg)*) } else { println!($en $(, $arg)*) }
    };
}

/// Biçimlenmiş metin (`String`).
macro_rules! text2 {
    ($tr:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::sys::is_turkish() { format!($tr $(, $arg)*) } else { format!($en $(, $arg)*) }
    };
}

mod app;
mod fish;
mod flags;
mod gfx;
mod hud;
mod lang;
mod scene;
mod sim;
mod sys;
mod util;

use app::{Core, Options};
use hud::Labels;
use lang::{Lang, Msg};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use sys::screens::Choice;
use sys::settings::{self, Settings};
use sys::tray::{Tray, TrayCmd, F_AUTOSTART, F_DEMO, F_LANG_SHIFT, F_PANEL, F_SCREEN_SHIFT, F_WALLPAPER};
use sys::wallpaper::{self, Strategy};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, NamedKey};
#[cfg(windows)]
use winit::platform::windows::WindowAttributesExtWindows;
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Fullscreen, Icon, Window, WindowId};

const USAGE_TR: &str = "PC Aquarium — bilgisayarının akvaryumu

Kullanım: pc-aquarium [seçenekler]

  --wallpaper        Masaüstü simgelerinin arkasında, canlı duvar kâğıdı olarak aç
  --fullscreen       Tam ekran aç
  --monitor N        Kullanılacak ekran (1 ana ekran, 2, ...); verilmezse menüde seçilen
  --span             Bütün ekranlara yay: tek geniş akvaryum
  --demo             Gerçek programlar yerine örnek veriyle çalış
  --labels KİP       Balık adları: big (büyükler), all (hepsi), off (kapalı)
  --no-panel         Sistem özeti panelini gizle
  --hour SAAT        Günün saatini sabitle (0-24); verilmezse bilgisayarın saati
  --fps SAYI         Saniyedeki kare sayısını sınırla (duvar kâğıdında varsayılan 30)
  --scale ORAN       Sahne çizim ölçeği (0.3-1.0); yavaş ekran kartlarında düşür
  --lang KOD         Arayüz dili: en, tr, de, fr, es, it, pt, ru (verilmezse Windows'unki)
  --shot DOSYA.png   Pencere açmadan tek kare çizip kaydet (--size GxY, --warm SANİYE)
  /s                 Ekran koruyucu olarak çalış (dosyayı .scr diye kopyalayınca)

Tuşlar: L etiketler, H panel, T gün/gece, D demo, W duvar kâğıdı, F11 tam ekran,
        M ekran, S görüntü kaydet, G dil, Esc çıkış. Sol tık yem atar, sağ tık ürkütür
        (duvar kâğıdında sağ tık Windows'un menüsünü açar; orada orta tık ürkütür).";

const USAGE_EN: &str = "PC Aquarium — your computer's fish tank

Usage: pc-aquarium [options]

  --wallpaper        Run as a live wallpaper behind the desktop icons
  --fullscreen       Open fullscreen
  --monitor N        Screen to use (1 is the main one, 2, ...); the menu choice by default
  --span             Stretch across all screens: one wide aquarium
  --demo             Use sample data instead of your real programs
  --labels MODE      Fish names: big (largest only), all, off
  --no-panel         Hide the system summary panel
  --hour HOUR        Fix the time of day (0-24); the system clock by default
  --fps N            Limit frames per second (30 by default as wallpaper)
  --scale RATIO      Scene render scale (0.3-1.0); lower it on slow graphics cards
  --lang CODE        Interface language: en, tr, de, fr, es, it, pt, ru (Windows' own by default)
  --shot FILE.png    Render one frame without opening a window (--size WxH, --warm SECONDS)
  /s                 Run as a screensaver (when the file is copied as .scr)

Keys: L labels, H panel, T time of day, D demo, W wallpaper, F11 fullscreen,
      M screen, S save image, G language, Esc quit. Left click feeds, right click startles
      (as a wallpaper the right click opens Windows' own menu; there the middle click startles).";

/// Yardım metni, geçerli dilde.
fn usage() -> &'static str {
    sys::tr(USAGE_TR, USAGE_EN)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    Window,
    Fullscreen,
    Wallpaper,
    /// Ekran koruyucu: tam ekran; fare ya da klavyeyle kapanır.
    Saver,
}

struct Cli {
    mode: Mode,
    opts: Options,
    shot: Option<String>,
    gallery: Option<String>,
    focus: Option<usize>,
    size: (u32, u32),
    /// `--size` açıkça verildiyse pencere de bu boyutta (fiziksel piksel) açılır.
    window_size: Option<(u32, u32)>,
    warm: f32,
    fps: Option<u32>,
    exit_after: Option<f32>,
    strategy: Option<Strategy>,
    selftest: bool,
    feed: bool,
    hover: Option<String>,
    time: f32,
    list: bool,
    /// Komut satırında seçilen ekran (`--monitor N`, `--span`); yalnızca o çalıştırma için geçerlidir.
    screen: Option<Choice>,
    /// Ayar dosyasındaki ekran seçimi.
    saved_screen: Choice,
    /// Tanılama: tek karede yazıların yerleşeceği alan (x, y, genişlik, yükseklik).
    hud_area: Option<(i32, i32, i32, i32)>,
    /// Tanılama: bu kadar saniyede bir sıradaki ekran seçimine geç (ayar dosyasına yazmadan).
    cycle_screens: Option<f32>,
    /// Tanıtım: bu senaryoyu kare kare çizip ham olarak standart çıktıya yaz.
    reel: Option<String>,
    /// Tanıtım senaryosunun süresi (sn).
    seconds: f32,
    no_throttle: bool,
    selftest_lost: bool,
    /// Ayar dosyasındaki dil seçimi (`--lang` bunu yalnızca o çalıştırma için ezer).
    saved_lang: Option<Lang>,
    /// Tanılama: tek karede, ısınmadan sonra dili değiştir (çalışırken geçişi sınar).
    toggle_lang: bool,
    /// Tanılama: tek karede imlecin duracağı yer (piksel).
    cursor: Option<(f32, f32)>,
    /// Tanılama: örnek verideki programların belleğini değiştir: (anahtar, MB, saniye), sırayla.
    /// Tek karede her değişiklikten sonra o kadar süre yüzülür; senaryoda değişiklik o anda yapılır.
    grow: Vec<(String, f32, f32)>,
    /// Tanılama: bu anahtarlı balığın hareketini izle ve özetle.
    trace: Option<String>,
    /// Tanılama: kare sınırını yenilemeye kilitleme, yalnızca zamanlayıcı kullan (karşılaştırma için).
    timer_pacing: bool,
}

fn parse_args() -> Result<Option<Cli>, String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // Önce kayıtlı ayarlar, sonra komut satırı: komut satırı baskındır.
    let saved = Settings::load();
    // Dil en başta belirlenir: ayrıştırma hataları ve yardım metni de doğru dilde çıksın.
    // Sıra: `--lang`, yoksa uygulamada seçilip kaydedilen dil, o da yoksa Windows'un dili.
    lang::set(saved.lang);
    if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case("--lang")) {
        if let Some(l) = args.get(i + 1).and_then(|v| Lang::from_code(v)) {
            lang::set(Some(l));
        }
    }
    let mut cli = Cli {
        mode: Mode::Window,
        opts: Options { demo: false, hour: None, tod: saved.tod, labels: saved.labels, panel: saved.panel, help: true, scale: None, ui_scale: None, seed: 20261208 },
        shot: None,
        gallery: None,
        focus: None,
        size: (1920, 1080),
        window_size: None,
        warm: 24.0,
        fps: None,
        exit_after: None,
        strategy: None,
        selftest: false,
        feed: false,
        hover: None,
        time: 3.0,
        list: false,
        screen: None,
        saved_screen: saved.screen,
        hud_area: None,
        cycle_screens: None,
        reel: None,
        seconds: 8.0,
        no_throttle: false,
        selftest_lost: false,
        saved_lang: saved.lang,
        toggle_lang: false,
        cursor: None,
        grow: Vec::new(),
        trace: None,
        timer_pacing: false,
    };
    let mut i = 0;
    while i < args.len() {
        let arg = args[i].to_lowercase();
        let mut value = |name: &str| -> Result<String, String> {
            i += 1;
            args.get(i).cloned().ok_or_else(|| text2!("{} bir değer ister", "{} needs a value", name))
        };
        let number = |s: String, name: &str| -> Result<f32, String> { s.replace(',', ".").parse::<f32>().map_err(|_| text2!("{}: sayı bekleniyordu, '{}' geldi", "{}: expected a number, got '{}'", name, s)) };
        match arg.as_str() {
            // Windows ekran koruyucu anahtarları: /s çalıştır, /p önizleme, /c ayarlar.
            "/s" | "-s" => cli.mode = Mode::Saver,
            a if a.starts_with("/p") || a.starts_with("/c") => return Ok(None),
            "--wallpaper" | "-w" => cli.mode = Mode::Wallpaper,
            "--fullscreen" | "-f" => cli.mode = Mode::Fullscreen,
            "--window" => cli.mode = Mode::Window,
            "--demo" => cli.opts.demo = true,
            "--no-panel" => cli.opts.panel = false,
            "--no-help" => cli.opts.help = false,
            "--labels" => {
                cli.opts.labels = match value("--labels")?.to_lowercase().as_str() {
                    "all" | "hepsi" => Labels::All,
                    "off" | "kapali" | "kapalı" | "none" => Labels::Off,
                    _ => Labels::Big,
                }
            }
            "--lang" => {
                let v = value("--lang")?;
                match Lang::from_code(&v) {
                    Some(l) => lang::set(Some(l)),
                    None => return Err(text2!("--lang: şunlardan biri bekleniyordu: {}; '{}' geldi", "--lang: expected one of {}; got '{}'", lang::ALL.map(|l| l.code()).join(", "), v)),
                }
            }
            "--hour" => {
                cli.opts.hour = Some(number(value("--hour")?, "--hour")?.rem_euclid(24.0));
                cli.opts.tod = None;
            }
            "--scale" => cli.opts.scale = Some(number(value("--scale")?, "--scale")?.clamp(0.3, 1.0)),
            "--ui-scale" => cli.opts.ui_scale = Some(number(value("--ui-scale")?, "--ui-scale")?.clamp(0.5, 4.0)),
            "--seed" => cli.opts.seed = number(value("--seed")?, "--seed")? as u64,
            "--fps" => cli.fps = Some((number(value("--fps")?, "--fps")? as u32).clamp(1, 240)),
            "--shot" => cli.shot = Some(value("--shot")?),
            "--gallery" => cli.gallery = Some(value("--gallery")?),
            "--focus" => cli.focus = Some(number(value("--focus")?, "--focus")? as usize),
            "--time" => cli.time = number(value("--time")?, "--time")?,
            "--warm" => cli.warm = number(value("--warm")?, "--warm")?.clamp(0.0, 600.0),
            "--feed" => cli.feed = true,
            "--list" => cli.list = true,
            "--monitor" => cli.screen = Some(Choice::One((number(value("--monitor")?, "--monitor")? as usize).clamp(1, 64))),
            "--span" => cli.screen = Some(Choice::All),
            "--cycle-screens" => cli.cycle_screens = Some(number(value("--cycle-screens")?, "--cycle-screens")?.max(1.0)),
            "--reel" => cli.reel = Some(value("--reel")?.to_lowercase()),
            "--seconds" => cli.seconds = number(value("--seconds")?, "--seconds")?.clamp(0.1, 600.0),
            // Tanıtım: uygulamanın simgesini PNG olarak yaz (boyut: --size).
            "--icon" => {
                let out = value("--icon")?;
                let n = cli.size.0.clamp(16, 1024);
                gfx::renderer::save_png(std::path::Path::new(&out), n, n, &sys::icon_rgba(n))?;
                return Ok(None);
            }
            "--hud-area" => {
                let v = value("--hud-area")?;
                let n: Vec<i32> = v.split(',').filter_map(|t| t.trim().parse().ok()).collect();
                if n.len() != 4 {
                    return Err(text2!("--hud-area: 0,0,1920,1080 gibi bir değer bekleniyordu, '{}' geldi", "--hud-area: expected a value like 0,0,1920,1080, got '{}'", v));
                }
                cli.hud_area = Some((n[0], n[1], n[2], n[3]));
            }
            // Tanılama: bağlı ekranları, yerleşimleri ve hangilerinin kaplı olduğunu yaz.
            "--screens" => {
                let screens = sys::screens::list();
                let covered = wallpaper::covered_screens(std::ptr::null_mut(), &screens.iter().map(|s| s.rect()).collect::<Vec<_>>());
                for (i, sc) in screens.iter().enumerate() {
                    tell!(
                        "{}: {} | konum {},{} | {}",
                        "{}: {} | at {},{} | {}",
                        i + 1,
                        sys::screens::describe(&screens, i, lang::current()),
                        sc.x,
                        sc.y,
                        if covered[i] { sys::tr("bir pencereyle kaplı", "covered by a window") } else { sys::tr("masaüstü görünüyor", "desktop visible") }
                    );
                }
                for choice in (1..=screens.len()).map(Choice::One).chain([Choice::All]) {
                    if let Some(l) = sys::screens::layout(&screens, choice) {
                        tell!("seçim {}: pencere {:?}, yazı alanı {:?}", "choice {}: window {:?}, text area {:?}", choice.to_text(), l.rect, l.hud);
                    }
                }
                tell!("kayıtlı seçim: {}", "saved choice: {}", saved.screen.to_text());
                return Ok(None);
            }
            "--no-throttle" => cli.no_throttle = true,
            "--toggle-lang" => cli.toggle_lang = true,
            "--trace" => cli.trace = Some(value("--trace")?),
            "--timer-pacing" => cli.timer_pacing = true,
            "--cursor" => {
                let v = value("--cursor")?;
                let parsed = v.split_once(',').and_then(|(a, b)| Some((a.trim().parse::<f32>().ok()?, b.trim().parse::<f32>().ok()?)));
                cli.cursor = Some(parsed.ok_or_else(|| text2!("--cursor: 1650,157 gibi bir değer bekleniyordu, '{}' geldi", "--cursor: expected a value like 1650,157, got '{}'", v))?);
            }
            "--selftest-device-lost" => cli.selftest_lost = true,
            "--grow" => {
                let v = value("--grow")?;
                // Virgülle ayrılmış adımlar: program=MB@saniye.
                let step = |s: &str| {
                    let (key, rest) = s.split_once('=')?;
                    let (mem, secs) = rest.split_once('@').unwrap_or((rest, "3"));
                    Some((key.trim().to_lowercase(), mem.trim().parse::<f32>().ok()?, secs.trim().parse::<f32>().ok()?.clamp(0.0, 600.0)))
                };
                let steps: Option<Vec<(String, f32, f32)>> = v.split(',').map(step).collect();
                cli.grow = steps.ok_or_else(|| text2!("--grow: code=2300@3 gibi bir değer bekleniyordu, '{}' geldi", "--grow: expected a value like code=2300@3, got '{}'", v))?;
            }
            "--hover" => cli.hover = Some(value("--hover")?),
            "--exit-after" => cli.exit_after = Some(number(value("--exit-after")?, "--exit-after")?),
            "--size" => {
                let v = value("--size")?;
                let parsed = v.to_lowercase().split_once('x').and_then(|(a, b)| Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?)));
                cli.size = parsed.filter(|s| s.0 >= 64 && s.1 >= 64 && s.0 <= 8192 && s.1 <= 8192).ok_or_else(|| text2!("--size: 1920x1080 gibi bir değer bekleniyordu, '{}' geldi", "--size: expected a value like 1920x1080, got '{}'", v))?;
                cli.window_size = Some(cli.size);
            }
            // Duvar kâğıdı yerleşimini zorlamak ve sınamak için (tanılama).
            "--wallpaper-strategy" => {
                cli.strategy = match value("--wallpaper-strategy")?.to_lowercase().as_str() {
                    "progman" => Some(Strategy::Progman),
                    _ => Some(Strategy::WorkerW),
                }
            }
            // Tanılama: masaüstü katmanının ortalama rengini yaz / masaüstünü yenile.
            "--desktop-probe" => {
                tell!("masaüstü (ana ekran) ortalama renk: {:?}", "desktop (primary screen) average colour: {:?}", wallpaper::probe_mean((0, 0, 1920, 1080)));
                return Ok(None);
            }
            "--restore-desktop" => {
                let how = match value("--restore-desktop")?.to_lowercase().as_str() {
                    "redraw" => wallpaper::Restore::Redraw,
                    "notify" => wallpaper::Restore::Notify,
                    _ => wallpaper::Restore::Reload,
                };
                tell!("önce: {:?}", "before: {:?}", wallpaper::probe_mean((0, 0, 1920, 1080)));
                wallpaper::restore_desktop(how);
                std::thread::sleep(Duration::from_millis(1500));
                tell!("{:?} sonrası: {:?}", "after {:?}: {:?}", how, wallpaper::probe_mean((0, 0, 1920, 1080)));
                return Ok(None);
            }
            "--selftest-registry" => {
                match settings::registry_selftest() {
                    Ok(()) => tell!("kayıt defteri öz sınaması: tamam | açılışta başlatma şu an: {}", "registry self-test: ok | start with Windows is currently: {}", if settings::autostart_enabled() { sys::tr("açık", "on") } else { sys::tr("kapalı", "off") }),
                    Err(e) => tell!("kayıt defteri öz sınaması: HATA: {}", "registry self-test: ERROR: {}", e),
                }
                return Ok(None);
            }
            "--selftest-wallpaper" => {
                cli.selftest = true;
                cli.mode = Mode::Wallpaper;
            }
            "--help" | "-h" | "/?" => {
                // Ülke tablosunun kaynağı ve tarihi de burada belirtilir (CC BY 4.0 gereği).
                let table = sys::geo::Geo::load().map(|g| g.label().to_string()).unwrap_or_default();
                let text = text2!(
                    "{}\n\nÜlke bilgisi: IP Geolocation by DB-IP (https://db-ip.com), tablo: {}. Adresler yalnızca bu bilgisayarda, uygulamaya gömülü tabloda aranır.",
                    "{}\n\nCountry data: IP Geolocation by DB-IP (https://db-ip.com), table: {}. Addresses are looked up only on this computer, in the table built into the app.",
                    usage(),
                    table
                );
                println!("{text}");
                message_box(&text, false);
                return Ok(None);
            }
            other => return Err(text2!("Bilinmeyen seçenek: {}\n\n{}", "Unknown option: {}\n\n{}", other, usage())),
        }
        i += 1;
    }
    Ok(Some(cli))
}

fn message_box(text: &str, error: bool) {
    // Konsoldan çalıştırıldıysa (çıktı bir yere bağlıysa) ileti kutusu açma.
    if cfg!(debug_assertions) {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK};
        let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
        unsafe { MessageBoxW(std::ptr::null_mut(), wide(text).as_ptr(), wide("PC Aquarium").as_ptr(), MB_OK | if error { MB_ICONERROR } else { MB_ICONINFORMATION }) };
    }
    #[cfg(not(windows))]
    eprintln!("{}{}", if error { "error: " } else { "" }, text);
}

/// Tek tek türleri yakından görmek için sınama görüntüsü.
fn run_gallery(cli: &Cli, out: &str) -> Result<(), String> {
    use fish::species::ALL_SPECIES;
    use gfx::fishdraw::FishInstance;
    use gfx::renderer::{save_png, Frame, Renderer};
    use glam::Vec3;
    let (w, h) = cli.size;
    let assets = fish::build_assets();
    let scenery = scene::env::build(7);
    let instance = gfx::new_instance();
    let gpu = gfx::Gpu::new(&instance, None, false)?;
    let atlas = flags::FlagAtlas::new();
    let mut renderer = Renderer::new(&gpu, wgpu::TextureFormat::Rgba8UnormSrgb, w, h, &assets, &scenery, &atlas.pixels);
    let cam = scene::Camera::new(w as f32 / h as f32, 0.0);
    let look = scene::look_for(cli.opts.hour.unwrap_or(13.0), 0.0);
    let time = cli.time;
    let globals = scene::globals(&cam, &look, time, 0.2, time * 0.006, w, h);
    let mut lists: Vec<Vec<FishInstance>> = vec![Vec::new(); ALL_SPECIES.len()];
    match cli.focus {
        Some(i) => {
            let i = i.min(ALL_SPECIES.len() - 1);
            let dir = Vec3::new(-1.0, 0.05, 0.35).normalize();
            lists[i].push(FishInstance::new(Vec3::new(0.0, 0.2, 6.0), dir, Vec3::Y, 7.0, [time * 6.0, 0.8, 0.0, time * 3.0], [1.0, 1.0, 1.0, 0.0]));
        }
        None => {
            for (i, list) in lists.iter_mut().enumerate() {
                let (col, row) = ((i % 4) as f32, (i / 4) as f32);
                let pos = Vec3::new(-6.3 + col * 4.2, 2.3 - row * 3.0, 2.0);
                let dir = Vec3::new(if i % 2 == 0 { -1.0 } else { 1.0 }, 0.0, 0.25).normalize();
                list.push(FishInstance::new(pos, dir, Vec3::Y, 3.3, [i as f32 * 1.3 + time * 6.0, 0.7, 0.0, time * 3.0], [1.0, 1.0, 1.0, 0.0]));
            }
        }
    }
    let frame = Frame { globals, fish: &lists, bubbles: &[] };
    let img = renderer.render_to_image(&gpu, &frame, None);
    save_png(std::path::Path::new(out), w, h, &img)
}

/// Tanılama: bir balığın hareketini `seconds` saniye boyunca kare kare izler ve akıcılığını
/// özetler. Takılma, ani dönüş yönü değişimi ya da hedef değiştirme burada sayıya dökülür.
fn trace_fish(core: &mut Core, key: &str, fps: f32, seconds: f32) {
    let dt = 1.0 / fps;
    let steps = (seconds * fps) as usize;
    let find = |core: &Core| core.world.fish.iter().find(|f| f.info.key.eq_ignore_ascii_case(key)).map(|f| (f.pos, f.fwd, f.speed, f.goal(), f.bend, f.len));
    let Some(mut prev) = find(core) else {
        eprintln!("trace: no fish named '{key}'");
        return;
    };
    let (mut speeds, mut rates, mut accels) = (Vec::new(), Vec::new(), Vec::new());
    let (mut goal_changes, mut flips, mut bend_flips) = (0u32, 0u32, 0u32);
    let (mut last_sign, mut last_bend_sign) = (0.0f32, 0.0f32);
    let mut series = String::new();
    for step in 0..steps {
        core.tick(dt);
        let Some(cur) = find(core) else { break };
        let yaw = |v: glam::Vec3| v.z.atan2(v.x);
        let rate = util::wrap_angle(yaw(cur.1) - yaw(prev.1)) / dt;
        if (cur.3 - prev.3).length() > 0.5 {
            goal_changes += 1;
        }
        // Dönüş yönünün değişmesi (küçük titreşimler sayılmaz).
        if rate.abs() > 0.03 {
            let sign = rate.signum();
            if last_sign != 0.0 && sign != last_sign {
                flips += 1;
            }
            last_sign = sign;
        }
        if cur.4.abs() > 0.08 {
            let sign = cur.4.signum();
            if last_bend_sign != 0.0 && sign != last_bend_sign {
                bend_flips += 1;
            }
            last_bend_sign = sign;
        }
        accels.push((cur.2 - prev.2) / dt);
        speeds.push(cur.2);
        rates.push(rate);
        if step % (fps as usize) == 0 {
            series.push_str(&format!("{:.2}/{:+.2} ", cur.2, rate));
        }
        prev = cur;
    }
    let mut sorted = speeds.clone();
    sorted.sort_by(|a, b| a.total_cmp(b));
    let median = sorted[sorted.len() / 2];
    let stalls = speeds.windows(2).filter(|w| w[0] >= median * 0.5 && w[1] < median * 0.5).count();
    let max_accel = accels.iter().fold(0.0f32, |m, a| m.max(a.abs()));
    // Dönüş hızındaki en büyük ani değişim (rad/sn², kareden kareye).
    let max_jerk = rates.windows(2).fold(0.0f32, |m, w| m.max(((w[1] - w[0]) / dt).abs()));
    println!(
        "TRACE {key}: len {:.1} | {seconds:.0}s @ {fps:.0}fps | speed min {:.2} median {:.2} max {:.2} | stalls {stalls} | max accel {:.2} | yaw-rate max {:.2}, max jump {:.2} rad/s2 | turn reversals {flips} | bend reversals {bend_flips} | goal changes {goal_changes}",
        prev.5,
        sorted[0],
        median,
        sorted[sorted.len() - 1],
        max_accel,
        rates.iter().fold(0.0f32, |m, r| m.max(r.abs())),
        max_jerk
    );
    println!("TRACE per-second speed/yaw-rate: {series}");
}

/// Pencere açmadan tek kare: ekran görüntüsü üretmek ve sınamak için.
/// Küçük balıkların en kalabalık olduğu yer (ekran pikseli): ürkütme sahnesinde oraya tıklanır.
fn crowded_spot(core: &Core, w: f32, h: f32) -> Option<(f32, f32)> {
    let points: Vec<(f32, f32)> = core.world.fish.iter().filter(|f| f.len < 3.0).filter_map(|f| core.screen_pos_of(&f.info.key)).filter(|p| p.0 > w * 0.2 && p.0 < w * 0.8 && p.1 > h * 0.2 && p.1 < h * 0.8).collect();
    let reach = (h * 0.2) * (h * 0.2);
    let near = |p: &(f32, f32)| points.iter().filter(|q| (p.0 - q.0) * (p.0 - q.0) + (p.1 - q.1) * (p.1 - q.1) < reach).count();
    points.iter().max_by_key(|p| near(p)).copied()
}

/// Tanıtım: bir senaryoyu kare kare çizip ham RGBA olarak standart çıktıya yazar (hareketli görüntü
/// ve video üretmek için). Her kareden önce 32 baytlık bir başlık gelir: "REEL", kare numarası,
/// genişlik, yükseklik, imleç x ve y (imleç yoksa eksi), olay (1 sol tık, 2 sağ tık), saat.
///
/// Senaryolar: `swim` (yalnızca yüzme), `feed` (iki kez yem atılır), `startle` (kalabalık bir yere
/// sağ tık), `daynight` (bir gün baştan sona), `hover` (önce bir balığın, sonra paneldeki ilk
/// bayrağın üstüne gelinir).
fn run_reel(cli: &Cli, scene: &str) -> Result<(), String> {
    use std::io::Write;
    let (w, h) = cli.size;
    let fps = cli.fps.unwrap_or(30).max(1) as f32;
    let instance = gfx::new_instance();
    let gpu = gfx::Gpu::new(&instance, None, false)?;
    let mut opts = cli.opts.clone();
    opts.scale = Some(opts.scale.unwrap_or(1.0));
    let mut core = Core::new(gpu, wgpu::TextureFormat::Rgba8UnormSrgb, w, h, &opts);
    core.warm_up(cli.warm);
    if cli.hud_area.is_some() {
        core.hud_area = cli.hud_area;
    }
    let frames = (cli.seconds * fps).round().max(1.0) as u32;
    let (fw, fh) = (w as f32, h as f32);
    // Yumuşak geçiş: a anında 0, b anında 1.
    let ease = |a: f32, b: f32, t: f32| {
        let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
        k * k * (3.0 - 2.0 * k)
    };
    let mix = |p: (f32, f32), q: (f32, f32), k: f32| (p.0 + (q.0 - p.0) * k, p.1 + (q.1 - p.1) * k);
    let stdout = std::io::stdout();
    let mut out = std::io::BufWriter::with_capacity(1 << 22, stdout.lock());
    let mut spot: Option<(f32, f32)> = None;
    let mut clicked = [false; 2];
    let mut grown = 0;
    for i in 0..frames {
        let t = i as f32 / fps;
        let mut cursor: Option<(f32, f32)> = None;
        let mut event = 0u32;
        // Her senaryoda kullanılabilir: verilen anlarda programların belleği değişir.
        while let Some((key, mem, at)) = cli.grow.get(grown) {
            if t < *at {
                break;
            }
            grown += 1;
            core.demo_memory(key, *mem);
        }
        match scene {
            "feed" => {
                let (rest, a, b) = ((fw * 0.82, fh * 0.78), (fw * 0.40, fh * 0.34), (fw * 0.63, fh * 0.47));
                cursor = Some(if t < 3.0 { mix(rest, a, ease(0.3, 1.1, t)) } else { mix(a, b, ease(3.3, 4.0, t)) });
                for (n, (at, target)) in [(1.3f32, a), (4.2f32, b)].into_iter().enumerate() {
                    if t >= at && !clicked[n] {
                        clicked[n] = true;
                        core.click(target.0, target.1, false);
                        event = 1;
                    }
                }
            }
            "startle" => {
                let target = *spot.get_or_insert_with(|| crowded_spot(&core, fw, fh).unwrap_or((fw * 0.5, fh * 0.5)));
                cursor = Some(mix((fw * 0.86, fh * 0.2), target, ease(0.3, 1.3, t)));
                if t >= 1.7 && !clicked[0] {
                    clicked[0] = true;
                    core.click(target.0, target.1, true);
                    event = 2;
                }
            }
            "daynight" => core.set_hour(Some((5.5 + 24.0 * t / cli.seconds).rem_euclid(24.0))),
            "hover" => {
                let fish = core.screen_pos_of(cli.hover.as_deref().unwrap_or("chrome")).unwrap_or((fw * 0.5, fh * 0.5));
                let s = core.ui_scale;
                let flag = core.hud.panel_rect.map(|r| (r[0] + 26.0 * s, r[1] + r[3] - 27.0 * s)).unwrap_or((fw * 0.9, fh * 0.15));
                let split = cli.seconds * 0.5;
                let at = if t < split { mix((fw * 0.55, fh * 0.92), fish, ease(0.2, 1.4, t)) } else { mix(fish, flag, ease(split, split + 1.0, t)) };
                cursor = Some(at);
                core.cursor = Some(at);
            }
            _ => {}
        }
        core.tick(1.0 / fps);
        let (_, _, img) = core.shot();
        let mut head = Vec::with_capacity(32);
        head.extend_from_slice(b"REEL");
        for v in [i, w, h] {
            head.extend_from_slice(&v.to_le_bytes());
        }
        for v in [cursor.map(|c| c.0).unwrap_or(-1.0), cursor.map(|c| c.1).unwrap_or(-1.0)] {
            head.extend_from_slice(&v.to_le_bytes());
        }
        head.extend_from_slice(&event.to_le_bytes());
        head.extend_from_slice(&core.hour().to_le_bytes());
        out.write_all(&head).and_then(|_| out.write_all(&img)).map_err(|e| e.to_string())?;
    }
    out.flush().map_err(|e| e.to_string())
}

fn run_shot(cli: &Cli, out: &str) -> Result<(), String> {
    let t0 = Instant::now();
    let (w, h) = cli.size;
    let instance = gfx::new_instance();
    let gpu = gfx::Gpu::new(&instance, None, false)?;
    let info = gpu.adapter.get_info();
    let adapter = format!("{} ({:?})", info.name, info.backend);
    let mut opts = cli.opts.clone();
    opts.scale = Some(opts.scale.unwrap_or(1.0));
    let mut core = Core::new(gpu, wgpu::TextureFormat::Rgba8UnormSrgb, w, h, &opts);
    core.warm_up(cli.warm);
    if cli.feed {
        core.click(w as f32 * 0.4, h as f32 * 0.3, false);
        for _ in 0..100 {
            core.tick(1.0 / 30.0);
        }
    }
    for (key, mem, after) in &cli.grow {
        // Bir programın belleği değişir, sonra verilen süre kadar yüzülür: dönüşüm bu arada olur.
        if !core.demo_memory(key, *mem) {
            note!("uyarı: örnek veride '{}' adlı program yok", "warning: the sample data has no program named '{}'", key);
        }
        for _ in 0..(*after * 30.0) as u32 {
            core.tick(1.0 / 30.0);
        }
    }
    if let Some(key) = &cli.hover {
        // İmleci istenen balığın üstünde tut; bilgi kartı belirsin.
        for _ in 0..24 {
            core.cursor = core.screen_pos_of(key);
            core.tick(1.0 / 30.0);
        }
        core.cursor = core.screen_pos_of(key);
        if core.cursor.is_none() {
            note!("uyarı: '{}' adlı balık bulunamadı", "warning: no fish named '{}'", key);
        }
        // Öndeki başka bir balık imlecin altına girmiş olabilir: kartı kimin aldığı yazılır.
        let under = core.world.hovered.and_then(|id| core.world.fish.iter().find(|f| f.id == id)).map(|f| f.info.key.clone()).unwrap_or_default();
        note!("imlecin altındaki balık: {}", "fish under the cursor: {}", under);
    }
    if cli.toggle_lang {
        // Çalışırken dil değiştirme: metinler hemen, program adları ilk veriyle yenilenmeli.
        lang::set(Some(if lang::current() == Lang::Tr { Lang::En } else { Lang::Tr }));
        core.language_changed();
        let until = Instant::now() + Duration::from_millis(if cli.opts.demo { 0 } else { 2600 });
        loop {
            for _ in 0..30 {
                core.tick(1.0 / 30.0);
            }
            if Instant::now() >= until {
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    if cli.hud_area.is_some() {
        core.hud_area = cli.hud_area;
    }
    if let Some(key) = &cli.trace {
        trace_fish(&mut core, key, cli.fps.unwrap_or(30) as f32, 120.0);
    }
    if let Some(at) = cli.cursor {
        // İmleç verilen yerde dursun: bir kez çizilince (bayrağın üstünde mi?) belirlenir,
        // sonraki adımlarda vurgu yerleşir.
        core.cursor = Some(at);
        let _ = core.shot();
        for _ in 0..20 {
            core.tick(1.0 / 30.0);
        }
    }
    sys::memory_mark("ısınma bitti", "warm-up done");
    let (w, h, img) = core.shot();
    sys::memory_mark("ilk kare çizildi", "first frame drawn");
    gfx::renderer::save_png(std::path::Path::new(out), w, h, &img)?;
    if cli.list {
        // Tanılama: hangi program hangi balık, nerede.
        let mut fish: Vec<&sim::Fish> = core.world.fish.iter().collect();
        fish.sort_by(|a, b| b.len.total_cmp(&a.len));
        for f in fish.iter().take(60) {
            let at = core.screen_pos_of(&f.info.key).map(|p| format!("{:.0},{:.0}", p.0, p.1)).unwrap_or_default();
            note!(
                "{:<28} {:<11} boy {:>5.2}  {:>7.0} MB  işl %{:>4.1}  bağ {:>3}  konum {:>6.1} {:>6.1} {:>6.1}  yön {:>5.2} {:>5.2} {:>5.2}  hız {:>4.1}  {:?}  ekran {}",
                "{:<28} {:<11} len {:>5.2}  {:>7.0} MB  cpu {:>4.1}%  conn {:>3}  pos {:>6.1} {:>6.1} {:>6.1}  dir {:>5.2} {:>5.2} {:>5.2}  speed {:>4.1}  {:?}  screen {}",
                f.info.key,
                format!("{:?}", f.species),
                f.len,
                f.info.mem_mb,
                f.info.cpu,
                f.info.conns,
                f.pos.x,
                f.pos.y,
                f.pos.z,
                f.fwd.x,
                f.fwd.y,
                f.fwd.z,
                f.speed,
                f.state,
                at
            );
        }
    }
    let snap = &core.world.snapshot;
    note!(
        "yazıldı: {} ({}x{}, {:.1} sn) | ekran kartı: {} | {} balık, {} baloncuk | {} süreç, {} bağlantı, işlemci %{:.0}, bellek {:.1}/{:.1} GB",
        "written: {} ({}x{}, {:.1} s) | graphics: {} | {} fish, {} bubbles | {} processes, {} connections, CPU {:.0}%, memory {:.1}/{:.1} GB",
        out,
        w,
        h,
        t0.elapsed().as_secs_f32(),
        adapter,
        core.world.fish.len(),
        core.world.bubbles.len(),
        snap.proc_count,
        snap.conn_count,
        snap.cpu_total,
        snap.mem_used_gb,
        snap.mem_total_gb
    );
    Ok(())
}

enum UserEvent {
    Tray(TrayCmd),
    /// Yenileme sayacından haber: kare zamanı.
    Vsync,
}

struct Win {
    window: Arc<Window>,
    surface: wgpu::Surface<'static>,
    config: wgpu::SurfaceConfiguration,
    view_format: wgpu::TextureFormat,
    hwnd: isize,
    /// Duvar kâğıdı modunda kaplanan dikdörtgen (ekran koordinatı).
    rect: (i32, i32, i32, i32),
    /// Duvar kâğıdı modunda pencerenin içindeki ekranlar (ekran koordinatı).
    parts: Vec<(i32, i32, i32, i32)>,
}

/// Durumu yoklanan bir fare tuşunda "kısa, yerinde tık" algısı. Duvar kâğıdı modunda pencere fare
/// olayı almadığı için tıklar böyle yakalanır.
#[derive(Default)]
struct Tap {
    down: bool,
    /// Tuşa basıldığı yer ve an; imleç o sırada masaüstünde değilse boş.
    press: Option<(i32, i32, Instant)>,
}

impl Tap {
    /// Tuşun şimdiki durumunu ve imlecin masaüstündeki yerini alır; bir tık tamamlandıysa yerini verir.
    fn update(&mut self, down: bool, pos: Option<(i32, i32)>, now: Instant) -> Option<(i32, i32)> {
        let mut hit = None;
        if down && !self.down {
            self.press = pos.map(|p| (p.0, p.1, now));
        }
        if !down && self.down {
            if let (Some((px, py, t0)), Some((x, y))) = (self.press.take(), pos) {
                // Kısa, yerinde bir tık: sürükleme ya da simge taşıma değil.
                if now.duration_since(t0) < Duration::from_millis(350) && (x - px).abs() < 6 && (y - py).abs() < 6 {
                    hit = Some((x, y));
                }
            }
        }
        self.down = down;
        hit
    }
}

struct App {
    cli: Cli,
    /// Duvar kâğıdının ve tam ekranın gösterileceği ekran: biri ya da hepsi.
    screen: Choice,
    proxy: EventLoopProxy<UserEvent>,
    instance: wgpu::Instance,
    core: Option<Core>,
    win: Option<Win>,
    mode: Mode,
    /// Bir sonraki turda geçilecek kip.
    want: Option<Mode>,
    tray: Option<Tray>,
    tray_flags: Arc<AtomicU32>,
    started: Instant,
    last: Instant,
    next: Instant,
    frames: u64,
    fps_t: Instant,
    fps_n: u32,
    fps: f32,
    slow: u32,
    hidden: bool,
    left_tap: Tap,
    middle_tap: Tap,
    saver_origin: Option<(f64, f64)>,
    check_t: Instant,
    covered: bool,
    selftest_done: bool,
    /// Öz sınama: (katman, bölge, akvaryumdan önceki görüntü).
    before: Option<(isize, (i32, i32, i32, i32), Vec<u8>)>,
    /// Öz sınama: akvaryumun son karesi.
    last_frame: Option<Vec<u8>>,
    switch_at: Option<Instant>,
    errors_seen: u32,
    error_streak: u32,
    /// Tanılama: her karenin sunulduğu an ve o sırada bileştiricinin bildirdiği yenileme anı (sayaç adımı).
    pace: Vec<(i64, i64)>,
    /// Kare sınırını ekran yenilemesine kilitleyen sayaç (ilk gerektiğinde başlatılır).
    ticker: Option<sys::vsync::Ticker>,
    ticker_tried: bool,
    /// Yenileme sayacından haber geldi: kare zamanı.
    tick_due: bool,
    /// Son döngüde kareleri yenileme sayacı mı başlatıyordu?
    ticking: bool,
    /// Kareler yenilemeye kilitliyken bir karenin süresi (sn); zamanlayıcıyla gidiliyorsa `None`.
    locked: Option<f32>,
    /// Sayaçtan haber gelmediyse bu ana kadar zamanlayıcıyla devam edilir.
    vsync_hold: Instant,
    /// Tanılama: yenilemeye kilitli ve zamanlayıcıyla çizilen kare sayıları.
    paced: (u32, u32),
    /// Tanılama: sıradaki ekran değişiminin zamanı (başlangıçtan beri sn).
    cycle_at: f32,
    /// Tanılama: uzun süren kareler (başlangıçtan beri sn; masaüstü yoklaması, benzetim, yüzey
    /// alma, çizim, sunma süreleri ms).
    slow_frames: Vec<(f32, [f32; 5])>,
    reported: bool,
    failed: Option<String>,
}

fn hwnd_of(window: &Window) -> Result<isize, String> {
    match window.window_handle().map_err(|e| e.to_string())?.as_raw() {
        RawWindowHandle::Win32(h) => Ok(h.hwnd.get()),
        RawWindowHandle::AppKit(h) => Ok(h.ns_view.as_ptr() as isize),
        _ => Err(sys::tr("Pencere tanıtıcısı alınamadı.", "Could not get the window handle.").to_string()),
    }
}

fn pictures_path() -> std::path::PathBuf {
    let t = sys::local_time();
    let name = format!("pc-aquarium-{:04}{:02}{:02}-{:02}{:02}{:02}.png", t.0, t.1, t.2, t.3, t.4, t.5);
    let dir = std::env::var_os("USERPROFILE").map(|p| std::path::PathBuf::from(p).join("Pictures").join("PC Aquarium")).unwrap_or_else(|| std::path::PathBuf::from("."));
    let _ = std::fs::create_dir_all(&dir);
    dir.join(name)
}

impl App {
    fn new(cli: Cli, proxy: EventLoopProxy<UserEvent>) -> App {
        let now = Instant::now();
        App {
            mode: cli.mode,
            screen: cli.screen.unwrap_or(cli.saved_screen),
            cli,
            proxy,
            instance: gfx::new_instance(),
            core: None,
            win: None,
            want: None,
            tray: None,
            tray_flags: Arc::new(AtomicU32::new(0)),
            started: now,
            last: now,
            next: now,
            frames: 0,
            fps_t: now,
            fps_n: 0,
            fps: 0.0,
            slow: 0,
            hidden: false,
            left_tap: Tap::default(),
            middle_tap: Tap::default(),
            saver_origin: None,
            check_t: now,
            covered: false,
            selftest_done: false,
            before: None,
            last_frame: None,
            switch_at: None,
            errors_seen: 0,
            error_streak: 0,
            pace: Vec::new(),
            ticker: None,
            ticker_tried: false,
            tick_due: false,
            ticking: false,
            locked: None,
            vsync_hold: now,
            paced: (0, 0),
            cycle_at: 0.0,
            slow_frames: Vec::new(),
            reported: false,
            failed: None,
        }
    }

    /// Verilen kipte pencereyi (ve ilk seferde çizim çekirdeğini) açar.
    fn open(&mut self, el: &ActiveEventLoop, mode: Mode) -> Result<(), String> {
        let icon = Icon::from_rgba(sys::icon_rgba(64), 64, 64).ok();
        let mut attrs = Window::default_attributes().with_title("PC Aquarium").with_window_icon(icon);
        if self.cli.exit_after.is_some() {
            // Süreli sınama çalıştırması: kullanıcının üzerinde çalıştığı pencereden odağı alma.
            attrs = attrs.with_active(false);
        }
        let mut rect = (0, 0, 0, 0);
        let mut parts: Vec<(i32, i32, i32, i32)> = Vec::new();
        let mut hud_area: Option<(i32, i32, i32, i32)> = None;
        match mode {
            Mode::Window => {
                attrs = match self.cli.window_size {
                    Some((w, h)) => attrs.with_inner_size(PhysicalSize::new(w, h)),
                    None => attrs.with_inner_size(LogicalSize::new(1280.0, 720.0)),
                }
                .with_min_inner_size(LogicalSize::new(480.0, 270.0));
            }
            Mode::Fullscreen | Mode::Saver => attrs = attrs.with_fullscreen(Some(Fullscreen::Borderless(self.monitor_for(el)))),
            Mode::Wallpaper => {
                // Seçime göre tek ekran ya da bütün ekranları kaplayan en küçük dikdörtgen.
                let layout = sys::screens::layout(&sys::screens::list(), self.screen).ok_or_else(|| sys::tr("Ekran bulunamadı.", "No screen was found.").to_string())?;
                rect = layout.rect;
                hud_area = if layout.parts.len() > 1 { Some(layout.hud) } else { None };
                parts = layout.parts;
                #[cfg(windows)]
                {
                    attrs = attrs.with_skip_taskbar(true);
                }
                attrs = attrs.with_decorations(false).with_visible(false).with_active(false).with_position(PhysicalPosition::new(rect.0, rect.1)).with_inner_size(PhysicalSize::new(rect.2.max(1) as u32, rect.3.max(1) as u32));
            }
        }
        let window = Arc::new(el.create_window(attrs).map_err(|e| text2!("Pencere açılamadı: {}", "Could not open the window: {}", e))?);
        let hwnd = hwnd_of(&window)?;
        if mode == Mode::Wallpaper {
            if self.cli.selftest && self.before.is_none() {
                // Öz sınama: akvaryum eklenmeden önce masaüstü nasıl görünüyordu?
                if let Some(d) = wallpaper::find_desktop() {
                    let root = if d.nested { d.progman } else { d.workerw };
                    self.before = wallpaper::capture_region(root, rect).map(|c| (root as isize, rect, c.2));
                }
            }
            let at = wallpaper::attach(hwnd as _, rect, self.cli.strategy)?;
            note!("duvar kâğıdı: {:?} yerleşimi{} | {}", "wallpaper: {:?} placement{} | {}", at.strategy, if at.nested { sys::tr(" (iç içe masaüstü düzeni)", " (nested desktop layout)") } else { "" }, wallpaper::describe(hwnd as _));
        }
        if mode == Mode::Saver {
            window.set_cursor_visible(false);
        }
        let surface = self.instance.create_surface(window.clone()).map_err(|e| text2!("Çizim yüzeyi oluşturulamadı: {}", "Could not create the drawing surface: {}", e))?;
        let size = window.inner_size();
        let (w, h) = if mode == Mode::Wallpaper { (rect.2.max(1) as u32, rect.3.max(1) as u32) } else { (size.width.max(1), size.height.max(1)) };
        let ui_scale = self.cli.opts.ui_scale.unwrap_or(window.scale_factor() as f32).clamp(0.75, 4.0);

        if self.core.is_none() {
            let gpu = gfx::Gpu::new(&self.instance, Some(&surface), false)?;
            let caps = surface.get_capabilities(&gpu.adapter);
            let format = caps.formats.iter().copied().find(|f| f.is_srgb()).or_else(|| caps.formats.first().copied()).ok_or_else(|| sys::tr("Ekran kartı bu pencereye çizemiyor.", "The graphics card cannot draw to this window.").to_string())?;
            let info = gpu.adapter.get_info();
            note!("ekran kartı: {} ({:?}) | yüzey biçimi: {:?}", "graphics: {} ({:?}) | surface format: {:?}", info.name, info.backend, format);
            self.core = Some(Core::new(gpu, format.add_srgb_suffix(), w, h, &self.cli.opts));
        }
        let core = self.core.as_mut().unwrap();
        let view_format = core.renderer.out_format;
        let caps = surface.get_capabilities(&core.gpu.adapter);
        let format = caps.formats.iter().copied().find(|f| *f == view_format).or_else(|| caps.formats.iter().copied().find(|f| f.add_srgb_suffix() == view_format)).ok_or_else(|| sys::tr("Yeni pencerenin renk biçimi uyuşmuyor.", "The new window's colour format does not match.").to_string())?;
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: w,
            height: h,
            present_mode: wgpu::PresentMode::AutoVsync,
            alpha_mode: caps.alpha_modes.first().copied().unwrap_or(wgpu::CompositeAlphaMode::Opaque),
            view_formats: if format == view_format { vec![] } else { vec![view_format] },
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&core.gpu.device, &config);
        if self.cli.opts.scale.is_none() {
            core.render_scale = app::default_scale(w, h);
        }
        core.resize(w, h);
        core.ui_scale = ui_scale;
        core.wallpaper = mode == Mode::Wallpaper;
        core.hud_area = hud_area;
        core.cursor = None;
        if mode == Mode::Wallpaper {
            core.hud.help = core.hud.help.max(if self.cli.opts.help { 12.0 } else { 0.0 });
        }
        self.win = Some(Win { window, surface, config, view_format, hwnd, rect, parts });
        self.mode = mode;
        self.hidden = false;
        self.saver_origin = None;
        self.sync_flags();
        Ok(())
    }

    /// Seçili ekranın pencere sistemi tanıtıcısı (tam ekran için). "Hepsi" seçiliyse ana ekran.
    fn monitor_for(&self, el: &ActiveEventLoop) -> Option<winit::monitor::MonitorHandle> {
        let screens = sys::screens::list();
        let index = match self.screen.effective(screens.len()) {
            Choice::One(n) => n - 1,
            Choice::All => 0,
        };
        let target = screens.get(index)?;
        el.available_monitors().find(|m| m.position().x == target.x && m.position().y == target.y)
    }

    /// Kalıcı ayarlar: bir sonraki açılışta da aynı görünüm.
    fn save_settings(&self) {
        if let Some(core) = &self.core {
            Settings { labels: core.hud.labels, panel: core.hud.panel, tod: core.tod(), lang: self.cli.saved_lang, screen: self.cli.saved_screen }.save();
        }
    }

    /// Akvaryumun gösterileceği ekranı değiştirir ve seçimi kaydeder.
    fn set_screen(&mut self, el: &ActiveEventLoop, choice: Choice) {
        self.cli.saved_screen = self.apply_screen(el, choice);
        self.save_settings();
    }

    /// Akvaryumu seçilen ekrana (ya da hepsine) taşır; uygulanan seçimi döndürür.
    fn apply_screen(&mut self, el: &ActiveEventLoop, choice: Choice) -> Choice {
        let screens = sys::screens::list();
        let choice = choice.effective(screens.len());
        self.screen = choice;
        match self.mode {
            Mode::Wallpaper => self.switch(el, Mode::Wallpaper),
            // Tam ekran pencere tek ekrana sığar: "hepsi" seçilirse olduğu yerde kalır.
            Mode::Fullscreen | Mode::Saver if choice != Choice::All => {
                if let Some(win) = &self.win {
                    win.window.set_fullscreen(Some(Fullscreen::Borderless(self.monitor_for(el))));
                }
            }
            _ => {}
        }
        // Seçim şu an görünen pencereyi değiştirmediyse nerede geçerli olacağı da söylenir.
        let later = self.mode == Mode::Window || (self.mode != Mode::Wallpaper && choice == Choice::All);
        let name = sys::screens::choice_name(&screens, choice, lang::current());
        if let Some(core) = &mut self.core {
            let text = if screens.len() < 2 {
                core.hud.t(Msg::OneScreenOnly).to_string()
            } else if later {
                lang::fill(core.hud.t(Msg::ScreenIsLater), &[&name])
            } else {
                lang::fill(core.hud.t(Msg::ScreenIs), &[&name])
            };
            core.hud.say(text);
        }
        choice
    }

    /// Ekran düzeni değişti (ekran takıldı, çıkarıldı, çözünürlük değişti): duvar kâğıdı yeni
    /// düzene göre yeniden yerleştirilir.
    fn displays_changed(&mut self, el: &ActiveEventLoop) {
        if self.mode != Mode::Wallpaper {
            return;
        }
        let Some(win) = &self.win else { return };
        let Some(layout) = sys::screens::layout(&sys::screens::list(), self.screen) else { return };
        if layout.rect != win.rect || layout.parts != win.parts {
            note!("ekran düzeni değişti: duvar kâğıdı {:?} alanına yeniden yerleşiyor", "the screen layout changed: moving the wallpaper to {:?}", layout.rect);
            self.switch(el, Mode::Wallpaper);
        }
    }

    fn close_window(&mut self) {
        let was_wallpaper = self.mode == Mode::Wallpaper && self.win.is_some();
        if let (Some(win), true) = (&self.win, was_wallpaper) {
            wallpaper::detach(win.hwnd as _);
        }
        self.win = None;
        if was_wallpaper {
            wallpaper::restore_desktop(wallpaper::Restore::Redraw);
        }
    }

    fn switch(&mut self, el: &ActiveEventLoop, mode: Mode) {
        // Pencere ile tam ekran arasında aynı pencere kullanılır.
        if let (Some(win), true) = (&self.win, self.mode != Mode::Wallpaper && mode != Mode::Wallpaper) {
            win.window.set_fullscreen(if mode == Mode::Window { None } else { Some(Fullscreen::Borderless(None)) });
            self.mode = mode;
            return;
        }
        let before = self.mode;
        self.close_window();
        if let Err(e) = self.open(el, mode) {
            note!("kip değiştirilemedi: {}", "could not switch mode: {}", e);
            self.win = None;
            let back = if before == Mode::Wallpaper { Mode::Window } else { before };
            match self.open(el, if mode == Mode::Wallpaper { back } else { Mode::Window }) {
                Ok(()) => {
                    if let Some(core) = &mut self.core {
                        core.hud.say(e);
                    }
                }
                Err(e2) => {
                    self.failed = Some(e2);
                    el.exit();
                }
            }
        }
    }

    fn sync_flags(&self) {
        let mut f = 0;
        if self.mode == Mode::Wallpaper {
            f |= F_WALLPAPER;
        }
        if let Some(core) = &self.core {
            if core.hud.panel {
                f |= F_PANEL;
            }
            if core.is_demo() {
                f |= F_DEMO;
            }
        }
        if settings::autostart_enabled() {
            f |= F_AUTOSTART;
        }
        f |= (lang::choice_code() as u32) << F_LANG_SHIFT;
        f |= (self.screen.code() as u32) << F_SCREEN_SHIFT;
        self.tray_flags.store(f, Ordering::Relaxed);
    }

    fn command(&mut self, el: &ActiveEventLoop, cmd: TrayCmd) {
        match cmd {
            TrayCmd::ToggleWallpaper => self.want = Some(if self.mode == Mode::Wallpaper { Mode::Window } else { Mode::Wallpaper }),
            TrayCmd::Fullscreen => self.want = Some(if self.mode == Mode::Fullscreen { Mode::Window } else { Mode::Fullscreen }),
            TrayCmd::Quit => el.exit(),
            TrayCmd::Screenshot => self.screenshot(),
            TrayCmd::Screen(code) => self.set_screen(el, Choice::from_code(code)),
            TrayCmd::DisplaysChanged => self.displays_changed(el),
            TrayCmd::Language(code) => {
                let choice = lang::choice_from_code(code);
                lang::set(choice);
                self.cli.saved_lang = choice;
                if let Some(core) = &mut self.core {
                    core.language_changed();
                }
                self.save_settings();
            }
            TrayCmd::Autostart => {
                let on = !settings::autostart_enabled();
                let result = settings::set_autostart(on);
                if let Some(core) = &mut self.core {
                    let text = match result {
                        Ok(()) if on => core.hud.t(Msg::AutostartOn).to_string(),
                        Ok(()) => core.hud.t(Msg::AutostartOff).to_string(),
                        Err(e) => e,
                    };
                    core.hud.say(text);
                }
            }
            _ => {
                if let Some(core) = &mut self.core {
                    match cmd {
                        TrayCmd::Labels => core.hud.cycle_labels(),
                        TrayCmd::Panel => {
                            core.hud.panel = !core.hud.panel;
                            let text = core.hud.t(if core.hud.panel { Msg::PanelOn } else { Msg::PanelOff });
                            core.hud.say(text.to_string());
                        }
                        TrayCmd::TimeOfDay => core.cycle_time(),
                        TrayCmd::Demo => {
                            let on = !core.is_demo();
                            core.set_demo(on);
                        }
                        _ => {}
                    }
                }
                if matches!(cmd, TrayCmd::Labels | TrayCmd::Panel | TrayCmd::TimeOfDay) {
                    self.save_settings();
                }
            }
        }
        self.sync_flags();
    }

    fn screenshot(&mut self) {
        let Some(core) = &mut self.core else { return };
        let path = pictures_path();
        // Bildirimler ve imleç kartı görüntüye girmesin diye kare yeniden çizilir.
        let (w, h, img) = core.shot();
        let text = match gfx::renderer::save_png(&path, w, h, &img) {
            Ok(()) => lang::fill(core.hud.t(Msg::Saved), &[&path.display().to_string()]),
            Err(e) => lang::fill(core.hud.t(Msg::NotSaved), &[&e.to_string()]),
        };
        core.hud.say(text);
    }

    /// İki kare arasındaki hedef süre; sıfır ise ekranın tazeleme hızına bırakılır.
    fn interval(&self) -> Duration {
        if self.hidden {
            return Duration::from_millis(200);
        }
        if self.mode == Mode::Wallpaper {
            if self.covered && !self.cli.no_throttle {
                return Duration::from_millis(500);
            }
            return Duration::from_secs_f64(1.0 / self.cli.fps.unwrap_or(30) as f64);
        }
        match self.cli.fps {
            Some(f) => Duration::from_secs_f64(1.0 / f as f64),
            None => Duration::ZERO,
        }
    }

    /// Kare sınırı ekran yenilemesine kilitlenebiliyorsa kaç yenilemede bir kare çizileceği ve bir
    /// karenin süresi (sn). Sınır yoksa (ekranın kendi hızı), pencere gizliyse, masaüstü kaplıyken
    /// ya da sayaç yanıt vermiyorsa `None`: kareleri zamanlayıcı başlatır.
    fn refresh_step(&mut self, interval: Duration, now: Instant) -> Option<(u32, f32)> {
        let wanted = !(interval.is_zero() || self.hidden || self.cli.timer_pacing || interval > Duration::from_millis(120) || self.win.is_none());
        if wanted && self.ticker.is_none() && !self.ticker_tried {
            self.ticker_tried = true;
            let proxy = self.proxy.clone();
            self.ticker = sys::vsync::Ticker::spawn(move || {
                let _ = proxy.send_event(UserEvent::Vsync);
            });
        }
        let ticker = self.ticker.as_ref()?;
        let step = if wanted { ticker.hz().and_then(|hz| sys::vsync::divisor(hz, 1.0 / interval.as_secs_f32()).map(|k| (k, k as f32 / hz))) } else { None };
        // Sayaç yanıt vermezken de çalışır bırakılır: düzeldiğini ancak böyle anlar.
        ticker.set_step(step.map(|s| s.0).unwrap_or(0));
        if !ticker.healthy() || now < self.vsync_hold {
            return None;
        }
        step
    }

    /// Duvar kâğıdı modunda pencere fare almaz: imleç ve tıklamalar yoklanır.
    fn poll_desktop_input(&mut self, now: Instant) {
        let Some(win) = &self.win else { return };
        let (hwnd, rect) = (win.hwnd, win.rect);
        if now.duration_since(self.check_t) > Duration::from_millis(1000) {
            self.check_t = now;
            self.covered = wallpaper::desktop_covered(hwnd as _, &win.parts);
        }
        let Some(core) = &mut self.core else { return };
        let pos = wallpaper::cursor_on_desktop(hwnd as _).filter(|p| p.0 >= 0 && p.1 >= 0 && p.0 < rect.2 && p.1 < rect.3);
        core.cursor = pos.map(|p| (p.0 as f32, p.1 as f32));
        if let Some((x, y)) = self.left_tap.update(wallpaper::left_button_down(), pos, now) {
            core.click(x as f32, y as f32, false);
        }
        // Sağ tık masaüstünün kendi menüsünü açar; bu modda balıkları orta tık ürkütür.
        if let Some((x, y)) = self.middle_tap.update(wallpaper::middle_button_down(), pos, now) {
            core.click(x as f32, y as f32, true);
        }
    }

    /// Ekran kartı aygıtı kaybolunca (sürücü sıfırlanması ya da güncellemesi) her şeyi yeniden
    /// kurmak yerine uygulama aynı kipte yeniden başlatılır. Art arda olursa vazgeçilir.
    fn relaunch(&mut self, el: &ActiveEventLoop) {
        let previous: u32 = std::env::var("PC_AQUARIUM_RELAUNCH").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
        let count = if self.started.elapsed() > Duration::from_secs(60) { 1 } else { previous + 1 };
        if count > 3 {
            self.failed = Some(sys::tr("Ekran kartı art arda yanıt vermedi; akvaryum kapatıldı.", "The graphics card kept failing; the aquarium was closed.").to_string());
        } else if let Ok(exe) = std::env::current_exe() {
            let mut args: Vec<String> = std::env::args().skip(1).filter(|a| !matches!(a.to_lowercase().as_str(), "--wallpaper" | "-w" | "--fullscreen" | "-f" | "--window" | "--selftest-device-lost")).collect();
            match self.mode {
                Mode::Wallpaper => args.push("--wallpaper".to_string()),
                Mode::Fullscreen => args.push("--fullscreen".to_string()),
                Mode::Window | Mode::Saver => {}
            }
            note!("ekran kartı aygıtı kayboldu; akvaryum yeniden başlatılıyor ({}. deneme)", "graphics device lost; restarting the aquarium (attempt {})", count);
            let _ = std::process::Command::new(exe).args(&args).env("PC_AQUARIUM_RELAUNCH", count.to_string()).spawn();
        }
        el.exit();
    }

    fn frame(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        let mut dt = now.duration_since(self.last).as_secs_f32();
        self.last = now;
        // Kareler yenilemeye kilitliyken ekranda eşit aralıklarla görünür; ölçülen süredeki küçük
        // oynamalar (iş parçacığının uyanma gecikmesi) harekete yansımasın.
        if let Some(step) = self.locked {
            if (dt - step).abs() < step * 0.25 {
                dt = step;
            }
        }
        if let Some(core) = &self.core {
            // Aygıt kaybı ya bildirilir ya da her karede hata olarak görünür (20 kare üst üste).
            let errors = core.gpu.errors.load(Ordering::Relaxed);
            self.error_streak = if errors != self.errors_seen { self.error_streak + 1 } else { 0 };
            self.errors_seen = errors;
            if core.gpu.lost.load(Ordering::Relaxed) || self.error_streak >= 20 {
                self.relaunch(el);
                return;
            }
            if self.cli.selftest_lost && !self.selftest_done && self.started.elapsed() > Duration::from_secs(3) {
                // Öz sınama: aygıtı bilerek yok et; uygulama kendini yeniden başlatmalı.
                self.selftest_done = true;
                core.gpu.device.destroy();
            }
        }
        let mut marks = [now; 6];
        if self.mode == Mode::Wallpaper {
            self.poll_desktop_input(now);
        }
        marks[1] = Instant::now();
        let (Some(win), Some(core)) = (&self.win, &mut self.core) else { return };
        core.tick(dt);
        marks[2] = Instant::now();
        if self.hidden || win.config.width < 2 || win.config.height < 2 {
            return;
        }
        match win.surface.get_current_texture() {
            Ok(frame) => {
                marks[3] = Instant::now();
                let view = frame.texture.create_view(&wgpu::TextureViewDescriptor { format: Some(win.view_format), ..Default::default() });
                core.render(&view);
                marks[4] = Instant::now();
                frame.present();
                marks[5] = Instant::now();
                self.frames += 1;
                self.fps_n += 1;
                if self.cli.exit_after.is_some() {
                    // Tanılama: karenin sunulduğu an ile bileştiricinin bildirdiği son yenileme anı.
                    if let Some(t) = sys::vsync::timing() {
                        self.pace.push((sys::vsync::qpc(), t.vblank));
                    }
                    // Tanılama: uzun süren kare hangi aşamada oyalandı?
                    let since = now.duration_since(self.started).as_secs_f32();
                    if since > 3.0 && marks[5].duration_since(now) > Duration::from_millis(14) && self.slow_frames.len() < 12 {
                        let mut parts = [0.0f32; 5];
                        for (i, part) in parts.iter_mut().enumerate() {
                            *part = marks[i + 1].duration_since(marks[i]).as_secs_f32() * 1000.0;
                        }
                        self.slow_frames.push((since, parts));
                    }
                }
            }
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => win.surface.configure(&core.gpu.device, &win.config),
            Err(wgpu::SurfaceError::OutOfMemory) => {
                self.failed = Some(sys::tr("Ekran kartının belleği yetmedi.", "The graphics card ran out of memory.").to_string());
                el.exit();
            }
            Err(_) => {}
        }

        // Saniyede bir: kare hızını ölç; ekran kartı yetişemiyorsa sahneyi küçült.
        let span = now.duration_since(self.fps_t).as_secs_f32();
        if span >= 1.0 {
            self.fps = self.fps_n as f32 / span;
            self.fps_n = 0;
            self.fps_t = now;
            let target = match (self.mode, self.cli.fps) {
                (Mode::Wallpaper, f) => f.unwrap_or(30) as f32,
                (_, Some(f)) => f as f32,
                _ => win.window.current_monitor().and_then(|m| m.refresh_rate_millihertz()).map(|r| r as f32 / 1000.0).unwrap_or(60.0).min(60.0),
            };
            // Yenilemeye kilitliyken gerçek hız sınırın biraz altında olabilir (144 Hz ekranda 28,8).
            let target = self.locked.map(|s| 1.0 / s).unwrap_or(target);
            let settled = now.duration_since(self.started).as_secs_f32() > 4.0;
            if settled && !self.covered && self.fps < target * 0.78 {
                self.slow += 1;
            } else {
                self.slow = 0;
            }
            if self.slow >= 3 && self.cli.opts.scale.is_none() && core.render_scale > 0.55 && !core.frozen {
                let k = (core.render_scale * 0.82).max(0.5);
                note!("kare hızı düşük ({:.0}/sn): çizim ölçeği {:.2} -> {:.2}", "low frame rate ({:.0}/s): render scale {:.2} -> {:.2}", self.fps, core.render_scale, k);
                core.set_render_scale(k);
                self.slow = 0;
            }
        }
    }

    /// Duvar kâğıdı öz sınaması: Windows'un masaüstü katmanında gösterdiği görüntü, bizim
    /// çizdiğimiz kareyle aynı mı? (Görüntü saklanmaz; yalnızca eşleşme oranı yazılır.)
    fn selftest(&mut self) {
        let t = self.started.elapsed().as_secs_f32();
        let (Some(win), Some(core)) = (&self.win, &mut self.core) else { return };
        if t > 4.0 && !core.frozen && !self.selftest_done {
            core.frozen = true;
            core.hud.help = 0.0;
        }
        if t > 5.2 && !self.selftest_done {
            self.selftest_done = true;
            let (w, h, mine) = core.shot();
            self.last_frame = Some(mine.clone());
            match wallpaper::capture_region(wallpaper::root_of(win.hwnd as _), win.rect) {
                Some((cw, ch, theirs)) if cw == w && ch == h => {
                    let (mut total, mut close, mut sum) = (0u32, 0u32, 0u64);
                    for gy in 0..27 {
                        for gx in 0..48 {
                            let (x, y) = ((gx * w + w / 2) / 48, (gy * h + h / 2) / 27);
                            let i = ((y * w + x) * 4) as usize;
                            let d = (0..3).map(|c| (mine[i + c] as i32 - theirs[i + c] as i32).unsigned_abs()).max().unwrap_or(255);
                            total += 1;
                            sum += d as u64;
                            if d <= 18 {
                                close += 1;
                            }
                        }
                    }
                    tell!(
                        "ÖZ SINAMA: {}/{} nokta eşleşti (ortalama fark {:.1}/255) | {}x{} | {} kare | {:.0} kare/sn",
                        "SELF-TEST: {}/{} points match (mean difference {:.1}/255) | {}x{} | {} frames | {:.0} fps",
                        close,
                        total,
                        sum as f32 / total as f32,
                        w,
                        h,
                        self.frames,
                        self.fps
                    );
                }
                Some((cw, ch, _)) => tell!("ÖZ SINAMA: boyut uyuşmadı: pencere {}x{}, yakalanan {}x{}", "SELF-TEST: size mismatch: window {}x{}, captured {}x{}", w, h, cw, ch),
                None => tell!("ÖZ SINAMA: masaüstü katmanı yakalanamadı", "SELF-TEST: could not capture the desktop layer"),
            }
            // İkinci aşama: uygulama açıkken pencere kipine dön; masaüstü eski hâline gelmeli.
            core.frozen = false;
            self.want = Some(Mode::Window);
            self.switch_at = Some(Instant::now());
        }
    }

    fn selftest_after_switch(&mut self, el: &ActiveEventLoop) {
        let Some(t0) = self.switch_at else { return };
        if t0.elapsed() < Duration::from_millis(2500) || self.mode == Mode::Wallpaper {
            return;
        }
        self.switch_at = None;
        if let Some((root, region, before)) = &self.before {
            match wallpaper::capture_region(*root as _, *region) {
                Some((_, _, after)) if after.len() == before.len() => {
                    let n = before.len() / 4;
                    let same = (0..n).filter(|i| (0..3).all(|c| (before[i * 4 + c] as i32 - after[i * 4 + c] as i32).abs() <= 8)).count();
                    tell!(
                        "ÖZ SINAMA: pencere kipine dönünce masaüstünün %{:.1}'i eski görüntüsüyle aynı (kip {:?})",
                        "SELF-TEST: after switching back to a window, {:.1}% of the desktop matches its old image (mode {:?})",
                        same as f32 * 100.0 / n.max(1) as f32,
                        self.mode
                    );
                }
                _ => tell!("ÖZ SINAMA: pencere kipine dönünce masaüstü yakalanamadı", "SELF-TEST: could not capture the desktop after switching back"),
            }
        }
        el.exit();
    }

    /// Tanılama: kareler eşit aralıklarla mı sunuldu?
    fn report_pacing(&self) {
        let Some(t) = sys::vsync::timing() else { return };
        let ticks = sys::vsync::qpc_frequency() as f64;
        // Açılışın ilk üç saniyesi sayılmaz (dokular yüklenirken kareler gecikir).
        let Some(first) = self.pace.first().map(|p| p.0) else { return };
        let pace: Vec<(i64, i64)> = self.pace.iter().copied().filter(|p| (p.0 - first) as f64 / ticks >= 3.0).collect();
        if pace.len() < 20 {
            return;
        }
        let ms = 1000.0 / ticks;
        let period = t.period as f64;
        // Art arda iki karenin sunulması arasındaki süre.
        let mut gaps: Vec<f64> = pace.windows(2).map(|w| (w[1].0 - w[0].0) as f64 * ms).collect();
        gaps.sort_by(|a, b| a.total_cmp(b));
        let pick = |q: f64| gaps[((gaps.len() - 1) as f64 * q) as usize];
        let mean = gaps.iter().sum::<f64>() / gaps.len() as f64;
        let spread = (gaps.iter().map(|g| (g - mean) * (g - mean)).sum::<f64>() / gaps.len() as f64).sqrt();
        // Bileştiricinin art arda iki karemiz sırasında bildirdiği yenileme anları kaç yenileme aralıklı?
        let mut steps = [0u32; 5];
        for w in pace.windows(2) {
            steps[(((w[1].1 - w[0].1) as f64 / period).round() as i64).clamp(0, 4) as usize] += 1;
        }
        // Karenin, bildirilen yenileme anına göre sunulduğu an.
        let (lo, hi) = pace.iter().fold((f64::MAX, f64::MIN), |m, p| {
            let d = (p.0 - p.1) as f64 * ms;
            (m.0.min(d), m.1.max(d))
        });
        tell!(
            "ZAMANLAMA: ekran {:.2} Hz | yenilemeye kilitli {} kare, zamanlayıcıyla {} kare | kareler arası süre en az {:.1} / ortanca {:.1} / %99 {:.1} / en çok {:.1} ms, sapma {:.2} ms | bileştirici adımı (yenileme): 0×{} 1×{} 2×{} 3×{} 4+×{} | sunum anı yenilemeye göre {:.1}..{:.1} ms",
            "PACING: display {:.2} Hz | {} frames locked to the refresh, {} by timer | time between frames min {:.1} / median {:.1} / p99 {:.1} / max {:.1} ms, deviation {:.2} ms | compositor step (refreshes): 0x{} 1x{} 2x{} 3x{} 4+x{} | submit time relative to the refresh {:.1}..{:.1} ms",
            t.hz,
            self.paced.0,
            self.paced.1,
            pick(0.0),
            pick(0.5),
            pick(0.99),
            pick(1.0),
            spread,
            steps[0],
            steps[1],
            steps[2],
            steps[3],
            steps[4],
            lo,
            hi
        );
        if let Some(core) = &self.core {
            if core.painter.reloads > 0 {
                tell!("YAZI TİPİ: arka planda {} kez yeniden yüklendi", "FONTS: reloaded in the background {} times", core.painter.reloads);
            }
        }
        for (at, p) in &self.slow_frames {
            tell!(
                "UZUN KARE: {:.1}. sn | masaüstü yoklaması {:.1} ms, benzetim {:.1} ms, yüzey alma {:.1} ms, çizim {:.1} ms, sunma {:.1} ms",
                "SLOW FRAME: at {:.1} s | desktop poll {:.1} ms, simulation {:.1} ms, acquire {:.1} ms, render {:.1} ms, present {:.1} ms",
                at,
                p[0],
                p[1],
                p[2],
                p[3],
                p[4]
            );
        }
        if std::env::var_os("PC_AQUARIUM_PACE_RAW").is_some() {
            for w in pace.windows(2).take(24) {
                eprintln!(
                    "PACE-RAW dt {:6.2} ms | since vblank {:8.2} ms | vblank step {:6.3} refreshes",
                    (w[1].0 - w[0].0) as f64 * ms,
                    (w[1].0 - w[1].1) as f64 * ms,
                    (w[1].1 - w[0].1) as f64 / period
                );
            }
        }
    }

    fn report(&mut self) {
        if self.reported {
            return;
        }
        self.reported = true;
        self.report_pacing();
        let secs = self.started.elapsed().as_secs_f32();
        if let Some(core) = &self.core {
            let (iw, ih) = core.renderer.size();
            let (ow, oh) = core.out_size();
            tell!(
                "ÖZET: kip {:?} | {} kare / {:.1} sn = {:.1} kare/sn (son ölçüm {:.0}) | pencere {}x{}, sahne {}x{} (ölçek {:.2}) | {} balık, {} baloncuk | {} süreç, {} bağlantı",
                "SUMMARY: mode {:?} | {} frames / {:.1} s = {:.1} fps (last {:.0}) | window {}x{}, scene {}x{} (scale {:.2}) | {} fish, {} bubbles | {} processes, {} connections",
                self.mode,
                self.frames,
                secs,
                self.frames as f32 / secs.max(0.01),
                self.fps,
                ow,
                oh,
                iw,
                ih,
                core.render_scale,
                core.world.fish.len(),
                core.world.bubbles.len(),
                core.world.snapshot.proc_count,
                core.world.snapshot.conn_count
            );
        }
    }
}

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.win.is_some() {
            return;
        }
        let mode = self.mode;
        if let Err(e) = self.open(el, mode) {
            // Duvar kâğıdı olarak açılamadıysa pencere olarak dene.
            let retry = if mode == Mode::Wallpaper && !self.cli.selftest { self.open(el, Mode::Window) } else { Err(e.clone()) };
            match retry {
                Ok(()) => {
                    if let Some(core) = &mut self.core {
                        core.hud.say(e);
                    }
                }
                Err(e2) => {
                    self.failed = Some(e2);
                    el.exit();
                    return;
                }
            }
        }
        if self.mode != Mode::Saver && self.tray.is_none() {
            let proxy = self.proxy.clone();
            self.tray = Tray::spawn(
                self.tray_flags.clone(),
                Box::new(move |cmd| {
                    let _ = proxy.send_event(UserEvent::Tray(cmd));
                }),
            );
        }
        self.last = Instant::now();
        self.next = self.last;
    }

    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        match event {
            UserEvent::Tray(cmd) => self.command(el, cmd),
            UserEvent::Vsync => {
                if let Some(t) = &self.ticker {
                    t.ack();
                }
                self.tick_due = true;
            }
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if self.win.as_ref().map(|w| w.window.id()) != Some(id) {
            return;
        }
        let saver = self.mode == Mode::Saver;
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::Resized(size) => {
                if let (Some(win), Some(core)) = (&mut self.win, &mut self.core) {
                    self.hidden = size.width < 2 || size.height < 2;
                    if !self.hidden && (size.width, size.height) != (win.config.width, win.config.height) {
                        win.config.width = size.width;
                        win.config.height = size.height;
                        win.surface.configure(&core.gpu.device, &win.config);
                        if self.cli.opts.scale.is_none() {
                            core.render_scale = app::default_scale(size.width, size.height);
                        }
                        core.resize(size.width, size.height);
                    }
                }
            }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => {
                if let (Some(core), None) = (&mut self.core, self.cli.opts.ui_scale) {
                    core.ui_scale = (scale_factor as f32).clamp(0.75, 4.0);
                }
            }
            WindowEvent::Occluded(occluded) => self.hidden = occluded,
            WindowEvent::CursorMoved { position, .. } => {
                if saver {
                    // Ekran koruyucu: fare belirgin biçimde oynarsa kapan.
                    let o = *self.saver_origin.get_or_insert((position.x, position.y));
                    if (position.x - o.0).abs() + (position.y - o.1).abs() > 24.0 && self.started.elapsed() > Duration::from_millis(800) {
                        note!("ekran koruyucu: fare oynadı, kapanıyor ({:.1} sn)", "screensaver: the mouse moved, closing ({:.1} s)", self.started.elapsed().as_secs_f32());
                        el.exit();
                    }
                } else if let Some(core) = &mut self.core {
                    core.cursor = Some((position.x as f32, position.y as f32));
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(core) = &mut self.core {
                    core.cursor = None;
                }
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
                if saver {
                    note!("ekran koruyucu: fareye basıldı, kapanıyor", "screensaver: a mouse button was pressed, closing");
                    el.exit();
                } else if let Some(core) = &mut self.core {
                    if let Some((x, y)) = core.cursor {
                        match button {
                            MouseButton::Left => core.click(x, y, false),
                            MouseButton::Right | MouseButton::Middle => core.click(x, y, true),
                            _ => {}
                        }
                    }
                }
            }
            // Pencere odağı alırken basılı duran tuşlar için üretilen yapay olaylar sayılmaz.
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed && !event.repeat => {
                if saver {
                    note!("ekran koruyucu: tuşa basıldı, kapanıyor", "screensaver: a key was pressed, closing");
                    el.exit();
                    return;
                }
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => {
                        if self.mode == Mode::Fullscreen {
                            self.want = Some(Mode::Window);
                        } else {
                            el.exit();
                        }
                    }
                    Key::Named(NamedKey::F11) => self.command(el, TrayCmd::Fullscreen),
                    Key::Named(NamedKey::F12) => self.command(el, TrayCmd::Screenshot),
                    Key::Named(NamedKey::F1) => {
                        if let Some(core) = &mut self.core {
                            core.hud.help = 14.0;
                        }
                    }
                    Key::Character(c) => match c.to_lowercase().as_str() {
                        "l" => self.command(el, TrayCmd::Labels),
                        "h" => self.command(el, TrayCmd::Panel),
                        "t" => self.command(el, TrayCmd::TimeOfDay),
                        "d" => self.command(el, TrayCmd::Demo),
                        "w" => self.command(el, TrayCmd::ToggleWallpaper),
                        "f" => self.command(el, TrayCmd::Fullscreen),
                        "s" => self.command(el, TrayCmd::Screenshot),
                        // Ekran: 1, 2, …, hepsi sırasıyla.
                        "m" => {
                            let count = sys::screens::list().len();
                            let mut next = self.screen.next(count);
                            // Tam ekran pencere tek ekrandadır: "hepsi" adımı atlanır.
                            if self.mode == Mode::Fullscreen && next == Choice::All {
                                next = next.next(count);
                            }
                            self.command(el, TrayCmd::Screen(next.code()));
                        }
                        // Dil: sıradaki dile geçer (Windows'un diline dönüş simge menüsündedir).
                        "g" => self.command(el, TrayCmd::Language(lang::current().next().index() as u8 + 1)),
                        "q" => el.exit(),
                        "?" => {
                            if let Some(core) = &mut self.core {
                                core.hud.help = 14.0;
                            }
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
            // Pencere boyutlandırılırken olay döngüsü durur; çizim buradan sürer.
            WindowEvent::RedrawRequested => self.frame(el),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        if let Some(mode) = self.want.take() {
            if mode != self.mode {
                self.switch(el, mode);
                self.sync_flags();
            }
        }
        if self.cli.selftest {
            self.selftest();
            self.selftest_after_switch(el);
        }
        if let Some(every) = self.cli.cycle_screens {
            // Tanılama: çalışırken ekran değiştirme (menüdeki seçimle aynı yol, ayar yazılmadan).
            let t = self.started.elapsed().as_secs_f32();
            if self.cycle_at == 0.0 {
                self.cycle_at = every;
            }
            if t >= self.cycle_at {
                self.cycle_at += every;
                let next = self.screen.next(sys::screens::list().len());
                let applied = self.apply_screen(el, next);
                self.sync_flags();
                let (rect, size) = self.win.as_ref().map(|w| (w.rect, (w.config.width, w.config.height))).unwrap_or_default();
                tell!("EKRAN DEĞİŞTİ ({:.1}. sn): seçim {} | pencere {:?} | yüzey {}x{} | kip {:?}", "SCREEN CHANGED (at {:.1} s): choice {} | window {:?} | surface {}x{} | mode {:?}", t, applied.to_text(), rect, size.0, size.1, self.mode);
            }
        }
        if let Some(limit) = self.cli.exit_after {
            if self.started.elapsed().as_secs_f32() >= limit {
                self.report();
                el.exit();
                return;
            }
        }
        let now = Instant::now();
        let interval = self.interval();
        // Kare sınırı ekranın yenileme hızına uyuyorsa (60 Hz ekranda 30 kare gibi) kareleri
        // zamanlayıcı değil yenileme sayacı başlatır: her kare ekranda tam olarak aynı sayıda
        // yenileme boyunca kalır. Zamanlayıcı yenileme anlarına göre kaydığı için bazı kareler
        // bir, bazıları üç yenileme görünür ve yavaş süzülen büyük balıklar takılıyormuş gibi olur.
        if let Some((_, seconds)) = self.refresh_step(interval, now) {
            if !self.ticking {
                // Sayaca yeni geçildi: ilk haber gelene kadar süre tanınır.
                self.ticking = true;
                self.next = now + interval * 3;
            }
            // Haber gelmezse (bileştirici durduysa) süre dolunca yine çizilir ve bir süre
            // zamanlayıcıyla devam edilir.
            if self.tick_due || now >= self.next {
                if self.tick_due {
                    self.locked = Some(seconds);
                    self.paced.0 += 1;
                } else {
                    self.locked = None;
                    self.vsync_hold = now + Duration::from_secs(3);
                    self.paced.1 += 1;
                }
                self.tick_due = false;
                self.frame(el);
                self.next = now + interval * 3;
            }
            el.set_control_flow(ControlFlow::WaitUntil(self.next));
            return;
        }
        if self.ticking {
            self.ticking = false;
            self.next = self.next.min(now + interval);
        }
        self.locked = None;
        self.tick_due = false;
        if now >= self.next {
            if !interval.is_zero() {
                self.paced.1 += 1;
            }
            self.frame(el);
            // Geç kalındıysa arayı kapatmak için art arda kare çizilmez: ritim yeniden kurulur.
            self.next += interval;
            if self.next <= now {
                self.next = now + interval;
            }
        }
        el.set_control_flow(if interval.is_zero() { ControlFlow::Poll } else { ControlFlow::WaitUntil(self.next) });
    }

    fn exiting(&mut self, _el: &ActiveEventLoop) {
        self.tray = None;
        self.ticker = None;
        self.close_window();
    }
}

fn main() {
    let cli = match parse_args() {
        Ok(Some(cli)) => cli,
        Ok(None) => return,
        Err(e) => {
            eprintln!("{e}");
            message_box(&e, true);
            std::process::exit(2);
        }
    };
    let offscreen = if let Some(out) = &cli.gallery {
        Some(run_gallery(&cli, out))
    } else if let Some(scene) = &cli.reel {
        Some(run_reel(&cli, scene))
    } else {
        cli.shot.as_ref().map(|out| run_shot(&cli, out))
    };
    if let Some(result) = offscreen {
        if let Err(e) = result {
            note!("hata: {}", "error: {}", e);
            std::process::exit(1);
        }
        return;
    }

    let event_loop = match EventLoop::<UserEvent>::with_user_event().build() {
        Ok(l) => l,
        Err(e) => {
            let text = text2!("Pencere sistemi başlatılamadı: {}", "Could not start the window system: {}", e);
            eprintln!("{text}");
            message_box(&text, true);
            std::process::exit(1);
        }
    };
    let mut app = App::new(cli, event_loop.create_proxy());
    let run = event_loop.run_app(&mut app);
    let error = app.failed.take().or_else(|| run.err().map(|e| e.to_string()));
    // Çıkarken pencere ve simge kapanmış olsun.
    app.tray = None;
    app.close_window();
    if let Some((root, region, before)) = app.before.take() {
        // Öz sınama: akvaryum kalkınca masaüstü eski hâline döndü mü?
        let alike = |a: &[u8], b: &[u8]| -> f32 {
            if a.len() != b.len() || a.is_empty() {
                return -1.0;
            }
            let n = a.len() / 4;
            let same = (0..n).filter(|i| (0..3).all(|c| (a[i * 4 + c] as i32 - b[i * 4 + c] as i32).abs() <= 8)).count();
            same as f32 * 100.0 / n as f32
        };
        let mean = |a: &[u8]| -> (u32, u32, u32) {
            let n = (a.len() / 4).max(1) as u64;
            let mut s = [0u64; 3];
            for p in a.chunks_exact(4) {
                for c in 0..3 {
                    s[c] += p[c] as u64;
                }
            }
            ((s[0] / n) as u32, (s[1] / n) as u32, (s[2] / n) as u32)
        };
        let ours = app.last_frame.take().unwrap_or_default();
        for wait in [300u64, 1500, 3000] {
            std::thread::sleep(Duration::from_millis(wait));
            match wallpaper::capture_region(root as _, region) {
                Some((_, _, after)) => tell!(
                    "ÖZ SINAMA: çıkıştan sonra (+{} ms): eski masaüstüyle %{:.1}, akvaryumun son karesiyle %{:.1} aynı | ortalama renk önce {:?}, sonra {:?}",
                    "SELF-TEST: after exit (+{} ms): {:.1}% matches the old desktop, {:.1}% matches the aquarium's last frame | average colour before {:?}, after {:?}",
                    wait,
                    alike(&before, &after),
                    alike(&ours, &after),
                    mean(&before),
                    mean(&after)
                ),
                None => tell!("ÖZ SINAMA: çıkıştan sonra masaüstü yakalanamadı", "SELF-TEST: could not capture the desktop after exit"),
            }
        }
    }
    if let Some(e) = error {
        note!("hata: {}", "error: {}", e);
        message_box(&e, true);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Yardım metninin iki dili aynı seçenekleri, aynı sırayla anlatmalı.
    #[test]
    fn both_help_texts_list_the_same_options() {
        let options = |text: &str| -> Vec<String> { text.lines().filter_map(|l| l.split_whitespace().next()).filter(|w| w.starts_with("--") || *w == "/s").map(|w| w.to_string()).collect() };
        let (tr, en) = (options(USAGE_TR), options(USAGE_EN));
        assert!(tr.len() >= 12, "seçenekler bulunamadı: {tr:?}");
        assert_eq!(tr, en);
        assert_eq!(USAGE_TR.lines().count(), USAGE_EN.lines().count());
    }

    /// Duvar kâğıdı modunda yoklanan tuş: yalnızca kısa ve yerinde bir basış tık sayılır.
    #[test]
    fn a_short_still_press_is_a_tap_but_a_drag_or_a_hold_is_not() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut tap = Tap::default();
        // Kısa, yerinde tık: bırakıldığı yer verilir.
        assert_eq!(tap.update(true, Some((100, 100)), at(0)), None);
        assert_eq!(tap.update(true, Some((101, 100)), at(40)), None);
        assert_eq!(tap.update(false, Some((102, 101)), at(120)), Some((102, 101)));
        // Tuş bırakılmış dururken yeni bir tık üretilmez.
        assert_eq!(tap.update(false, Some((102, 101)), at(160)), None);
        // Sürükleme (simge taşıma, seçim dikdörtgeni).
        assert_eq!(tap.update(true, Some((100, 100)), at(1000)), None);
        assert_eq!(tap.update(false, Some((140, 100)), at(1100)), None);
        // Basılı tutma.
        assert_eq!(tap.update(true, Some((100, 100)), at(2000)), None);
        assert_eq!(tap.update(false, Some((100, 100)), at(2600)), None);
        // Başka bir pencerenin üstünde başlayan ya da orada biten basış.
        assert_eq!(tap.update(true, None, at(3000)), None);
        assert_eq!(tap.update(false, Some((100, 100)), at(3100)), None);
        assert_eq!(tap.update(true, Some((100, 100)), at(4000)), None);
        assert_eq!(tap.update(false, None, at(4100)), None);
    }
}
