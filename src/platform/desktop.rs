use super::GameWindow;
use anyhow::{Context, Result, anyhow, ensure};
use std::{ffi::c_void, mem, ptr, thread, time::Duration};
use windows_sys::{
    Win32::{
        Foundation::HWND,
        System::{
            Com::{
                CLSCTX_ALL, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize,
            },
            Registry::{
                HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW,
            },
        },
    },
    core::GUID,
};

const CLSID_IMMERSIVE_SHELL: GUID = GUID {
    data1: 0xc2f03a33,
    data2: 0x21f5,
    data3: 0x47fa,
    data4: [0xb4, 0xbb, 0x15, 0x63, 0x62, 0xa2, 0xf2, 0x39],
};
const IID_SERVICE_PROVIDER: GUID = GUID {
    data1: 0x6d5140c1,
    data2: 0x7436,
    data3: 0x11ce,
    data4: [0x80, 0x34, 0x00, 0xaa, 0x00, 0x60, 0x09, 0xfa],
};
const CLSID_VDM_INTERNAL: GUID = GUID {
    data1: 0xc5e0cdca,
    data2: 0x7b6e,
    data3: 0x41b2,
    data4: [0x9f, 0xc4, 0xd9, 0x39, 0x75, 0xcc, 0x46, 0x7b],
};
const IID_VDM_INTERNAL: GUID = GUID {
    data1: 0x53f5ca0b,
    data2: 0x158f,
    data3: 0x4124,
    data4: [0x90, 0x0c, 0x05, 0x71, 0x58, 0x06, 0x0b, 0x27],
};
const IID_APPVIEW: GUID = GUID {
    data1: 0x1841c6d7,
    data2: 0x4f9d,
    data3: 0x42c0,
    data4: [0xaf, 0x41, 0x87, 0x47, 0x53, 0x8f, 0x10, 0xe5],
};
const IID_DESKTOP: GUID = GUID {
    data1: 0x3f07f4be,
    data2: 0xb107,
    data3: 0x441a,
    data4: [0xaf, 0x0f, 0x39, 0xd8, 0x25, 0x29, 0x07, 0x2c],
};
const CLSID_VDM: GUID = GUID::from_u128(0xaa509086_5ca9_4c25_8f95_589d3c07b48a);
const IID_VDM: GUID = GUID::from_u128(0xa5cd92ff_29be_454c_8d04_d82879fb3f1b);
const REG_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\VirtualDesktops";

struct ComPtr(*mut c_void);
impl ComPtr {
    fn new(p: *mut c_void) -> Self {
        Self(p)
    }
    fn p(&self) -> *mut c_void {
        self.0
    }
    fn release(&mut self) {
        if self.0.is_null() {
            return;
        }
        // SAFETY: IUnknown::Release is vtable slot 2 on this owned COM pointer.
        unsafe {
            let f: unsafe extern "system" fn(*mut c_void) -> u32 = vmethod(self.0, 2);
            f(self.0);
        }
        self.0 = ptr::null_mut();
    }
}
impl Drop for ComPtr {
    fn drop(&mut self) {
        self.release();
    }
}
unsafe fn vmethod<T: Copy>(p: *mut c_void, index: usize) -> T {
    // SAFETY: Caller guarantees a live COM interface and a vtable slot with the requested signature.
    let vt = unsafe { *(p as *mut *mut *mut c_void) };
    let address = unsafe { *vt.add(index) };
    unsafe { mem::transmute_copy(&address) }
}
struct Apartment;
impl Apartment {
    fn new() -> Result<Self> {
        // SAFETY: Initializes the calling thread in a single-threaded COM apartment; Drop balances it.
        let hr = unsafe { CoInitializeEx(ptr::null_mut(), COINIT_APARTMENTTHREADED as u32) };
        ensure!(hr >= 0, "COM initialization failed: {hr:#x}");
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: This thread successfully initialized COM in Apartment::new.
        unsafe {
            CoUninitialize();
        }
    }
}

pub struct VirtualDesktop {
    internal: ComPtr,
    collection: ComPtr,
    public: ComPtr,
    apartment: Option<Apartment>,
}
impl VirtualDesktop {
    pub fn new() -> Result<Self> {
        let apartment = Apartment::new()?;
        let mut shell = ptr::null_mut();
        // SAFETY: GUID constants are valid; the null outer object requests a standalone COM object; shell is an output pointer.
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_IMMERSIVE_SHELL,
                ptr::null_mut(),
                CLSCTX_ALL,
                &IID_SERVICE_PROVIDER,
                &mut shell,
            )
        };
        ensure!(
            hr >= 0 && !shell.is_null(),
            "ImmersiveShell init failed: {hr:#x}"
        );
        let shell = ComPtr::new(shell);
        let query = |class: &GUID, iid: &GUID| -> Result<ComPtr> {
            let mut out = ptr::null_mut();
            // SAFETY: ImmersiveShell exposes IServiceProvider::QueryService at vtable slot 3; out is writable.
            let f: unsafe extern "system" fn(
                *mut c_void,
                *const GUID,
                *const GUID,
                *mut *mut c_void,
            ) -> i32 = unsafe { vmethod(shell.p(), 3) };
            let hr = unsafe { f(shell.p(), class, iid, &mut out) };
            ensure!(hr >= 0 && !out.is_null(), "QueryService failed: {hr:#x}");
            Ok(ComPtr::new(out))
        };
        let internal = query(&CLSID_VDM_INTERNAL, &IID_VDM_INTERNAL)?;
        let collection = query(&IID_APPVIEW, &IID_APPVIEW)?;
        let mut public = ptr::null_mut();
        let hr = unsafe {
            CoCreateInstance(
                &CLSID_VDM,
                ptr::null_mut(),
                CLSCTX_ALL,
                &IID_VDM,
                &mut public,
            )
        };
        ensure!(
            hr >= 0 && !public.is_null(),
            "VirtualDesktopManager init failed: {hr:#x}"
        );
        drop(shell);
        Ok(Self {
            internal,
            collection,
            public: ComPtr::new(public),
            apartment: Some(apartment),
        })
    }
    pub fn count(&self) -> Result<i32> {
        let mut n = 0;
        // SAFETY: IVirtualDesktopManagerInternal::GetCount is slot 3 and n is writable.
        let f: unsafe extern "system" fn(*mut c_void, *mut i32) -> i32 =
            unsafe { vmethod(self.internal.p(), 3) };
        let hr = unsafe { f(self.internal.p(), &mut n) };
        ensure!(hr >= 0, "GetCount failed: {hr:#x}");
        Ok(n)
    }
    pub(super) fn live_ids(&self) -> Result<Vec<[u8; 16]>> {
        self.desktop_list()?.iter().map(Self::id).collect()
    }
    fn desktop_list(&self) -> Result<Vec<ComPtr>> {
        let mut arr = ptr::null_mut();
        // SAFETY: GetDesktops is vtable slot 7 and arr is an output IObjectArray pointer.
        let get: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            unsafe { vmethod(self.internal.p(), 7) };
        let hr = unsafe { get(self.internal.p(), &mut arr) };
        ensure!(hr >= 0 && !arr.is_null(), "GetDesktops failed: {hr:#x}");
        let arr = ComPtr::new(arr);
        let mut n = 0;
        // SAFETY: IObjectArray::GetCount is slot 3; n is writable.
        let count: unsafe extern "system" fn(*mut c_void, *mut u32) -> i32 =
            unsafe { vmethod(arr.p(), 3) };
        let hr = unsafe { count(arr.p(), &mut n) };
        ensure!(hr >= 0, "IObjectArray::GetCount failed: {hr:#x}");
        let mut out = Vec::new();
        for i in 0..n {
            let mut item = ptr::null_mut();
            // SAFETY: IObjectArray::GetAt is slot 4; IID_DESKTOP identifies the requested interface.
            let at: unsafe extern "system" fn(
                *mut c_void,
                u32,
                *const GUID,
                *mut *mut c_void,
            ) -> i32 = unsafe { vmethod(arr.p(), 4) };
            let hr = unsafe { at(arr.p(), i, &IID_DESKTOP, &mut item) };
            ensure!(
                hr >= 0 && !item.is_null(),
                "Get desktop {i} failed: {hr:#x}"
            );
            out.push(ComPtr::new(item));
        }
        Ok(out)
    }
    fn id(desktop: &ComPtr) -> Result<[u8; 16]> {
        let mut id = GUID::default();
        // SAFETY: IVirtualDesktop::GetId is slot 4 and id is writable.
        let get: unsafe extern "system" fn(*mut c_void, *mut GUID) -> i32 =
            unsafe { vmethod(desktop.p(), 4) };
        let hr = unsafe { get(desktop.p(), &mut id) };
        ensure!(hr >= 0, "Get desktop ID failed: {hr:#x}");
        Ok(guid_bytes(&id))
    }
    fn find(&self, wanted: [u8; 16]) -> Result<ComPtr> {
        for desktop in self.desktop_list()? {
            if Self::id(&desktop)? == wanted {
                return Ok(desktop);
            }
        }
        Err(anyhow!("Virtual desktop ID not found"))
    }
    pub fn current_id(&self) -> Result<[u8; 16]> {
        let mut desktop = ptr::null_mut();
        // SAFETY: GetCurrentDesktop on this manager IID is slot 6.
        let get: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            unsafe { vmethod(self.internal.p(), 6) };
        let hr = unsafe { get(self.internal.p(), &mut desktop) };
        ensure!(
            hr >= 0 && !desktop.is_null(),
            "Get current virtual desktop failed: {hr:#x}"
        );
        Self::id(&ComPtr::new(desktop))
    }
    fn second_desktop(&self) -> Result<[u8; 16]> {
        if let Some(second) = self.desktop_list()?.get(1) {
            return Self::id(second);
        }
        // CreateDesktop on this manager IID is slot 11. Creating a desktop
        // through the shell interface leaves the current desktop active.
        let create: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> i32 =
            unsafe { vmethod(self.internal.p(), 11) };
        let mut created = ptr::null_mut();
        let hr = unsafe { create(self.internal.p(), &mut created) };
        ensure!(
            hr >= 0 && !created.is_null(),
            "Could not create Desktop 2: {hr:#x}"
        );
        let _created = ComPtr::new(created);
        let desktops = self.desktop_list()?;
        Self::id(desktops.get(1).context("Desktop 2 is unavailable")?)
    }
    pub fn window_desktop(&self, game: GameWindow) -> Result<[u8; 16]> {
        ensure!(game.is_open(), "The selected window closed");
        let mut id = GUID::default();
        // SAFETY: IVirtualDesktopManager::GetWindowDesktopId is slot 4.
        let get: unsafe extern "system" fn(*mut c_void, HWND, *mut GUID) -> i32 =
            unsafe { vmethod(self.public.p(), 4) };
        let hr = unsafe { get(self.public.p(), game.hwnd(), &mut id) };
        ensure!(hr >= 0, "Get window's virtual desktop failed: {hr:#x}");
        Ok(guid_bytes(&id))
    }
    fn window_view(&self, hwnd: HWND) -> Result<ComPtr, i32> {
        let mut view = ptr::null_mut();
        // SAFETY: IApplicationViewCollection::GetViewForHwnd is slot 6; view is a writable COM output.
        let get: unsafe extern "system" fn(*mut c_void, HWND, *mut *mut c_void) -> i32 =
            unsafe { vmethod(self.collection.p(), 6) };
        let hr = unsafe { get(self.collection.p(), hwnd, &mut view) };
        if hr < 0 {
            return Err(hr);
        }
        if view.is_null() {
            return Err(windows_sys::Win32::Foundation::E_POINTER);
        }
        Ok(ComPtr::new(view))
    }
    fn move_window(&self, game: GameWindow, id: [u8; 16]) -> Result<()> {
        let d = self.find(id)?;
        ensure!(game.is_open(), "The selected window closed");
        let view = self
            .window_view(game.hwnd())
            .map_err(|hr| anyhow!("Get game window view failed: {hr:#x}"))?;
        // SAFETY: Internal manager, view and desktop pointers are valid and retained for the call.
        let move_view: unsafe extern "system" fn(*mut c_void, *mut c_void, *mut c_void) -> i32 =
            unsafe { vmethod(self.internal.p(), 4) };
        let hr = unsafe { move_view(self.internal.p(), view.p(), d.p()) };
        ensure!(hr >= 0, "Move game window failed: {hr:#x}");
        for _ in 0..20 {
            if self.window_desktop(game)? == id {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(25));
        }
        anyhow::bail!("Windows did not move the game to the requested desktop")
    }
}
impl Drop for VirtualDesktop {
    fn drop(&mut self) {
        self.internal.release();
        self.collection.release();
        self.public.release();
        self.apartment.take();
    }
}
fn guid_bytes(g: &GUID) -> [u8; 16] {
    // SAFETY: GUID is a 16-byte C-layout value; registry IDs store this exact Windows representation.
    unsafe {
        let src = std::slice::from_raw_parts(g as *const GUID as *const u8, 16);
        let mut out = [0; 16];
        out.copy_from_slice(src);
        out
    }
}

pub fn desktop_ids() -> Result<(Vec<[u8; 16]>, [u8; 16])> {
    let path: Vec<u16> = REG_PATH.encode_utf16().chain(Some(0)).collect();
    let mut key: HKEY = ptr::null_mut();
    // SAFETY: Registry path is nul-terminated; key is a writable handle output and is closed below.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, path.as_ptr(), 0, KEY_READ, &mut key) };
    ensure!(rc == 0, "Open virtual desktop registry key failed: {rc:#x}");
    let read = |name: &str| -> Result<Vec<u8>> {
        let n: Vec<u16> = name.encode_utf16().chain(Some(0)).collect();
        let (mut size, mut ty) = (0u32, 0u32);
        // SAFETY: Null data requests the value size; key and name stay valid.
        let rc = unsafe {
            RegQueryValueExW(
                key,
                n.as_ptr(),
                ptr::null(),
                &mut ty,
                ptr::null_mut(),
                &mut size,
            )
        };
        ensure!(rc == 0, "Read registry value size failed: {rc:#x}");
        let mut data = vec![0u8; size as usize];
        // SAFETY: data provides size writable bytes as returned by the preceding query.
        let rc = unsafe {
            RegQueryValueExW(
                key,
                n.as_ptr(),
                ptr::null(),
                &mut ty,
                data.as_mut_ptr(),
                &mut size,
            )
        };
        ensure!(rc == 0, "Read registry value failed: {rc:#x}");
        data.truncate(size as usize);
        Ok(data)
    };
    let result = (|| {
        let all = read("VirtualDesktopIDs")?;
        let active = read("CurrentVirtualDesktop")?;
        ensure!(
            all.len() >= 16 && all.len() % 16 == 0 && active.len() == 16,
            "Invalid virtual desktop registry data"
        );
        let ids = all
            .as_chunks::<16>()
            .0
            .iter()
            .map(|c| {
                let mut id = [0u8; 16];
                id.copy_from_slice(c);
                id
            })
            .collect();
        let mut current = [0u8; 16];
        current.copy_from_slice(&active);
        Ok((ids, current))
    })();
    // SAFETY: key was successfully opened above.
    unsafe {
        RegCloseKey(key);
    }
    result
}
/// Tracks only the selected game's placement for the lifetime of a search.
pub struct GameDesktop<'a> {
    desktops: &'a VirtualDesktop,
    game: GameWindow,
    original: Option<[u8; 16]>,
}
impl<'a> GameDesktop<'a> {
    pub fn new(desktops: &'a VirtualDesktop, game: GameWindow) -> Self {
        Self {
            desktops,
            game,
            original: None,
        }
    }
    pub fn hide(&mut self) -> Result<()> {
        let origin = self.desktops.window_desktop(self.game)?;
        // A pinned window can have a special ID and cannot be restored by moving it.
        self.desktops
            .find(origin)
            .context("Unpin the game from all desktops before starting hidden mode")?;
        let second = self.desktops.second_desktop()?;
        ensure!(
            second != self.desktops.current_id()?,
            "Desktop 2 is active. Start a hidden search from another desktop"
        );
        if origin != second {
            // Record the origin before moving so a partial failure still gets cleaned up.
            self.original = Some(origin);
            self.desktops.move_window(self.game, second)?;
        }
        Ok(())
    }
    pub fn restore(&mut self) -> Result<()> {
        if let Some(origin) = self.original
            && self.game.is_open()
            && self.desktops.window_desktop(self.game)? != origin
        {
            self.desktops
                .move_window(self.game, origin)
                .context("Could not restore the game to its original desktop")?;
        }
        self.original = None;
        Ok(())
    }
}
impl Drop for GameDesktop<'_> {
    fn drop(&mut self) {
        // Normal exits report errors explicitly. Keep a final attempt for unwinding.
        if self.original.is_some() {
            let _ = self.restore();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/windows/virtual_desktop.rs"]
mod integration;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn immersive_shell_identifier_matches_original_windows_bytes() {
        assert_eq!(
            guid_bytes(&CLSID_IMMERSIVE_SHELL),
            [
                0x33, 0x3a, 0xf0, 0xc2, 0xf5, 0x21, 0xfa, 0x47, 0xb4, 0xbb, 0x15, 0x63, 0x62, 0xa2,
                0xf2, 0x39
            ]
        );
    }
}
