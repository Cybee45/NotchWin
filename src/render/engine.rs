use crate::island::{IslandModel, WIN_H, WIN_W};
use crate::render::dragon::DragonAtlas;
use crate::render::draw;
use windows::core::{Interface, Result, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1Bitmap, ID2D1Bitmap1, ID2D1Device, ID2D1DeviceContext, ID2D1Factory1,
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE,
};
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_SDK_VERSION,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, DWRITE_FACTORY_TYPE_SHARED,
    DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_WEIGHT_BOLD,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_REGULAR, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_ALIGNMENT_TRAILING, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory2, IDXGIDevice, IDXGIFactory2, IDXGISurface, IDXGISwapChain1,
    DXGI_CREATE_FACTORY_FLAGS, DXGI_PRESENT, DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL, DXGI_USAGE_RENDER_TARGET_OUTPUT,
};
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnLoad,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

pub struct TextFormats {
    pub title: IDWriteTextFormat,
    pub subtitle: IDWriteTextFormat,
    pub caption: IDWriteTextFormat,
    pub caption_center: IDWriteTextFormat,
    pub caption_right: IDWriteTextFormat,
    pub micro: IDWriteTextFormat,
    pub micro_center: IDWriteTextFormat,
    pub hud_value: IDWriteTextFormat,
}

pub struct RenderEngine {
    pub d2d_factory: ID2D1Factory1,
    pub d2d_ctx: ID2D1DeviceContext,
    pub dwrite_factory: IDWriteFactory,
    pub formats: TextFormats,
    wic_factory: IWICImagingFactory,
    swap_chain: IDXGISwapChain1,
    _dcomp_device: IDCompositionDevice,
    _dcomp_target: IDCompositionTarget,
    _dcomp_visual: IDCompositionVisual,
    _d3d_device: ID3D11Device,
    _d2d_device: ID2D1Device,
    dpi: f32,

    // Cached album art GPU bitmap & pixel dragon sprite atlas
    cached_art_rev: u64,
    pub cached_art_bitmap: Option<ID2D1Bitmap>,
    pub dragon_atlas: DragonAtlas,
}

fn wide_str(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn make_text_format(
    factory: &IDWriteFactory,
    size: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    align: windows::Win32::Graphics::DirectWrite::DWRITE_TEXT_ALIGNMENT,
) -> Result<IDWriteTextFormat> {
    let font_name = wide_str("Segoe UI Variable Display");
    let locale = wide_str("en-US");
    unsafe {
        let fmt = factory.CreateTextFormat(
            PCWSTR(font_name.as_ptr()),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size,
            PCWSTR(locale.as_ptr()),
        )?;
        fmt.SetTextAlignment(align)?;
        fmt.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
        fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
        let trimming = DWRITE_TRIMMING {
            granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
            delimiter: 0,
            delimiterCount: 0,
        };
        if let Ok(ellipsis) = factory.CreateEllipsisTrimmingSign(&fmt) {
            let _ = fmt.SetTrimming(&trimming, &ellipsis);
        }
        Ok(fmt)
    }
}

impl RenderEngine {
    pub fn new(hwnd: HWND, dpi: f32) -> Result<Self> {
        let width_px = ((WIN_W * dpi / 96.0).round() as u32).max(1);
        let height_px = ((WIN_H * dpi / 96.0).round() as u32).max(1);

        unsafe {
            // Try hardware GPU first; gracefully fall back to WARP software D3D11 for universal compatibility.
            let mut d3d_device_opt: Option<ID3D11Device> = None;
            let feature_levels = [D3D_FEATURE_LEVEL_11_0];
            let hw = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                None,
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&feature_levels),
                D3D11_SDK_VERSION,
                Some(&mut d3d_device_opt),
                None,
                None,
            );
            if hw.is_err() {
                D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    None,
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&feature_levels),
                    D3D11_SDK_VERSION,
                    Some(&mut d3d_device_opt),
                    None,
                    None,
                )?;
            }
            let d3d_device = d3d_device_opt.expect("D3D11 device created");
            let dxgi_device: IDXGIDevice = d3d_device.cast()?;
            let dxgi_factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0))?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: width_px,
                Height: height_px,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: 0,
            };

            let swap_chain = dxgi_factory.CreateSwapChainForComposition(&dxgi_device, &desc, None)?;

            let dcomp_device: IDCompositionDevice = DCompositionCreateDevice(&dxgi_device)?;
            let dcomp_target = dcomp_device.CreateTargetForHwnd(hwnd, true)?;
            let dcomp_visual = dcomp_device.CreateVisual()?;
            dcomp_visual.SetContent(&swap_chain)?;
            dcomp_target.SetRoot(&dcomp_visual)?;
            dcomp_device.Commit()?;

            let d2d_factory: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let d2d_device = d2d_factory.CreateDevice(&dxgi_device)?;
            let d2d_ctx = d2d_device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);

            Self::bind_swap_chain_target(&d2d_ctx, &swap_chain, dpi)?;

            let dwrite_factory: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let formats = TextFormats {
                title: make_text_format(
                    &dwrite_factory,
                    14.0,
                    DWRITE_FONT_WEIGHT_SEMI_BOLD,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                subtitle: make_text_format(
                    &dwrite_factory,
                    12.0,
                    DWRITE_FONT_WEIGHT_REGULAR,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                caption: make_text_format(
                    &dwrite_factory,
                    11.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                caption_center: make_text_format(
                    &dwrite_factory,
                    11.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                caption_right: make_text_format(
                    &dwrite_factory,
                    11.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?,
                micro: make_text_format(
                    &dwrite_factory,
                    10.5,
                    DWRITE_FONT_WEIGHT_REGULAR,
                    DWRITE_TEXT_ALIGNMENT_LEADING,
                )?,
                micro_center: make_text_format(
                    &dwrite_factory,
                    10.5,
                    DWRITE_FONT_WEIGHT_MEDIUM,
                    DWRITE_TEXT_ALIGNMENT_CENTER,
                )?,
                hud_value: make_text_format(
                    &dwrite_factory,
                    12.5,
                    DWRITE_FONT_WEIGHT_BOLD,
                    DWRITE_TEXT_ALIGNMENT_TRAILING,
                )?,
            };

            let wic_factory: IWICImagingFactory =
                CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
            let dragon_atlas = DragonAtlas::new(&d2d_ctx)?;

            Ok(Self {
                d2d_factory,
                d2d_ctx,
                dwrite_factory,
                formats,
                wic_factory,
                swap_chain,
                _dcomp_device: dcomp_device,
                _dcomp_target: dcomp_target,
                _dcomp_visual: dcomp_visual,
                _d3d_device: d3d_device,
                _d2d_device: d2d_device,
                dpi,
                cached_art_rev: 0,
                cached_art_bitmap: None,
                dragon_atlas,
            })
        }
    }

    fn bind_swap_chain_target(
        ctx: &ID2D1DeviceContext,
        swap_chain: &IDXGISwapChain1,
        dpi: f32,
    ) -> Result<()> {
        unsafe {
            let surface: IDXGISurface = swap_chain.GetBuffer(0)?;
            let bmp_props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi,
                dpiY: dpi,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                ..Default::default()
            };
            let target_bmp: ID2D1Bitmap1 =
                ctx.CreateBitmapFromDxgiSurface(&surface, Some(&bmp_props))?;
            ctx.SetTarget(&target_bmp);
            ctx.SetDpi(dpi, dpi);
            Ok(())
        }
    }

    pub fn update_dpi(&mut self, new_dpi: f32) -> Result<()> {
        if (self.dpi - new_dpi).abs() < 0.5 {
            return Ok(());
        }
        self.dpi = new_dpi;
        let width_px = ((WIN_W * new_dpi / 96.0).round() as u32).max(1);
        let height_px = ((WIN_H * new_dpi / 96.0).round() as u32).max(1);
        unsafe {
            self.d2d_ctx.SetTarget(None);
            self.swap_chain.ResizeBuffers(
                2,
                width_px,
                height_px,
                DXGI_FORMAT_B8G8R8A8_UNORM,
                DXGI_SWAP_CHAIN_FLAG(0),
            )?;
            Self::bind_swap_chain_target(&self.d2d_ctx, &self.swap_chain, new_dpi)?;
        }
        Ok(())
    }

    fn sync_album_art(&mut self, model: &IslandModel) {
        if model.media.artwork_revision == self.cached_art_rev {
            return;
        }
        self.cached_art_rev = model.media.artwork_revision;
        self.cached_art_bitmap = model
            .media
            .artwork_bytes
            .as_deref()
            .and_then(|bytes| self.decode_bitmap(bytes).ok());
    }

    fn decode_bitmap(&self, bytes: &[u8]) -> Result<ID2D1Bitmap> {
        unsafe {
            let stream = self.wic_factory.CreateStream()?;
            stream.InitializeFromMemory(bytes)?;
            let decoder = self.wic_factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnLoad,
            )?;
            let frame = decoder.GetFrame(0)?;
            let converter = self.wic_factory.CreateFormatConverter()?;
            converter.Initialize(
                &frame,
                &GUID_WICPixelFormat32bppPBGRA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let bmp: ID2D1Bitmap1 = self.d2d_ctx.CreateBitmapFromWicBitmap(&converter, None)?;
            Ok(bmp.into())
        }
    }

    pub fn render(&mut self, model: &IslandModel) -> Result<()> {
        self.sync_album_art(model);

        unsafe {
            self.d2d_ctx.BeginDraw();
            self.d2d_ctx.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));

            draw::render_island(self, model);

            let _ = self.d2d_ctx.EndDraw(None, None);
            let _ = self.swap_chain.Present(1, DXGI_PRESENT(0));
        }
        Ok(())
    }
}
