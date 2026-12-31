//! Core Text supplies the ink for full-width Chinese UI characters. Keep egui's
//! layout, hit testing, clipping, selection and the terminal font independent.
use eframe::egui::{
    self, FontFamily, Rect, Shape, Vec2,
    epaint::{TextureAtlas, mutex::Mutex},
    layers::ShapeIdx,
};
use std::{
    collections::HashMap,
    sync::{Arc, Weak},
};

unsafe extern "C" {
    fn jayxterm_pingfang(character: u16, weight: u32, pixels: usize, mask: *mut u8) -> bool;
}

#[derive(Default)]
struct GlyphCache {
    atlas: Weak<Mutex<TextureAtlas>>,
    glyphs: HashMap<(char, u32, usize), Option<Rect>>,
}

pub fn install(ctx: &egui::Context) {
    // A viewport on a different display can have its own atlas. egui also
    // discards an atlas when the font settings change or it fills up.
    let caches = parking_lot::Mutex::new(Vec::<GlyphCache>::new());
    ctx.on_end_pass(
        "PingFang SC",
        Arc::new(move |ctx| {
            let atlas = ctx.fonts(|fonts| fonts.texture_atlas());
            let layers = ctx.memory(|m| m.layer_ids().collect::<Vec<_>>());
            let mut caches = caches.lock();
            caches.retain(|cache| cache.atlas.strong_count() > 0);
            let weak = Arc::downgrade(&atlas);
            let cache = match caches.iter_mut().find(|cache| cache.atlas.ptr_eq(&weak)) {
                Some(cache) => cache,
                None => {
                    caches.push(GlyphCache {
                        atlas: weak,
                        ..Default::default()
                    });
                    caches.last_mut().unwrap()
                }
            };
            ctx.graphics_mut(|graphics| {
                let mut atlas = atlas.lock();
                for layer in layers {
                    let Some(list) = graphics.get_mut(layer) else {
                        continue;
                    };
                    for index in 0..list.next_idx().0 {
                        list.mutate_shape(ShapeIdx(index), |entry| {
                            cache.paint(&mut atlas, &mut entry.shape);
                        });
                    }
                }
            });
        }),
    );
}

fn is_cjk(ch: char) -> bool {
    matches!(ch, '\u{3001}'..='\u{303f}' | '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{ff01}'..='\u{ff60}')
}

impl GlyphCache {
    fn paint(&mut self, atlas: &mut TextureAtlas, shape: &mut Shape) {
        let Shape::Text(text) = shape else { return };
        let sections = &text.galley.job.sections;
        if sections
            .iter()
            .all(|s| s.format.font_id.family == FontFamily::Monospace)
            || !text.galley.text().chars().any(is_cjk)
        {
            return;
        }
        let galley = Arc::make_mut(&mut text.galley);
        let scale = galley.pixels_per_point;
        galley.mesh_bounds = Rect::NOTHING;
        for row in &mut galley.rows {
            // epaint 0.31 emits one quad per non-empty glyph, separate from
            // the background and selection vertices. Leave their colors intact.
            let vertices = &mut row.visuals.mesh.vertices[row.visuals.glyph_vertex_range.clone()];
            let glyphs = row.glyphs.iter().filter(|g| !g.uv_rect.is_nothing());
            let (quads, _) = vertices.as_chunks_mut::<4>();
            for (glyph, quad) in glyphs.zip(quads) {
                if !is_cjk(glyph.chr) {
                    continue;
                }
                let font = &galley.job.sections[glyph.section_index as usize]
                    .format
                    .font_id;
                let weight = match &font.family {
                    FontFamily::Proportional => 400,
                    FontFamily::Name(name) if name.as_ref() == super::MEDIUM => 500,
                    FontFamily::Name(name) if name.as_ref() == super::SEMIBOLD => 600,
                    _ => continue,
                };
                let pixels = (font.size * scale).round() as usize;
                // A fallback font may have a narrow replacement glyph. Never
                // expand it into the next character's space.
                if pixels as f32 > glyph.advance_width * scale + 1.0 {
                    continue;
                }
                let uv = self
                    .glyphs
                    .entry((glyph.chr, weight, pixels))
                    .or_insert_with(|| rasterize(atlas, glyph.chr, weight, pixels));
                let Some(uv) = uv else { continue };
                let center =
                    egui::pos2(glyph.pos.x + glyph.advance_width / 2.0, row.rect.center().y);
                let top_left = (center.to_vec2() * scale - uv.size() / 2.0).round();
                let corners = [
                    uv.left_top(),
                    uv.right_top(),
                    uv.left_bottom(),
                    uv.right_bottom(),
                ];
                for (vertex, corner) in quad.iter_mut().zip(corners) {
                    vertex.uv = corner;
                    vertex.pos = ((top_left + (corner - uv.min)) / scale).to_pos2();
                }
            }
            row.visuals.mesh_bounds = row.visuals.mesh.calc_bounds();
            galley.mesh_bounds = galley.mesh_bounds.union(row.visuals.mesh_bounds);
        }
    }
}

fn rasterize(atlas: &mut TextureAtlas, ch: char, weight: u32, pixels: usize) -> Option<Rect> {
    if !(1..=512).contains(&pixels) || atlas.fill_ratio() > 0.9 {
        return None;
    }
    let mut mask = vec![0; pixels * pixels];
    // SAFETY: is_cjk accepts only BMP characters. The C function writes a
    // pixels × pixels 8-bit mask synchronously and never retains its pointer.
    if !unsafe { jayxterm_pingfang(ch as u16, weight, pixels, mask.as_mut_ptr()) }
        || mask.iter().all(|&a| a == 0)
    {
        return None;
    }
    let ((x, y), image) = atlas.allocate((pixels, pixels));
    for (i, alpha) in mask.into_iter().enumerate() {
        image[(x + i % pixels, y + i / pixels)] = f32::from(alpha) / 255.0;
    }
    Some(Rect::from_min_size(
        egui::pos2(x as f32, y as f32),
        Vec2::splat(pixels as f32),
    ))
}

#[cfg(test)]
#[test]
fn pingfang_weights_draw_distinct_visible_glyphs() {
    // A Unicode mapping alone is insufficient on macOS. Check the actual ink.
    let mut atlas = TextureAtlas::new([1024, 64]);
    let coverage = [400, 500, 600].map(|weight| {
        let rect = rasterize(&mut atlas, '搜', weight, 32).unwrap();
        atlas
            .image()
            .region([rect.left() as usize, rect.top() as usize], [32, 32])
            .pixels
            .iter()
            .sum::<f32>()
    });
    assert!(
        coverage[0] > 0.0 && coverage[0] < coverage[1] && coverage[1] < coverage[2],
        "{coverage:?}"
    );
}
