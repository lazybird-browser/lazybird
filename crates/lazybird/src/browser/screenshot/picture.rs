use super::*;

/// GPUI textures are no larger than this. So a longer screenshot of the whole page shows shrunk. The copy and the saved
/// file keep the full size.
pub(super) const MAX_SHOWN_SIDE: u32 = 8192;

/// `pixels` is the screenshot in device pixels. `image` is what shows, and it can be smaller.
pub(super) struct Picture {
    pub(super) pixels: Bitmap,
    pub(super) image: Arc<RenderImage>,
}

/// BGRA pixels, row by row.
#[derive(Clone)]
pub(super) struct Bitmap {
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) bgra: Arc<Vec<u8>>,
}

impl Picture {
    pub(super) fn new(frame: Frame) -> Option<Self> {
        let Frame {
            width,
            height,
            device_pixel_ratio: _,
            bgra,
        } = frame;
        let factor = width.max(height).div_ceil(MAX_SHOWN_SIDE).max(1);
        let pixels = Bitmap {
            width,
            height,
            bgra: Arc::new(bgra),
        };
        let shown = pixels.shrink(factor)?;
        let image = match ImageFrame::from_bgra(
            shown.width,
            shown.height,
            Arc::unwrap_or_clone(shown.bgra),
            Duration::ZERO,
        ) {
            Ok(image) => image,
            Err(error) => {
                log::error!("Unable to show a screenshot: {error:#}");
                return None;
            }
        };
        Some(Self {
            pixels,
            image: Arc::new(RenderImage::from_frames([image])),
        })
    }
}

impl Bitmap {
    /// Returns `None` when the shrunk picture has no pixels.
    pub(super) fn shrink(&self, factor: u32) -> Option<Self> {
        if factor <= 1 {
            return Some(self.clone());
        }
        let width = self.width / factor;
        let height = self.height / factor;
        if width == 0 || height == 0 {
            return None;
        }
        let area = factor * factor;
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                let mut sums = [0u32; 4];
                for dy in 0..factor {
                    let row = ((y * factor + dy) * self.width + x * factor) as usize * 4;
                    for pixel in self.bgra[row..row + factor as usize * 4].as_chunks::<4>().0 {
                        for (sum, channel) in sums.iter_mut().zip(pixel) {
                            *sum += u32::from(*channel);
                        }
                    }
                }
                bgra.extend(sums.map(|sum| (sum / area) as u8));
            }
        }
        Some(Self {
            width,
            height,
            bgra: Arc::new(bgra),
        })
    }

    /// The rectangle must be inside the picture.
    pub(super) fn crop(&self, x: u32, y: u32, width: u32, height: u32) -> Self {
        let mut bgra = Vec::with_capacity(width as usize * height as usize * 4);
        for row in y..y + height {
            let start = (row * self.width + x) as usize * 4;
            bgra.extend_from_slice(&self.bgra[start..start + width as usize * 4]);
        }
        Self {
            width,
            height,
            bgra: Arc::new(bgra),
        }
    }

    pub(super) fn encode_png(&self) -> Result<Vec<u8>> {
        let mut rgb = Vec::with_capacity(self.width as usize * self.height as usize * 3);
        for [blue, green, red, _] in self.bgra.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[*red, *green, *blue]);
        }
        let mut png = Vec::new();
        let mut encoder = png::Encoder::new(&mut png, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&rgb)?;
        writer.finish()?;
        Ok(png)
    }
}

/// Firefox uses the same name.
pub(super) fn file_name(title: &str, now: &jiff::ZonedDateTime) -> String {
    let title = title
        .chars()
        .map(|c| {
            if c.is_control() || matches!(c, '/' | '\\' | ':') {
                ' '
            } else {
                c
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let title: String = title.chars().take(80).collect();
    let stamp = now.strftime("%Y-%m-%d at %H-%M-%S");
    if title.is_empty() {
        format!("Screenshot {stamp}")
    } else {
        format!("Screenshot {stamp} {}", title.trim_end())
    }
}

pub(super) fn free_path(directory: &Path, name: &str) -> PathBuf {
    let mut path = directory.join(format!("{name}.png"));
    let mut number = 2;
    while path.exists() {
        path = directory.join(format!("{name} ({number}).png"));
        number += 1;
    }
    path
}

pub(super) fn save(pixels: &Bitmap, directory: &Path, name: &str) -> Result<PathBuf> {
    let png = pixels.encode_png()?;
    std::fs::create_dir_all(directory)
        .with_context(|| format!("Unable to make the folder {}", directory.display()))?;
    let path = free_path(directory, name);
    std::fs::write(&path, png).with_context(|| format!("Unable to write {}", path.display()))?;
    Ok(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_screenshots_after_the_time_and_the_title() {
        let now: jiff::ZonedDateTime = "2026-12-17T09:05:03[UTC]".parse().unwrap();
        assert_eq!(
            file_name("  Reddit: the front page / of\tthe internet ", &now),
            "Screenshot 2026-12-17 at 09-05-03 Reddit the front page of the internet"
        );
        assert_eq!(file_name("", &now), "Screenshot 2026-12-17 at 09-05-03");
    }

    #[test]
    fn shrinks_a_picture_to_the_mean_of_its_pixels() {
        let pixels = Bitmap {
            width: 2,
            height: 2,
            bgra: Arc::new(vec![
                0, 0, 0, 255, 100, 0, 0, 255, 0, 200, 0, 255, 0, 0, 40, 255,
            ]),
        };
        let shrunk = pixels.shrink(2).unwrap();
        assert_eq!((shrunk.width, shrunk.height), (1, 1));
        assert_eq!(*shrunk.bgra, vec![25, 50, 10, 255]);
    }
}
