//! Finds the games installed on this PC and how to start each one. Read-only.
use serde::{Deserialize, Serialize};
use std::{cmp::Reverse, collections::{BTreeMap, BTreeSet}, env, fs, path::{Path, PathBuf}};
use windows::{core::{HSTRING, PWSTR}, Win32::Storage::Packaging::Appx::{PackageFamilyNameFromId, PACKAGE_ID}};

#[derive(Clone, Default, Serialize)]
pub struct Copy {
    /// Which filter it belongs to: Steam, Epic, Xbox, GOG, Ubisoft, EA, Battle.net, Folder or Other.
    pub source: &'static str,
    pub from: String,
    /// 0 until measured, because reading every file of a big game takes a while.
    pub size: u64,
    pub dir: PathBuf,
    /// For a game without a launcher: the .exe that starts it, and how many it could be.
    pub file: String,
    pub files: usize,
    /// What Windows opens to start it: a launcher link, an Xbox app id or an .exe.
    #[serde(skip)]
    pub target: String,
    #[serde(skip)]
    pub args: String,
    /// Steam app id or Microsoft Store id, used to find the official art.
    #[serde(skip)]
    pub store: Option<String>,
}

pub struct Found {
    pub name: String,
    pub copy: Copy,
}

/// What you chose in Find games, kept in folders.json.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Folders {
    pub added: Vec<PathBuf>,
    /// Single games picked after a scan of the whole PC.
    pub games: Vec<PathBuf>,
    /// `Games` folders you told the app to forget.
    pub ignored: Vec<PathBuf>,
    /// The start file picked by hand, by game folder.
    pub start: BTreeMap<PathBuf, PathBuf>,
}

/// Letters and digits only, so "Hollow Knight" and "hollow_knight" are one game.
pub fn key(name: &str) -> String {
    name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect()
}

/// Every game, with the copies of one game grouped together.
pub fn all(mine: &Folders) -> BTreeMap<String, (String, Vec<Copy>)> {
    let mut games = BTreeMap::new();
    let mut found: Vec<Found> = [steam(), epic(), xbox(), roblox()].into_iter().flatten().collect();
    // a Ubisoft or EA game bought on Steam or Epic is in both lists, and only starts properly from where it was bought
    let bought: Vec<PathBuf> = found.iter().map(|f| low(&f.copy.dir)).collect();
    found.extend(more_stores(&installed(), &ubisoft_list()).into_iter().filter(|f| !bought.contains(&low(&f.copy.dir))));
    let taken: Vec<PathBuf> = found.iter().map(|f| f.copy.dir.clone()).collect();
    found.extend(folders(mine, &taken));
    for f in found {
        games.entry(key(&f.name)).or_insert((f.name, vec![])).1.push(f.copy);
    }
    games.remove("");
    games
}

fn low(p: &Path) -> PathBuf { PathBuf::from(p.to_string_lossy().to_lowercase()) }

fn dirs(path: &Path) -> Vec<PathBuf> {
    fs::read_dir(path).into_iter().flatten().flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir())).map(|e| e.path()).collect()
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Steam and Epic already know their sizes; everything else is added up from its files.
pub fn measure(copy: &Copy) -> u64 {
    if copy.size > 0 { return copy.size }
    let worlds = if copy.from == "Minecraft Launcher" { size(&PathBuf::from(env::var("APPDATA").unwrap_or_default()).join(".minecraft")) } else { 0 };
    size(&copy.dir) + worlds
}

/// Links are not followed, so nothing is counted twice and there are no loops.
fn size(path: &Path) -> u64 {
    fs::read_dir(path).into_iter().flatten().flatten().map(|e| match e.metadata() {
        Ok(m) if m.is_dir() => size(&e.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

pub fn drives() -> impl Iterator<Item = PathBuf> {
    ('A'..='Z').map(|c| PathBuf::from(format!("{c}:\\"))).filter(|p| p.exists())
}

/// Values of one key in Steam's own text format: `"key"  "value"` on each line.
fn vdf(text: &str, wanted: &str) -> Vec<String> {
    text.lines().filter_map(|l| {
        let p: Vec<&str> = l.split('"').collect();
        (p.len() >= 5 && p[1].eq_ignore_ascii_case(wanted)).then(|| p[3].replace("\\\\", "\\"))
    }).collect()
}

fn steam() -> Vec<Found> {
    let Ok(root) = windows_registry::CURRENT_USER.open("Software\\Valve\\Steam").and_then(|k| k.get_string("SteamPath")) else { return vec![] };
    let list = fs::read_to_string(Path::new(&root).join("steamapps/libraryfolders.vdf")).unwrap_or_default();
    let mut out = vec![];
    for lib in vdf(&list, "path") {
        let apps = Path::new(&lib).join("steamapps");
        for file in fs::read_dir(&apps).into_iter().flatten().flatten().map(|e| e.path()) {
            if file.extension().is_none_or(|e| e != "acf") { continue }
            let text = fs::read_to_string(&file).unwrap_or_default();
            let get = |k| vdf(&text, k).into_iter().next().unwrap_or_default();
            let id = get("appid");
            let installed = get("StateFlags").parse::<u32>().is_ok_and(|f| f & 4 != 0);
            // 228980 is Steam's shared runtime files
            if !installed || id == "228980" { continue }
            out.push(Found { name: get("name"), copy: Copy {
                source: "Steam", from: "Steam".into(), size: get("SizeOnDisk").parse().unwrap_or(0), file: String::new(), files: 0, args: String::new(),
                dir: apps.join("common").join(get("installdir")), target: format!("steam://rungameid/{id}"), store: Some(id),
            } });
        }
    }
    out
}

fn epic() -> Vec<Found> {
    let base = env::var("ProgramData").unwrap_or_default();
    let mut out = vec![];
    for file in fs::read_dir(Path::new(&base).join("Epic/EpicGamesLauncher/Data/Manifests")).into_iter().flatten().flatten() {
        let Ok(text) = fs::read_to_string(file.path()) else { continue };
        let Ok(j) = serde_json::from_str::<serde_json::Value>(&text) else { continue };
        let get = |k: &str| j[k].as_str().unwrap_or_default().to_string();
        let dir = PathBuf::from(get("InstallLocation").replace('/', "\\"));
        let is_game = j["AppCategories"].as_array().is_some_and(|c| c.iter().any(|c| c == "games"));
        if !is_game || !dir.exists() { continue }
        out.push(Found { name: get("DisplayName"), copy: Copy {
            source: "Epic", from: "Epic".into(), size: j["InstallSize"].as_u64().unwrap_or(0), dir, file: String::new(), files: 0, args: String::new(), store: None,
            target: format!("com.epicgames.launcher://apps/{}%3A{}%3A{}?action=launch&silent=true", get("CatalogNamespace"), get("CatalogItemId"), get("AppName")),
        } });
    }
    out
}

/// "RGBX", a count, then the folder name in UTF-16: where a drive keeps its Xbox games.
fn gaming_root(bytes: &[u8]) -> Option<String> {
    let units: Vec<u16> = bytes.strip_prefix(b"RGBX")?.get(4..)?.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

fn family_name(name: &str, publisher: &str) -> Option<String> {
    let (name, publisher) = (HSTRING::from(name), HSTRING::from(publisher));
    let id = PACKAGE_ID { name: PWSTR(name.as_ptr() as _), publisher: PWSTR(publisher.as_ptr() as _), ..Default::default() };
    let (mut buf, mut len) = ([0u16; 128], 128);
    unsafe { PackageFamilyNameFromId(&id, &mut len, Some(PWSTR(buf.as_mut_ptr()))) }.ok().ok()?;
    Some(String::from_utf16_lossy(&buf[..len as usize - 1]))
}

fn xbox() -> Vec<Found> {
    let roots = drives().filter_map(|d| Some(d.join(gaming_root(&fs::read(d.join(".GamingRoot")).ok()?)?)));
    roots.flat_map(|r| dirs(&r)).filter_map(|d| xbox_game(&d)).collect()
}

fn xbox_game(folder: &Path) -> Option<Found> {
    let dir = folder.join("Content");
    let read = |f: &str| fs::read_to_string(dir.join(f)).ok().map(|t| t.trim_start_matches('\u{feff}').to_string());
    let (manifest, config) = (read("appxmanifest.xml")?, read("MicrosoftGame.config")?);
    let (manifest, config) = (roxmltree::Document::parse(&manifest).ok()?, roxmltree::Document::parse(&config).ok()?);
    let attr = |doc: &roxmltree::Document, tag: &str, a: &str| doc.descendants().find(|n| n.tag_name().name() == tag)?.attribute(a).map(str::to_string);
    let package = attr(&manifest, "Identity", "Name")?;
    let family = family_name(&package, &attr(&manifest, "Identity", "Publisher")?)?;
    let app = attr(&manifest, "Application", "Id")?;
    // some games put their package id where the title belongs
    let title = [attr(&config, "Executable", "OverrideDisplayName"), attr(&config, "ShellVisuals", "DefaultDisplayName")].into_iter().flatten()
        .find(|n| *n != package && !n.starts_with("ms-resource")).unwrap_or_else(|| file_name(folder));
    let store = config.descendants().find(|n| n.tag_name().name() == "StoreId").and_then(|n| n.text()).map(str::to_string);
    let mut copy = Copy { source: "Xbox", from: "Xbox".into(), size: 0, dir, file: String::new(), files: 0, args: String::new(), target: format!("shell:AppsFolder\\{family}!{app}"), store };
    if title == "Minecraft Launcher" {
        copy.source = "Other";
        copy.from = title;
        return Some(Found { name: "Minecraft".into(), copy });
    }
    Some(Found { name: title, copy })
}

/// One line of Windows' own list of installed programs.
#[derive(Default)]
struct Installed { id: String, name: String, publisher: String, dir: PathBuf, remove: String }

fn installed() -> Vec<Installed> {
    use windows_registry::{CURRENT_USER, LOCAL_MACHINE};
    const LIST: &str = "Microsoft\\Windows\\CurrentVersion\\Uninstall";
    let lists = [(LOCAL_MACHINE, "SOFTWARE\\"), (LOCAL_MACHINE, "SOFTWARE\\WOW6432Node\\"), (CURRENT_USER, "SOFTWARE\\")];
    lists.iter().filter_map(|(root, at)| root.open(format!("{at}{LIST}")).ok()).flat_map(|list| {
        let ids: Vec<String> = list.keys().map(|k| k.collect()).unwrap_or_default();
        ids.into_iter().filter_map(|id| {
            let k = list.open(&id).ok()?;
            let get = |n: &str| k.get_string(n).unwrap_or_default();
            Some(Installed { name: get("DisplayName"), publisher: get("Publisher"), dir: folder(&get("InstallLocation")), remove: get("UninstallString"), id })
        }).collect::<Vec<_>>()
    }).collect()
}

fn folder(text: &str) -> PathBuf { PathBuf::from(text.trim_matches('"').replace('/', "\\").trim_end_matches('\\')) }

/// Ubisoft Connect's own list: a number and a folder for each game.
fn ubisoft_list() -> Vec<(String, PathBuf)> {
    ["SOFTWARE\\WOW6432Node\\Ubisoft\\Launcher\\Installs", "SOFTWARE\\Ubisoft\\Launcher\\Installs"].iter()
        .filter_map(|at| windows_registry::LOCAL_MACHINE.open(at).ok()).flat_map(|list| {
            let ids: Vec<String> = list.keys().map(|k| k.collect()).unwrap_or_default();
            ids.into_iter().filter_map(|id| Some((folder(&list.open(&id).ok()?.get_string("InstallDir").ok()?), id))).map(|(d, id)| (id, d)).collect::<Vec<_>>()
        }).collect()
}

/// What Battle.net calls a game when it is installed, and when it is started.
const BLIZZARD: [(&str, &str); 26] = [("wow", "WoW"), ("diablo3", "D3"), ("s2", "S2"), ("s1", "S1"), ("hs_beta", "WTCG"), ("heroes", "Hero"), ("prometheus", "Pro"), ("viper", "VIPR"), ("odin", "ODIN"), ("w3", "W3"), ("lazarus", "LAZR"),
    ("zeus", "ZEUS"), ("wlby", "WLBY"), ("osi", "OSI"), ("rtro", "RTRO"), ("fore", "FORE"), ("anbs", "ANBS"), ("auks", "AUKS"), ("fenris", "Fen"), ("fen", "Fen"), ("d1", "D1"), ("w1r", "W1R"), ("w2r", "W2R"), ("w1", "W1"), ("w2", "W2"), ("aqua", "AQUA")];

/// Games from GOG, Ubisoft Connect, the EA app and Battle.net.
/// shortcut: written from Playnite's open code and never tried with a real game of these stores, check when one is at hand.
fn more_stores(list: &[Installed], ubisoft: &[(String, PathBuf)]) -> Vec<Found> {
    let mut out: Vec<Found> = vec![];
    let mut add = |source: &'static str, name: &str, dir: &Path, target: String, args: String| {
        if target.is_empty() || out.iter().any(|f| low(&f.copy.dir) == low(dir)) { return }
        let name = if name.trim().is_empty() { file_name(dir) } else { name.trim().to_string() };
        out.push(Found { name, copy: Copy { source, from: source.into(), dir: dir.into(), target, args, ..Default::default() } });
    };
    let first = |dir: &Path| start_files(dir).first().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
    let battle = list.iter().find(|p| p.name == "Battle.net").map(|p| p.dir.join("Battle.net.exe")).filter(|e| e.exists());
    for p in list.iter().filter(|p| p.dir.components().count() > 1 && p.dir.is_dir()) {
        if let Some(id) = p.id.strip_suffix("_is1").filter(|id| p.publisher == "GOG.com" && id.parse::<u64>().is_ok()) {
            let info: serde_json::Value = fs::read(p.dir.join(format!("goggame-{id}.info"))).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
            // an add-on names the game it belongs to
            if info["rootGameId"].as_str().is_some_and(|root| !root.is_empty() && root != id) { continue }
            let task = info["playTasks"].as_array().and_then(|t| t.iter().find(|t| t["isPrimary"] == true)).cloned().unwrap_or_default();
            let exe = task["path"].as_str().map(|e| p.dir.join(e.replace('/', "\\"))).filter(|e| e.extension().is_some_and(|x| x.eq_ignore_ascii_case("exe")) && e.is_file());
            let args = if exe.is_some() { task["arguments"].as_str().unwrap_or_default().to_string() } else { String::new() };
            add("GOG", info["name"].as_str().unwrap_or(&p.name), &p.dir, exe.map_or_else(|| first(&p.dir), |e| e.to_string_lossy().into_owned()), args);
        } else if p.remove.contains("EAInstaller") {
            add("EA", &p.name, &p.dir, ea_start(&p.dir).map_or_else(|| first(&p.dir), |e| e.to_string_lossy().into_owned()), String::new());
        } else if let Some(uid) = p.remove.split("--uid=").nth(1).filter(|_| p.remove.contains("Battle.net")).map(|u| u.split([' ', '"']).next().unwrap_or_default().to_lowercase()) {
            if uid == "battle.net" || p.name == "Battle.net" { continue }
            match (BLIZZARD.iter().find(|b| b.0 == uid), &battle) {
                (Some(b), Some(client)) => add("Battle.net", &p.name, &p.dir, client.to_string_lossy().into_owned(), format!("--exec=\"launch {}\"", b.1)),
                _ => add("Battle.net", &p.name, &p.dir, first(&p.dir), String::new()),
            }
        }
    }
    for (id, dir) in ubisoft.iter().filter(|u| u.0.parse::<u64>().is_ok() && u.1.is_dir()) {
        let entry = format!("Uplay Install {id}");
        let name = list.iter().find(|p| p.id == entry).map_or("", |p| &p.name);
        add("Ubisoft", name, dir, format!("uplay://launch/{id}/0"), String::new());
    }
    out
}

/// The program an EA game says it starts with, leaving out its trial.
fn ea_start(dir: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(dir.join("__Installer\\installerdata.xml")).ok()?;
    let doc = roxmltree::Document::parse(text.trim_start_matches('\u{feff}')).ok()?;
    doc.descendants().filter(|n| n.has_tag_name("launcher")).find_map(|l| {
        let get = |t: &str| l.children().find(|n| n.has_tag_name(t)).and_then(|n| n.text()).unwrap_or_default();
        // "[where the folder is written down]game.exe"
        let exe = dir.join(get("filePath").rsplit(']').next()?);
        (get("trial") != "1" && exe.is_file()).then_some(exe)
    })
}

fn roblox() -> Vec<Found> {
    let versions = PathBuf::from(env::var("LOCALAPPDATA").unwrap_or_default()).join("Roblox\\Versions");
    let newest = dirs(&versions).into_iter().map(|d| d.join("RobloxPlayerBeta.exe")).filter(|e| e.exists())
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok());
    newest.map(|exe| {
        let dir = exe.parent().unwrap().to_path_buf();
        Found { name: "Roblox".into(), copy: Copy { source: "Other", from: "Roblox Player".into(), size: 0, dir, file: String::new(), files: 0, args: String::new(), target: exe.to_string_lossy().into(), store: None } }
    }).into_iter().collect()
}

/// Where loose games are looked for: `Games` on any drive, or the folders in MY_GAMES_FOLDERS (split by ;).
pub fn roots() -> Vec<PathBuf> {
    match env::var("MY_GAMES_FOLDERS") {
        Ok(list) => list.split(';').map(PathBuf::from).collect(),
        Err(_) => drives().map(|d| d.join("Games")).filter(|d| d.exists()).collect(),
    }
}

/// Games without a launcher. `taken` are the folders of games a launcher already owns.
fn folders(mine: &Folders, taken: &[PathBuf]) -> Vec<Found> {
    let taken: Vec<PathBuf> = taken.iter().map(|t| low(t)).collect();
    let mut seen = BTreeSet::new();
    roots().iter().filter(|r| !mine.ignored.contains(r)).flat_map(|r| dirs(r)).chain(mine.added.iter().flat_map(|d| games_in(d))).chain(mine.games.iter().cloned())
        .filter(|d| { let d = low(d); !taken.iter().any(|t| t.starts_with(&d) || d.starts_with(t)) && seen.insert(d) })
        .filter_map(|dir| {
            let files = start_files(&dir);
            let exe = mine.start.get(&dir).filter(|f| files.contains(f)).or(files.first())?;
            Some(Found { name: clean(&file_name(&dir)), copy: Copy { source: "Folder", from: "Folder".into(), size: 0, target: exe.to_string_lossy().into(), file: file_name(exe), files: files.len(), args: String::new(), dir, store: None } })
        }).collect()
}

/// An added folder is either one game, or a folder full of them.
pub fn games_in(dir: &Path) -> Vec<PathBuf> {
    let files = start_files(dir);
    let own = files.iter().any(|f| f.parent() == Some(dir)) || files.first().is_some_and(|f| alike(f, &key(&clean(&file_name(dir)))) == 0);
    if own { vec![dir.to_path_buf()] } else { dirs(dir).into_iter().filter(|d| !start_files(d).is_empty()).collect() }
}

/// Folders that never hold a game of yours (nor do names that start with a dot): Windows itself, caches, and the launchers' own programs.
const NOT_HERE: [&str; 23] = ["launcher", "windows", "windows.old", "$recycle.bin", "system volume information", "recovery", "perflogs", "programdata", "appdata", "windowsapps", "node_modules", "steamapps", "temp", "cache",
    "playbackengines", "unity hub", "epic games launcher", "ea desktop", "steam", "common files", "microsoft", "microsoft visual studio", "windows kits"];
/// Files that game engines and stores put beside a game, and other programs almost never have.
const SIGNS: [&str; 23] = ["engine.buildinfo.dll", "start_protected_game.exe", "easyanticheat", "battleye", "uplay_r1_loader64.dll", "upc_r2_loader64.dll", "unityplayer.dll", "gameassembly.dll", "steam_api.dll", "steam_api64.dll", "steam_appid.txt", "eossdk-win64-shipping.dll", "eossdk-win32-shipping.dll", "galaxy.dll", "galaxy64.dll", "data.win",
    "bink2w64.dll", "binkw32.dll", "binkw64.dll", "fmodex.dll", "fmodex64.dll", "rpg_rt.exe", "renpy"];
/// Folders inside a game, not the game's own folder.
const INNER: [&str; 20] = ["bin", "bin32", "bin64", "binaries", "win64", "win32", "x64", "x86", "x86_64", "windows", "game", "plugins", "lib", "libs", "system", "release", "retail", "managed", "data", "redist"];

/// The game's own folder, from the folder a sign was found in.
fn game_root(dir: &Path) -> Option<PathBuf> {
    // Unreal games keep an Engine folder next to the game's
    if let Some(engine) = dir.ancestors().find(|a| file_name(a).eq_ignore_ascii_case("engine")) { return engine.parent().map(Path::to_path_buf) }
    let inner = |d: &Path| { let n = file_name(d).to_lowercase(); INNER.contains(&n.as_str()) || n.ends_with("_data") };
    let root = dir.ancestors().find(|a| !inner(a))?;
    let up = root.parent()?;
    Some(if up.join("Engine").is_dir() { up } else { root }.to_path_buf())
}

/// Looks for games below `dir`. `keep` are folders a result may never contain, `known` are games already in the library.
/// `step` hears about every folder and stops the search by returning false.
pub fn hunt(dir: &Path, depth: usize, keep: &[PathBuf], known: &[PathBuf], out: &mut Vec<PathBuf>, step: &mut dyn FnMut(&Path, usize) -> bool) -> bool {
    if !step(dir, out.len()) { return false }
    let entries: Vec<_> = fs::read_dir(dir).into_iter().flatten().flatten().collect();
    let sign = entries.iter().any(|e| { let n = e.file_name().to_string_lossy().to_lowercase(); SIGNS.contains(&n.as_str()) || n.starts_with("oo2core_") || n.ends_with("-shipping.exe") });
    if sign {
        if let Some(root) = game_root(dir).filter(|r| only_a_game(r, keep) && !known.iter().any(|k| only_a_game(k, std::slice::from_ref(r)) == false) && !start_files(r).is_empty()) {
            // one game can hold several signs, some deeper than others: keep only its outermost folder
            out.retain(|o| !o.starts_with(&root));
            if !out.iter().any(|o| root.starts_with(o)) { out.push(root) }
            return true;
        }
    }
    if depth == 0 { return true }
    for e in entries {
        let mut path = e.path();
        // these launchers keep games inside their own folder
        if ["gog galaxy", "ubisoft game launcher"].contains(&file_name(&path).to_lowercase().as_str()) { path.push("games") }
        // links are not followed
        if !e.file_type().is_ok_and(|t| t.is_dir()) || file_name(&path).starts_with('.') || NOT_HERE.contains(&file_name(&path).to_lowercase().as_str()) || known.contains(&path) || out.iter().any(|o| path.starts_with(o)) { continue }
        if !hunt(&path, depth - 1, keep, known, out, step) { return false }
    }
    true
}

/// "Undertale.v1.08" becomes "Undertale" and "elden ring" becomes "Elden Ring"; "FIFA 23" stays.
pub fn clean(folder: &str) -> String {
    let s = folder.replace('_', " ");
    let version = |rest: &str| {
        let r = rest.trim_start_matches([' ', '.', '-', '(', '[']);
        let digits = r.trim_start_matches(['v', 'V']);
        let after = digits.trim_start_matches(|c: char| c.is_ascii_digit());
        r.len() < rest.len() && after.len() < digits.len() && (digits.len() < r.len() || after.starts_with('.'))
    };
    let cut = s.char_indices().skip(1).find(|(i, _)| version(&s[*i..])).map_or(s.len(), |(i, _)| i);
    let s = s[..cut].trim();
    let dots = if s.contains(' ') { s.to_string() } else { s.replace('.', " ") };
    let s = dots.trim();
    if s.chars().any(char::is_uppercase) { return s.to_string() }
    s.split(' ').map(|w| w.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect::<String>()).collect::<Vec<_>>().join(" ")
}

/// Files and folders that belong to a game but are not the game itself.
const NOT_THE_GAME: [&str; 16] = ["crash", "redist", "setup", "install", "unins", "oalinst", "dotnet", "anticheat", "trial", "touchup", "cleanup", "artbook", "soundtrack", "guide", "server", "helper"];

/// Whether a game's folder can be deleted without taking anything in `keep` with it.
pub fn only_a_game(dir: &Path, keep: &[PathBuf]) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let dir = low(dir);
    dir.components().count() > 2 && !keep.iter().any(|k| low(k).starts_with(&dir))
}

/// Whether a running program is this copy of a game.
pub fn runs(copy: &Copy, exe: &Path, family: &str) -> bool {
    let low = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
    let name = file_name(exe).to_lowercase();
    if NOT_THE_GAME.iter().any(|n| name.contains(n)) { return false }
    let store = !family.is_empty() && copy.target.starts_with(&format!("shell:AppsFolder\\{family}!"));
    // a folder this short would be a whole drive
    store || (copy.dir.components().count() > 2 && low(exe).starts_with(low(&copy.dir)))
}

/// 0 when the file is named like the game, 1 when nearly, 2 when not.
fn alike(file: &Path, name: &str) -> u8 {
    let stem = key(&file.file_stem().unwrap_or_default().to_string_lossy());
    if stem == name { 0 } else if stem.contains(name) || name.contains(&stem) { 1 } else { 2 }
}

/// Every .exe that could start the game, best guess first: named like the folder, then the least buried, then the biggest.
pub fn start_files(dir: &Path) -> Vec<PathBuf> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<(usize, u64, PathBuf)>) {
        for e in fs::read_dir(dir).into_iter().flatten().flatten() {
            let (path, Ok(m)) = (e.path(), e.metadata()) else { continue };
            let name = file_name(&path).to_lowercase();
            if NOT_THE_GAME.iter().any(|n| name.contains(n)) { continue }
            if m.is_dir() && depth < 5 { walk(&path, depth + 1, out) } else if name.ends_with(".exe") { out.push((depth, m.len(), path)) }
        }
    }
    let mut found = vec![];
    walk(dir, 0, &mut found);
    let name = key(&clean(&file_name(dir)));
    found.sort_by_cached_key(|(depth, size, path)| (alike(path, &name), *depth, Reverse(*size)));
    found.into_iter().map(|f| f.2).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        for (folder, name) in [("Undertale.v1.08", "Undertale"), ("Dark.Souls.Remastered.v1.04", "Dark Souls Remastered"), ("elden ring", "Elden Ring"), ("FIFA 23", "FIFA 23"), ("Hollow_Knight", "Hollow Knight"), ("Portal 2", "Portal 2"), ("Celeste (v1.4.0.0)", "Celeste"), ("Hades 1.38", "Hades"), ("7 Days", "7 Days"), ("Dead by Vlad", "Dead by Vlad")] {
            assert_eq!(clean(folder), name);
        }
    }

    #[test]
    fn four_stores() {
        let base = env::temp_dir().join(format!("allcade-stores-{}", std::process::id()));
        let put = |f: &str, text: &str| { fs::create_dir_all(base.join(f).parent().unwrap()).unwrap(); fs::write(base.join(f), text).unwrap() };
        put("Witch/goggame-1207.info", r#"{"gameId":"1207","rootGameId":"1207","name":"The Witch","playTasks":[{"isPrimary":false,"path":"tool.exe"},{"isPrimary":true,"path":"bin/witch.exe","arguments":"-dx12"}]}"#);
        put("Witch/bin/witch.exe", "x");
        put("Witch/tool.exe", "x");
        put("Witch/goggame-1300.info", r#"{"gameId":"1300","rootGameId":"1207","name":"The Witch - Add-on"}"#);
        put("Old/old.exe", "x");
        let ea = |trial, exe| format!("<launcher><filePath>[HKEY_LOCAL_MACHINE\\SOFTWARE\\EA Sports\\Ball\\Install Dir]{exe}</filePath><trial>{trial}</trial></launcher>");
        put("Ball/__Installer/installerdata.xml", &format!("<DiPManifest><runtime>{}{}</runtime></DiPManifest>", ea(1, "Trial.exe"), ea(0, "Start.exe")));
        for f in ["Ball/Trial.exe", "Ball/Start.exe", "Ball/Ball.exe", "Bnet/Battle.net.exe", "Cards/Cards.exe", "New/New.exe", "Creed/creed.exe"] { put(f, "x") }
        let p = |id: &str, name: &str, publisher: &str, dir: &str, remove: &str| Installed { id: id.into(), name: name.into(), publisher: publisher.into(), dir: base.join(dir), remove: remove.into() };
        let blizzard = |uid: &str| format!("\"C:\\ProgramData\\Battle.net\\Agent\\Blizzard Uninstaller.exe\" --lang=enUS --uid={uid} --displayname=\"x\"");
        let list = [
            p("1207_is1", "Witch old name", "GOG.com", "Witch", ""), p("1300_is1", "Add-on", "GOG.com", "Witch", ""), p("99_is1", "Old", "GOG.com", "Old", ""), p("77_is1", "Gone", "GOG.com", "Gone", ""),
            p("{A}", "Ball 23", "Electronic Arts", "Ball", "\"C:\\Program Files\\Common Files\\EAInstaller\\Ball 23\\Cleanup.exe\" uninstall_game"),
            p("Battle.net", "Battle.net", "Blizzard Entertainment", "Bnet", &blizzard("battle.net")), p("Hearthstone", "Hearthstone", "Blizzard Entertainment", "Cards", &blizzard("hs_beta")), p("New", "New", "Blizzard Entertainment", "New", &blizzard("unheard_of")),
            p("Uplay Install 82", "Some Creed", "Ubisoft", "Creed", ""), p("Notepad", "Notepad", "Someone", "Old", "remove.exe"),
        ];
        let got: Vec<String> = more_stores(&list, &[("82".into(), base.join("Creed")), ("83".into(), base.join("Gone"))]).into_iter()
            .map(|f| format!("{} {} {} {}", f.copy.source, f.name, f.copy.target.replace(&*base.to_string_lossy(), ""), f.copy.args)).collect();
        assert_eq!(got, ["GOG The Witch \\Witch\\bin\\witch.exe -dx12", "GOG Old \\Old\\old.exe ", "EA Ball 23 \\Ball\\Start.exe ", "Battle.net Hearthstone \\Bnet\\Battle.net.exe --exec=\"launch WTCG\"", "Battle.net New \\New\\New.exe ", "Ubisoft Some Creed uplay://launch/82/0 "]);
        fs::remove_dir_all(base).unwrap();
        // the real lists on this PC can be read
        assert!(!installed().is_empty());
    }

    #[test]
    fn whole_pc() {
        let base = env::temp_dir().join(format!("allcade-hunt-{}", std::process::id()));
        for f in ["My Stuff/Celeste/Celeste.exe", "My Stuff/Celeste/steam_api64.dll", "Fast/Rune/Rune.exe", "Fast/Rune/Rune/Binaries/Win64/Rune-Win64-Shipping.exe", "Fast/Rune/Engine/Binaries/x.dll", "Deep/a/Owl/bin/x64/galaxy64.dll", "Deep/a/Owl/bin/x64/Owl.exe",
            "Work/Editor/Editor.exe", "Zed/Ball 23/Ball23.exe", "Zed/Ball 23/oo2core_9_win64.dll", "Twice/Moss/Moss/steam_api64.dll", "Twice/Moss/Moss/Moss.exe", "Twice/Moss/bin/steam_api64.dll", "Known/Hades/Hades.exe", "Known/Hades/steam_api.dll", "Windows/Fake/Fake.exe", "Windows/Fake/steam_api.dll", "GOG Galaxy/galaxy64.dll", "GOG Galaxy/GalaxyClient.exe", "GOG Galaxy/Games/Fen/Fen.exe", "GOG Galaxy/Games/Fen/galaxy64.dll", "Empty/steam_api.dll"] {
            fs::create_dir_all(base.join(f).parent().unwrap()).unwrap();
            fs::write(base.join(f), "x").unwrap();
        }
        let look = |known: &[PathBuf], stop: usize| { let (mut out, mut n) = (vec![], 0); hunt(&base, 8, &[base.clone()], known, &mut out, &mut |_, _| { n += 1; n <= stop }); out.sort(); out };
        assert_eq!(look(&[base.join("Known/Hades")], 999), ["Deep/a/Owl", "Fast/Rune", "GOG Galaxy/games/Fen", "My Stuff/Celeste", "Twice/Moss", "Zed/Ball 23"].map(|d| base.join(d)));
        assert!(look(&[], 999).contains(&base.join("Known/Hades")));
        assert!(look(&[], 1).is_empty()); // stopped at once
        fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn deleting() {
        let keep = [r"C:\Users\me", r"C:\Games", r"C:\Games\Pack\Other Game", r"D:\Apps\Medley"].map(PathBuf::from);
        for (dir, yes) in [(r"C:\Games\Elden Ring", true), (r"C:\", false), (r"C:\games", false), (r"C:\GAMES\pack", false), (r"C:\Users", false), (r"C:\Users\me\Celeste", true), (r"D:\Apps\Medley", false)] {
            assert_eq!(only_a_game(Path::new(dir), &keep), yes, "{dir}");
        }
    }

    #[test]
    fn steam_text() {
        assert_eq!(vdf("\t\"path\"\t\t\"D:\\\\Steam\"\n\"x\"\n{", "path"), ["D:\\Steam"]);
    }

    #[test]
    fn xbox_folder() {
        assert_eq!(gaming_root(b"RGBX\x01\0\0\0X\0b\0\0\0").as_deref(), Some("Xb"));
        assert_eq!(gaming_root(b"nope"), None);
        assert_eq!(gaming_root(b"RGBX"), None);
    }

    #[test]
    fn running() {
        let mut c = Copy { source: "Folder", from: "Folder".into(), size: 0, dir: "C:\\Games\\Hades".into(), file: String::new(), files: 1, args: String::new(), target: "shell:AppsFolder\\Dead_1!App".into(), store: None };
        assert!(runs(&c, Path::new("c:\\games\\hades\\x64\\HADES.exe"), ""));
        assert!(!runs(&c, Path::new("C:\\Games\\Hades II\\Hades2.exe"), ""));
        assert!(!runs(&c, Path::new("C:\\Games\\Hades\\UnityCrashHandler64.exe"), ""));
        assert!(runs(&c, Path::new("C:\\Program Files\\WindowsApps\\x\\y.exe"), "Dead_1"));
        c.dir = "C:\\".into();
        assert!(!runs(&c, Path::new("C:\\Windows\\explorer.exe"), ""));
    }

    #[test]
    fn added_folders() {
        let base = env::temp_dir().join(format!("my-games-test-{}", std::process::id()));
        for f in ["Many/Celeste/Celeste.exe", "Many/Celeste/tools/editor.exe", "Many/Notes/readme.txt", "Hades/bin/x64/Hades.exe", "Odd/game.exe"] {
            fs::create_dir_all(base.join(f).parent().unwrap()).unwrap();
            fs::write(base.join(f), "x").unwrap();
        }
        assert_eq!(games_in(&base.join("Many")), [base.join("Many/Celeste")]);
        assert_eq!(games_in(&base.join("Hades")), [base.join("Hades")]);
        assert_eq!(games_in(&base.join("Odd")), [base.join("Odd")]);
        let dir = base.join("Many").join("Celeste");
        let editor = dir.join("tools").join("editor.exe");
        assert_eq!(start_files(&dir), [dir.join("Celeste.exe"), editor.clone()]);
        let mut mine = Folders { added: vec![base.join("Many"), dir.clone()], ..Default::default() };
        let files = |m: &Folders, taken: &[PathBuf]| folders(m, taken).into_iter().filter(|f| f.copy.dir == dir).map(|f| f.copy.file).collect::<Vec<_>>();
        assert_eq!(files(&mine, &[]), ["Celeste.exe"]); // added twice, listed once
        assert!(files(&mine, &[dir.clone()]).is_empty()); // a launcher already has it
        mine.start.insert(dir.clone(), editor);
        assert_eq!(files(&mine, &[]), ["editor.exe"]);
        mine.start.insert(dir.clone(), "C:\\Windows\\notepad.exe".into());
        assert_eq!(files(&mine, &[]), ["Celeste.exe"]); // never something outside the game
        fs::remove_dir_all(base).unwrap();
    }

    /// Prints what is really on this PC: cargo test -- --ignored --nocapture
    #[test]
    #[ignore]
    fn this_pc() {
        let t = std::time::Instant::now();
        let games = all(&Folders::default());
        println!("found in {:?}", t.elapsed());
        for (_, (name, copies)) in games {
            for c in copies { println!("{name} | {} | {:.1} GB | {}", c.from, measure(&c) as f64 / 1e9, c.target) }
        }
        println!("took {:?}", t.elapsed());
    }
}
