//! Rendering SVG artwork into the pixel formats Windows packaging needs.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use resvg::{tiny_skia, usvg};

pub fn load(path: &Path) -> Result<usvg::Tree> {
    let svg = fs::read(path).with_context(|| format!("reading {}", path.display()))?;
    usvg::Tree::from_data(&svg, &usvg::Options::default(), &usvg::Resolvers::default())
        .with_context(|| format!("parsing {}", path.display()))
}

/// Renders the whole drawing stretched to `width` x `height` pixels.
pub fn render(tree: &usvg::Tree, width: u32, height: u32) -> Result<tiny_skia::Pixmap> {
    let mut pixmap = tiny_skia::Pixmap::new(width, height).context("image size is not zero")?;
    let size = tree.size();
    resvg::render(
        tree,
        tiny_skia::Transform::from_scale(
            width as f32 / size.width(),
            height as f32 / size.height(),
        ),
        &mut pixmap.as_mut(),
    );
    Ok(pixmap)
}

/// The pixels as straight (not premultiplied) RGBA, as `.ico` entries expect.
pub fn straight_rgba(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    pixmap
        .pixels()
        .iter()
        .flat_map(|pixel| {
            let color = pixel.demultiply();
            [color.red(), color.green(), color.blue(), color.alpha()]
        })
        .collect()
}

/// A 24-bit bottom-up BMP, the format WiX dialogs take. The artwork is
/// opaque, so alpha is dropped.
pub fn bmp(pixmap: &tiny_skia::Pixmap) -> Vec<u8> {
    const HEADER: u32 = 14 + 40;
    let (width, height) = (pixmap.width(), pixmap.height());
    let stride = (width * 3).div_ceil(4) * 4;
    let image_size = stride * height;
    let mut out = Vec::with_capacity((HEADER + image_size) as usize);
    out.extend_from_slice(b"BM");
    out.extend_from_slice(&(HEADER + image_size).to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&HEADER.to_le_bytes());
    out.extend_from_slice(&40u32.to_le_bytes());
    out.extend_from_slice(&(width as i32).to_le_bytes());
    out.extend_from_slice(&(height as i32).to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&24u16.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&image_size.to_le_bytes());
    out.extend_from_slice(&[0; 16]);
    let pixels = pixmap.pixels();
    for row in (0..height).rev() {
        let start = out.len();
        for column in 0..width {
            let color = pixels[(row * width + column) as usize].demultiply();
            out.extend_from_slice(&[color.blue(), color.green(), color.red()]);
        }
        out.resize(start + stride as usize, 0);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bmp_rows_are_padded_to_four_bytes() {
        let pixmap = tiny_skia::Pixmap::new(3, 2).unwrap();
        let data = bmp(&pixmap);
        // 3 pixels * 3 bytes = 9, padded to 12, two rows.
        assert_eq!(data.len(), 54 + 24);
        assert_eq!(&data[..2], b"BM");
    }
}
