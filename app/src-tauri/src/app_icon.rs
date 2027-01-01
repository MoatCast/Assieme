//! The Claude and ChatGPT apps' own icons, read from the apps installed on this Mac (Settings › General).

use objc2::{AllocAnyThread, rc::autoreleasepool};
use objc2_app_kit::{
    NSBitmapImageFileType, NSBitmapImageRep, NSDeviceRGBColorSpace, NSGraphicsContext, NSWorkspace,
};
use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

/// The picture's side in pixels: 24 px on screen, sharp at 2x.
const SIDE: u16 = 64;

/// The apps that have an icon to show, and nothing else: the page never names a path.
fn bundles(app: &str) -> &'static [&'static str] {
    match app {
        "claude-app" => &["com.anthropic.claudefordesktop"],
        "codex" => &["com.openai.codex", "com.openai.chat"],
        _ => &[],
    }
}

/// The first installed app's icon as a PNG; empty when none of them is on this Mac.
fn png(bundles: &[&str]) -> Vec<u8> {
    autoreleasepool(|_| draw(bundles).unwrap_or_default())
}

fn draw(bundles: &[&str]) -> Option<Vec<u8>> {
    if bundles.is_empty() {
        return None;
    }
    let workspace = NSWorkspace::sharedWorkspace();
    let path = bundles.iter().find_map(|id| {
        workspace
            .URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?
            .path()
    })?;
    let icon = workspace.iconForFile(&path);
    // SAFETY: null planes make AppKit allocate the bitmap; the rest describes 8-bit RGBA.
    let bitmap = unsafe {
        NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
            NSBitmapImageRep::alloc(), std::ptr::null_mut(), SIDE as isize, SIDE as isize, 8, 4, true, false, NSDeviceRGBColorSpace, 0, 0)
    }?;
    let context = NSGraphicsContext::graphicsContextWithBitmapImageRep(&bitmap)?;
    NSGraphicsContext::saveGraphicsState_class();
    NSGraphicsContext::setCurrentContext(Some(&context));
    let side = f64::from(SIDE);
    icon.drawInRect(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(side, side)));
    NSGraphicsContext::restoreGraphicsState_class();
    // SAFETY: PNG takes no properties.
    let data = unsafe {
        bitmap.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
    }?;
    Some(data.to_vec())
}

/// `app`'s icon, as PNG bytes; empty when it is not one of the two apps or is not installed. AppKit draws on the main
/// thread, so the command is async and waits for it there.
#[tauri::command]
pub async fn app_icon(
    handle: tauri::AppHandle,
    app: String,
) -> Result<tauri::ipc::Response, String> {
    let ids = bundles(&app);
    let (tx, rx) = std::sync::mpsc::channel();
    handle
        .run_on_main_thread(move || {
            let _ = tx.send(png(ids));
        })
        .map_err(|e| e.to_string())?;
    let bytes = tauri::async_runtime::spawn_blocking(move || rx.recv())
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn app_icon_takes_only_the_two_apps() {
        for name in ["claude-code", "/Applications/Safari.app", ""] {
            assert!(png(bundles(name)).is_empty(), "{name}");
        }
        assert_eq!(bundles("claude-app"), ["com.anthropic.claudefordesktop"]);
        assert_eq!(bundles("codex"), ["com.openai.codex", "com.openai.chat"]);
    }

    #[test]
    fn app_icon_is_a_png_of_an_installed_app() {
        // Finder is on every Mac.
        assert!(png(&["com.apple.finder"]).starts_with(b"\x89PNG"));
        assert!(png(&["dev.assieme.none"]).is_empty());
    }
}
