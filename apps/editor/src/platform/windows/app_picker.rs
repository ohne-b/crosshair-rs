use crate::AppPickerRow;
use crosshair_platform::foreground::VisibleApp;
use futures_channel::oneshot;
use slint::{Model, ModelRc, Rgba8Pixel, SharedPixelBuffer, VecModel};
use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::mpsc,
};
use windows::{
    Win32::{
        Graphics::Imaging::{
            CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
            WICConvertBitmapSource,
        },
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::{
            Shell::SHDefExtractIconW,
            WindowsAndMessaging::{DestroyIcon, HICON},
        },
    },
    core::HSTRING,
};

pub fn options(apps: Vec<VisibleApp>, icon_size: i32) -> ModelRc<AppPickerRow> {
    let rows = Rc::new(VecModel::default());
    rows.push(AppPickerRow {
        name: "Browse for executable…".into(),
        ..Default::default()
    });
    for app in &apps {
        rows.push(AppPickerRow {
            name: app.name.as_str().into(),
            ..Default::default()
        });
    }
    if apps.is_empty() {
        return rows.into();
    }
    let target = Rc::downgrade(&rows);
    let (request, requests) = mpsc::channel::<(
        PathBuf,
        oneshot::Sender<Option<SharedPixelBuffer<Rgba8Pixel>>>,
    )>();
    let _ = std::thread::Builder::new()
        .name("app-picker-icons".into())
        .spawn(move || {
            with_icon_factory(|factory| {
                for (path, reply) in requests {
                    let _ = reply.send(executable_icon(factory, &path, icon_size));
                }
            });
        });
    let _ = slint::spawn_local(async move {
        for (index, app) in apps.into_iter().enumerate() {
            if target.strong_count() == 0 {
                break;
            }
            let (send, receive) = oneshot::channel();
            if request.send((app.path, send)).is_err() {
                break;
            }
            let Ok(pixels) = receive.await else {
                break;
            };
            let Some(rows) = target.upgrade() else {
                break;
            };
            if let Some(pixels) = pixels {
                rows.set_row_data(
                    index + 1,
                    AppPickerRow {
                        name: app.name.as_str().into(),
                        icon: slint::Image::from_rgba8_premultiplied(pixels),
                    },
                );
            }
        }
    });
    rows.into()
}

pub(crate) fn with_icon_factory(read: impl FnOnce(&IWICImagingFactory)) {
    unsafe {
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            return;
        }
        if let Ok(factory) = CoCreateInstance::<_, IWICImagingFactory>(
            &CLSID_WICImagingFactory,
            None,
            CLSCTX_INPROC_SERVER,
        ) {
            read(&factory);
        }
        CoUninitialize();
    }
}

pub(crate) fn executable_icon(
    factory: &IWICImagingFactory,
    path: &Path,
    size: i32,
) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    unsafe {
        let mut icon = HICON::default();
        let result = SHDefExtractIconW(
            &HSTRING::from(path.as_os_str()),
            0,
            0,
            Some(&mut icon),
            None,
            size.clamp(1, 256) as u32,
        );
        if result.is_err() || icon.is_invalid() {
            return None;
        }
        let bitmap = factory.CreateBitmapFromHICON(icon);
        let _ = DestroyIcon(icon);
        let rgba = WICConvertBitmapSource(&GUID_WICPixelFormat32bppPRGBA, &bitmap.ok()?).ok()?;
        let (mut width, mut height) = (0, 0);
        rgba.GetSize(&mut width, &mut height).ok()?;
        if !(1..=256).contains(&width) || !(1..=256).contains(&height) {
            return None;
        }
        let mut pixels = SharedPixelBuffer::<Rgba8Pixel>::new(width, height);
        rgba.CopyPixels(std::ptr::null(), width * 4, pixels.make_mut_bytes())
            .ok()?;
        Some(pixels)
    }
}
