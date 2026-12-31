use crate::icons::Icon;
use eframe::egui::{self, Color32, FontId, Stroke, Vec2};

#[derive(Clone, Copy)]
pub struct Palette {
    pub page: Color32,
    pub chrome: Color32,
    pub surface: Color32,
    pub line: Color32,
    pub ink: Color32,
    pub muted: Color32,
    pub success: Color32,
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
            success: if light {
                Color32::from_rgb(23, 101, 71)
            } else {
                Color32::from_rgb(160, 218, 193)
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

pub const BUTTON_HEIGHT: f32 = 36.5;
pub const FIELD_HEIGHT: f32 = 37.0;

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
    let button_font = &style.text_styles[&egui::TextStyle::Button];
    let line_height = ctx.fonts(|fonts| fonts.row_height(button_font));
    style.spacing.button_padding = Vec2::new(13.0, ((BUTTON_HEIGHT - line_height) / 2.0).max(0.0));
    style.spacing.interact_size = Vec2::new(32.0, BUTTON_HEIGHT);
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
    if p.light {
        visuals.warn_fg_color = Color32::from_rgb(128, 82, 7);
        visuals.error_fg_color = Color32::from_rgb(165, 29, 50);
    } else {
        visuals.warn_fg_color = Color32::from_rgb(235, 206, 156);
        visuals.error_fg_color = Color32::from_rgb(255, 183, 191);
    }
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
        widgets.expansion = 0.0;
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

pub fn singleline<'a>(
    ui: &egui::Ui,
    text: &'a mut String,
    size: f32,
    height: f32,
    horizontal_padding: impl Into<egui::Margin>,
) -> egui::TextEdit<'a> {
    // egui 0.31 hit-tests relative to the inner rect, before vertical alignment.
    // Center that rect too, so clicking a glyph places the caret at that glyph.
    let font = FontId::proportional(size);
    let line_height = ui.fonts(|fonts| fonts.row_height(&font));
    let inset = ((height - line_height) / 2.0 - 1.0).max(0.0) as i8;
    egui::TextEdit::singleline(text)
        .font(font)
        .vertical_align(egui::Align::Center)
        .margin(egui::Margin {
            top: inset,
            bottom: inset,
            ..horizontal_padding.into()
        })
        .min_size(Vec2::new(0.0, height))
}

pub fn field<'a>(ui: &egui::Ui, text: &'a mut String) -> egui::TextEdit<'a> {
    singleline(ui, text, 13.0, FIELD_HEIGHT, 13)
}

pub fn session_field<'a>(ui: &egui::Ui, text: &'a mut String) -> egui::TextEdit<'a> {
    singleline(ui, text, 11.0, FIELD_HEIGHT, 13).desired_width(f32::INFINITY)
}

pub fn text_line(ui: &mut egui::Ui, height: f32, text: egui::RichText) {
    let size = Vec2::new(ui.available_width(), height);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.set_height(height);
            ui.add(egui::Label::new(text).truncate());
        },
    );
}

/// Lay out the controls from the right before giving the label the remaining width.
pub fn action_row(ui: &mut egui::Ui, label: &str, actions: impl FnOnce(&mut egui::Ui)) {
    ui.allocate_ui_with_layout(
        Vec2::new(ui.available_width(), ui.spacing().interact_size.y),
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            actions(ui);
            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                ui.add(egui::Label::new(label).truncate())
                    .on_hover_text(label);
            });
        },
    );
}

pub fn dialog_actions(ui: &mut egui::Ui, buttons: impl FnOnce(&mut egui::Ui)) {
    let size = Vec2::new(ui.available_width(), BUTTON_HEIGHT);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::right_to_left(egui::Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 9.0;
            ui.spacing_mut().button_padding = Vec2::new(9.0, 6.0);
            buttons(ui);
        },
    );
}

pub fn primary(
    ui: &mut egui::Ui,
    text: &str,
    p: Palette,
    size: Vec2,
    icon: Option<Icon>,
) -> egui::Response {
    let label = crate::fonts::semibold(text).size(13.0).color(p.on_accent);
    ui.add_sized(size, |ui: &mut egui::Ui| {
        let add = |ui: &mut egui::Ui, label: egui::WidgetText| {
            ui.add(
                egui::Button::new(label)
                    .truncate()
                    .fill(p.accent)
                    .stroke(Stroke::NONE),
            )
        };
        match icon {
            Some(icon) => icon.with_text(ui, label, add),
            None => add(ui, label.into()),
        }
    })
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
