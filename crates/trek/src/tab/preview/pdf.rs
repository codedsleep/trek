//! Render one PDF page with Poppler, without creating files or opening a viewer.

use super::IMAGE_PIXELS;
use gtk::{gdk, gio, glib};
use std::{path::Path, time::Duration};

/// Dropping the communication future cancels the read, but leaves the child
/// running. Stop it too when the cursor moves or the render times out.
struct Renderer(gio::Subprocess);

impl Drop for Renderer {
    fn drop(&mut self) {
        if self.0.identifier().is_some() {
            self.0.force_exit();
        }
    }
}

pub(super) async fn render(path: &Path, page: i32) -> Option<gdk::Texture> {
    let page = page.to_string();
    // With no output prefix pdftoppm writes the PNG to stdout. Pass the
    // absolute path as a single argument, including any non-UTF-8 bytes.
    let process = Renderer(
        gio::Subprocess::newv(
            &[
                "pdftoppm".as_ref(),
                "-png".as_ref(),
                "-singlefile".as_ref(),
                "-f".as_ref(),
                page.as_ref(),
                "-l".as_ref(),
                page.as_ref(),
                "-scale-to".as_ref(),
                IMAGE_PIXELS.to_string().as_ref(),
                "-cropbox".as_ref(),
                path.as_os_str(),
            ],
            gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
        )
        .ok()?,
    );
    let (png, _) =
        glib::future_with_timeout(Duration::from_secs(5), process.0.communicate_future(None))
            .await
            .ok()?
            .ok()?;
    if !process.0.is_successful() {
        return None;
    }
    let png = png?;
    gio::spawn_blocking(move || gdk::Texture::from_bytes(&png).ok())
        .await
        .ok()?
}
