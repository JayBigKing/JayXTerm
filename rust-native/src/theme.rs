use eframe::egui::{self, Color32, FontId, Stroke, Vec2};

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub chrome: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub hover: Color32,
    pub accent: Color32,
    pub on_accent: Color32,
    pub terminal: Color32,
    pub light: bool,
}
impl Palette {
    pub fn new(rgb: [u8; 3]) -> Self {
        let light = u32::from(rgb[0]) * 3 + u32::from(rgb[1]) * 6 + u32::from(rgb[2]) > 1400;
        let page = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
        let adjust = |delta: i16| {
            let delta = if light { -delta } else { delta };
            let c = rgb.map(|v| (i16::from(v) + delta).clamp(0, 255) as u8);
            Color32::from_rgb(c[0], c[1], c[2])
        };
        Self {
            page,
            chrome: adjust(2),
            surface: adjust(9),
            line: adjust(23),
            hover: adjust(18),
            terminal: adjust(-10),
            ink: if light {
                Color32::from_rgb(35, 47, 64)
            } else {
                Color32::from_rgb(237, 242, 248)
            },
            muted: if light {
                Color32::from_rgb(84, 99, 118)
            } else {
                Color32::from_rgb(186, 198, 212)
            },
            accent: if light {
                Color32::from_rgb(43, 88, 155)
            } else {
                Color32::from_rgb(180, 205, 243)
            },
            on_accent: if light {
                Color32::WHITE
            } else {
                Color32::from_rgb(36, 49, 67)
            },
            light,
        }
    }
}

pub fn apply(ctx: &egui::Context, rgb: [u8; 3]) -> Palette {
    let p = Palette::new(rgb);
    let mut style = (*ctx.style()).clone();
    style
        .text_styles
        .insert(egui::TextStyle::Body, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, FontId::proportional(13.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, FontId::proportional(11.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, FontId::proportional(24.0));
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 7.0);
    style.spacing.interact_size = Vec2::new(32.0, 30.0);
    style.spacing.window_margin = egui::Margin::same(20);
    let mut visuals = if p.light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    visuals.panel_fill = p.page;
    visuals.window_fill = p.chrome;
    visuals.extreme_bg_color = p.surface;
    visuals.faint_bg_color = p.surface;
    visuals.override_text_color = Some(p.ink);
    visuals.window_corner_radius = egui::CornerRadius::same(10);
    visuals.window_stroke = Stroke::new(1.0_f32, p.line);
    visuals.selection.bg_fill = p.hover;
    visuals.selection.stroke = Stroke::new(1.0_f32, p.accent);
    for widgets in [
        &mut visuals.widgets.inactive,
        &mut visuals.widgets.active,
        &mut visuals.widgets.hovered,
        &mut visuals.widgets.open,
    ] {
        widgets.corner_radius = egui::CornerRadius::same(6);
        widgets.bg_fill = p.chrome;
        widgets.weak_bg_fill = p.chrome;
        widgets.bg_stroke = Stroke::new(1.0_f32, p.line);
        widgets.fg_stroke = Stroke::new(1.0_f32, p.ink);
    }
    visuals.widgets.hovered.bg_fill = p.hover;
    visuals.widgets.inactive.bg_fill = p.line;
    visuals.widgets.hovered.weak_bg_fill = p.hover;
    visuals.widgets.active.bg_fill = p.hover;
    visuals.widgets.active.weak_bg_fill = p.hover;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, p.muted);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, p.line);
    style.visuals = visuals;
    ctx.set_style(style);
    p
}

pub fn primary(ui: &mut egui::Ui, text: &str, p: Palette, size: Vec2) -> egui::Response {
    ui.add_sized(
        size,
        egui::Button::new(egui::RichText::new(text).color(p.on_accent).strong())
            .fill(p.accent)
            .stroke(Stroke::NONE),
    )
}

pub fn frame(fill: Color32, margin: egui::Margin) -> egui::Frame {
    egui::Frame::new().fill(fill).inner_margin(margin)
}

/// Size the content box so that the frame also fits in a small viewport.
pub fn dialog(
    ctx: &egui::Context,
    title: &str,
    max_size: Vec2,
    padding: egui::Margin,
) -> egui::Window<'static> {
    let frame = egui::Frame::window(&ctx.style()).inner_margin(padding);
    let outer = (ctx.screen_rect().size() - Vec2::splat(32.0)).min(max_size);
    egui::Window::new(title)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .frame(frame)
        .title_bar(false)
        .fixed_size(outer - frame.total_margin().sum())
}
