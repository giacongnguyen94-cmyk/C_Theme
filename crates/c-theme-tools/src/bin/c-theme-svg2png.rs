//! `svg2png` — render an SVG file to PNG with Direct2D.
//!
//! Original: `src/tools/svg2png.cpp` (82 lines).
//!
//! Usage: `c-theme-svg2png entrada.svg saida.png [tamanho] [k]`
//! (`tamanho` defaults to 512, `k` — a 0..1 scale about the centre
//! — defaults to 1). Loads the SVG into an `ID2D1DeviceContext5`,
//! fills in a missing `viewBox` from the `width`/`height`
//! attributes, draws it onto a WIC bitmap render target, and encodes
//! the result as PNG.
//!
//! Real Direct2D + WIC implementation using the `windows` crate.
//! Two C++ conveniences have no direct `windows` 0.58 equivalent
//! and are spelled out instead:
//!
//! * the `D2D1::RenderTargetProperties` / `D2D1::PixelFormat` /
//!   `D2D1::SizeF` / `D2D1::Matrix3x2F` helpers become struct
//!   literals (`D2D1_RENDER_TARGET_PROPERTIES`,
//!   `D2D1_PIXEL_FORMAT`, `D2D_SIZE_F`, and
//!   `Foundation::Numerics::Matrix3x2`, which is what
//!   `ID2D1DeviceContext::SetTransform` takes);
//! * the inline `ID2D1SvgElement::SetAttributeValue` /
//!   `GetAttributeValue` overloads for `D2D1_SVG_LENGTH` become
//!   `SetAttributeValue2` / `GetAttributeValue2` with
//!   `D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH`.

use c_theme_tools::wide;
use windows::core::{w, Interface, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::GENERIC_WRITE;
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DeviceContext5, ID2D1Factory1, ID2D1SvgDocument,
    D2D1_FEATURE_LEVEL_DEFAULT, D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_SOFTWARE,
    D2D1_RENDER_TARGET_USAGE_NONE, D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
    D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX, D2D1_SVG_LENGTH, D2D1_SVG_LENGTH_UNITS_NUMBER,
    D2D1_SVG_VIEWBOX, D2D1_FACTORY_TYPE_SINGLE_THREADED,
};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_SIZE_F, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_ContainerFormatPng, GUID_WICPixelFormat32bppBGRA,
    GUID_WICPixelFormat32bppPBGRA, IWICBitmapFrameEncode, IWICImagingFactory,
    WICBitmapCacheOnLoad, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom,
};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED,
};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag2;
use windows::Win32::UI::Shell::SHCreateStreamOnFileEx;

fn main() {
    std::process::exit(real_main());
}

fn real_main() -> i32 {
    let args: Vec<String> = std::env::args_os()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.len() < 3 {
        eprintln!("uso: svg2png entrada.svg saida.png [tamanho]");
        return 2;
    }
    let size: u32 = args.get(3).and_then(|s| s.parse().ok()).unwrap_or(512);
    let mut k: f32 = args.get(4).and_then(|s| s.parse().ok()).unwrap_or(1.0);
    if k <= 0.0 || k > 1.0 {
        k = 1.0;
    }

    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let wic: IWICImagingFactory = match CoCreateInstance(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            Ok(f) => f,
            Err(_) => return 3,
        };
        let d2d: ID2D1Factory1 =
            match D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None) {
                Ok(f) => f,
                Err(_) => return 3,
            };
        let bmp = match wic.CreateBitmap(
            size,
            size,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapCacheOnLoad,
        ) {
            Ok(b) => b,
            Err(_) => return 3,
        };
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 0.0,
            dpiY: 0.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = match d2d.CreateWicBitmapRenderTarget(&bmp, &props) {
            Ok(rt) => rt,
            Err(_) => return 4,
        };
        let dc: ID2D1DeviceContext5 = match rt.cast() {
            Ok(dc) => dc,
            Err(_) => {
                eprintln!("sem ID2D1DeviceContext5 (SVG)");
                return 5;
            }
        };
        let in_path = wide(&args[1]);
        let input = match SHCreateStreamOnFileEx(
            PCWSTR::from_raw(in_path.as_ptr()),
            0, // STGM_READ
            0,
            false,
            None::<&windows::Win32::System::Com::IStream>,
        ) {
            Ok(s) => s,
            Err(_) => {
                eprintln!("nao abriu {}", args[1]);
                return 6;
            }
        };
        let svg: ID2D1SvgDocument = match dc.CreateSvgDocument(
            &input,
            D2D_SIZE_F {
                width: size as f32,
                height: size as f32,
            },
        ) {
            Ok(s) => s,
            Err(e) => {
                eprintln!("SVG invalido (0x{:08X}): {}", e.code().0 as u32, args[1]);
                return 7;
            }
        };
        if let Ok(root) = svg.GetRoot() {
            let mut vb = D2D1_SVG_VIEWBOX {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 0.0,
            };
            let has = root.IsAttributeSpecified(w!("viewBox"), None).as_bool()
                && root
                    .GetAttributeValue2(
                        w!("viewBox"),
                        D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX,
                        &mut vb as *mut D2D1_SVG_VIEWBOX as *mut std::ffi::c_void,
                        std::mem::size_of::<D2D1_SVG_VIEWBOX>() as u32,
                    )
                    .is_ok()
                && vb.width > 0.0;
            if !has {
                let zero = D2D1_SVG_LENGTH {
                    value: 0.0,
                    units: D2D1_SVG_LENGTH_UNITS_NUMBER,
                };
                let mut wlen = zero;
                let mut hlen = zero;
                let _ = root.GetAttributeValue2(
                    w!("width"),
                    D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
                    &mut wlen as *mut D2D1_SVG_LENGTH as *mut std::ffi::c_void,
                    std::mem::size_of::<D2D1_SVG_LENGTH>() as u32,
                );
                let _ = root.GetAttributeValue2(
                    w!("height"),
                    D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
                    &mut hlen as *mut D2D1_SVG_LENGTH as *mut std::ffi::c_void,
                    std::mem::size_of::<D2D1_SVG_LENGTH>() as u32,
                );
                if wlen.value > 0.0
                    && hlen.value > 0.0
                    && wlen.units == D2D1_SVG_LENGTH_UNITS_NUMBER
                {
                    vb = D2D1_SVG_VIEWBOX {
                        x: 0.0,
                        y: 0.0,
                        width: wlen.value,
                        height: hlen.value,
                    };
                    let _ = root.SetAttributeValue2(
                        w!("viewBox"),
                        D2D1_SVG_ATTRIBUTE_POD_TYPE_VIEWBOX,
                        &vb as *const D2D1_SVG_VIEWBOX as *const std::ffi::c_void,
                        std::mem::size_of::<D2D1_SVG_VIEWBOX>() as u32,
                    );
                }
            }
            let wlen = D2D1_SVG_LENGTH {
                value: size as f32,
                units: D2D1_SVG_LENGTH_UNITS_NUMBER,
            };
            let hlen = wlen;
            let _ = root.SetAttributeValue2(
                w!("width"),
                D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
                &wlen as *const D2D1_SVG_LENGTH as *const std::ffi::c_void,
                std::mem::size_of::<D2D1_SVG_LENGTH>() as u32,
            );
            let _ = root.SetAttributeValue2(
                w!("height"),
                D2D1_SVG_ATTRIBUTE_POD_TYPE_LENGTH,
                &hlen as *const D2D1_SVG_LENGTH as *const std::ffi::c_void,
                std::mem::size_of::<D2D1_SVG_LENGTH>() as u32,
            );
        }
        let _ = dc.BeginDraw();
        let clear = D2D1_COLOR_F {
            r: 0.0,
            g: 0.0,
            b: 0.0,
            a: 0.0,
        };
        let _ = dc.Clear(Some(&clear as *const D2D1_COLOR_F));
        let c = size as f32 / 2.0;
        let scale = Matrix3x2 {
            M11: k,
            M12: 0.0,
            M21: 0.0,
            M22: k,
            M31: c * (1.0 - k),
            M32: c * (1.0 - k),
        };
        let _ = dc.SetTransform(&scale as *const Matrix3x2);
        dc.DrawSvgDocument(&svg);
        let identity = Matrix3x2 {
            M11: 1.0,
            M12: 0.0,
            M21: 0.0,
            M22: 1.0,
            M31: 0.0,
            M32: 0.0,
        };
        let _ = dc.SetTransform(&identity as *const Matrix3x2);
        if let Err(e) = dc.EndDraw(None, None) {
            eprintln!("desenho falhou (0x{:08X})", e.code().0 as u32);
            return 8;
        }
        let out_stream = match wic.CreateStream() {
            Ok(s) => s,
            Err(_) => return 9,
        };
        let out_path = wide(&args[2]);
        if out_stream
            .InitializeFromFilename(PCWSTR::from_raw(out_path.as_ptr()), GENERIC_WRITE.0)
            .is_err()
        {
            eprintln!("nao gravou {}", args[2]);
            return 9;
        }
        let enc = match wic.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null()) {
            Ok(e) => e,
            Err(_) => return 9,
        };
        if enc.Initialize(&out_stream, WICBitmapEncoderNoCache).is_err() {
            return 9;
        }
        let mut frame: Option<IWICBitmapFrameEncode> = None;
        let mut frame_opts: Option<IPropertyBag2> = None;
        if enc.CreateNewFrame(&mut frame, &mut frame_opts).is_err() {
            return 9;
        }
        let frame = match frame {
            Some(f) => f,
            None => return 9,
        };
        if frame.Initialize(None::<&IPropertyBag2>).is_err() {
            return 9;
        }
        if frame.SetSize(size, size).is_err() {
            return 9;
        }
        let mut fmt = GUID_WICPixelFormat32bppPBGRA;
        if frame.SetPixelFormat(&mut fmt).is_err() {
            return 9;
        }
        let conv = match wic.CreateFormatConverter() {
            Ok(c) => c,
            Err(_) => return 9,
        };
        if conv
            .Initialize(
                &bmp,
                &GUID_WICPixelFormat32bppBGRA,
                WICBitmapDitherTypeNone,
                None::<&windows::Win32::Graphics::Imaging::IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .is_err()
        {
            return 9;
        }
        let mut fmt2 = GUID_WICPixelFormat32bppBGRA;
        if frame.SetPixelFormat(&mut fmt2).is_err() {
            return 9;
        }
        if frame.WriteSource(&conv, std::ptr::null()).is_err() {
            return 9;
        }
        let _ = frame.Commit();
        let _ = enc.Commit();
        0
    }
}
