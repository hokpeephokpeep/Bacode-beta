use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;
use windows::core::{implement, BOOL, Result, HRESULT};
use windows::Win32::Foundation::{
    DRAGDROP_S_CANCEL, DRAGDROP_S_DROP, DRAGDROP_S_USEDEFAULTCURSORS, DV_E_FORMATETC,
    E_NOTIMPL, HGLOBAL, S_OK,
};
use windows::Win32::System::Com::{
    IDataObject, IDataObject_Impl, IEnumFORMATETC, DVASPECT_CONTENT, FORMATETC, STGMEDIUM,
    TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT,
};
use windows::Win32::System::Ole::{
    DoDragDrop, IDropSource, IDropSource_Impl, DROPEFFECT, DROPEFFECT_COPY,
};
use windows::Win32::UI::Shell::DROPFILES;

#[implement(IDropSource)]
struct SimpleDropSource;

impl IDropSource_Impl for SimpleDropSource_Impl {
    fn QueryContinueDrag(&self, fescapepressed: BOOL, grfkeystate: windows::Win32::System::SystemServices::MODIFIERKEYS_FLAGS) -> HRESULT {
        if fescapepressed.as_bool() {
            return DRAGDROP_S_CANCEL;
        }
        // MK_LBUTTON = 0x0001
        if (grfkeystate.0 & 0x0001) == 0 {
            return DRAGDROP_S_DROP;
        }
        S_OK
    }

    fn GiveFeedback(&self, _dweffect: DROPEFFECT) -> HRESULT {
        DRAGDROP_S_USEDEFAULTCURSORS
    }
}

#[implement(IDataObject)]
struct FileDropDataObject {
    path_utf16: Vec<u16>,
}

impl FileDropDataObject {
    fn new(path: &Path) -> Self {
        let mut wide: Vec<u16> = OsStr::new(path).encode_wide().collect();
        wide.push(0); // null-terminate file path
        wide.push(0); // double-null terminate DROPFILES list
        Self { path_utf16: wide }
    }

    fn is_hdrop(&self, fmt: &FORMATETC) -> bool {
        // CF_HDROP = 15
        fmt.cfFormat == 15
            && (fmt.tymed & (TYMED_HGLOBAL.0 as u32)) != 0
            && (fmt.dwAspect & DVASPECT_CONTENT.0) != 0
    }

    fn make_hdrop_medium(&self) -> Result<STGMEDIUM> {
        let header_size = std::mem::size_of::<DROPFILES>();
        let data_bytes = self.path_utf16.len() * 2;
        let total = header_size + data_bytes;

        unsafe {
            let hmem: HGLOBAL = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, total)?;
            let ptr_mem = GlobalLock(hmem) as *mut u8;
            if ptr_mem.is_null() {
                return Err(windows::core::Error::from_thread());
            }

            let df = ptr_mem as *mut DROPFILES;
            (*df).pFiles = header_size as u32;
            (*df).fWide = BOOL(1);

            let dst = ptr_mem.add(header_size) as *mut u16;
            ptr::copy_nonoverlapping(self.path_utf16.as_ptr(), dst, self.path_utf16.len());

            let _ = GlobalUnlock(hmem);

            Ok(STGMEDIUM {
                tymed: TYMED_HGLOBAL.0 as u32,
                u: windows::Win32::System::Com::STGMEDIUM_0 { hGlobal: hmem },
                pUnkForRelease: std::mem::ManuallyDrop::new(None),
            })
        }
    }
}

impl IDataObject_Impl for FileDropDataObject_Impl {
    fn GetData(&self, pformatetcin: *const FORMATETC) -> Result<STGMEDIUM> {
        let fmt = unsafe { &*pformatetcin };
        if self.is_hdrop(fmt) {
            self.make_hdrop_medium()
        } else {
            Err(DV_E_FORMATETC.into())
        }
    }

    fn GetDataHere(&self, _pformatetc: *const FORMATETC, _pmedium: *mut STGMEDIUM) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryGetData(&self, pformatetc: *const FORMATETC) -> HRESULT {
        let fmt = unsafe { &*pformatetc };
        if self.is_hdrop(fmt) {
            S_OK
        } else {
            DV_E_FORMATETC
        }
    }

    fn GetCanonicalFormatEtc(
        &self,
        _pformatectin: *const FORMATETC,
        pformatetcout: *mut FORMATETC,
    ) -> HRESULT {
        unsafe {
            if !pformatetcout.is_null() {
                (*pformatetcout).ptd = ptr::null_mut();
            }
        }
        E_NOTIMPL
    }

    fn SetData(
        &self,
        _pformatetc: *const FORMATETC,
        _pmedium: *const STGMEDIUM,
        _frelease: BOOL,
    ) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumFormatEtc(&self, _dwdirection: u32) -> Result<IEnumFORMATETC> {
        Err(E_NOTIMPL.into())
    }

    fn DAdvise(
        &self,
        _pformatetc: *const FORMATETC,
        _advf: u32,
        _padvsink: windows::core::Ref<'_, windows::Win32::System::Com::IAdviseSink>,
    ) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn DUnadvise(&self, _dwconnection: u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn EnumDAdvise(&self) -> Result<windows::Win32::System::Com::IEnumSTATDATA> {
        Err(E_NOTIMPL.into())
    }
}

/// Starts a native Windows OLE file drag-and-drop operation (`CF_HDROP`) for `file_path`.
/// Must be called on the main STA UI thread!
pub fn start_file_drag(file_path: &Path) {
    let _ = unsafe { RegisterClipboardFormatW(windows::core::w!("Shell IDList Array")) };
    let data_obj: IDataObject = FileDropDataObject::new(file_path).into();
    let drop_src: IDropSource = SimpleDropSource.into();
    let mut effect = DROPEFFECT(0);
    unsafe {
        let _ = DoDragDrop(&data_obj, &drop_src, DROPEFFECT_COPY, &mut effect);
    }
}
