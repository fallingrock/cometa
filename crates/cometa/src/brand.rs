//! Originales de Grafito. Las texturas se cargan una vez por contexto gráfico.
//! Los límites de la palabra incluyen su espacio de protección.
use crate::theme::*;
use egui::{Color32, Painter, Pos2, Rect, Response, Sense, TextureHandle, Ui, Vec2};

fn asset(painter: &Painter, name: &'static str, bytes: &'static [u8]) -> TextureHandle {
    let ctx = painter.ctx();
    let id = egui::Id::unique(("grafito", name));
    if let Some(texture) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return texture;
    }
    let png = image::load_from_memory(bytes)
        .expect("PNG integrado de Grafito")
        .into_rgba8();
    let image = egui::ColorImage::from_rgba_unmultiplied(
        [png.width() as usize, png.height() as usize],
        png.as_raw(),
    );
    let tex = ctx.load_texture(name, image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(id, tex.clone()));
    tex
}
macro_rules! art {
    ($p:expr, $name:literal,$rect:expr) => {{
        let texture = asset(
            $p,
            $name,
            include_bytes!(concat!("../assets/grafito/", $name, ".png")),
        );
        $p.image(
            texture.id(),
            $rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
            Color32::WHITE,
        );
    }};
}

pub fn wordmark(ui: &mut Ui, rect: Rect, compact: bool) -> Response {
    let response = ui.interact(rect, ui.scope_id().with("cometa_start"), Sense::click());
    let hint = crate::i18n::t("Inicio");
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), hint));
    let p = ui.painter_at(rect);
    if response.hovered() || response.has_focus() {
        p.rect_filled(rect.shrink(5.), 8., G3);
        if response.has_focus() {
            p.rect_stroke(
                rect.shrink(4.),
                8.,
                egui::Stroke::new(3., ACCENT),
                egui::StrokeKind::Inside,
            );
        }
    }
    let size = Vec2::new(if compact { 132. } else { 148. }, 66.);
    let scale = (rect.width() / size.x).min(rect.height() / size.y).min(1.);
    let with_mark = rect.width() >= size.x * scale + 30.;
    let offset = if with_mark { 15. } else { 0. };
    let dest = Rect::from_center_size(rect.center() + Vec2::new(offset, 0.), size * scale);
    if with_mark {
        small(
            &p,
            Rect::from_center_size(
                dest.left_center() + Vec2::new(1., 0.),
                Vec2::splat(28. * scale.sqrt()),
            ),
        );
    }
    if compact {
        art!(&p, "Cabina-compacta", dest);
    } else {
        art!(&p, "Cabina", dest);
    }
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(hint)
}

pub fn signature(p: &Painter, r: Rect) {
    art!(p, "Cometa", r);
}
pub fn hills(p: &Painter, r: Rect) {
    art!(p, "Encinar", r);
}
pub fn small(p: &Painter, r: Rect) {
    art!(p, "Simbolo-pequeno", r);
}

/// Coordenadas del atlas de trazo Lucide. Los 2 px lógicos transparentes
/// impiden que el filtrado lineal arrastre píxeles de la celda vecina.
pub fn glyph(p: &Painter, name: &str, center: Pos2, size: f32, color: Color32) -> bool {
    let n = match name {
        "arrow-right" => 0,
        "external" => 1,
        "camera" => 2,
        "chevron-down" => 3,
        "chevron-left" => 4,
        "chevron-right" => 5,
        "circle-check" => 6,
        "ring" => 7,
        "eye" => 8,
        "pad" => 9,
        "log" | "history" => 10,
        "home" => 11,
        "map" => 12,
        "menu" => 13,
        "octagon-alert" => 14,
        "orbit" => 15,
        "printer" => 16,
        "radio" => 17,
        "refresh" => 18,
        "vision" => 19,
        "settings" => 20,
        "shield" => 21,
        "square" => 22,
        "video" => 23,
        "wifi-off" => 24,
        _ => return false,
    } as f32;
    let tex = asset(p, "Lucide", include_bytes!("../assets/grafito/lucide.png"));
    let uv = Rect::from_min_max(Pos2::new(n / 25., 0.), Pos2::new((n + 1.) / 25., 1.));
    p.image(
        tex.id(),
        Rect::from_center_size(center, Vec2::splat(size * 28. / 24.)),
        uv,
        color,
    );
    true
}
