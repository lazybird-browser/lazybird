use std::{
    path::{Path, PathBuf},
    process::Command,
};

fn main() {
    // The executable loads the bridge and Ladybird's libraries from the Ladybird build. So the rpath must point there.
    // Windows has no rpath: there, mise.toml puts the DLLs on the PATH.
    println!("cargo:rerun-if-env-changed=DEP_LAZYBIRD_BRIDGE_LIB_DIR");
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap();
    if target_os != "windows"
        && let Ok(library_dir) = std::env::var("DEP_LAZYBIRD_BRIDGE_LIB_DIR")
    {
        println!("cargo:rustc-link-arg-bins=-Wl,-rpath,{library_dir}");
    }

    if target_os == "windows" {
        add_windows_resources();
    }
    if target_os != "macos" {
        return;
    }
    let manifest_dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap());

    // The executable runs outside an app bundle. So it carries the Info.plist that gives macOS the application name.
    let info_plist = manifest_dir.join("Info.plist");
    println!("cargo:rerun-if-changed={}", info_plist.display());
    println!(
        "cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        info_plist.display()
    );

    let icon = manifest_dir.join("../../icons/lazybird.icon");
    println!("cargo:rerun-if-changed={}", icon.display());
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").unwrap());
    render_app_icon(&icon, &out_dir.join("lazybird.icns"));
}

/// The icon and the version that Windows shows for the executable.
fn add_windows_resources() {
    println!("cargo:rerun-if-changed=lazybird.rc");
    println!("cargo:rerun-if-changed=../../icons/lazybird.ico");
    let part = |name: &str| std::env::var(format!("CARGO_PKG_VERSION_{name}")).unwrap();
    let (major, minor, patch) = (part("MAJOR"), part("MINOR"), part("PATCH"));
    let macros = [
        format!("LAZYBIRD_VERSION_NUMBERS={major},{minor},{patch},0"),
        format!("LAZYBIRD_VERSION=\"{major}.{minor}.{patch}\""),
    ];
    embed_resource::compile("lazybird.rc", macros)
        .manifest_required()
        .unwrap();
}

/// An app outside a bundle has no asset catalog for macOS to render the icon from, and `actool`'s `.icns` stops at
/// 256 pixels. So `ictool` renders each size, and the app sets the result as its icon when it starts.
fn render_app_icon(icon: &Path, icns: &Path) {
    let developer_dir = Command::new("xcode-select")
        .arg("-p")
        .output()
        .expect("run xcode-select");
    let developer_dir = PathBuf::from(String::from_utf8(developer_dir.stdout).unwrap().trim());
    let ictool =
        developer_dir.join("../Applications/Icon Composer.app/Contents/Executables/ictool");
    assert!(
        ictool.exists(),
        "{} is missing. Rendering the app icon needs Xcode 26 or newer.",
        ictool.display()
    );

    let iconset = icns.with_extension("iconset");
    let _ = std::fs::remove_dir_all(&iconset);
    std::fs::create_dir_all(&iconset).unwrap();
    for size in [16, 32, 128, 256, 512] {
        for scale in [1, 2] {
            let suffix = if scale == 2 { "@2x" } else { "" };
            let canvas = size * scale;
            // Apple's grid for macOS icons puts an 824-pixel square in a 1024-pixel canvas. ictool fills the whole
            // canvas, so its icon would show bigger than every other app's in the Dock.
            let body = (canvas as f32 * 824. / 1024.).round() as u32;
            let body_png = iconset.join(format!("body_{canvas}.png"));
            let status = Command::new(&ictool)
                .arg(icon)
                .args(["--export-image", "--output-file"])
                .arg(&body_png)
                .args(["--platform", "macOS", "--rendition", "Default"])
                .args(["--width", &body.to_string(), "--height", &body.to_string()])
                .args(["--scale", "1"])
                .stdout(std::process::Stdio::null())
                .status()
                .expect("run ictool");
            assert!(
                status.success(),
                "ictool could not render {}",
                body_png.display()
            );
            place_on_canvas(
                &body_png,
                canvas,
                &iconset.join(format!("icon_{size}x{size}{suffix}.png")),
            );
            std::fs::remove_file(&body_png).unwrap();
        }
    }
    let status = Command::new("iconutil")
        .args(["--convert", "icns", "--output"])
        .arg(icns)
        .arg(&iconset)
        .status()
        .expect("run iconutil");
    assert!(
        status.success(),
        "iconutil could not make {}",
        icns.display()
    );
}

/// Centers the icon on a transparent canvas, over a shadow like the one macOS draws under an icon from an app bundle.
fn place_on_canvas(body_png: &Path, canvas: u32, output: &Path) {
    let file = std::fs::File::open(body_png).unwrap();
    let mut decoder = png::Decoder::new(std::io::BufReader::new(file));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    // ictool renders in Display P3. Without its profile, the colors would read as sRGB.
    let icc_profile = reader.info().icc_profile.clone().map(|p| p.into_owned());
    let mut body_pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut body_pixels).unwrap();
    assert_eq!(frame.color_type, png::ColorType::Rgba);
    let body = frame.width as usize;
    let canvas = canvas as usize;
    let inset = (canvas - body) / 2;

    // These numbers match what macOS 26 draws, measured at 1024 pixels.
    let scale = canvas as f32 / 1024.;
    let shadow_drop = (8. * scale).round() as usize;
    let shadow_blur = (12. * scale).round() as usize;
    let shadow_opacity = 0.25;

    let mut shadow = vec![0f32; canvas * canvas];
    for y in 0..body {
        let shadow_y = y + inset + shadow_drop;
        if shadow_y >= canvas {
            break;
        }
        for x in 0..body {
            shadow[shadow_y * canvas + x + inset] =
                body_pixels[(y * body + x) * 4 + 3] as f32 / 255.;
        }
    }
    // Three box blurs come close to a Gaussian blur.
    for _ in 0..3 {
        box_blur(&mut shadow, canvas, shadow_blur);
    }

    let mut pixels = vec![0u8; canvas * canvas * 4];
    for y in 0..canvas {
        for x in 0..canvas {
            let in_body = (inset..inset + body).contains(&x) && (inset..inset + body).contains(&y);
            let body_pixel = if in_body {
                let i = ((y - inset) * body + x - inset) * 4;
                &body_pixels[i..i + 4]
            } else {
                &[0; 4][..]
            };
            let body_alpha = body_pixel[3] as f32 / 255.;
            let alpha = body_alpha + shadow[y * canvas + x] * shadow_opacity * (1. - body_alpha);
            let out = &mut pixels[(y * canvas + x) * 4..][..4];
            if alpha > 0. {
                // The shadow is black, so it adds only alpha.
                for channel in 0..3 {
                    out[channel] = (body_pixel[channel] as f32 * body_alpha / alpha).round() as u8;
                }
                out[3] = (alpha * 255.).round() as u8;
            }
        }
    }

    let mut info = png::Info::with_size(canvas as u32, canvas as u32);
    info.color_type = png::ColorType::Rgba;
    info.bit_depth = png::BitDepth::Eight;
    info.icc_profile = icc_profile.map(std::borrow::Cow::Owned);
    let file = std::fs::File::create(output).unwrap();
    let mut writer = png::Encoder::with_info(std::io::BufWriter::new(file), info)
        .unwrap()
        .write_header()
        .unwrap();
    writer.write_image_data(&pixels).unwrap();
}

fn box_blur(values: &mut [f32], side: usize, radius: usize) {
    if radius == 0 {
        return;
    }
    let mut scratch = vec![0f32; side];
    for row in values.chunks_exact_mut(side) {
        box_blur_line(row, radius, &mut scratch);
    }
    let mut column = vec![0f32; side];
    for x in 0..side {
        for y in 0..side {
            column[y] = values[y * side + x];
        }
        box_blur_line(&mut column, radius, &mut scratch);
        for y in 0..side {
            values[y * side + x] = column[y];
        }
    }
}

fn box_blur_line(line: &mut [f32], radius: usize, scratch: &mut [f32]) {
    let width = (2 * radius + 1) as f32;
    let mut sum: f32 = line[..=radius.min(line.len() - 1)].iter().sum();
    for i in 0..line.len() {
        scratch[i] = sum / width;
        if i + radius + 1 < line.len() {
            sum += line[i + radius + 1];
        }
        if i >= radius {
            sum -= line[i - radius];
        }
    }
    line.copy_from_slice(scratch);
}
