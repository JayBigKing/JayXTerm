use eframe::egui::{self, Color32, Pos2, Response, Stroke, Ui, Vec2, Widget, WidgetText};

#[derive(Clone, Copy)]
pub enum Icon {
    Upload,
    Download,
    Grip,
    Back,
    Forward,
    Up,
    Down,
    Enter,
    ChevronDown,
    ChevronRight,
    ChevronLeft,
    Open,
    Home,
    Refresh,
    Edit,
    Star,
    Close,
    Search,
    Plus,
    Minus,
    Server,
    Folder,
    File,
    Link,
}

impl Icon {
    // Match the 20-point SVG grid in src/icons.js, independent of the UI font.
    pub fn paint(self, ui: &Ui, center: Pos2, size: f32, color: Color32) {
        if !ui.is_rect_visible(egui::Rect::from_center_size(center, Vec2::splat(size))) {
            return;
        }
        let scale = size / 20.0;
        let point = |x: f32, y: f32| center + Vec2::new(x - 10.0, y - 10.0) * scale;
        let stroke = Stroke::new(1.65 * scale, color);
        let line = |a: (f32, f32), b: (f32, f32)| {
            ui.painter()
                .line_segment([point(a.0, a.1), point(b.0, b.1)], stroke);
        };
        let path = |points: &[(f32, f32)]| {
            let points = points.iter().map(|&(x, y)| point(x, y)).collect();
            ui.painter().add(egui::Shape::line(points, stroke));
        };
        match self {
            Self::Upload | Self::Download => {
                line((10., 2.5), (10., 13.));
                if matches!(self, Self::Download) {
                    path(&[(5.5, 8.5), (10., 13.), (14.5, 8.5)]);
                } else {
                    path(&[(5.5, 7.), (10., 2.5), (14.5, 7.)]);
                }
                line((3., 17.), (17., 17.));
            }
            Self::Grip => {
                for x in [7.5, 12.5] {
                    for y in [5., 10., 15.] {
                        ui.painter().circle_filled(point(x, y), 1.5 * scale, color);
                    }
                }
            }
            Self::Back | Self::Forward => {
                line((3., 10.), (17., 10.));
                let dir = if matches!(self, Self::Back) { -1. } else { 1. };
                path(&[(10. + dir, 4.), (10. + 7. * dir, 10.), (10. + dir, 16.)]);
            }
            Self::Up | Self::Down => {
                line((10., 3.), (10., 17.));
                let dir = if matches!(self, Self::Up) { -1. } else { 1. };
                path(&[(4., 10. + dir), (10., 10. + 7. * dir), (16., 10. + dir)]);
            }
            Self::ChevronDown => path(&[(5., 7.5), (10., 12.5), (15., 7.5)]),
            Self::ChevronRight => path(&[(7.5, 5.), (12.5, 10.), (7.5, 15.)]),
            Self::ChevronLeft => path(&[(12.5, 5.), (7.5, 10.), (12.5, 15.)]),
            Self::Open => {
                path(&[(10., 4.), (16., 4.), (16., 10.)]);
                line((4., 16.), (16., 4.));
            }
            Self::Home => {
                path(&[(2., 9.), (10., 2.), (18., 9.)]);
                path(&[
                    (4., 8.),
                    (4., 17.),
                    (8., 17.),
                    (8., 12.),
                    (12., 12.),
                    (12., 17.),
                    (16., 17.),
                    (16., 8.),
                ]);
            }
            Self::Enter => {
                path(&[(17., 4.), (17., 12.), (3., 12.)]);
                path(&[(7., 8.), (3., 12.), (7., 16.)]);
            }
            Self::Refresh => {
                let arc = (0..=24)
                    .map(|i| {
                        let angle = (15. + 13.25 * i as f32).to_radians();
                        center + Vec2::angled(angle) * (7. * scale)
                    })
                    .collect();
                ui.painter().add(egui::Shape::line(arc, stroke));
                path(&[(16.5, 2.5), (16.5, 7.), (12., 7.)]);
            }
            Self::Edit => {
                path(&[
                    (3., 17.),
                    (4., 13.),
                    (14.5, 2.5),
                    (17.5, 5.5),
                    (7., 16.),
                    (3., 17.),
                ]);
                line((12., 5.), (15., 8.));
            }
            Self::Star => {
                path(&[
                    (10., 2.),
                    (12.5, 7.1),
                    (18., 8.),
                    (14., 12.),
                    (15., 17.5),
                    (10., 15.),
                    (5., 17.5),
                    (6., 12.),
                    (2., 8.),
                    (7.5, 7.1),
                    (10., 2.),
                ]);
            }
            Self::Close => {
                line((4.5, 4.5), (15.5, 15.5));
                line((4.5, 15.5), (15.5, 4.5));
            }
            Self::Search => {
                ui.painter()
                    .circle_stroke(point(8.5, 8.5), 5.5 * scale, stroke);
                line((12.5, 12.5), (17., 17.));
            }
            Self::Plus | Self::Minus => {
                line((3., 10.), (17., 10.));
                if matches!(self, Self::Plus) {
                    line((10., 3.), (10., 17.));
                }
            }
            Self::Server => {
                for top in [3., 11.5] {
                    let rect = egui::Rect::from_min_max(point(3., top), point(17., top + 5.5));
                    ui.painter()
                        .rect_stroke(rect, 1., stroke, egui::StrokeKind::Middle);
                    line((6., top + 2.75), (7., top + 2.75));
                }
            }
            Self::Folder => path(&[
                (2., 3.5),
                (8., 3.5),
                (10.5, 6.),
                (18., 6.),
                (18., 16.5),
                (2., 16.5),
                (2., 3.5),
            ]),
            Self::File => {
                path(&[
                    (4., 2.),
                    (11., 2.),
                    (16., 7.),
                    (16., 18.),
                    (4., 18.),
                    (4., 2.),
                ]);
                path(&[(11., 2.), (11., 7.), (16., 7.)]);
            }
            Self::Link => {
                line((7.5, 12.5), (12.5, 7.5));
                path(&[
                    (8., 6.),
                    (11., 3.),
                    (14., 2.5),
                    (17.5, 6.),
                    (17., 9.),
                    (14., 12.),
                ]);
                path(&[
                    (6., 8.),
                    (3., 11.),
                    (2.5, 14.),
                    (6., 17.5),
                    (9., 17.),
                    (12., 14.),
                ]);
            }
        }
    }

    pub fn button(self, title: &'static str) -> impl Widget {
        self.toggle(title, false)
    }

    pub fn toggle(self, title: &'static str, selected: bool) -> impl Widget {
        move |ui: &mut Ui| {
            let size = match self {
                Self::Download => Vec2::new(23., 22.),
                _ => Vec2::splat(
                    ui.spacing()
                        .interact_size
                        .y
                        .min(ui.available_height())
                        .clamp(20., 30.),
                ),
            };
            let response = ui.add(
                egui::Button::new("")
                    .small()
                    .min_size(size)
                    .selected(selected),
            );
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, ui.is_enabled(), title)
            });
            let color = if selected || response.hovered() {
                ui.visuals().selection.stroke.color
            } else {
                ui.visuals().text_color()
            };
            self.paint(ui, response.rect.center(), 16., color);
            response.on_hover_text(title)
        }
    }

    pub fn text_button(self, label: &'static str) -> impl Widget {
        move |ui: &mut Ui| self.with_text(ui, label, |ui, text| ui.button(text))
    }

    // Reserve space in the text layout so the icon shares the label's hit target.
    pub fn with_text(
        self,
        ui: &mut Ui,
        text: impl Into<WidgetText>,
        add: impl FnOnce(&mut Ui, WidgetText) -> Response,
    ) -> Response {
        let mut job = text.into().into_layout_job(
            ui.style(),
            egui::TextStyle::Button.into(),
            ui.text_valign(),
        );
        job.sections[0].leading_space = 20.;
        let color = job.sections[0].format.color;
        let galley = WidgetText::from(job).into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            ui.available_width(),
            egui::TextStyle::Button,
        );
        let width = galley.size().x;
        let response = add(ui, galley.into());
        let center = if ui.layout().horizontal_align() == egui::Align::LEFT {
            response.rect.left_center() + Vec2::new(ui.spacing().button_padding.x + 8., 0.)
        } else {
            response.rect.center() - Vec2::new(width / 2. - 8., 0.)
        };
        let color = if color == Color32::PLACEHOLDER {
            ui.visuals().text_color()
        } else {
            color
        };
        self.paint(ui, center, 16., color);
        response
    }
}
