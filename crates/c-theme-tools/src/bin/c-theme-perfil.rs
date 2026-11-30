//! `perfil` — sampling profiler.
//!
//! Original: `src/tools/perfil.cpp` (99 lines).
//!
//! Usage: `c-theme-perfil <pid> [segundos]` (default 10 seconds).
//! Samples the target process's threads: every 2 ms it snapshots
//! the threads, checks each thread's cycle time, and for threads
//! that ran since the last check it suspends the thread, walks the
//! stack with DbgHelp (`StackWalk64` + `SymFromAddr`), and counts
//! self/inclusive hits and full stacks. Prints the top
//! `C_ThemeShell!` functions (inclusive), the top self functions,
//! and the 6 hottest stacks.
//!
//! Real Win32/DbgHelp implementation using the `windows` crate.
//! `CONTEXT` needs the `Win32_System_Kernel` feature and
//! `QueryThreadCycleTime` the `Win32_System_WindowsProgramming`
//! feature (both added to the workspace `windows` dependency).

use std::collections::{BTreeMap, HashMap};

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Diagnostics::Debug::{
    AddrModeFlat, GetThreadContext, StackWalk64, SymFromAddr, SymFunctionTableAccess64,
    SymGetModuleBase64, SymGetModuleInfo64, SymInitializeW, SymSetOptions, CONTEXT,
    CONTEXT_FULL_AMD64, IMAGEHLP_MODULE64, STACKFRAME64, SYMBOL_INFO, SYMOPT_DEFERRED_LOADS,
    SYMOPT_LOAD_LINES, SYMOPT_UNDNAME,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Thread32First, Thread32Next, TH32CS_SNAPTHREAD, THREADENTRY32,
};
use windows::Win32::System::SystemInformation::{GetTickCount, IMAGE_FILE_MACHINE_AMD64};
use windows::Win32::System::Threading::{
    OpenProcess, OpenThread, ResumeThread, Sleep, SuspendThread, PROCESS_ALL_ACCESS,
    THREAD_GET_CONTEXT, THREAD_QUERY_INFORMATION, THREAD_SUSPEND_RESUME,
};
use windows::Win32::System::WindowsProgramming::QueryThreadCycleTime;
use windows::core::PCWSTR;

use c_theme_tools::wide;

fn cstr_from_bytes(b: &[i8]) -> String {
    let end = b.iter().position(|&c| c == 0).unwrap_or(b.len());
    String::from_utf8_lossy(
        &b[..end].iter().map(|&c| c as u8).collect::<Vec<u8>>(),
    )
    .into_owned()
}

/// `Sym` (`perfil.cpp`): `Module!Symbol` for an address, or
/// `Module+offset` when no symbol resolves.
fn sym(proc: HANDLE, a: u64) -> String {
    unsafe {
        let mut buf = vec![0u8; std::mem::size_of::<SYMBOL_INFO>() + 256];
        let si = buf.as_mut_ptr() as *mut SYMBOL_INFO;
        (*si).SizeOfStruct = std::mem::size_of::<SYMBOL_INFO>() as u32;
        (*si).MaxNameLen = 255;
        let mut mi = IMAGEHLP_MODULE64 {
            SizeOfStruct: std::mem::size_of::<IMAGEHLP_MODULE64>() as u32,
            ..Default::default()
        };
        let module = if SymGetModuleInfo64(proc, a, &mut mi).is_ok() {
            cstr_from_bytes(&mi.ModuleName)
        } else {
            "?".to_string()
        };
        let mut disp: u64 = 0;
        if SymFromAddr(proc, a, Some(&mut disp), si).is_ok() {
            let name_ptr = (*si).Name.as_ptr();
            let mut bytes = Vec::new();
            for i in 0..255 {
                let c = *name_ptr.add(i);
                if c == 0 {
                    break;
                }
                bytes.push(c as u8);
            }
            let name = String::from_utf8_lossy(&bytes).into_owned();
            return format!("{}!{}", module, name);
        }
        format!("{}+{:X}", module, a.wrapping_sub(mi.BaseOfImage))
    }
}

/// `top` (`perfil.cpp`): print the `n` hottest entries of a map.
fn top(m: &BTreeMap<String, i32>, n: usize, title: &str, total: i32) {    let mut v: Vec<(i32, String)> = m.iter().map(|(k, c)| (*c, k.clone())).collect();
    v.sort_by(|a, b| b.cmp(a));
    println!("{}", title);
    for (c, k) in v.iter().take(n) {
        println!(
            "  {:5} {:5.1}%  {}",
            c,
            100.0 * *c as f64 / total.max(1) as f64,
            k
        );
    }
}

/// `extern "system"` wrappers so the DbgHelp callbacks coerce to
/// the `PFUNCTION_TABLE_ACCESS_ROUTINE64` /
/// `PGET_MODULE_BASE_ROUTINE64` function-pointer types `StackWalk64`
/// expects (passing the generic `SymFunctionTableAccess64` /
/// `SymGetModuleBase64` items directly does not coerce).
unsafe extern "system" fn fta(h: HANDLE, a: u64) -> *mut std::ffi::c_void {
    SymFunctionTableAccess64(h, a)
}

unsafe extern "system" fn gmb(h: HANDLE, a: u64) -> u64 {
    SymGetModuleBase64(h, a)
}

fn main() {
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() {
        println!("perfil <pid> [segundos]");
        std::process::exit(1);
    }
    let pid: u32 = args[0].parse().unwrap_or(0);
    let secs: i32 = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10);

    let proc = match unsafe { OpenProcess(PROCESS_ALL_ACCESS, false, pid) } {
        Ok(h) => h,
        Err(_) => {
            println!("sem acesso ao processo");
            std::process::exit(1);
        }
    };
    unsafe {
        SymSetOptions(SYMOPT_UNDNAME | SYMOPT_DEFERRED_LOADS | SYMOPT_LOAD_LINES);
        let mut busca = String::from(".;bin\\obj");
        if let Ok(extra) = std::env::var("_NT_SYMBOL_PATH") {
            busca.push(';');
            busca.push_str(&extra);
        }
        let busca_w = wide(&busca);
        let _ = SymInitializeW(proc, PCWSTR::from_raw(busca_w.as_ptr()), true);
    }

    let mut self_counts: BTreeMap<String, i32> = BTreeMap::new();
    let mut incl: BTreeMap<String, i32> = BTreeMap::new();
    let mut stacks: BTreeMap<String, i32> = BTreeMap::new();
    let mut last: HashMap<u32, u64> = HashMap::new();
    let mut samples = 0i32;

    let end = unsafe { GetTickCount() }.wrapping_add(secs as u32 * 1000);
    while unsafe { GetTickCount() } < end {
        let snap = match unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0) } {
            Ok(h) => h,
            Err(_) => {
                unsafe { Sleep(2) };
                continue;
            }
        };
        let mut te = THREADENTRY32 {
            dwSize: std::mem::size_of::<THREADENTRY32>() as u32,
            ..Default::default()
        };
        let mut ok = unsafe { Thread32First(snap, &mut te).is_ok() };
        while ok {
            if te.th32OwnerProcessID == pid {
                if let Ok(th) = unsafe {
                    OpenThread(
                        THREAD_SUSPEND_RESUME | THREAD_GET_CONTEXT | THREAD_QUERY_INFORMATION,
                        false,
                        te.th32ThreadID,
                    )
                } {
                    let mut cyc: u64 = 0;
                    let _ = unsafe { QueryThreadCycleTime(th, &mut cyc) };
                    let ran = match last.get(&te.th32ThreadID) {
                        Some(prev) => cyc.wrapping_sub(*prev) > 20000,
                        None => false,
                    };
                    last.insert(te.th32ThreadID, cyc);
                    if ran && unsafe { SuspendThread(th) } != u32::MAX {
                        let mut ctx = CONTEXT::default();
                        ctx.ContextFlags = CONTEXT_FULL_AMD64;
                        if unsafe { GetThreadContext(th, &mut ctx).is_ok() } {
                            let mut sf = STACKFRAME64::default();
                            sf.AddrPC.Offset = ctx.Rip;
                            sf.AddrPC.Mode = AddrModeFlat;
                            sf.AddrFrame.Offset = ctx.Rbp;
                            sf.AddrFrame.Mode = AddrModeFlat;
                            sf.AddrStack.Offset = ctx.Rsp;
                            sf.AddrStack.Mode = AddrModeFlat;
                            let mut fr: Vec<String> = Vec::new();
                            for _ in 0..24 {
                                let walked = unsafe {
                                    StackWalk64(
                                        IMAGE_FILE_MACHINE_AMD64.0 as u32,
                                        proc,
                                        th,
                                        &mut sf,
                                        &mut ctx as *mut CONTEXT as *mut std::ffi::c_void,
                                        None,
                                        Some(fta),
                                        Some(gmb),
                                        None,
                                    )
                                };
                                if !walked.as_bool() || sf.AddrPC.Offset == 0 {
                                    break;
                                }
                                fr.push(sym(proc, sf.AddrPC.Offset));
                            }
                            if !fr.is_empty() {
                                samples += 1;
                                *self_counts.entry(fr[0].clone()).or_insert(0) += 1;
                                let mut seen: HashMap<&str, bool> = HashMap::new();
                                for f in &fr {
                                    if seen.insert(f.as_str(), true).is_none() {
                                        *incl.entry(f.clone()).or_insert(0) += 1;
                                    }
                                }
                                let mut s = String::new();
                                for f in fr.iter().take(14) {
                                    s += &format!("    {}\n", f);
                                }
                                *stacks.entry(s).or_insert(0) += 1;
                            }
                        }
                        unsafe {
                            ResumeThread(th);
                        }
                    }
                    let _ = unsafe { CloseHandle(th) };
                }
            }
            ok = unsafe { Thread32Next(snap, &mut te).is_ok() };
        }
        let _ = unsafe { CloseHandle(snap) };
        unsafe { Sleep(2) };
    }

    println!("amostras: {}", samples);
    let mut ours: BTreeMap<String, i32> = BTreeMap::new();
    for (k, c) in &incl {
        if k.starts_with("C_ThemeShell!") {
            ours.insert(k.clone(), *c);
        }
    }
    top(&ours, 40, "funcoes do Shell (inclusivo):", samples);
    top(&self_counts, 15, "onde estava (proprio):", samples);
    let mut v: Vec<(i32, String)> = stacks.iter().map(|(k, c)| (*c, k.clone())).collect();
    v.sort_by(|a, b| b.cmp(a));
    for (i, (c, s)) in v.iter().take(6).enumerate() {
        print!("pilha {} ({}):\n{}", i + 1, c, s);
    }
}
