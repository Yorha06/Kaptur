use std::fs;
use std::path::{Path, PathBuf};

fn push_u16(bytes: &mut Vec<u8>, value: u16) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_u32(bytes: &mut Vec<u8>, value: u32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn push_i32(bytes: &mut Vec<u8>, value: i32) {
    bytes.extend_from_slice(&value.to_le_bytes());
}

fn icon_dib(logo: &image::RgbaImage, size: u32) -> Vec<u8> {
    let resized = image::imageops::resize(logo, size, size, image::imageops::FilterType::Lanczos3);
    let xor_size = size * size * 4;
    let mask_stride = ((size + 31) / 32) * 4;
    let and_size = mask_stride * size;
    let mut dib = Vec::with_capacity(40 + xor_size as usize + and_size as usize);

    // BITMAPINFOHEADER. ICO DIB height is doubled because it includes the AND mask.
    push_u32(&mut dib, 40);
    push_i32(&mut dib, size as i32);
    push_i32(&mut dib, (size * 2) as i32);
    push_u16(&mut dib, 1);
    push_u16(&mut dib, 32);
    push_u32(&mut dib, 0); // BI_RGB
    push_u32(&mut dib, xor_size + and_size);
    push_i32(&mut dib, 0);
    push_i32(&mut dib, 0);
    push_u32(&mut dib, 0);
    push_u32(&mut dib, 0);

    // 32-bit BGRA XOR bitmap, stored bottom-up as required by the ICO format.
    for y in (0..size).rev() {
        for x in 0..size {
            let [red, green, blue, alpha] = resized.get_pixel(x, y).0;
            dib.extend_from_slice(&[blue, green, red, alpha]);
        }
    }

    // Alpha carries transparency; an all-zero AND mask is correct for 32-bit icons.
    dib.resize(dib.len() + and_size as usize, 0);
    dib
}

fn write_icon(source: &Path, destination: &Path) {
    let logo = image::open(source)
        .unwrap_or_else(|error| panic!("cannot read {}: {error}", source.display()))
        .into_rgba8();
    assert_eq!(logo.width(), logo.height(), "ui/logo.png must be square");

    let sizes = [16_u32, 24, 32, 48, 64, 128, 256];
    let images: Vec<Vec<u8>> = sizes.iter().map(|size| icon_dib(&logo, *size)).collect();
    let mut ico = Vec::new();
    push_u16(&mut ico, 0);
    push_u16(&mut ico, 1);
    push_u16(&mut ico, sizes.len() as u16);

    let mut offset = 6_u32 + sizes.len() as u32 * 16;
    for (size, image) in sizes.iter().zip(images.iter()) {
        ico.push(if *size == 256 { 0 } else { *size as u8 });
        ico.push(if *size == 256 { 0 } else { *size as u8 });
        ico.push(0);
        ico.push(0);
        push_u16(&mut ico, 1);
        push_u16(&mut ico, 32);
        push_u32(&mut ico, image.len() as u32);
        push_u32(&mut ico, offset);
        offset += image.len() as u32;
    }
    for image in images {
        ico.extend_from_slice(&image);
    }

    if let Some(parent) = destination.parent() {
        fs::create_dir_all(parent).expect("cannot create icon output directory");
    }
    fs::write(destination, ico).expect("cannot write ui/kaptur.ico");
}

fn main() {
    println!("cargo:rerun-if-changed=../../ui/logo.png");

    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").expect("manifest dir"));
    let logo_path = manifest_dir.join("../../ui/logo.png");
    let icon_path = manifest_dir.join("../../ui/kaptur.ico");
    write_icon(&logo_path, &icon_path);

    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut resource = winres::WindowsResource::new();
        resource.set_icon(icon_path.to_str().expect("icon path is valid UTF-8"));
        resource.set("FileDescription", "Kaptur Native Screen Recorder");
        resource.set("ProductName", "Kaptur");
        resource.set("OriginalFilename", "kaptur.exe");
        resource.compile().expect("failed to embed the ui/logo.png-derived Windows icon");
    }
}
