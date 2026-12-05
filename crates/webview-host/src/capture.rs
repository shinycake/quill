//! `--capture <png>`: a PNG of the window's content, for screenshot
//! demos (no screen-recording permission needed). WebKit renders each
//! visible layered web view (`WKWebView takeSnapshotWithConfiguration:`)
//! and composites them in Z-order, so it only exists on macOS; the other
//! platforms ignore the flag.

#[cfg(target_os = "macos")]
pub fn capture(layers: &[&wry::WebView], path: std::path::PathBuf, done: impl Fn(bool) + 'static) {
    use block2::RcBlock;
    use objc2::rc::Retained;
    use objc2::{AllocAnyThread, Message};
    use objc2_app_kit::{
        NSBitmapImageFileType, NSBitmapImageRep, NSCompositingOperation, NSDeviceRGBColorSpace,
        NSGraphicsContext, NSImage,
    };
    use objc2_foundation::{NSDictionary, NSError, NSRect, NSSize, NSString};
    use objc2_web_kit::WKWebView;
    use std::cell::Cell;
    use std::path::Path;
    use std::rc::Rc;
    use wry::WebViewExtMacOS;

    struct Target {
        wk: Retained<WKWebView>,
        frame: NSRect,
    }

    struct CaptureState {
        remaining: Vec<Target>,
        collected: Vec<(NSRect, Retained<NSImage>)>,
        canvas_size: NSSize,
        scale: f64,
        path: std::path::PathBuf,
        done: Rc<dyn Fn(bool)>,
    }

    fn write_png_rep(rep: &NSBitmapImageRep, path: &Path) -> Option<()> {
        // SAFETY: an empty properties dictionary is valid for every file type.
        let png = unsafe {
            rep.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new())
        }?;
        let ns_path = NSString::from_str(path.to_str()?);
        png.writeToFile_atomically(&ns_path, true).then_some(())
    }

    fn write_single_png(image: &NSImage, path: &Path) -> Option<()> {
        let tiff = image.TIFFRepresentation()?;
        let rep = NSBitmapImageRep::imageRepWithData(&tiff)?;
        write_png_rep(&rep, path)
    }

    fn composite_and_write(
        collected: &[(NSRect, Retained<NSImage>)],
        canvas_size: NSSize,
        scale: f64,
        path: &Path,
    ) -> Option<()> {
        if let [(frame, image)] = collected
            && frame.origin.x == 0.0
            && frame.origin.y == 0.0
            && frame.size.width == canvas_size.width
            && frame.size.height == canvas_size.height
        {
            return write_single_png(image, path);
        }

        let px_w = (canvas_size.width * scale).round().max(1.0) as isize;
        let px_h = (canvas_size.height * scale).round().max(1.0) as isize;
        // SAFETY: null planes asks AppKit to allocate an 8-bpc RGBA bitmap
        // buffer; `NSDeviceRGBColorSpace` is valid for 4-channel RGBA.
        let rep = unsafe {
            NSBitmapImageRep::initWithBitmapDataPlanes_pixelsWide_pixelsHigh_bitsPerSample_samplesPerPixel_hasAlpha_isPlanar_colorSpaceName_bytesPerRow_bitsPerPixel(
                NSBitmapImageRep::alloc(),
                std::ptr::null_mut(),
                px_w,
                px_h,
                8,
                4,
                true,
                false,
                NSDeviceRGBColorSpace,
                0,
                0,
            )
        }?;
        rep.setSize(canvas_size);
        let ctx = NSGraphicsContext::graphicsContextWithBitmapImageRep(&rep)?;
        NSGraphicsContext::saveGraphicsState_class();
        NSGraphicsContext::setCurrentContext(Some(&ctx));
        for (frame, image) in collected {
            image.drawInRect_fromRect_operation_fraction(
                *frame,
                NSRect::ZERO,
                NSCompositingOperation::SourceOver,
                1.0,
            );
        }
        ctx.flushGraphics();
        NSGraphicsContext::restoreGraphicsState_class();
        write_png_rep(&rep, path)
    }

    fn snapshot_next(mut state: CaptureState) {
        let Some(target) = state.remaining.pop() else {
            let ok = composite_and_write(
                &state.collected,
                state.canvas_size,
                state.scale,
                &state.path,
            )
            .is_some();
            (state.done)(ok);
            return;
        };
        let frame = target.frame;
        let wk = target.wk;
        let cell = Rc::new(Cell::new(Some(state)));
        let block = RcBlock::new(move |image: *mut NSImage, _error: *mut NSError| {
            let Some(mut state) = cell.take() else {
                return;
            };
            // SAFETY: WebKit passes a valid `NSImage` or null for the duration of
            // the completion handler.
            let Some(image) = (unsafe { image.as_ref() }) else {
                (state.done)(false);
                return;
            };
            state.collected.push((frame, image.retain()));
            snapshot_next(state);
        });
        // SAFETY: a nil configuration snapshots the visible bounds; WebKit copies
        // the block and calls it once on the main thread.
        unsafe { wk.takeSnapshotWithConfiguration_completionHandler(None, &block) };
    }

    let Some(base) = layers.first() else {
        done(false);
        return;
    };
    let base_wk = base.webview();
    // SAFETY: `superview()` returns the owning parent NSView on the main thread.
    let canvas_size = unsafe { base_wk.superview() }
        .map(|superview| superview.frame().size)
        .unwrap_or_else(|| base_wk.frame().size);
    let scale = base_wk
        .window()
        .map(|win| win.backingScaleFactor())
        .filter(|s| s.is_finite() && *s >= 1.0)
        .unwrap_or(1.0);

    let mut targets = Vec::new();
    for layer in layers {
        let wk = layer.webview();
        if wk.isHidden() {
            continue;
        }
        let mut frame = wk.frame();
        // SAFETY: `superview()` returns the owning parent NSView on the main thread.
        if let Some(superview) = unsafe { wk.superview() }
            && superview.isFlipped()
        {
            let parent_h = superview.frame().size.height;
            frame.origin.y = parent_h - frame.origin.y - frame.size.height;
        }
        let wk_super: Retained<WKWebView> = Retained::into_super(wk);
        targets.push(Target {
            wk: wk_super,
            frame,
        });
    }
    if targets.is_empty() {
        done(false);
        return;
    }
    // Reverse so `pop()` visits bottom-to-top Z-order.
    targets.reverse();

    snapshot_next(CaptureState {
        remaining: targets,
        collected: Vec::new(),
        canvas_size,
        scale,
        path,
        done: Rc::new(done),
    });
}

#[cfg(not(target_os = "macos"))]
pub fn capture(
    _layers: &[&wry::WebView],
    _path: std::path::PathBuf,
    done: impl Fn(bool) + 'static,
) {
    done(false);
}
