//! The Kitty6 mark: assets/kitty6-mark.svg, drawn with resvg at the exact
//! pixel size it is shown at (crisp at 16 px and at 512), the window icon
//! made from it, and PNG files of it and of screenshots.

use std::collections::HashMap;
use std::path::Path;

use eframe::egui::{self, Color32, ColorImage, Pos2, Rect, TextureHandle, TextureOptions, vec2};

pub const SVG: &[u8] = include_bytes!("../assets/kitty6-mark.svg");

/// The tile behind the mark in the window icon (the page colour).
const TILE: [u8; 3] = [14, 15, 18];

fn tree(svg: &[u8]) -> Result<resvg::usvg::Tree, String> {
    resvg::usvg::Tree::from_data(svg, &resvg::usvg::Options::default()).map_err(|e| e.to_string())
}

/// The mark `px` pixels square, on a transparent ground (or on the icon's
/// rounded tile, `tile`), premultiplied RGBA.
pub fn render(svg: &[u8], px: u32, tile: bool) -> Result<tiny_skia::Pixmap, String> {
    let tree = tree(svg)?;
    let mut pm = tiny_skia::Pixmap::new(px.max(1), px.max(1)).ok_or("bad size")?;
    let size = tree.size();
    let f = px as f32;
    let (inset, scale) = if tile {
        let r = f * 0.22;
        let rect = tiny_skia::Rect::from_xywh(0.0, 0.0, f, f).unwrap();
        let path = rounded(rect, r);
        let mut paint = tiny_skia::Paint::default();
        paint.set_color_rgba8(TILE[0], TILE[1], TILE[2], 255);
        paint.anti_alias = true;
        pm.fill_path(&path, &paint, tiny_skia::FillRule::Winding, tiny_skia::Transform::identity(), None);
        (f * 0.12, f * 0.76 / size.width().max(size.height()))
    } else {
        (0.0, f / size.width().max(size.height()))
    };
    let dx = inset + (f - 2.0 * inset - size.width() * scale) / 2.0;
    let dy = inset + (f - 2.0 * inset - size.height() * scale) / 2.0;
    resvg::render(&tree, tiny_skia::Transform::from_row(scale, 0.0, 0.0, scale, dx, dy), &mut pm.as_mut());
    Ok(pm)
}

fn rounded(r: tiny_skia::Rect, rad: f32) -> tiny_skia::Path {
    // A rounded square with circular corners (k: the cubic's handle for a quarter circle).
    let k = 0.552_284_8 * rad;
    let (l, t, rt, b) = (r.left(), r.top(), r.right(), r.bottom());
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(l + rad, t);
    pb.line_to(rt - rad, t);
    pb.cubic_to(rt - rad + k, t, rt, t + rad - k, rt, t + rad);
    pb.line_to(rt, b - rad);
    pb.cubic_to(rt, b - rad + k, rt - rad + k, b, rt - rad, b);
    pb.line_to(l + rad, b);
    pb.cubic_to(l + rad - k, b, l, b - rad + k, l, b - rad);
    pb.line_to(l, t + rad);
    pb.cubic_to(l, t + rad - k, l + rad - k, t, l + rad, t);
    pb.close();
    pb.finish().unwrap()
}

/// The window and taskbar icon: the mark on its tile, 256 pixels.
pub fn icon() -> egui::IconData {
    match render(SVG, 256, true) {
        Ok(pm) => {
            let rgba = pm.pixels().iter().flat_map(|p| {
                let c = p.demultiply();
                [c.red(), c.green(), c.blue(), c.alpha()]
            });
            egui::IconData { rgba: rgba.collect(), width: 256, height: 256 }
        }
        Err(_) => egui::IconData::default(),
    }
}

/// The mark as a PNG file, `px` square (`tile`: as the icon).
pub fn save_png(svg: &[u8], px: u32, tile: bool, out: &Path) -> Result<(), String> {
    render(svg, px, tile)?.save_png(out).map_err(|e| e.to_string())
}

/// An egui screenshot as a PNG file.
pub fn save_screenshot(img: &ColorImage, out: &Path) -> Result<(), String> {
    let [w, h] = img.size;
    let mut pm = tiny_skia::Pixmap::new(w as u32, h as u32).ok_or("empty screenshot")?;
    for (dst, src) in pm.pixels_mut().iter_mut().zip(&img.pixels) {
        *dst = tiny_skia::ColorU8::from_rgba(src.r(), src.g(), src.b(), 255).premultiply();
    }
    pm.save_png(out).map_err(|e| e.to_string())
}

/// The mark's textures, one for each pixel size it is drawn at.
#[derive(Default)]
pub struct Marks {
    tex: HashMap<u32, TextureHandle>,
}

impl Marks {
    /// The mark in `rect` (a square), drawn at the screen's own pixel size.
    pub fn paint(&mut self, ui: &egui::Ui, rect: Rect) {
        let ppp = ui.ctx().pixels_per_point();
        let px = (rect.width().max(rect.height()) * ppp).round().clamp(8.0, 2048.0) as u32;
        let tex = self.tex.entry(px).or_insert_with(|| {
            let img = match render(SVG, px, false) {
                Ok(pm) => ColorImage::from_rgba_premultiplied([px as usize, px as usize], pm.data()),
                Err(_) => ColorImage::new([1, 1], vec![Color32::TRANSPARENT]),
            };
            ui.ctx().load_texture(format!("kitty6-mark-{px}"), img, TextureOptions::LINEAR)
        });
        // Snapped to whole pixels so the edges stay sharp.
        let side = px as f32 / ppp;
        let c = rect.center();
        let min = Pos2::new(((c.x - side / 2.0) * ppp).round() / ppp, ((c.y - side / 2.0) * ppp).round() / ppp);
        let r = Rect::from_min_size(min, vec2(side, side));
        ui.painter().image(tex.id(), r, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mark_parses_and_draws() {
        let pm = render(SVG, 64, false).unwrap();
        assert!(pm.pixels().iter().any(|p| p.alpha() > 200), "nothing drawn");
        let icon = icon();
        assert_eq!(icon.rgba.len(), 256 * 256 * 4);
        // The tile's corner is transparent, its middle is not.
        assert_eq!(icon.rgba[3], 0);
        assert_eq!(icon.rgba[(128 * 256 + 128) * 4 + 3], 255);
    }

    #[test]
    fn the_mark_is_paths_only() {
        let s = std::str::from_utf8(SVG).unwrap();
        for bad in ["<text", "<image", "<script", "href=\"http", "data:"] {
            assert!(!s.contains(bad), "{bad} in the mark");
        }
    }
}
