//! ScreenCaptureKit capture for the FFmpeg raw video pipe.
//! Keep the display filter on the capture thread for the lifetime of a share.
use super::{Source, Target};
use screencapturekit::{
    screenshot_manager::{CGImageExt, SCScreenshotManager},
    shareable_content::SCShareableContent,
    stream::{configuration::SCStreamConfiguration, content_filter::SCContentFilter},
};

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGMainDisplayID() -> u32;
}

pub(super) fn primary() -> Source {
    Source::Display(unsafe { CGMainDisplayID() } as usize)
}

pub(super) fn targets() -> Result<Vec<Target>, String> {
    let content = SCShareableContent::get().map_err(|_| "无法读取窗口，请检查屏幕录制权限")?;
    let mut targets = Vec::new();
    for (i, d) in content.displays().into_iter().enumerate() {
        let source = Source::Display(d.display_id() as usize);
        let label = if source == primary() {
            "主屏幕"
        } else {
            "显示器"
        };
        targets.push(Target {
            source,
            label: format!("{label} {}  ·  {} × {}", i + 1, d.width(), d.height()),
        });
    }
    for window in content.windows() {
        let Some(owner) = window.owning_application() else {
            continue;
        };
        let pid = owner.process_id() as u32;
        if pid == std::process::id() || !window.is_on_screen() || window.window_layer() != 0 {
            continue;
        }
        let Some(title) = window.title().filter(|s| !s.is_empty()) else {
            continue;
        };
        targets.push(Target {
            source: Source::Window {
                id: window.window_id() as usize,
                pid,
            },
            label: format!("{} · {title}", owner.application_name()),
        });
    }
    Ok(targets)
}

pub struct Screen {
    filter: SCContentFilter,
    config: SCStreamConfiguration,
    rgba: Vec<u8>,
}
impl Screen {
    pub fn open(source: Source, height: u32) -> Option<Self> {
        let content = SCShareableContent::get().ok()?;
        let filter = match source {
            Source::Display(id) => {
                let d = content
                    .displays()
                    .into_iter()
                    .find(|d| d.display_id() as usize == id)?;
                SCContentFilter::create()
                    .with_display(&d)
                    .with_excluding_windows(&[])
                    .build()
                    .ok()?
            }
            Source::Window { id, pid } => {
                let win = content.windows().into_iter().find(|w| {
                    w.window_id() as usize == id
                        && w.is_on_screen()
                        && w.owning_application()
                            .is_some_and(|a| a.process_id() as u32 == pid)
                })?;
                SCContentFilter::create().with_window(&win).build().ok()?
            }
            #[cfg(test)]
            Source::Pattern => return None,
        };
        let width = height * 16 / 9;
        let config = SCStreamConfiguration::new()
            .with_width(width)
            .with_height(height)
            .with_scales_to_fit(true)
            .with_preserves_aspect_ratio(true)
            .ok()?;
        Some(Self {
            filter,
            config,
            rgba: vec![0; (width * height * 4) as usize],
        })
    }
    pub fn frame(&mut self) -> Option<&[u8]> {
        let image = SCScreenshotManager::capture_image(&self.filter, &self.config).ok()?;
        if image.rgba_data_into(&mut self.rgba).ok()? != self.rgba.len() {
            return None;
        }
        Some(&self.rgba)
    }
}
