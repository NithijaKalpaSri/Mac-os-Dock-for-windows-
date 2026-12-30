//! Icons, wallpaper and text, all through components that ship with Windows.
use crate::render::*;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::PropertiesSystem::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn key(g: u128, pid: u32) -> PROPERTYKEY { PROPERTYKEY { fmtid: GUID::from_u128(g), pid } }

unsafe fn take(p: PWSTR) -> String {
    let s = p.to_string().unwrap_or_default();
    CoTaskMemFree(Some(p.0 as _));
    s
}

pub fn shell_item(path: &str) -> Option<IShellItem2> {
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None).ok() }
}
pub fn item_name(i: &IShellItem2) -> String { unsafe { i.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| take(p)).unwrap_or_default() } }
pub fn item_prop(i: &IShellItem2, k: PROPERTYKEY) -> String { unsafe { i.GetString(&k).map(|p| take(p)).unwrap_or_default() } }
pub fn link_target(i: &IShellItem2) -> String { item_prop(i, key(0xb9b4b3fc_2b51_4a42_b5d8_324146afcf25, 2)) }
pub fn file_description(i: &IShellItem2) -> String { item_prop(i, key(0x0cef7d53_fa64_11d1_a203_0000f81fedee, 3)) }

/// (display name, id) for everything in the Start menu. Only used on first run.
pub fn start_menu() -> Vec<(String, String)> {
    let mut v = vec![];
    unsafe {
        let Some(root) = shell_item("shell:AppsFolder") else { return v };
        let Ok(e) = root.BindToHandler::<_, IEnumShellItems>(None, &BHID_EnumItems) else { return v };
        loop {
            let mut it = [None];
            if e.Next(&mut it, None).is_err() { break }
            let Some(i) = it[0].take() else { break };
            let n = i.GetDisplayName(SIGDN_NORMALDISPLAY).map(|p| take(p)).unwrap_or_default();
            let id = i.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).map(|p| take(p)).unwrap_or_default();
            v.push((n, id));
        }
    }
    v
}

/// Large icon, or the small one when Windows only has a small icon and pads it inside a frame.
pub fn shell_icon(item: &IShellItem2) -> Option<Img> {
    let big = icon_at(item, 256)?;
    let (w, h) = (big.w, big.h);
    let mid: Vec<usize> = (0..w * h).filter(|i| { let (x, y) = (i % w, i / w); x > w / 8 && x < w * 7 / 8 && y > h / 8 && y < h * 7 / 8 && big.px[*i] >> 24 > 24 }).collect();
    let wide = mid.iter().map(|i| i % w).max().unwrap_or(w).saturating_sub(mid.iter().map(|i| i % w).min().unwrap_or(0));
    if wide * 10 < w * 3 { icon_at(item, 48).or(Some(big)) } else { Some(big) }
}

/// The cover Steam has already saved for a game.
pub fn steam_full_cover(app: &str) -> Option<Img> {
    if app.is_empty() || !app.bytes().all(|b| b.is_ascii_digit()) { return None }
    let steam = link_target(&shell_item("shell:AppsFolder\\{7C5A40EF-A0FB-4BFC-874A-C0F2E0B9FA8E}\\Steam\\Steam.exe")?);
    let dir = std::path::Path::new(&steam).parent()?.join("appcache\\librarycache").join(app);
    unsafe {
        let fac: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let fr = fac.CreateDecoderFromFilename(&HSTRING::from(dir.join("library_600x900.jpg").as_os_str()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?.GetFrame(0).ok()?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h).ok()?;
        pixels(&fac, &fr.cast().ok()?, w, h).ok()
    }
}
/// Square crop of it, for the dock.
pub fn steam_cover(app: &str) -> Option<Img> {
    let img = steam_full_cover(app)?;
    let n = img.w.min(img.h);
    let top = (img.h - n) / 3;
    Some(Img { w: n, h: n, px: (0..n * n).map(|i| img.px[(i / n + top) * img.w + i % n]).collect() })
}

fn icon_at(item: &IShellItem2, size: i32) -> Option<Img> {
    unsafe {
        let f: IShellItemImageFactory = item.cast().ok()?;
        let hb = f.GetImage(SIZE { cx: size, cy: size }, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK).ok()?;
        let mut bm = BITMAP::default();
        GetObjectW(hb, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as _));
        let (w, h) = (bm.bmWidth as usize, bm.bmHeight.unsigned_abs() as usize);
        let mut img = Img::new(w, h);
        let mut bi = bmi(w as i32, h as i32);
        let dc = GetDC(None);
        GetDIBits(dc, hb, 0, h as u32, Some(img.px.as_mut_ptr() as _), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(hb);
        if img.px.iter().all(|p| p >> 24 == 0) { for p in &mut img.px { *p |= 0xFF000000; } }
        // Some icons arrive with straight alpha; the renderer needs premultiplied.
        if img.px.iter().any(|p| { let a = p >> 24; (p >> 16 & 255) > a + 2 || (p >> 8 & 255) > a + 2 || (p & 255) > a + 2 }) {
            for p in &mut img.px { let a = *p >> 24; *p = (a << 24) | (mul(*p, a + (a >> 7)) & 0x00FFFFFF); }
        }
        Some(img)
    }
}

pub fn bmi(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: w, biHeight: -h, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() }
}

unsafe fn pixels(fac: &IWICImagingFactory, src: &IWICBitmapSource, w: u32, h: u32) -> Result<Img> {
    let conv = fac.CreateFormatConverter()?;
    conv.Initialize(src, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)?;
    let mut img = Img::new(w as usize, h as usize);
    let bytes = std::slice::from_raw_parts_mut(img.px.as_mut_ptr() as *mut u8, img.px.len() * 4);
    conv.CopyPixels(std::ptr::null(), w * 4, bytes)?;
    Ok(img)
}

pub fn png(data: &[u8]) -> Result<Img> {
    unsafe {
        let fac: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let st = fac.CreateStream()?;
        st.InitializeFromMemory(data)?;
        let fr = fac.CreateDecoderFromStream(&st, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?.GetFrame(0)?;
        let (mut w, mut h) = (0, 0);
        fr.GetSize(&mut w, &mut h)?;
        pixels(&fac, &fr.cast()?, w, h)
    }
}

/// The desktop wallpaper, cropped to fill, blurred, at 1/8 of the monitor size.
pub fn frosted_wallpaper(mw: i32, mh: i32) -> Option<Img> {
    unsafe {
        let mut buf = [0u16; 520];
        SystemParametersInfoW(SPI_GETDESKWALLPAPER, 520, Some(buf.as_mut_ptr() as _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok()?;
        let mut path = String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c == 0)?]);
        if path.is_empty() || !std::path::Path::new(&path).exists() {
            path = format!("{}\\Microsoft\\Windows\\Themes\\TranscodedWallpaper", std::env::var("APPDATA").ok()?);
        }
        let fac: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let dec = fac.CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let fr = dec.GetFrame(0).ok()?;
        let (mut iw, mut ih) = (0u32, 0u32);
        fr.GetSize(&mut iw, &mut ih).ok()?;
        let (w, h) = ((mw / 8).max(8) as usize, (mh / 8).max(8) as usize);
        let k = (w as f32 / iw as f32).max(h as f32 / ih as f32);
        let (sw, sh) = (((iw as f32 * k).ceil() as u32).max(w as u32), ((ih as f32 * k).ceil() as u32).max(h as u32));
        let sc = fac.CreateBitmapScaler().ok()?;
        sc.Initialize(&fr, sw, sh, WICBitmapInterpolationModeFant).ok()?;
        let big = pixels(&fac, &sc.cast().ok()?, sw, sh).ok()?;
        let (ox, oy) = ((sw as usize - w) / 2, (sh as usize - h) / 2);
        let mut img = Img::new(w, h);
        for y in 0..h { for x in 0..w { img.px[y * w + x] = big.px[(y + oy) * big.w + x + ox]; } }
        blur(&mut img, 4);
        Some(img)
    }
}

/// White text as a coverage mask stored in the alpha channel.
pub fn text(s: &str, px: i32, face: crate::surface::Face) -> Img {
    use crate::surface::Face;
    let (family, weight) = match face { Face::Text => (w!("Segoe UI Variable Text"), 400), Face::Bold => (w!("Segoe UI Variable Text"), 600), Face::Glyph => (w!("Segoe Fluent Icons"), 400) };
    unsafe {
        let dc = CreateCompatibleDC(None);
        let font = CreateFontW(-px, 0, 0, 0, weight, 0, 0, 0, 1, 0, 0, ANTIALIASED_QUALITY.0 as u32, 0, family);
        let of = SelectObject(dc, font);
        let ws: Vec<u16> = s.encode_utf16().take(60).collect();
        let mut sz = SIZE::default();
        let _ = GetTextExtentPoint32W(dc, &ws, &mut sz);
        let (w, h) = (sz.cx.max(1), sz.cy.max(1));
        let mut bits = std::ptr::null_mut();
        let mut img = Img::new(w as usize, h as usize);
        if let Ok(bm) = CreateDIBSection(dc, &bmi(w, h), DIB_RGB_COLORS, &mut bits, None, 0) {
            let ob = SelectObject(dc, bm);
            SetTextColor(dc, COLORREF(0xFFFFFF));
            SetBkMode(dc, TRANSPARENT);
            let _ = TextOutW(dc, 0, 0, &ws);
            let _ = GdiFlush();
            for (d, s) in img.px.iter_mut().zip(std::slice::from_raw_parts(bits as *const u32, (w * h) as usize)) {
                let a = (s >> 8) & 255;
                *d = a * 0x01010101;
            }
            SelectObject(dc, ob);
            let _ = DeleteObject(bm);
        }
        SelectObject(dc, of);
        let _ = DeleteObject(font);
        let _ = DeleteDC(dc);
        img
    }
}
