//! "DropTa to iPhone / Mac" in the Windows 11 File Explorer context menu.
//!
//! Windows 11's compact menu only shows commands from *packaged* apps, implemented as COM objects
//! with `IExplorerCommand`. SyncTa registers this DLL through a sparse package (see
//! `packaging/AppxManifest.xml`); Explorer loads it in a surrogate process. On click it starts
//! `SyncTa.exe send <files…>` from the same folder, which queues the files for Apple devices.
#![cfg(windows)]
#![allow(non_snake_case)]

use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};

use windows::core::{implement, InRef, Interface, Result, BOOL, GUID, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_NOTIMPL, HMODULE, S_FALSE, S_OK,
};
use windows::Win32::System::Com::{CoTaskMemFree, IBindCtx, IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::{
    GetModuleFileNameW, GetModuleHandleExW, GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS,
    GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
};
use windows::Win32::UI::Shell::{
    IEnumExplorerCommand, IExplorerCommand, IExplorerCommand_Impl, IShellItemArray, SHStrDupW,
    ECF_DEFAULT, ECS_ENABLED, SIGDN_FILESYSPATH,
};

/// Must match `Clsid` in packaging/AppxManifest.xml.
pub const CLSID_DROPTA: GUID = GUID::from_u128(0x76FF5684_77B9_4966_A2C8_3F0EADEFD11A);

static OBJECTS: AtomicUsize = AtomicUsize::new(0);

/// Folder containing this DLL (SyncTa.exe sits next to it).
fn own_folder() -> Option<std::path::PathBuf> {
    unsafe {
        let mut module = HMODULE::default();
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(own_folder as *const () as *const u16),
            &mut module,
        )
        .ok()?;
        let mut buf = [0u16; 1024];
        let len = GetModuleFileNameW(Some(module), &mut buf) as usize;
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len]));
        path.parent().map(|p| p.to_path_buf())
    }
}

fn dup(s: &str) -> Result<PWSTR> {
    let wide: Vec<u16> = s.encode_utf16().chain(Some(0)).collect();
    unsafe { SHStrDupW(PCWSTR(wide.as_ptr())) }
}

fn selected_paths(items: &IShellItemArray) -> Result<Vec<String>> {
    let mut paths = Vec::new();
    unsafe {
        for i in 0..items.GetCount()? {
            let item = items.GetItemAt(i)?;
            if let Ok(name) = item.GetDisplayName(SIGDN_FILESYSPATH) {
                paths.push(name.to_string().unwrap_or_default());
                CoTaskMemFree(Some(name.0 as *const c_void));
            }
        }
    }
    Ok(paths)
}

#[implement(IExplorerCommand)]
struct DropTaCommand;

impl DropTaCommand {
    fn new() -> Self {
        OBJECTS.fetch_add(1, Ordering::SeqCst);
        DropTaCommand
    }
}

impl Drop for DropTaCommand {
    fn drop(&mut self) {
        OBJECTS.fetch_sub(1, Ordering::SeqCst);
    }
}

impl IExplorerCommand_Impl for DropTaCommand_Impl {
    fn GetTitle(&self, _items: InRef<'_, IShellItemArray>) -> Result<PWSTR> {
        dup("DropTa to iPhone / Mac")
    }

    fn GetIcon(&self, _items: InRef<'_, IShellItemArray>) -> Result<PWSTR> {
        let exe = own_folder().ok_or(E_NOTIMPL)?.join("SyncTa.exe");
        dup(&format!("{},0", exe.display()))
    }

    fn GetToolTip(&self, _items: InRef<'_, IShellItemArray>) -> Result<PWSTR> {
        dup("Queue for your iPhone, iPad or Mac (run GetTa there)")
    }

    fn GetCanonicalName(&self) -> Result<GUID> {
        Ok(CLSID_DROPTA)
    }

    fn GetState(&self, _items: InRef<'_, IShellItemArray>, _ok_to_be_slow: BOOL) -> Result<u32> {
        Ok(ECS_ENABLED.0 as u32)
    }

    fn Invoke(&self, items: InRef<'_, IShellItemArray>, _bind: InRef<'_, IBindCtx>) -> Result<()> {
        let Some(items) = items.as_ref() else {
            return Ok(());
        };
        let paths = selected_paths(items)?;
        if paths.is_empty() {
            return Ok(());
        }
        let exe = own_folder().ok_or(E_NOTIMPL)?.join("SyncTa.exe");
        std::process::Command::new(exe)
            .arg("send")
            .args(paths)
            .spawn()
            .map_err(|_| windows::core::Error::from(E_NOTIMPL))?;
        Ok(())
    }

    fn GetFlags(&self) -> Result<u32> {
        Ok(ECF_DEFAULT.0 as u32)
    }

    fn EnumSubCommands(&self) -> Result<IEnumExplorerCommand> {
        Err(E_NOTIMPL.into())
    }
}

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: InRef<'_, windows::core::IUnknown>,
        riid: *const GUID,
        object: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IExplorerCommand = DropTaCommand::new().into();
        unsafe { command.query(riid, object).ok() }
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// COM entry point: hand out the class factory for our CLSID.
///
/// # Safety
/// Called by COM with valid pointers: `clsid` and `riid` point to GUIDs and `object` to writable
/// storage for an interface pointer. Null pointers are rejected with `E_POINTER`.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    riid: *const GUID,
    object: *mut *mut c_void,
) -> HRESULT {
    if clsid.is_null() || riid.is_null() || object.is_null() {
        return windows::Win32::Foundation::E_POINTER;
    }
    *object = std::ptr::null_mut();
    if *clsid != CLSID_DROPTA {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    factory.query(riid, object)
}

/// COM entry point: the DLL may be unloaded once no command objects are alive.
#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if OBJECTS.load(Ordering::SeqCst) == 0 {
        S_OK
    } else {
        S_FALSE
    }
}
