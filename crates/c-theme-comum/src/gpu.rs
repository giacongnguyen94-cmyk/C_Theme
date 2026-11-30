//! GPU — porte de `src/comum/gpu.h` (60 linhas).
//!
//! `AdaptadorDaTela()` descobre o adaptador do ecrã principal via
//! `D3DKMTOpenAdapterFromGdiDisplayName` (gdi32.dll, por
//! `GetProcAddress`, como o C++) e `CreateDXGIFactory1` /
//! `EnumAdapterByLuid`. `CriarNaTela()` tenta criar o dispositivo
//! no adaptador do ecrã e cai para o adaptador de hardware quando
//! falha. `NomeDoAdaptador()` lê a descrição do adaptador via
//! `IDXGIDevice::GetAdapter::GetDesc`. Noutros alvos são stubs
//! `unimplemented!`.

/// Nome de exibição GDI (`\.\DISPLAY1`) — 32 WCHAR.
#[derive(Debug, Clone, Copy)]
#[repr(C)]
pub struct AbrirPorNome {
    /// Nome do dispositivo (`DeviceName`).
    pub nome: [u16; 32],
    /// `hAdapter` (saída).
    pub h_adapter: u32,
    /// `AdapterLuid` (saída).
    pub luid: (u32, i32),
    /// `VidPnSourceId` (saída).
    pub vidpn: u32,
}

impl Default for AbrirPorNome {
    fn default() -> Self {
        AbrirPorNome { nome: [0; 32], h_adapter: 0, luid: (0, 0), vidpn: 0 }
    }
}

#[cfg(windows)]
type Luid = windows::Win32::Foundation::LUID;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Luid {
    pub LowPart: u32,
    pub HighPart: i32,
}

/// Tipos stub fora do Windows (para as assinaturas compilarem).
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IDXGIAdapter;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct D3D_DRIVER_TYPE(pub i32);
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ID3D11Device;
#[cfg(not(windows))]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct ID3D11DeviceContext;

/// `AdaptadorDaTela()` — LUID do adaptador do ecrã principal
/// (ponto 0,0), via `D3DKMTOpenAdapterFromGdiDisplayName`.
#[cfg(windows)]
pub fn adaptador_da_tela() -> Option<Luid> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromPoint, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::core::s;

    type AbrirFn = unsafe extern "system" fn(*mut AbrirPorNome) -> i32;
    type FecharFn = unsafe extern "system" fn(*mut u32) -> i32;

    unsafe {
        let gdi = GetModuleHandleW(windows::core::w!("gdi32.dll")).ok()?;
        let abrir: Option<AbrirFn> =
            std::mem::transmute(GetProcAddress(gdi, s!("D3DKMTOpenAdapterFromGdiDisplayName")));
        let fechar: Option<FecharFn> =
            std::mem::transmute(GetProcAddress(gdi, s!("D3DKMTCloseAdapter")));
        let (abrir, fechar) = (abrir?, fechar?);
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(mon, &mut mi.monitorInfo as *mut _ as *mut windows::Win32::Graphics::Gdi::MONITORINFO)
            .as_bool()
        {
            return None;
        }
        let mut a = AbrirPorNome::default();
        a.nome = mi.szDevice;
        if abrir(&mut a) != 0 {
            return None;
        }
        let luid = Luid { LowPart: a.luid.0, HighPart: a.luid.1 };
        let _ = fechar(&mut a.h_adapter);
        Some(luid)
    }
}

/// `AdaptadorDaTela()` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn adaptador_da_tela() -> Option<Luid> {
    unimplemented!("Win32: gpu::AdaptadorDaTela (D3DKMTOpenAdapterFromGdiDisplayName) — src/comum/gpu.h");
}

/// `CriarNaTela(criar, flags)` — tenta criar no adaptador do ecrã
/// (`D3D_DRIVER_TYPE_UNKNOWN` + adaptador DXGI) e, se falhar, no
/// adaptador de hardware (`D3D_DRIVER_TYPE_HARDWARE`, sem adaptador).
/// Devolve `(criado, na_tela)`.
#[cfg(windows)]
pub fn criar_na_tela<F>(flags: u32, mut criar: F) -> (bool, bool)
where
    F: FnMut(
        Option<windows::Win32::Graphics::Dxgi::IDXGIAdapter>,
        windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE,
        u32,
    ) -> bool,
{
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory4};
    if let Some(luid) = adaptador_da_tela() {
        if let Ok(fac) = unsafe { CreateDXGIFactory1::<IDXGIFactory4>() } {
            if let Ok(ad) = unsafe { fac.EnumAdapterByLuid::<windows::Win32::Graphics::Dxgi::IDXGIAdapter>(luid) } {
                if criar(Some(ad), D3D_DRIVER_TYPE_UNKNOWN, flags) {
                    return (true, true);
                }
            }
        }
    }
    use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
    if criar(None, D3D_DRIVER_TYPE_HARDWARE, flags) {
        return (true, false);
    }
    (false, false)
}

/// `CriarNaTela` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn criar_na_tela<F>(flags: u32, mut criar: F) -> (bool, bool)
where
    F: FnMut(Option<IDXGIAdapter>, D3D_DRIVER_TYPE, u32) -> bool,
{
    let _ = (flags, &mut criar);
    unimplemented!("Win32: gpu::CriarNaTela (D3D11CreateDevice) — src/comum/gpu.h");
}

/// `CriarD3D11(flags)` — `D3D11CreateDevice` no adaptador do ecrã
/// (com fallback para hardware). Devolve `(device, contexto,
/// na_tela)`.
#[cfg(windows)]
pub fn criar_d3d11(
    flags: u32,
) -> Option<(
    windows::Win32::Graphics::Direct3D11::ID3D11Device,
    windows::Win32::Graphics::Direct3D11::ID3D11DeviceContext,
    bool,
)> {
    use windows::Win32::Graphics::Direct3D::{
        D3D_FEATURE_LEVEL_10_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_11_1,
    };
    use windows::Win32::Graphics::Direct3D11::{
        D3D11CreateDevice, D3D11_SDK_VERSION, ID3D11Device, ID3D11DeviceContext,
        D3D11_CREATE_DEVICE_FLAG,
    };
    use windows::Win32::Graphics::Dxgi::IDXGIAdapter;
    use windows::Win32::Foundation::HMODULE;

    let niveis = [D3D_FEATURE_LEVEL_11_1, D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0];
    let mut saida: Option<(ID3D11Device, ID3D11DeviceContext, bool)> = None;
    let (criado, na_tela) = criar_na_tela(flags, |ad: Option<IDXGIAdapter>, tipo, fl| {
        let mut dev: Option<ID3D11Device> = None;
        let mut ctx: Option<ID3D11DeviceContext> = None;
        let r = unsafe {
            D3D11CreateDevice(
                ad.as_ref(),
                tipo,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_FLAG(fl),
                Some(&niveis),
                D3D11_SDK_VERSION,
                Some(&mut dev),
                None,
                Some(&mut ctx),
            )
        };
        if r.is_ok() {
            if let (Some(d), Some(c)) = (dev, ctx) {
                saida = Some((d, c, false));
                return true;
            }
        }
        false
    });
    if criado {
        saida.map(|(d, c, _)| (d, c, na_tela))
    } else {
        None
    }
}

/// `CriarD3D11` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn criar_d3d11(_flags: u32) -> Option<(ID3D11Device, ID3D11DeviceContext, bool)> {
    unimplemented!("Win32: gpu::CriarD3D11 (D3D11CreateDevice) — src/comum/gpu.h");
}

/// `NomeDoAdaptador(dev)` — descrição do adaptador de um
/// dispositivo D3D11 (`IDXGIDevice::GetAdapter::GetDesc`).
#[cfg(windows)]
pub fn nome_do_adaptador(
    dev: &windows::Win32::Graphics::Direct3D11::ID3D11Device,
) -> String {
    use windows::Win32::Graphics::Dxgi::IDXGIDevice;
    use windows::core::Interface;
    unsafe {
        let Ok(dx) = dev.cast::<IDXGIDevice>() else {
            return String::new();
        };
        let Ok(ad) = dx.GetAdapter() else {
            return String::new();
        };
        let Ok(desc) = ad.GetDesc() else {
            return String::new();
        };
        let fim = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
        String::from_utf16_lossy(&desc.Description[..fim])
    }
}

/// `NomeDoAdaptador` fora do Windows: sem Win32.
#[cfg(not(windows))]
pub fn nome_do_adaptador(_dev: &ID3D11Device) -> String {
    unimplemented!("Win32: gpu::NomeDoAdaptador (IDXGIDevice::GetAdapter) — src/comum/gpu.h");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abrir_por_nome_default() {
        let a = AbrirPorNome::default();
        assert_eq!(a.nome, [0; 32]);
        assert_eq!(a.h_adapter, 0);
        assert_eq!(a.luid, (0, 0));
        assert_eq!(a.vidpn, 0);
        assert_eq!(std::mem::size_of::<AbrirPorNome>(), 32 * 2 + 4 + 8 + 4);
    }
}
