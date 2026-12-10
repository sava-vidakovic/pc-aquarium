//! Çalışan programların örneklenmesi: ad, bellek, işlemci, bağlantılar.
//!
//! Aynı programın bütün süreçleri tek balıkta toplanır (Chrome'un onlarca süreci tek balinadır);
//! Windows'un hizmet barındırıcıları (svchost) ise tek tek sürü üyesi olur.

use super::geo::Geo;
use crate::lang::{Lang, Msg};
use super::{Category, ProcEntry, Snapshot};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use std::time::Duration;
use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

/// Tek başına yüzen balık sayısının üst sınırı; gerisi sürüye katılır.
pub const MAX_SOLO: usize = 48;
pub const MAX_SCHOOL: usize = 90;

/// Tanınmayan bir programın tek başına yüzmesi için gereken en az bellek (MB). Bunun altındaki
/// yardımcılar kitaplıklarını yükleyip beklemektedir; sürüye katılırlar.
const SOLO_MIN_MB: f32 = 1.0;

/// Program adından (küçük harf, uzantısız) tür ailesini çıkarır.
pub fn categorize(n: &str) -> Category {
    const BROWSER: &[&str] = &["chrome", "msedge", "firefox", "opera", "opera_gx", "brave", "vivaldi", "arc", "iexplore", "chromium", "zen", "librewolf", "browser", "msedgewebview2", "waterfox", "thorium", "tor"];
    const SECURITY: &[&str] = &[
        "msmpeng", "nissrv", "mpdefendercoreservice", "securityhealthservice", "securityhealthsystray", "smartscreen", "sgrmbroker", "mssense", "sensendr", "avp", "avpui", "avgsvc", "avgui", "avastsvc", "avastui", "bdservicehost", "bdagent",
        "ekrn", "egui", "mbam", "mbamservice", "mcshield", "nortonsecurity", "sophosui", "wrsa", "msseces", "360tray",
    ];
    const DEV: &[&str] = &[
        "code", "devenv", "idea64", "pycharm64", "clion64", "rider64", "webstorm64", "goland64", "rustrover64", "studio64", "phpstorm64", "datagrip64", "cargo", "rustc", "rust-analyzer", "node", "python", "pythonw", "python3", "java", "javaw",
        "dotnet", "git", "bash", "sh", "powershell", "pwsh", "cmd", "conhost", "windowsterminal", "openconsole", "wsl", "wslhost", "wslservice", "vmmem", "vmmemwsl", "vmwp", "docker", "dockerd", "com.docker.backend", "docker desktop",
        "cursor", "windsurf", "zed", "sublime_text", "notepad++", "gh", "msbuild", "cl", "link", "clang", "gcc", "go", "deno", "bun", "php", "ruby", "perl", "postgres", "pg_ctl", "mysqld", "redis-server", "mongod", "sqlservr", "nginx",
        "httpd", "vbcscompiler", "servicehub.host.dotnet.x64", "ollama", "codex", "electron", "gitkraken", "postman", "insomnia", "pgadmin4", "dbeaver", "alacritty", "wezterm-gui", "nvim", "vim", "uv", "uvx", "pip", "npm", "pnpm", "yarn", "odoo-bin", "ngrok", "mcp-for-blender", "wsl-pro-service",
    ];
    const CHAT: &[&str] = &["discord", "slack", "teams", "ms-teams", "msteams", "telegram", "whatsapp", "whatsapp.root", "signal", "skype", "zoom", "thunderbird", "outlook", "olk", "element", "viber", "wechat", "line", "messenger", "hxoutlook", "mailspring", "chatgpt", "copilot", "copilotapp", "copilotapphost", "copilot-runtime", "lm studio", "perplexity", "gemini"];
    const MEDIA: &[&str] = &[
        "spotify", "vlc", "wmplayer", "mpc-hc64", "mpc-be64", "mpv", "itunes", "applemusic", "musicbee", "foobar2000", "obs64", "steam", "steamwebhelper", "steamservice", "epicgameslauncher", "epicwebhelper", "battle.net", "riotclientservices",
        "riotclientux", "leagueclient", "leagueclientux", "valorant", "gamebar", "gamebarftserver", "xboxpcapp", "xboxpcappft", "gamingservices", "video.ui", "microsoft.media.player", "netflix", "tidal", "deezer", "potplayermini64", "kmplayer",
        "audiodg", "origin", "eadesktop", "ubisoftconnect", "upc", "galaxyclient", "streamlabs obs", "twitch", "audacity", "winamp",
    ];
    const OFFICE: &[&str] = &[
        "winword", "excel", "powerpnt", "onenote", "msaccess", "mspub", "visio", "acrobat", "acrord32", "foxitpdfreader", "sumatrapdf", "notepad", "wordpad", "soffice", "soffice.bin", "onedrive", "dropbox", "googledrivefs", "notion", "obsidian",
        "evernote", "calculatorapp", "mspaint", "snippingtool", "microsoft.notes", "todo", "officeclicktorun", "msoia", "sdxhelper", "filecoauth", "onenotem", "wps", "et", "wpp", "typora", "logseq", "anki", "calibre",
    ];
    const CORE: &[&str] = &["system", "registry", "memory compression", "memcompression", "explorer", "lsass", "services", "csrss", "wininit", "winlogon", "smss", "secure system", "lsaiso"];
    const GRAPHICS: &[&str] = &[
        "dwm", "nvcontainer", "nvdisplay.container", "nvidia share", "nvidia overlay", "nvidia web helper", "nvsphelper64", "nvidia app", "amdrsserv", "radeonsoftware", "amdrssrcext", "atieclxx", "atiesrxx", "amdow", "amdfendrsr", "igfxem", "igfxcuiservice",
        "blender", "photoshop", "illustrator", "afterfx", "adobe premiere pro", "gimp-2.10", "gimp-3", "gimp", "krita", "figma", "paintdotnet", "unity", "unrealeditor", "resolve", "inkscape", "lightroom", "substance 3d painter", "houdini", "maya", "3dsmax",
        "clipstudiopaint", "aseprite", "godot",
    ];
    let has = |list: &[&str]| list.contains(&n);
    if n == "svchost" {
        Category::SystemHost
    } else if has(BROWSER) {
        Category::Browser
    } else if has(SECURITY) {
        Category::Security
    } else if has(GRAPHICS) {
        Category::Graphics
    } else if has(DEV) {
        Category::Dev
    } else if has(CHAT) {
        Category::Chat
    } else if has(MEDIA) {
        Category::Media
    } else if has(OFFICE) {
        Category::Office
    } else if has(CORE) {
        Category::Core
    } else {
        Category::Other
    }
}

/// Bilinen programların okunaklı adı: (Türkçe, İngilizce).
/// Bir programın okunaklı adı: ya her dilde aynıdır ya da çeviri tablosundan gelir.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Name {
    Fixed(&'static str),
    Text(Msg),
}

impl Name {
    pub fn get(self, lang: Lang) -> &'static str {
        match self {
            Name::Fixed(s) => s,
            Name::Text(m) => crate::lang::in_lang(m, lang),
        }
    }
}

pub fn friendly(n: &str) -> Option<Name> {
    let both = |s: &'static str| Some(Name::Fixed(s));
    let text = |m: Msg| Some(Name::Text(m));
    match n {
        "chrome" => both("Google Chrome"),
        "msedge" => both("Microsoft Edge"),
        "firefox" => both("Firefox"),
        "opera" | "opera_gx" => both("Opera"),
        "brave" => both("Brave"),
        "vivaldi" => both("Vivaldi"),
        "msedgewebview2" => both("Edge WebView2"),
        "msmpeng" | "mpdefendercoreservice" => both("Windows Defender"),
        "nissrv" => text(Msg::ProgDefenderNetwork),
        "securityhealthservice" | "securityhealthsystray" => text(Msg::ProgWindowsSecurity),
        "smartscreen" => both("SmartScreen"),
        "explorer" => text(Msg::ProgExplorer),
        "dwm" => text(Msg::ProgWindowManager),
        "system" => text(Msg::ProgKernel),
        "registry" => text(Msg::ProgRegistry),
        "memory compression" | "memcompression" => text(Msg::ProgMemoryCompression),
        "lsass" => text(Msg::ProgAuthentication),
        "services" => text(Msg::ProgServiceControl),
        "csrss" => text(Msg::ProgSubsystem),
        "winlogon" => text(Msg::ProgLogon),
        "audiodg" => text(Msg::ProgAudioEngine),
        "searchhost" | "searchindexer" => text(Msg::ProgSearch),
        "taskmgr" => text(Msg::ProgTaskManager),
        "code" => both("Visual Studio Code"),
        "devenv" => both("Visual Studio"),
        "windowsterminal" => both("Windows Terminal"),
        "powershell" | "pwsh" => both("PowerShell"),
        "cmd" => text(Msg::ProgCommandPrompt),
        "conhost" | "openconsole" => text(Msg::ProgConsoleHost),
        "node" => both("Node.js"),
        "python" | "pythonw" | "python3" => both("Python"),
        "java" | "javaw" => both("Java"),
        "vmmem" | "vmmemwsl" => text(Msg::ProgVirtualMachine),
        "docker desktop" | "com.docker.backend" | "dockerd" => both("Docker"),
        "chatgpt" => both("ChatGPT"),
        "copilotapp" | "copilot" => both("Copilot"),
        "lm studio" => both("LM Studio"),
        "anydesk" => both("AnyDesk"),
        "postgres" => both("PostgreSQL"),
        "cursor" => both("Cursor"),
        "discord" => both("Discord"),
        "slack" => both("Slack"),
        "teams" | "ms-teams" | "msteams" => both("Microsoft Teams"),
        "telegram" => both("Telegram"),
        "whatsapp" | "whatsapp.root" => both("WhatsApp"),
        "zoom" => both("Zoom"),
        "outlook" | "olk" | "hxoutlook" => both("Outlook"),
        "thunderbird" => both("Thunderbird"),
        "spotify" => both("Spotify"),
        "steam" | "steamwebhelper" | "steamservice" => both("Steam"),
        "vlc" => both("VLC"),
        "obs64" => both("OBS Studio"),
        "winword" => both("Word"),
        "excel" => both("Excel"),
        "powerpnt" => both("PowerPoint"),
        "onenote" => both("OneNote"),
        "onedrive" => both("OneDrive"),
        "notepad" => text(Msg::ProgNotepad),
        "mspaint" => both("Paint"),
        "blender" => both("Blender"),
        "photoshop" => both("Photoshop"),
        "pc-aquarium" => text(Msg::ProgThisApp),
        _ => None,
    }
}

/// "chrome.exe" → "chrome"
pub fn stem(name: &str) -> String {
    let lower = name.to_lowercase();
    lower.strip_suffix(".exe").map(|s| s.to_string()).unwrap_or(lower)
}

/// svchost komut satırından hizmetin adını çıkarır: `-s Hizmet`, yoksa `-k grup`.
fn service_from_cmd(cmd: &[OsString]) -> String {
    let args: Vec<String> = cmd.iter().map(|a| a.to_string_lossy().to_string()).collect();
    for flag in ["-s", "-k"] {
        if let Some(i) = args.iter().position(|a| a.eq_ignore_ascii_case(flag)) {
            if let Some(v) = args.get(i + 1) {
                return v.clone();
            }
        }
    }
    String::new()
}

#[derive(Default)]
struct Group {
    name: String,
    mem: u64,
    cpu: f32,
    procs: u32,
    top_pid: u32,
    top_mem: u64,
    pids: Vec<u32>,
}

pub struct Sampler {
    sys: System,
    geo: Option<Geo>,
    cores: f32,
    prev_conns: HashSet<u64>,
    first: bool,
    /// İlk ölçümde çalışmakta olan programlar.
    baseline: HashSet<String>,
    /// Sonradan açılanlar: küçük de olsalar kendi balıklarını alırlar.
    promoted: HashSet<String>,
    /// Windows'un süreç listesinin okunduğu arabellek; ölçümler arasında saklanır.
    list_buf: Vec<u64>,
}

/// Her sürecin özel çalışma kümesi: (süreç numarası → bayt).
///
/// Özel çalışma kümesi, bir sürecin bellekte duran ve yalnızca kendisine ait olan sayfalarıdır;
/// Görev Yöneticisi'nin "Bellek" sütunu bunu gösterir. Çalışma kümesinin tamamı toplansaydı
/// süreçlerin ortak kullandığı sayfalar (kitaplıklar) her süreçte yeniden sayılır, çok süreçli bir
/// program olduğundan iki üç kat büyük görünürdü.
///
/// Sayı, Görev Yöneticisi'nin de kaynağı olan süreç listesinden okunur: tek çağrı bütün süreçleri
/// verir ve süreçleri tek tek açmak gerekmez, yani korumalı sistem süreçleri de eksik kalmaz.
#[cfg(windows)]
fn private_working_sets(buf: &mut Vec<u64>) -> HashMap<u32, u64> {
    #[link(name = "ntdll")]
    extern "system" {
        fn NtQuerySystemInformation(class: u32, info: *mut std::ffi::c_void, size: u32, used: *mut u32) -> i32;
    }
    /// `SystemProcessInformation`
    const PROCESS_LIST: u32 = 5;
    /// `STATUS_INFO_LENGTH_MISMATCH`
    const TOO_SMALL: i32 = 0xC000_0004_u32 as i32;

    /// Listedeki bir kaydın başı (`SYSTEM_PROCESS_INFORMATION`). Yalnızca okunan alanların adı
    /// var, aradakiler yer tutar; düzen 32 ve 64 bitte Windows'unkiyle aynıdır.
    #[repr(C)]
    struct Record {
        /// Sonraki kayda kadar bayt sayısı; son kayıtta 0.
        next: u32,
        _threads: u32,
        /// `WorkingSetPrivateSize`
        private_ws: i64,
        /// Sayfa hatası ve iş parçacığı sayaçları, döngü süresi, üç zaman damgası.
        _counters: [u64; 5],
        /// Program adı: uzunlukları ve göstericisi.
        _name: [usize; 2],
        _priority: usize,
        /// `UniqueProcessId`
        pid: usize,
    }

    let mut out = HashMap::new();
    if buf.is_empty() {
        // 1 MB: birkaç yüz süreçli bir bilgisayara yeter.
        buf.resize(1 << 17, 0);
    }
    let mut used: u32 = 0;
    let mut status = TOO_SMALL;
    for _ in 0..6 {
        status = unsafe { NtQuerySystemInformation(PROCESS_LIST, buf.as_mut_ptr() as *mut std::ffi::c_void, (buf.len() * 8) as u32, &mut used) };
        if status != TOO_SMALL {
            break;
        }
        // Yetmedi: istenen boyuta, liste bu arada büyürse diye pay eklenir.
        let want = used as usize / 8 + (1 << 14);
        let len = if want > buf.len() { want } else { buf.len() * 2 };
        buf.resize(len, 0);
    }
    if status < 0 {
        return out;
    }
    let end = (used as usize).min(buf.len() * 8);
    let base = buf.as_ptr() as *const u8;
    let mut at = 0usize;
    while at + std::mem::size_of::<Record>() <= end {
        // Kayıt arabelleğin içindedir (üstteki sınama); hizasına güvenilmeden kopyalanır.
        let rec = unsafe { std::ptr::read_unaligned(base.add(at) as *const Record) };
        out.insert(rec.pid as u32, rec.private_ws.max(0) as u64);
        if rec.next == 0 {
            break;
        }
        at += rec.next as usize;
    }
    out
}

/// Windows dışında bu ölçü okunmaz: çalışma kümesinin tamamı kullanılır.
#[cfg(not(windows))]
fn private_working_sets(_buf: &mut Vec<u64>) -> HashMap<u32, u64> {
    HashMap::new()
}

impl Sampler {
    pub fn new() -> Sampler {
        let mut sys = System::new();
        sys.refresh_cpu_usage();
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f32;
        Sampler { sys, geo: Geo::load(), cores, prev_conns: HashSet::new(), first: true, baseline: HashSet::new(), promoted: HashSet::new(), list_buf: Vec::new() }
    }

    /// (süreç, ülke kodu, bağlantı kimliği)
    #[cfg(any(windows, target_os = "macos"))]
    fn connections(&self) -> Vec<(u32, u16, u64)> {
        match &self.geo {
            Some(geo) => super::net::connections(geo).into_iter().map(|c| (c.pid, c.code, c.key)).collect(),
            None => Vec::new(),
        }
    }

    #[cfg(not(any(windows, target_os = "macos")))]
    fn connections(&self) -> Vec<(u32, u16, u64)> {
        Vec::new()
    }

    pub fn sample(&mut self) -> Snapshot {
        let first = self.first;
        let kind = ProcessRefreshKind::nothing().with_cpu().with_memory().with_cmd(UpdateKind::OnlyIfNotSet);
        self.sys.refresh_processes_specifics(ProcessesToUpdate::All, true, kind);
        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();
        // Bellek ölçüsü özel çalışma kümesidir. Bu listede olmayan süreç için (iki okuma arasında
        // açılmışsa) çalışma kümesinin tamamı alınır.
        let private = private_working_sets(&mut self.list_buf);

        // Bağlantılar: süreç başına ülke sayımı ve yeni açılanlar.
        let conns = self.connections();
        let mut by_pid: HashMap<u32, Vec<(u16, bool)>> = HashMap::new();
        let mut keys = HashSet::with_capacity(conns.len());
        for (pid, code, key) in &conns {
            let fresh = !first && !self.prev_conns.contains(key);
            by_pid.entry(*pid).or_default().push((*code, fresh));
            keys.insert(*key);
        }
        let conn_count = conns.len() as u32;
        self.prev_conns = keys;
        self.first = false;

        let net_of = |pids: &[u32]| -> (u32, Vec<(u16, u32)>, Vec<u16>) {
            let mut counts: HashMap<u16, u32> = HashMap::new();
            let mut fresh = Vec::new();
            let mut total = 0;
            for pid in pids {
                if let Some(list) = by_pid.get(pid) {
                    for (code, is_new) in list {
                        *counts.entry(*code).or_default() += 1;
                        total += 1;
                        if *is_new && fresh.len() < 6 {
                            fresh.push(*code);
                        }
                    }
                }
            }
            let mut countries: Vec<(u16, u32)> = counts.into_iter().collect();
            countries.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            (total, countries, fresh)
        };

        let mut groups: HashMap<String, Group> = HashMap::new();
        let mut school: Vec<ProcEntry> = Vec::new();
        let mut proc_count = 0u32;
        for (pid, p) in self.sys.processes() {
            let pid = pid.as_u32();
            let name = p.name().to_string_lossy().to_string();
            // 0 numaralı süreç "boşta" sayacıdır, gerçek bir program değildir.
            if pid == 0 || name.is_empty() {
                continue;
            }
            proc_count += 1;
            let key = stem(&name);
            let mem = private.get(&pid).copied().unwrap_or_else(|| p.memory());
            let cpu = p.cpu_usage() / self.cores;
            if key == "svchost" {
                let (conns, countries, fresh) = net_of(&[pid]);
                school.push(ProcEntry {
                    key: format!("svchost.exe#{pid}"),
                    name,
                    detail: service_from_cmd(p.cmd()),
                    category: Category::SystemHost,
                    school: true,
                    mem_mb: mem as f32 / 1048576.0,
                    cpu,
                    procs: 1,
                    pid,
                    conns,
                    countries,
                    fresh,
                });
                continue;
            }
            let g = groups.entry(key).or_default();
            if g.procs == 0 || mem > g.top_mem {
                g.top_mem = mem;
                g.top_pid = pid;
                g.name = name;
            }
            g.mem += mem;
            g.cpu += cpu;
            g.procs += 1;
            g.pids.push(pid);
        }

        // Okunaklı adlar her ölçümde geçerli dile göre seçilir: dil değişince adlar da değişir.
        let lang = crate::lang::current();
        let mut solo: Vec<ProcEntry> = groups
            .into_iter()
            .map(|(key, g)| {
                let (conns, countries, fresh) = net_of(&g.pids);
                let detail = friendly(&key).map(|n| n.get(lang)).unwrap_or("").to_string();
                ProcEntry { category: categorize(&key), key, name: g.name, detail, school: false, mem_mb: g.mem as f32 / 1048576.0, cpu: g.cpu, procs: g.procs, pid: g.top_pid, conns, countries, fresh }
            })
            .collect();
        // İlk ölçümden sonra açılan programlar küçük de olsalar kendi balıklarını alır:
        // "yeni program = içeri giren yeni balık" böylece her zaman görünür.
        if first {
            self.baseline = solo.iter().map(|e| e.key.clone()).collect();
        } else {
            for e in &solo {
                if !self.baseline.contains(&e.key) && self.promoted.len() < 24 {
                    self.promoted.insert(e.key.clone());
                }
            }
            let alive: HashSet<&str> = solo.iter().map(|e| e.key.as_str()).collect();
            self.promoted.retain(|k| alive.contains(k.as_str()));
            self.baseline.retain(|k| alive.contains(k.as_str()));
        }

        // En çok bellek kullananlar tek başına yüzer; küçükler sürüye katılır.
        solo.sort_by(|a, b| b.mem_mb.total_cmp(&a.mem_mb).then_with(|| a.key.cmp(&b.key)));
        let mut keep: Vec<ProcEntry> = Vec::with_capacity(MAX_SOLO);
        for mut e in solo {
            let big = keep.len() < MAX_SOLO && (e.mem_mb >= SOLO_MIN_MB || e.conns > 0 || e.category != Category::Other);
            if big || self.promoted.contains(&e.key) {
                keep.push(e);
            } else {
                e.school = true;
                school.push(e);
            }
        }
        let mut solo = keep;
        school.sort_by(|a, b| (b.conns > 0).cmp(&(a.conns > 0)).then(b.mem_mb.total_cmp(&a.mem_mb)).then_with(|| a.key.cmp(&b.key)));
        school.truncate(MAX_SCHOOL);
        solo.extend(school);

        Snapshot {
            entries: solo,
            cpu_total: self.sys.global_cpu_usage(),
            mem_used_gb: self.sys.used_memory() as f32 / 1073741824.0,
            mem_total_gb: self.sys.total_memory() as f32 / 1073741824.0,
            proc_count,
            conn_count,
        }
    }
}

/// Arka planda örnekleyip her görüntüyü kanala yollar. `wake` yeni veri geldiğinde çağrılır.
pub fn spawn(tx: Sender<Snapshot>, stop: Arc<AtomicBool>, interval: Duration, wake: Box<dyn Fn() + Send>) -> std::thread::JoinHandle<()> {
    std::thread::Builder::new()
        .name("ornekleyici".into())
        .spawn(move || {
            let mut sampler = Sampler::new();
            // İşlemci kullanımı iki ölçüm arasındaki farktan hesaplanır: ilk ölçüm sıfır verir.
            sampler.sample();
            std::thread::sleep(Duration::from_millis(450));
            while !stop.load(Ordering::Relaxed) {
                if tx.send(sampler.sample()).is_err() {
                    break;
                }
                wake();
                let mut left = interval;
                while left > Duration::ZERO && !stop.load(Ordering::Relaxed) {
                    let step = left.min(Duration::from_millis(100));
                    std::thread::sleep(step);
                    left -= step;
                }
            }
        })
        .expect("örnekleyici başlatılamadı")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn well_known_programs_get_their_family() {
        assert_eq!(categorize(&stem("chrome.exe")), Category::Browser);
        assert_eq!(categorize(&stem("MsMpEng.exe")), Category::Security);
        assert_eq!(categorize(&stem("svchost.exe")), Category::SystemHost);
        assert_eq!(categorize(&stem("Code.exe")), Category::Dev);
        assert_eq!(categorize(&stem("bilinmeyen.exe")), Category::Other);
    }

    #[test]
    fn service_name_comes_from_command_line() {
        let cmd = |s: &str| s.split(' ').map(OsString::from).collect::<Vec<_>>();
        assert_eq!(service_from_cmd(&cmd("C:\\Windows\\system32\\svchost.exe -k netsvcs -p -s Schedule")), "Schedule");
        assert_eq!(service_from_cmd(&cmd("C:\\Windows\\system32\\svchost.exe -k DcomLaunch -p")), "DcomLaunch");
        assert_eq!(service_from_cmd(&[]), "");
    }

    #[test]
    fn sampler_sees_this_process() {
        let mut s = Sampler::new();
        let snap = s.sample();
        assert!(snap.proc_count > 3);
        assert!(snap.mem_total_gb > 0.5);
        assert!(!snap.entries.is_empty());
        // Anahtarlar tekrarsız olmalı: balıklar bunlarla eşleştirilir.
        let mut keys: Vec<&str> = snap.entries.iter().map(|e| e.key.as_str()).collect();
        keys.sort();
        let n = keys.len();
        keys.dedup();
        assert_eq!(n, keys.len());
    }

    /// Süreç listesinden okunan özel çalışma kümesi, Windows'un belgelenmiş sayacının bu süreç için
    /// verdiği sayıyla aynı olmalı.
    #[cfg(windows)]
    #[test]
    fn private_memory_matches_the_documented_counter() {
        /// `PROCESS_MEMORY_COUNTERS_EX2`
        #[repr(C)]
        struct Counters {
            cb: u32,
            _page_faults: u32,
            /// Çalışma kümesinin en yüksek değerinden özel belleğe dokuz sayaç.
            _sizes: [usize; 9],
            private_working_set: usize,
            _shared_commit: u64,
        }
        // Aynı işlev `sys` içinde sayaçların kısa biçimiyle tanımlıdır; burada uzun biçimi gerektiği
        // için öteki kitaplıktaki adıyla çağrılır.
        #[link(name = "psapi")]
        extern "system" {
            fn GetProcessMemoryInfo(process: *mut std::ffi::c_void, counters: *mut Counters, size: u32) -> i32;
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcess() -> *mut std::ffi::c_void;
        }
        // Eski Windows sürümleri bu sayacı vermez: `None`.
        let documented = || {
            let mut c: Counters = unsafe { std::mem::zeroed() };
            c.cb = std::mem::size_of::<Counters>() as u32;
            (unsafe { GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } != 0).then_some(c.private_working_set as f64)
        };
        // İlk çağrı arabelleği ayırır; karşılaştırılan ikincisidir, yoksa sayıyı arabelleğin kendisi oynatır.
        let mut buf = Vec::new();
        private_working_sets(&mut buf);
        let before = documented();
        let sets = private_working_sets(&mut buf);
        let after = documented();
        assert!(sets.len() > 3, "süreç listesi okunamadı");
        let ours = *sets.get(&std::process::id()).expect("bu süreç listede yok") as f64;
        assert!(ours > 0.0);
        if let (Some(a), Some(b)) = (before, after) {
            // Öteki sınamalar aynı anda bellek ayırır: sayı iki okumanın arasında bir yerdedir.
            let slack = a.max(b) * 0.1 + 262144.0;
            assert!(ours >= a.min(b) - slack && ours <= a.max(b) + slack, "listeden {ours} bayt okundu; sayaç önce {a}, sonra {b} dedi");
        }
    }
}
