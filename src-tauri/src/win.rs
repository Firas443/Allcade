//! The few things only Windows itself can do: read an icon, ask for a file, tell the free space, see and stop programs.
use image::RgbaImage;
use std::{error::Error, path::{Path, PathBuf}};
use windows::{core::{w, Interface, BOOL, HSTRING, PWSTR}, Win32::{
    Foundation::{CloseHandle, HWND, LPARAM, SIZE, WPARAM},
    Graphics::Gdi::{DeleteObject, GetDC, GetDIBits, ReleaseDC, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS},
    Storage::{FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW}, Packaging::Appx::GetPackageFamilyName},
    System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
    System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS},
    System::Threading::{OpenProcess, QueryFullProcessImageNameW, TerminateProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE},
    UI::HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
    UI::WindowsAndMessaging::{CreateIcon, EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, SendMessageW, ICON_BIG, ICON_SMALL, SM_CXICON, SM_CXSMICON, WM_CLOSE, WM_SETICON},
    UI::Shell::{Common::COMDLG_FILTERSPEC, FileOpenDialog, FileOperation, IFileOpenDialog, IFileOperation, IShellItem, FOFX_RECYCLEONDELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_WANTNUKEWARNING, IShellLinkW, ShellLink, IShellItemImageFactory, SHCreateItemFromParsingName, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH, SIIGBF_ICONONLY},
}};

/// Saves the icon inside an .exe as a picture.
pub fn save_icon(exe: &Path, to: &Path) -> Result<(), Box<dyn Error>> {
    const SIDE: i32 = 128;
    let mut px = vec![0u8; (SIDE * SIDE * 4) as usize];
    // a negative height means the first row is the top one
    let mut info = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: size_of::<BITMAPINFOHEADER>() as u32, biWidth: SIDE, biHeight: -SIDE, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
    let rows = unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(exe), None)?;
        let bitmap = item.GetImage(SIZE { cx: SIDE, cy: SIDE }, SIIGBF_ICONONLY)?;
        let dc = GetDC(None);
        let rows = GetDIBits(dc, bitmap, 0, SIDE as u32, Some(px.as_mut_ptr() as _), &mut info, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bitmap.into());
        rows
    };
    if rows != SIDE { return Err("the icon could not be read".into()) }
    straighten(&mut px);
    std::fs::create_dir_all(to.parent().unwrap())?;
    Ok(RgbaImage::from_raw(SIDE as u32, SIDE as u32, px).unwrap().save(to)?)
}

/// Windows gives blue first and colors already dimmed by their transparency; a PNG wants neither.
fn straighten(px: &mut [u8]) {
    for p in px.chunks_exact_mut(4) {
        p.swap(0, 2);
        let a = p[3] as u32;
        if a > 0 { for c in &mut p[..3] { *c = (*c as u32 * 255 / a).min(255) as u8 } }
    }
}

/// Windows' own window for choosing a folder or a picture. None when it is cancelled.
pub fn choose(owner: HWND, picture: bool) -> Option<PathBuf> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        if picture {
            dialog.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.jfif;*.png;*.webp") }]).ok()?;
            dialog.SetOptions(FOS_FORCEFILESYSTEM).ok()?;
            dialog.SetTitle(w!("Choose a picture")).ok()?;
        } else {
            dialog.SetOptions(FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM).ok()?;
            dialog.SetTitle(w!("Choose a folder with games")).ok()?;
        }
        dialog.Show(Some(owner)).ok()?;
        let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as _));
        path.map(PathBuf::from)
    }
}

/// Moves a folder to the Recycle Bin. Windows itself asks first when it is too big for the bin and would be gone for good.
pub fn recycle(owner: HWND, dir: &Path) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let work: IFileOperation = CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        work.SetOwnerWindow(owner)?;
        work.SetOperationFlags(FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_WANTNUKEWARNING | FOFX_RECYCLEONDELETE)?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dir), None)?;
        work.DeleteItem(&item, None)?;
        work.PerformOperations()
    }
}

/// Gives a window its picture in the title bar and on the taskbar, each at the exact size Windows shows it.
pub fn window_icon(window: HWND, picture: &RgbaImage) -> windows::core::Result<()> {
    for (kind, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        unsafe {
            let n = GetSystemMetricsForDpi(metric, GetDpiForWindow(window)).max(16);
            let mut px = image::imageops::resize(picture, n as u32, n as u32, image::imageops::FilterType::Lanczos3).into_raw();
            // Windows wants blue first
            px.chunks_exact_mut(4).for_each(|p| p.swap(0, 2));
            let mask = vec![0u8; (n * n) as usize];
            let icon = CreateIcon(None, n, n, 1, 32, mask.as_ptr(), px.as_ptr())?;
            SendMessageW(window, WM_SETICON, Some(WPARAM(kind as usize)), Some(LPARAM(icon.0 as isize)));
        }
    }
    Ok(())
}

/// Writes a Windows shortcut (.lnk).
pub fn shortcut(file: &Path, target: &str, args: &str, folder: &Path, icon: Option<&Path>) -> windows::core::Result<()> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(target))?;
        link.SetArguments(&HSTRING::from(args))?;
        link.SetWorkingDirectory(&HSTRING::from(folder))?;
        if let Some(i) = icon { link.SetIconLocation(&HSTRING::from(i), 0)? }
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(file), true)
    }
}

/// A disk inside or plugged into this PC, not one on the network.
pub fn local_disk(drive: &Path) -> bool { matches!(unsafe { GetDriveTypeW(&HSTRING::from(drive)) }, 2 | 3) }

pub fn free_space(drive: &str) -> Option<u64> {
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(&HSTRING::from(drive), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

pub struct Program {
    pub id: u32,
    pub exe: PathBuf,
    /// Only Xbox and Store apps have one.
    pub family: String,
}

/// Every program running now that Windows lets us look at.
pub fn programs() -> Vec<Program> {
    let mut out = vec![];
    unsafe {
        let Ok(list) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(list, &mut e).is_ok();
        while more {
            if let Ok(p) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let (mut path, mut len) = ([0u16; 1024], 1024);
                let (mut family, mut size) = ([0u16; 128], 128);
                if QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, PWSTR(path.as_mut_ptr()), &mut len).is_ok() {
                    let family = if GetPackageFamilyName(p, &mut size, Some(PWSTR(family.as_mut_ptr()))).is_ok() { String::from_utf16_lossy(&family[..size as usize - 1]) } else { String::new() };
                    out.push(Program { id: e.th32ProcessID, exe: String::from_utf16_lossy(&path[..len as usize]).into(), family });
                }
                let _ = CloseHandle(p);
            }
            more = Process32NextW(list, &mut e).is_ok();
        }
        let _ = CloseHandle(list);
    }
    out
}

/// Asks the programs to close, like pressing the X on their windows. False when they have no window.
pub fn ask_to_close(ids: &[u32]) -> bool {
    unsafe extern "system" fn each(window: HWND, seen: LPARAM) -> BOOL {
        let seen = &mut *(seen.0 as *mut (&[u32], bool));
        let mut id = 0;
        GetWindowThreadProcessId(window, Some(&mut id));
        if seen.0.contains(&id) && IsWindowVisible(window).as_bool() && PostMessageW(Some(window), WM_CLOSE, WPARAM(0), LPARAM(0)).is_ok() { seen.1 = true }
        true.into()
    }
    let mut seen = (ids, false);
    let _ = unsafe { EnumWindows(Some(each), LPARAM(&mut seen as *mut _ as isize)) };
    seen.1
}

pub fn end(id: u32) -> windows::core::Result<()> {
    unsafe {
        let p = OpenProcess(PROCESS_TERMINATE, false, id)?;
        let done = TerminateProcess(p, 1);
        let _ = CloseHandle(p);
        done
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn icon_colors() {
        let mut px = [10, 20, 30, 255, 0, 64, 128, 128, 0, 0, 0, 0];
        super::straighten(&mut px);
        assert_eq!(px, [30, 20, 10, 255, 255, 127, 0, 128, 0, 0, 0, 0]);
    }
}
