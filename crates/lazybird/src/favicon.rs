use crate::engine::Frame;

// Ladybird sends a favicon at the size the site serves, often 128 pixels or more. GPUI samples an image with a linear
// filter and no mipmaps, which skips most of a large image's pixels when it draws it small and leaves jagged edges. So
// the browser shrinks each favicon to the size it draws it at, on a 2x display.

/// A favicon in a tab, the bookmarks bar or a suggestion: 16 points or less.
pub const SMALL_FAVICON: u32 = 32;
/// A favicon on the new tab page: 26 points.
pub const NEW_TAB_PAGE_FAVICON: u32 = 52;

/// Shrinks a favicon whose largest side is over `largest_side` device pixels, by averaging the pixels that each new
/// pixel covers. A favicon that is small enough stays as it is.
pub fn shrink_favicon(frame: Frame, largest_side: u32) -> Frame {
    match shrink_bgra(frame.width, frame.height, &frame.bgra, largest_side) {
        Some((width, height, bgra)) => Frame {
            width,
            height,
            device_pixel_ratio: frame.device_pixel_ratio,
            bgra,
        },
        None => frame,
    }
}

/// Shrinks a favicon in a PNG as `shrink_favicon` does. A PNG that is small enough, or that can't be read, stays as it
/// is.
pub fn shrink_favicon_png(png: Vec<u8>, largest_side: u32) -> Vec<u8> {
    let Some((width, height, bgra)) = decode_png(&png) else {
        return png;
    };
    match shrink_bgra(width, height, &bgra, largest_side) {
        Some((width, height, bgra)) => encode_png(width, height, &bgra).unwrap_or(png),
        None => png,
    }
}

fn decode_png(png: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(png));
    decoder.set_transformations(
        png::Transformations::normalize_to_color8() | png::Transformations::ALPHA,
    );
    let mut reader = decoder.read_info().ok()?;
    let mut pixels = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut pixels).ok()?;
    pixels.truncate(info.buffer_size());
    let bgra = match info.color_type {
        png::ColorType::Rgba => pixels
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|&[r, g, b, a]| [b, g, r, a])
            .collect(),
        png::ColorType::GrayscaleAlpha => pixels
            .as_chunks::<2>()
            .0
            .iter()
            .flat_map(|&[gray, a]| [gray, gray, gray, a])
            .collect(),
        _ => return None,
    };
    Some((info.width, info.height, bgra))
}

fn encode_png(width: u32, height: u32, bgra: &[u8]) -> Option<Vec<u8>> {
    let rgba: Vec<u8> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|&[b, g, r, a]| [r, g, b, a])
        .collect();
    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().ok()?.write_image_data(&rgba).ok()?;
    Some(png)
}

fn shrink_bgra(
    width: u32,
    height: u32,
    bgra: &[u8],
    largest_side: u32,
) -> Option<(u32, u32, Vec<u8>)> {
    let largest = width.max(height);
    if largest <= largest_side {
        return None;
    }
    let scaled = |side: u32| (side * largest_side).div_ceil(largest).max(1);
    let (new_width, new_height) = (scaled(width), scaled(height));
    // Colors are weighted by alpha, so that the color of transparent pixels doesn't darken the edges.
    let weighted: Vec<[f32; 4]> = bgra
        .as_chunks::<4>()
        .0
        .iter()
        .map(|pixel| {
            let alpha = f32::from(pixel[3]) / 255.;
            [
                f32::from(pixel[0]) * alpha,
                f32::from(pixel[1]) * alpha,
                f32::from(pixel[2]) * alpha,
                alpha,
            ]
        })
        .collect();

    let columns = coverage(width, new_width);
    let mut across = vec![[0f32; 4]; (new_width * height) as usize];
    for y in 0..height as usize {
        for (x, sources) in columns.iter().enumerate() {
            let target = &mut across[y * new_width as usize + x];
            for &(source, weight) in sources {
                add(target, weight, &weighted[y * width as usize + source]);
            }
        }
    }

    let rows = coverage(height, new_height);
    let mut shrunk = Vec::with_capacity((new_width * new_height * 4) as usize);
    for sources in &rows {
        for x in 0..new_width as usize {
            let mut sum = [0f32; 4];
            for &(source, weight) in sources {
                add(&mut sum, weight, &across[source * new_width as usize + x]);
            }
            let alpha = sum[3];
            let channel = |value: f32| {
                if alpha > 0. {
                    (value / alpha).round().clamp(0., 255.) as u8
                } else {
                    0
                }
            };
            shrunk.extend_from_slice(&[
                channel(sum[0]),
                channel(sum[1]),
                channel(sum[2]),
                (alpha * 255.).round().clamp(0., 255.) as u8,
            ]);
        }
    }

    Some((new_width, new_height, shrunk))
}

fn add(sum: &mut [f32; 4], weight: f32, pixel: &[f32; 4]) {
    for (total, channel) in sum.iter_mut().zip(pixel) {
        *total += weight * channel;
    }
}

/// For each of `to` pixels along a side, the pixels of the `from` pixels along it that it covers, and how much of the
/// new pixel each one fills.
fn coverage(from: u32, to: u32) -> Vec<Vec<(usize, f32)>> {
    let scale = f64::from(from) / f64::from(to);
    (0..to)
        .map(|index| {
            let start = f64::from(index) * scale;
            let end = (start + scale).min(f64::from(from));
            let first = start.floor() as usize;
            let last = (end.ceil() as usize).min(from as usize);
            (first..last)
                .map(|source| {
                    let overlap = end.min(source as f64 + 1.) - start.max(source as f64);
                    (source, (overlap / (end - start)) as f32)
                })
                .filter(|&(_, weight)| weight > 0.)
                .collect()
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(width: u32, height: u32, pixel: impl Fn(u32, u32) -> [u8; 4]) -> Frame {
        Frame {
            width,
            height,
            device_pixel_ratio: 1.,
            bgra: (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .flat_map(|(x, y)| pixel(x, y))
                .collect(),
        }
    }

    #[test]
    fn a_small_favicon_stays_as_it_is() {
        let small = frame(16, 16, |x, _| [x as u8, 0, 0, 255]);
        let bgra = small.bgra.clone();
        let kept = shrink_favicon(small, SMALL_FAVICON);
        assert_eq!((kept.width, kept.height), (16, 16));
        assert_eq!(kept.bgra, bgra);
    }

    #[test]
    fn a_large_favicon_averages_the_pixels_each_new_pixel_covers() {
        // Black and white stripes one pixel wide. Sampling would pick one of them; averaging gives gray.
        let striped = frame(128, 64, |x, _| {
            let value = if x % 2 == 0 { 0 } else { 255 };
            [value, value, value, 255]
        });
        let shrunk = shrink_favicon(striped, SMALL_FAVICON);
        assert_eq!((shrunk.width, shrunk.height), (32, 16));
        for pixel in shrunk.bgra.as_chunks::<4>().0 {
            assert_eq!(*pixel, [128, 128, 128, 255]);
        }
    }

    #[test]
    fn transparent_pixels_do_not_darken_the_colors_beside_them() {
        let half_transparent = frame(64, 64, |x, _| {
            if x % 2 == 0 {
                [0, 0, 255, 255]
            } else {
                [0, 0, 0, 0]
            }
        });
        let shrunk = shrink_favicon(half_transparent, SMALL_FAVICON);
        for pixel in shrunk.bgra.as_chunks::<4>().0 {
            assert_eq!(*pixel, [0, 0, 255, 128]);
        }
    }

    #[test]
    fn a_large_png_favicon_is_shrunk() {
        let large = frame(128, 128, |_, _| [0, 0, 255, 255]);
        let png = encode_png(large.width, large.height, &large.bgra).unwrap();
        let (width, height, bgra) =
            decode_png(&shrink_favicon_png(png, NEW_TAB_PAGE_FAVICON)).unwrap();
        assert_eq!((width, height), (52, 52));
        assert!(
            bgra.as_chunks::<4>()
                .0
                .iter()
                .all(|pixel| *pixel == [0, 0, 255, 255])
        );
    }

    #[test]
    fn a_small_or_unreadable_png_favicon_stays_as_it_is() {
        let small = frame(16, 16, |_, _| [0, 0, 255, 255]);
        let png = encode_png(small.width, small.height, &small.bgra).unwrap();
        assert_eq!(shrink_favicon_png(png.clone(), SMALL_FAVICON), png);
        assert_eq!(
            shrink_favicon_png(b"not a png".to_vec(), SMALL_FAVICON),
            b"not a png"
        );
    }
}
