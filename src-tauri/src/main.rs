#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
mod art;
mod scan;
mod win;

use serde::Serialize;
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, sync::{atomic::{AtomicBool, Ordering::SeqCst}, Mutex}, thread, time::{Duration, Instant, SystemTime}};
use tauri::{menu::{Menu, MenuItem}, tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent}, webview::Color, AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder, WindowEvent};
use webview2_com::{Microsoft::Web::WebView2::Win32::{ICoreWebView2_19, ICoreWebView2_3, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL}, TrySuspendCompletedHandler};
use windows::{core::{Interface, HSTRING}, Win32::{System::{Com::{CoInitializeEx, COINIT_APARTMENTTHREADED}, Threading::{GetCurrentProcess, SetProcessWorkingSetSize}}, UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL}}};

const NAME: &str = "Allcade";

#[derive(Clone, Serialize)]
struct Game {
    id: String,
    name: String,
    copies: Vec<scan::Copy>,
    dir: PathBuf,
    /// The icon inside its .exe, for when there is no art.
    icon: bool,
    /// None until the art has been looked up.
    art: Option<art::Meta>,
}

#[derive(Default)]
struct Shelf {
    games: Mutex<Vec<Game>>,
    /// Held while art is being fetched, so it only happens once at a time.
    fetching: Mutex<()>,
    /// Seconds played and when it was last open, by game. Kept in times.json.
    times: Mutex<BTreeMap<String, (u64, u64)>>,
    /// What the last scan of the whole PC found, and whether to stop it.
    hunted: Mutex<Vec<PathBuf>>,
    halt: AtomicBool,
    /// The window is closed on purpose while a game runs; only the tray icon stays.
    resting: AtomicBool,
}

/// The icons you can choose in Settings; the first one is also the icon of the .exe.
const ICONS: [(&str, &[u8]); 6] = [
    ("joystick", include_bytes!("../../ui/icons/joystick.webp")), ("dpad", include_bytes!("../../ui/icons/dpad.webp")), ("glass", include_bytes!("../../ui/icons/glass.webp")),
    ("cabinet", include_bytes!("../../ui/icons/cabinet.webp")), ("cartridge", include_bytes!("../../ui/icons/cartridge.webp")), ("pad", include_bytes!("../../ui/icons/pad.webp")),
];

/// Shows the chosen icon on the taskbar and near the clock.
fn wear_icon(app: &AppHandle) -> Result<(), String> {
    let name = data(app).ok().and_then(|d| std::fs::read_to_string(d.join("icon.txt")).ok()).unwrap_or_default();
    let bytes = ICONS.iter().find(|i| i.0 == name).unwrap_or(&ICONS[0]).1;
    let picture = image::load_from_memory(bytes).map_err(|e| e.to_string())?.to_rgba8();
    if let Some(tray) = app.tray_by_id("main") {
        let small = image::imageops::resize(&picture, 32, 32, image::imageops::FilterType::Lanczos3);
        tray.set_icon(Some(tauri::image::Image::new_owned(small.into_raw(), 32, 32))).map_err(|e| e.to_string())?;
    }
    if let Some(w) = app.get_webview_window("main") { win::window_icon(owner(&w)?, &picture).map_err(|e| e.message())? }
    Ok(())
}

#[tauri::command(async)]
fn app_icon(app: AppHandle, name: String) -> Result<(), String> {
    if !ICONS.iter().any(|i| i.0 == name) { return Err("That icon does not exist.".into()) }
    std::fs::write(data(&app)?.join("icon.txt"), name).map_err(|e| format!("Your choice could not be saved. {e}"))?;
    wear_icon(&app)
}

fn games_only(all: &[Game]) -> Vec<Game> {
    all.iter().filter(|g| !g.art.as_ref().is_some_and(|a| a.software)).cloned().collect()
}

fn data(app: &AppHandle) -> Result<PathBuf, String> { app.path().app_local_data_dir().map_err(|e| e.to_string()) }

fn my_folders(app: &AppHandle) -> scan::Folders {
    data(app).ok().and_then(|d| std::fs::read(d.join("folders.json")).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

fn save_folders(app: &AppHandle, mine: &scan::Folders) -> Result<(), String> {
    std::fs::write(data(app)?.join("folders.json"), serde_json::to_vec(mine).unwrap()).map_err(|e| format!("Your choice could not be saved. {e}"))
}

#[tauri::command(async)]
fn library(app: AppHandle, shelf: State<Shelf>) -> Result<Vec<Game>, String> {
    let art_dir = data(&app)?.join("art");
    // the folder must exist before the window is allowed to read it, or the first start shows no pictures
    std::fs::create_dir_all(&art_dir).map_err(|e| e.to_string())?;
    app.asset_protocol_scope().allow_directory(&art_dir, true).map_err(|e| e.to_string())?;
    let games: Vec<Game> = scan::all(&my_folders(&app)).into_iter().map(|(id, (name, copies))| {
        let dir = art_dir.join(&id);
        let png = dir.join("icon.png");
        let icon = png.exists() || copies.iter().find(|c| c.target.ends_with(".exe")).is_some_and(|c| {
            // Battle.net starts its games itself, so the picture comes from the game's own file
            let own = if c.source == "Battle.net" { scan::start_files(&c.dir).into_iter().next() } else { None };
            win::save_icon(own.as_deref().unwrap_or(c.target.as_ref()), &png).is_ok()
        });
        Game { art: art::load(&dir), id, name, copies, dir, icon }
    }).collect();
    *shelf.games.lock().unwrap() = games.clone();
    thread::spawn(move || { measure(&app); fetch_art(&app) });
    Ok(games_only(&games))
}

fn measure(app: &AppHandle) {
    let shelf = app.state::<Shelf>();
    let mut copies: Vec<_> = shelf.games.lock().unwrap().iter().flat_map(|g| g.copies.clone()).collect();
    for c in &mut copies { c.size = scan::measure(c) }
    // only the sizes are written back: art may have arrived in the meantime
    let mut games = shelf.games.lock().unwrap();
    for c in games.iter_mut().flat_map(|g| &mut g.copies) { if let Some(m) = copies.iter().find(|m| m.dir == c.dir) { c.size = m.size } }
    let _ = app.emit("library", games_only(&games));
}

/// Three games at a time; the window is told after each one so its art appears right away.
fn fetch_art(app: &AppHandle) {
    let shelf = app.state::<Shelf>();
    let _busy = shelf.fetching.lock().unwrap();
    let todo = Mutex::new(shelf.games.lock().unwrap().iter().filter(|g| g.art.as_ref().is_none_or(art::Meta::old)).cloned().collect::<Vec<_>>());
    thread::scope(|s| for _ in 0..3 {
        s.spawn(|| loop {
            let Some(g) = todo.lock().unwrap().pop() else { break };
            let Ok(meta) = art::fetch(&g.name, &g.copies, &g.dir) else { continue };
            let mut games = shelf.games.lock().unwrap();
            if let Some(x) = games.iter_mut().find(|x| x.id == g.id) { x.art = Some(meta) }
            let _ = app.emit("library", games_only(&games));
        });
    });
}

/// The window only names a game; what gets opened always comes from our own scan.
fn copy(shelf: &Shelf, id: &str, copy: usize) -> Result<scan::Copy, String> {
    let games = shelf.games.lock().unwrap();
    games.iter().find(|g| g.id == id).and_then(|g| g.copies.get(copy)).cloned().ok_or_else(|| "That game is no longer here.".into())
}

fn open(target: &str, folder: &str) -> Result<(), String> { open_with(target, "", folder) }

fn open_with(target: &str, args: &str, folder: &str) -> Result<(), String> {
    let result = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        ShellExecuteW(None, None, &HSTRING::from(target), &HSTRING::from(args), &HSTRING::from(folder), SW_SHOWNORMAL)
    };
    // Windows reports success as any number above 32
    match result.0 as usize { 33.. => Ok(()), code => Err(format!("Windows could not open it (error {code}).")) }
}

#[tauri::command(async)]
fn play(shelf: State<Shelf>, id: String, copy: usize) -> Result<(), String> {
    let c = self::copy(&shelf, &id, copy)?;
    // a program expects to be started from its own folder
    let folder = PathBuf::from(&c.target).parent().filter(|_| c.target.to_lowercase().ends_with(".exe")).map(|d| d.to_string_lossy().into_owned()).unwrap_or_default();
    open_with(&c.target, &c.args, &folder)
}

#[tauri::command(async)]
fn open_folder(shelf: State<Shelf>, id: String, copy: usize) -> Result<(), String> {
    open(&self::copy(&shelf, &id, copy)?.dir.to_string_lossy(), "")
}

#[derive(Serialize)]
struct Places {
    /// Folders looked in for loose games.
    folders: Vec<PathBuf>,
    /// Left out because they are tools, not games.
    tools: Vec<String>,
    /// Free bytes on each drive that holds a game.
    free: Vec<(String, u64)>,
}

#[tauri::command(async)]
fn places(app: AppHandle, shelf: State<Shelf>) -> Places {
    let mine = my_folders(&app);
    let games = shelf.games.lock().unwrap();
    let drives: BTreeSet<String> = games.iter().flat_map(|g| &g.copies).filter_map(|c| c.dir.components().next()).map(|d| d.as_os_str().to_string_lossy().to_uppercase()).collect();
    Places {
        folders: scan::roots().into_iter().filter(|d| !mine.ignored.contains(d)).chain(mine.added.clone()).chain(mine.games.clone()).collect(),
        tools: games.iter().filter(|g| g.art.as_ref().is_some_and(|a| a.software)).map(|g| g.name.clone()).collect(),
        free: drives.into_iter().filter_map(|d| Some((d.clone(), win::free_space(&format!("{d}\\"))?))).collect(),
    }
}

fn owner(window: &WebviewWindow) -> Result<windows::Win32::Foundation::HWND, String> {
    Ok(windows::Win32::Foundation::HWND(window.hwnd().map_err(|e| e.to_string())?.0 as _))
}

/// The programs that belong to a game, by game.
fn programs_of(games: &[Game]) -> Vec<(String, Vec<u32>)> {
    let now = win::programs();
    games.iter().map(|g| (g.id.clone(), now.iter().filter(|p| g.copies.iter().any(|c| scan::runs(c, &p.exe, &p.family))).map(|p| p.id).collect::<Vec<_>>())).filter(|g| !g.1.is_empty()).collect()
}

#[tauri::command(async)]
fn running(shelf: State<Shelf>) -> Vec<String> {
    let games = shelf.games.lock().unwrap().clone();
    programs_of(&games).into_iter().map(|g| g.0).collect()
}

#[tauri::command(async)]
fn times(shelf: State<Shelf>) -> BTreeMap<String, (u64, u64)> { shelf.times.lock().unwrap().clone() }

/// Counts how long games are open, also while the window is closed. Looking twice a minute costs almost nothing.
fn count_time(app: &AppHandle) {
    let shelf = app.state::<Shelf>();
    let Ok(file) = data(app).map(|d| d.join("times.json")) else { return };
    if let Some(t) = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()) { *shelf.times.lock().unwrap() = t }
    let mut last = Instant::now();
    loop {
        thread::sleep(Duration::from_secs(30));
        // a PC that was asleep did not play
        let passed = last.elapsed().as_secs().min(60);
        last = Instant::now();
        let games = shelf.games.lock().unwrap().clone();
        let open = programs_of(&games);
        if open.is_empty() { continue }
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let mut times = shelf.times.lock().unwrap();
        for (id, _) in open { let t = times.entry(id).or_default(); *t = (t.0 + passed, now) }
        // written beside it first, so a crash cannot leave half a file
        let new = file.with_extension("new");
        if std::fs::write(&new, serde_json::to_vec(&*times).unwrap()).is_ok() { let _ = std::fs::rename(&new, &file); }
    }
}

/// Moves a game without a launcher to the Recycle Bin. `dir` is the folder you were shown, so nothing else can be deleted by mistake.
#[tauri::command(async)]
fn delete_game(app: AppHandle, window: WebviewWindow, shelf: State<Shelf>, id: String, copy: usize, dir: PathBuf) -> Result<(), String> {
    let (g, c) = (game(&shelf, &id)?, self::copy(&shelf, &id, copy)?);
    if c.dir != dir { return Err("Your games changed in the meantime. Try again.".into()) }
    if c.source != "Folder" { return Err("Uninstall this game where you installed it.".into()) }
    if !programs_of(&[g]).is_empty() { return Err("The game is still open. Stop it first.".into()) }
    let mut keep = not_games(&app);
    keep.extend(shelf.games.lock().unwrap().iter().flat_map(|g| &g.copies).map(|c| c.dir.clone()).filter(|d| *d != dir));
    if !scan::only_a_game(&dir, &keep) { return Err("This folder holds more than the game. Use Open folder and delete it yourself.".into()) }
    let done = win::recycle(owner(&window)?, &dir);
    if dir.exists() { return Err(done.err().map_or("It was not deleted.".into(), |e| format!("It was not fully deleted. {}", e.message()))) }
    let mut mine = my_folders(&app);
    mine.added.retain(|d| *d != dir);
    mine.games.retain(|d| *d != dir);
    mine.start.remove(&dir);
    save_folders(&app, &mine)
}

/// Asks the game to close itself, so it can save. Only `force` ends it at once. False when it could not be asked.
#[tauri::command(async)]
fn stop(shelf: State<Shelf>, id: String, force: bool) -> Result<bool, String> {
    let games: Vec<Game> = shelf.games.lock().unwrap().iter().filter(|g| g.id == id).cloned().collect();
    let ids: Vec<u32> = programs_of(&games).into_iter().flat_map(|g| g.1).collect();
    if !force { return Ok(ids.is_empty() || win::ask_to_close(&ids)) }
    for id in ids { win::end(id).map_err(|e| format!("Windows did not allow it. {}", e.message()))? }
    Ok(true)
}

/// Puts new art on the shelf and returns the list with it.
fn new_art(shelf: &Shelf, id: &str, meta: art::Meta) -> Vec<Game> {
    let mut games = shelf.games.lock().unwrap();
    if let Some(g) = games.iter_mut().find(|g| g.id == id) { g.art = Some(meta) }
    games_only(&games)
}

fn game(shelf: &Shelf, id: &str) -> Result<Game, String> {
    shelf.games.lock().unwrap().iter().find(|g| g.id == id).cloned().ok_or_else(|| "That game is no longer here.".into())
}

/// Asks for a picture and uses it as the cover or the banner. None when nothing was chosen.
#[tauri::command(async)]
fn change_art(window: WebviewWindow, shelf: State<Shelf>, id: String, banner: bool) -> Result<Option<Vec<Game>>, String> {
    let g = game(&shelf, &id)?;
    let Some(file) = win::choose(owner(&window)?, true) else { return Ok(None) };
    let meta = art::replace(&g.dir, g.art.unwrap_or_default(), banner, &file).map_err(|_| "That file could not be opened as a picture. Try a JPG, PNG or WebP.")?;
    Ok(Some(new_art(&shelf, &id, meta)))
}

/// Looks the official art up again, replacing your own pictures.
#[tauri::command(async)]
fn find_art(shelf: State<Shelf>, id: String) -> Result<Vec<Game>, String> {
    let g = game(&shelf, &id)?;
    let meta = art::fetch(&g.name, &g.copies, &g.dir).map_err(|_| "The art could not be downloaded. Check your internet connection.")?;
    Ok(new_art(&shelf, &id, meta))
}

/// Puts a shortcut to the game on the desktop. Never replaces one that is already there.
#[tauri::command(async)]
fn shortcut(app: AppHandle, shelf: State<Shelf>, id: String, copy: usize) -> Result<(), String> {
    let (g, c) = (game(&shelf, &id)?, self::copy(&shelf, &id, copy)?);
    let name: String = g.name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c)).collect();
    let file = app.path().desktop_dir().map_err(|e| e.to_string())?.join(format!("{name}.lnk"));
    if file.exists() { return Err(format!("{name} already has a shortcut on your desktop.")) }
    let exe = c.target.to_lowercase().ends_with(".exe");
    let icon = if exe { None } else { art::icon(&g.dir).ok() };
    // Explorer opens the links launchers and Xbox games use
    let (target, args) = if exe { (c.target.as_str(), c.args.clone()) } else { ("explorer.exe", format!("\"{}\"", c.target)) };
    let folder = if exe { PathBuf::from(&c.target).parent().unwrap().to_path_buf() } else { PathBuf::new() };
    win::shortcut(&file, target, &args, &folder, icon.as_deref()).map_err(|e| format!("The shortcut could not be made. {}", e.message()))
}

/// Opens the place that uninstalls the game. That place asks before it removes anything.
#[tauri::command(async)]
fn uninstall(shelf: State<Shelf>, id: String, copy: usize) -> Result<(), String> {
    let c = self::copy(&shelf, &id, copy)?;
    open(&match (c.source, c.store) {
        ("Steam", Some(app)) => format!("steam://uninstall/{app}"),
        ("Epic", _) => "com.epicgames.launcher://store/library".into(),
        ("Ubisoft", _) => c.target.trim_end_matches("/0").replace("launch", "uninstall"),
        ("Folder", _) => return Err("A game without a launcher is removed by deleting its folder.".into()),
        _ => "ms-settings:appsfeatures".into(),
    }, "")
}

/// Asks for a folder and remembers it. False when nothing was chosen.
#[tauri::command(async)]
fn add_folder(app: AppHandle, window: WebviewWindow) -> Result<bool, String> {
    let Some(dir) = win::choose(owner(&window)?, false) else { return Ok(false) };
    if dir.parent().is_none() { return Err("That is a whole drive. Choose the folder your games are in.".into()) }
    if scan::games_in(&dir).is_empty() { return Err(format!("No game was found in {}.", dir.display())) }
    let mut mine = my_folders(&app);
    mine.ignored.retain(|d| *d != dir);
    if !mine.added.contains(&dir) && !scan::roots().contains(&dir) { mine.added.push(dir) }
    save_folders(&app, &mine)?;
    Ok(true)
}

/// Only forgets the folder; nothing on the disk is touched.
#[tauri::command(async)]
fn remove_folder(app: AppHandle, dir: PathBuf) -> Result<(), String> {
    let mut mine = my_folders(&app);
    mine.added.retain(|d| *d != dir);
    mine.games.retain(|d| *d != dir);
    if scan::roots().contains(&dir) && !mine.ignored.contains(&dir) { mine.ignored.push(dir) }
    save_folders(&app, &mine)
}

/// Folders that are never one game, however they look.
fn not_games(app: &AppHandle) -> Vec<PathBuf> {
    let mut keep: Vec<PathBuf> = scan::roots();
    keep.extend(["USERPROFILE", "SystemRoot", "ProgramFiles", "ProgramFiles(x86)", "ProgramData"].iter().filter_map(std::env::var_os).map(PathBuf::from));
    keep.extend(std::env::current_exe());
    keep.extend([app.path().desktop_dir(), app.path().document_dir(), app.path().download_dir()].into_iter().flatten());
    keep
}

#[derive(Serialize)]
struct Pick { dir: PathBuf, name: String, file: String }

/// Looks through every disk for games that are not in the library yet. Only reads names; adds nothing.
#[tauri::command(async)]
fn search_pc(app: AppHandle, shelf: State<Shelf>) -> Vec<Pick> {
    shelf.halt.store(false, SeqCst);
    let known: Vec<PathBuf> = shelf.games.lock().unwrap().iter().flat_map(|g| &g.copies).map(|c| c.dir.clone()).collect();
    let keep = [not_games(&app), known.clone()].concat();
    let mut out = vec![];
    let mut told = Instant::now();
    let mut step = |dir: &std::path::Path, found: usize| {
        if told.elapsed() > Duration::from_millis(150) { told = Instant::now(); let _ = app.emit("looking", (dir, found)); }
        !app.state::<Shelf>().halt.load(SeqCst)
    };
    // itch.io keeps its games in a folder that is otherwise skipped
    let itch = std::env::var_os("APPDATA").map(|d| PathBuf::from(d).join("itch").join("apps"));
    for place in itch.into_iter().chain(scan::drives().filter(|d| win::local_disk(d))) {
        if !scan::hunt(&place, 7, &keep, &known, &mut out, &mut step) { break }
    }
    *shelf.hunted.lock().unwrap() = out.clone();
    out.into_iter().map(|dir| Pick { name: scan::clean(&scan::file_name(&dir)), file: scan::start_files(&dir).first().map(|f| scan::file_name(f)).unwrap_or_default(), dir }).collect()
}

#[tauri::command]
fn halt(shelf: State<Shelf>) { shelf.halt.store(true, SeqCst) }

/// Adds games the scan found; anything else is left out.
#[tauri::command(async)]
fn add_games(app: AppHandle, shelf: State<Shelf>, dirs: Vec<PathBuf>) -> Result<(), String> {
    let found = shelf.hunted.lock().unwrap().clone();
    let mut mine = my_folders(&app);
    for d in dirs { if found.contains(&d) && !mine.games.contains(&d) { mine.games.push(d) } }
    save_folders(&app, &mine)
}

/// Starts the game with the next .exe in its folder from now on.
#[tauri::command(async)]
fn next_file(app: AppHandle, shelf: State<Shelf>, id: String, copy: usize) -> Result<Vec<Game>, String> {
    let c = self::copy(&shelf, &id, copy)?;
    if c.source != "Folder" { return Err("Only a game without a launcher has a start file.".into()) }
    let files = scan::start_files(&c.dir);
    let now = files.iter().position(|f| f.as_os_str() == c.target.as_str()).map_or(0, |i| i + 1);
    let next = files.get(now % files.len().max(1)).ok_or("That game is no longer here.")?;
    let mut mine = my_folders(&app);
    mine.start.insert(c.dir.clone(), next.clone());
    save_folders(&app, &mine)?;
    let mut games = shelf.games.lock().unwrap();
    if let Some(x) = games.iter_mut().flat_map(|g| &mut g.copies).find(|x| x.dir == c.dir) {
        x.target = next.to_string_lossy().into();
        x.file = next.file_name().unwrap_or_default().to_string_lossy().into();
    }
    Ok(games_only(&games))
}

/// Whether Windows opens the app when you sign in. `on` changes it first.
#[tauri::command(async)]
fn boot(on: Option<bool>) -> Result<bool, String> {
    let exe = format!("\"{}\"", std::env::current_exe().map_err(|e| e.to_string())?.display());
    let run = windows_registry::CURRENT_USER.create("Software\\Microsoft\\Windows\\CurrentVersion\\Run").map_err(|e| e.to_string())?;
    // the app used to have other names
    let old = ["My games", "Medley"].map(|n| run.remove_value(n).is_ok());
    let on = if old.contains(&true) { on.or(Some(true)) } else { on };
    match on { Some(true) => run.set_string(NAME, &exe), Some(false) => run.remove_value(NAME), None => Ok(()) }.map_err(|e| e.to_string())?;
    // if the app was moved the old entry no longer works, so that counts as off
    Ok(run.get_string(NAME).is_ok_and(|v| v == exe))
}

/// Closes the whole interface so the game gets the memory. The tray icon brings it back.
#[tauri::command(async)]
fn rest(window: WebviewWindow, shelf: State<Shelf>) {
    shelf.resting.store(true, SeqCst);
    let _ = window.destroy();
    thread::sleep(Duration::from_secs(2));
    unsafe { let _ = SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX); }
}

fn show(app: &AppHandle) {
    let app = app.clone();
    // a window made on the main thread would freeze it
    thread::spawn(move || {
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.set_focus();
            return;
        }
        // never bigger than the screen, also when Windows makes everything larger
        let (w, h) = app.primary_monitor().ok().flatten().map_or((1440.0, 900.0), |m| { let s = m.work_area().size.to_logical::<f64>(m.scale_factor()); (s.width, s.height) });
        let built = WebviewWindowBuilder::new(&app, "main", WebviewUrl::default()).title(NAME).inner_size(w.min(1440.0), h.min(900.0)).min_inner_size(w.min(720.0), h.min(450.0))
            .center().decorations(false).background_color(Color(8, 10, 16, 255)).build();
        match built {
            Ok(_) => { app.state::<Shelf>().resting.store(false, SeqCst); let _ = wear_icon(&app); }
            // without a window the app would sit in the tray doing nothing
            Err(e) => { eprintln!("no window: {e}"); app.exit(1) }
        }
    });
}

/// Gives memory back while another window is in use, and pauses the page completely while minimised.
fn doze(window: &WebviewWindow, idle: bool, minimised: bool) {
    let _ = window.with_webview(move |view| unsafe {
        let controller = view.controller();
        let _ = controller.SetIsVisible(!minimised);
        let Ok(core) = controller.CoreWebView2() else { return };
        if let Ok(c) = core.cast::<ICoreWebView2_19>() {
            let _ = c.SetMemoryUsageTargetLevel(if idle { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW } else { COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL });
        }
        if let (true, Ok(c)) = (minimised, core.cast::<ICoreWebView2_3>()) {
            let _ = c.TrySuspend(&TrySuspendCompletedHandler::create(Box::new(|_, _| Ok(()))));
        }
    });
}

fn main() {
    let last = Mutex::new((false, false));
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show(app)))
        .manage(Shelf::default())
        .invoke_handler(tauri::generate_handler![library, play, open_folder, places, add_folder, remove_folder, search_pc, halt, add_games, next_file, running, times, delete_game, stop, change_art, find_art, shortcut, uninstall, boot, app_icon, rest])
        .on_window_event(move |window, event| {
            if !matches!(event, WindowEvent::Resized(_) | WindowEvent::Focused(_)) { return }
            let minimised = window.is_minimized().unwrap_or(false);
            let now = (minimised || !window.is_focused().unwrap_or(true), minimised);
            if std::mem::replace(&mut *last.lock().unwrap(), now) != now {
                if let Some(w) = window.app_handle().get_webview_window("main") { doze(&w, now.0, now.1) }
            }
        })
        .setup(|app| {
            let menu = Menu::with_items(app, &[&MenuItem::with_id(app, "open", format!("Open {NAME}"), true, None::<&str>)?, &MenuItem::with_id(app, "quit", "Quit", true, None::<&str>)?])?;
            TrayIconBuilder::with_id("main").icon(app.default_window_icon().unwrap().clone()).tooltip(NAME).menu(&menu).show_menu_on_left_click(false)
                .on_menu_event(|app, e| if e.id == "quit" { app.exit(0) } else { show(app) })
                .on_tray_icon_event(|tray, e| if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e { show(tray.app_handle()) })
                .build(app)?;
            show(app.handle());
            let app = app.handle().clone();
            thread::spawn(move || count_time(&app));
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app could not start")
        .run(|app, event| {
            // closing the window quits, unless it closed to make room for a game
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                if app.state::<Shelf>().resting.load(SeqCst) { api.prevent_exit() }
            }
        });
}
