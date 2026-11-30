//! Port of `src/shell/brilho.cpp` (`brilho` namespace in `shell.h`).
//!
//! The brightness watcher: a background thread with WMI
//! (`IWbemLocator` → `ROOT\WMI` → `WmiMonitorBrightnessEvent`)
//! reports brightness changes to the island.

use crate::log_line;

/// `brilho::Start()` — start the WMI brightness watcher.
///
/// Direct port of `brilho::Start` (`brilho.cpp`): a detached thread
/// initialises COM (MTA), connects to `ROOT\WMI`, sets the proxy
/// blanket, subscribes to `SELECT * FROM WmiMonitorBrightnessEvent`
/// and forwards each event's `Brightness` (converted to `VT_I4`) to
/// `ilha::Brilho`. Failures are logged and the watcher simply does
/// not run — the shell keeps working without brightness events.
pub fn start() {
    std::thread::spawn(|| {
        use windows::Win32::System::Com::{
            CoCreateInstance, CoInitializeEx, CoSetProxyBlanket, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
            EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL, RPC_C_IMP_LEVEL_IMPERSONATE,
        };
        use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
        use windows::Win32::System::Variant::{VariantChangeType, VAR_CHANGE_FLAGS, VT_I4};
        use windows::Win32::System::Wmi::{
            IWbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_INFINITE, WbemLocator,
        };
        use windows::core::{BSTR, VARIANT};
        unsafe {
            if CoInitializeEx(None, COINIT_MULTITHREADED).is_err() {
                log_line("brilho: CoInitializeEx falhou");
                return;
            }
            let locator: IWbemLocator = match CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER) {
                Ok(l) => l,
                Err(_) => {
                    log_line("brilho: IWbemLocator falhou");
                    return;
                }
            };
            let ns = BSTR::from("ROOT\\WMI");
            let empty = BSTR::new();
            let Ok(svc) = locator.ConnectServer(&ns, &empty, &empty, &empty, 0, &empty, None) else {
                log_line("brilho: ConnectServer ROOT\\WMI falhou");
                return;
            };
            let _ = CoSetProxyBlanket(
                &svc,
                RPC_C_AUTHN_WINNT,
                RPC_C_AUTHZ_NONE,
                None,
                RPC_C_AUTHN_LEVEL_CALL,
                RPC_C_IMP_LEVEL_IMPERSONATE,
                None,
                EOAC_NONE,
            );
            let lang = BSTR::from("WQL");
            let query = BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent");
            let Ok(en) = svc.ExecNotificationQuery(&lang, &query, WBEM_FLAG_FORWARD_ONLY, None) else {
                log_line("brilho: ExecNotificationQuery falhou");
                return;
            };
            loop {
                let mut objs = [None; 1];
                let mut got = 0u32;
                let hr = en.Next(WBEM_INFINITE, &mut objs, &mut got);
                if hr.is_err() || got == 0 {
                    break;
                }
                let Some(obj) = objs[0].take() else { continue };
                let name = crate::wide("Brightness");
                let mut var: VARIANT = std::mem::zeroed();
                if obj.Get(
                    windows::core::PCWSTR::from_raw(name.as_ptr()),
                    0,
                    &mut var,
                    None,
                    None,
                )
                .is_ok()
                {
                    let mut v4: VARIANT = std::mem::zeroed();
                    if VariantChangeType(&mut v4, &var, VAR_CHANGE_FLAGS(0), VT_I4).is_ok() {
                        let level = v4.as_raw().Anonymous.Anonymous.Anonymous.lVal;
                        crate::ilha::brilho(level);
                    }
                }
            }
        }
    });
}
