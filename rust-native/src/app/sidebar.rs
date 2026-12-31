use super::{Action, App, Session, Settings, theme};
use crate::{fonts, icons::Icon};
use eframe::egui::{self, Color32, FontId, Rect, Sense, Ui, Vec2};
use std::collections::{BTreeMap, BTreeSet};
use theme::Palette;

const RAIL: f32 = 36.0;
pub(super) const ROW: f32 = 29.0;
const WIDTH: f32 = 224.0;

#[derive(Default)]
pub(super) struct Sidebar {
    connections: bool,
    folded: bool,
    filter: String,
    collapsed: BTreeSet<String>,
    selected: Option<String>,
    active: Option<u64>,
}

impl App {
    pub(super) fn sidebar(
        &mut self,
        ctx: &egui::Context,
        wid: u64,
        settings: &Settings,
        palette: Palette,
        limit: f32,
    ) {
        let active = self.active(wid).and_then(|id| self.tabs.get(&id));
        let remote = active.filter(|tab| tab.auth.is_some());
        let connected = remote.is_some_and(|tab| tab.connected);
        // Keep the rail in place while the next SSH tab is connecting.
        let show_rail = remote.is_some()
            && (connected
                || self
                    .tabs
                    .values()
                    .any(|tab| tab.workspace == wid && tab.auth.is_some() && tab.connected));
        let sidebar = &mut self.workspaces.get_mut(&wid).unwrap().sidebar;
        if sidebar.active != active.map(|tab| tab.id) {
            sidebar.active = active.map(|tab| tab.id);
            if let Some(auth) = active.and_then(|tab| tab.auth.as_ref()) {
                sidebar.selected = Some(auth.session.id.clone());
            }
        }
        if !self
            .tabs
            .values()
            .any(|t| t.workspace == wid && t.auth.is_some())
        {
            sidebar.connections = false;
            sidebar.folded = false;
        }
        let remote = remote.filter(|tab| tab.connected).map(|tab| tab.id);
        let folded = show_rail && sidebar.folded;
        // Separate panel IDs keep the user's expanded width while folded.
        let id = egui::Id::new(("sidebar", wid, folded));
        let panel = egui::SidePanel::left(id).frame(egui::Frame::new().fill(palette.page));
        let panel = if folded {
            panel.exact_width(RAIL).resizable(false)
        } else {
            panel
                .default_width(WIDTH)
                .width_range(WIDTH..=limit.max(WIDTH))
                .resizable(true)
        };
        let result = panel.show(ctx, |ui| {
            let mut area = ui.max_rect();
            ui.set_min_width(area.width());
            if show_rail {
                let sidebar = &mut self.workspaces.get_mut(&wid).unwrap().sidebar;
                sidebar.rail(ui, palette, connected);
                if folded {
                    return;
                }
                area.min.x += RAIL;
            }
            area.min += Vec2::new(7., 10.);
            area.max.x -= 7.;
            let mut content = ui.new_child(egui::UiBuilder::new().max_rect(area));
            content.set_clip_rect(area);
            if let Some(id) = remote.filter(|_| !self.workspaces[&wid].sidebar.connections) {
                self.file_panel(&mut content, id, true);
            } else {
                self.connection_tree(&mut content, wid, settings, palette);
            }
        });
        let rect = result.response.rect;
        if !folded
            && ctx.input(|i| {
                i.pointer
                    .button_double_clicked(egui::PointerButton::Primary)
                    && i.pointer.interact_pos().is_some_and(|pos| {
                        rect.y_range().contains(pos.y) && (rect.right() - pos.x).abs() <= 5.
                    })
            })
        {
            ctx.data_mut(|data| data.remove::<egui::containers::panel::PanelState>(id));
            ctx.request_repaint();
        }
    }

    fn connection_tree(&mut self, ui: &mut Ui, wid: u64, settings: &Settings, palette: Palette) {
        let sidebar = &mut self.workspaces.get_mut(&wid).unwrap().sidebar;
        ui.spacing_mut().item_spacing = Vec2::new(5., 6.);
        ui.spacing_mut().interact_size.y = 31.;
        let changed = ui
            .horizontal(|ui| {
                let width = ui.available_width() - 31. - ui.spacing().item_spacing.x;
                let padding = egui::Margin {
                    left: 8 + 16 + 5,
                    right: 6,
                    ..egui::Margin::ZERO
                };
                let field = theme::singleline(ui, &mut sidebar.filter, 12., 31., padding)
                    .hint_text(egui::RichText::new("搜索连接").color(palette.muted));
                let search = ui.add_sized([width, 31.], field);
                // TextEdit returns the inner text rect. Keep the lens in the left padding.
                let lens = search.rect.left_center() - Vec2::new(5. + 8., 0.);
                Icon::Search.paint(ui, lens, 16., palette.muted);
                if ui
                    .add_sized([31., 31.], Icon::Plus.button("新建会话"))
                    .clicked()
                {
                    self.actions.push(Action::Edit(
                        wid,
                        Session {
                            encoding: settings.default_encoding.clone(),
                            ..Session::default()
                        },
                    ));
                }
                search.changed()
            })
            .inner;

        let query = sidebar.filter.trim().to_lowercase();
        let mut groups = SessionGroup::default();
        let mut detail = None;
        for session in &self.store.data.sessions {
            if sidebar.selected.as_ref() == Some(&session.id) {
                detail = Some(session);
            }
            if query.is_empty()
                || format!(
                    "{} {} {}@{}:{}",
                    session.group, session.name, session.username, session.host, session.port
                )
                .to_lowercase()
                .contains(&query)
            {
                groups.insert(session);
            }
        }
        let connected: BTreeSet<_> = self
            .tabs
            .values()
            .filter(|tab| tab.workspace == wid && tab.connected)
            .filter_map(|tab| tab.auth.as_ref().map(|auth| auth.session.id.as_str()))
            .collect();
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt("sessions")
            .auto_shrink([false, false])
            .max_height(ui.available_height() - 36.);
        if changed {
            scroll = scroll.vertical_scroll_offset(0.);
        }
        scroll.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.;
            if groups.count == 0 {
                let message = if query.is_empty() {
                    "点击 + 新建会话"
                } else {
                    "没有匹配的连接"
                };
                egui::Frame::new()
                    .inner_margin(egui::Margin::symmetric(10, 25))
                    .show(ui, |ui| {
                        theme::text_line(
                            ui,
                            20.,
                            egui::RichText::new(message).small().color(palette.muted),
                        );
                    });
            }
            groups.show(
                ui,
                sidebar,
                "",
                0,
                palette,
                &mut |session, selected, indent, ui| {
                    let (rect, response) = ui
                        .allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
                    if !ui.is_rect_visible(rect) {
                        return false;
                    }
                    highlight(ui, rect, selected, response.hovered(), palette);
                    let center = rect.left_center() + Vec2::new(indent + 8., 0.);
                    Icon::Server.paint(ui, center, 16., palette.muted);
                    let open_rect = Rect::from_center_size(
                        rect.right_center() - Vec2::new(12., 0.),
                        Vec2::new(22., 24.),
                    );
                    let open = ui
                        .interact(open_rect, response.id.with("open"), Sense::click())
                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                        .on_hover_text("新开 SSH 标签");
                    if open.hovered() {
                        ui.painter().rect_filled(open_rect, 4., palette.surface);
                    }
                    Icon::Open.paint(ui, open_rect.center(), 15., palette.muted);
                    let mut label = rect;
                    label.min.x = center.x + 14.;
                    label.max.x = open_rect.left() - 2.;
                    if connected.contains(session.id.as_str()) {
                        ui.painter().circle_filled(
                            label.right_center() - Vec2::new(5., 0.),
                            3.,
                            green(palette),
                        );
                        label.max.x -= 12.;
                    }
                    text(ui, label, &session.name, fonts::medium(13.), palette.ink);
                    let clicked = response.clicked() || open.clicked();
                    if clicked || response.hovered() || open.hovered() {
                        detail = Some(session);
                    }
                    let keyboard =
                        response.clicked() && !response.clicked_by(egui::PointerButton::Primary);
                    if (selected && response.double_clicked()) || keyboard || open.clicked() {
                        self.actions.push(Action::Open(wid, session.clone()));
                    }
                    response
                        .on_hover_text(format!(
                            "{}\n{}@{}:{}\n双击连接",
                            session.name, session.username, session.host, session.port
                        ))
                        .context_menu(|ui| {
                            if ui.button("连接").clicked() {
                                self.actions.push(Action::Open(wid, session.clone()));
                                ui.close_menu();
                            }
                            if ui.button("编辑").clicked() {
                                self.actions.push(Action::Edit(wid, session.clone()));
                                ui.close_menu();
                            }
                            if ui.button("删除会话").clicked() {
                                self.actions.push(Action::RemoveSession(session.id.clone()));
                                ui.close_menu();
                            }
                        });
                    clicked
                },
            );
        });
        let info = match detail {
            Some(s) => format!("{}@{}:{}", s.username, s.host, s.port),
            None => format!("{} 个连接", groups.count),
        };
        footer(ui, &info, palette);
    }
}

impl Sidebar {
    fn rail(&mut self, ui: &mut Ui, palette: Palette, connected: bool) {
        let mut rail = ui.max_rect();
        rail.set_width(RAIL);
        ui.painter().rect_filled(rail, 0., palette.terminal);
        for (index, (connections, icon, name)) in
            [(true, Icon::Server, "连接"), (false, Icon::Folder, "文件")]
                .into_iter()
                .enumerate()
        {
            let rect = Rect::from_min_size(
                rail.min + Vec2::new(0., 74. * index as f32),
                Vec2::new(RAIL, 74.),
            );
            let enabled = connections || connected;
            let response = if enabled {
                ui.interact(rect, ui.id().with(name), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
            } else {
                ui.interact(rect, ui.id().with(name), Sense::hover())
                    .on_hover_text("当前终端尚未连接")
            };
            if response.clicked() {
                self.connections = connections;
                self.folded = false;
            }
            let active = !self.folded && (self.connections || !connected) == connections;
            highlight(ui, rect, active, response.hovered(), palette);
            if active {
                ui.painter().rect_filled(
                    Rect::from_min_size(rect.min, Vec2::new(2., rect.height())),
                    0.,
                    green(palette),
                );
            }
            let color = if !enabled {
                palette.muted.gamma_multiply(0.5)
            } else if active {
                palette.ink
            } else {
                palette.muted
            };
            icon.paint(ui, rect.center_top() + Vec2::new(0., 20.), 17., color);
            for (i, ch) in name.chars().enumerate() {
                ui.painter().text(
                    rect.center_top() + Vec2::new(0., 41. + 15. * i as f32),
                    egui::Align2::CENTER_CENTER,
                    ch,
                    egui::FontId::proportional(12.),
                    color,
                );
            }
        }
        let rect = Rect::from_min_size(rail.left_bottom() - Vec2::new(0., RAIL), Vec2::splat(RAIL));
        let fold = ui
            .interact(rect, ui.id().with("fold"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if self.folded {
                "展开侧栏"
            } else {
                "收起侧栏"
            });
        highlight(ui, rect, false, fold.hovered(), palette);
        let icon = if self.folded {
            Icon::ChevronRight
        } else {
            Icon::ChevronLeft
        };
        icon.paint(ui, rect.center(), 18., palette.muted);
        if fold.clicked() {
            self.folded = !self.folded;
        }
    }
}

#[derive(Default)]
struct SessionGroup<'a> {
    children: BTreeMap<&'a str, SessionGroup<'a>>,
    sessions: Vec<&'a Session>,
    count: usize,
}

impl<'a> SessionGroup<'a> {
    fn insert(&mut self, session: &'a Session) {
        let mut group = self;
        group.count += 1;
        let path = if session.group.trim_matches([' ', '/']).is_empty() {
            "未分组"
        } else {
            &session.group
        };
        // Bound nesting from imported group names, retaining the rest in the leaf label.
        for part in path
            .splitn(32, '/')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            group = group.children.entry(part).or_default();
            group.count += 1;
        }
        group.sessions.push(session);
    }

    fn show(
        &self,
        ui: &mut Ui,
        sidebar: &mut Sidebar,
        prefix: &str,
        depth: usize,
        palette: Palette,
        row: &mut impl FnMut(&'a Session, bool, f32, &mut Ui) -> bool,
    ) {
        let indent = (depth.min(6) * 10) as f32;
        for (name, group) in &self.children {
            let key = format!("{prefix}/{name}");
            let searching = !sidebar.filter.trim().is_empty();
            let expanded = searching || !sidebar.collapsed.contains(&key);
            ui.add_space(4.);
            let (rect, response) =
                ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::click());
            highlight(ui, rect, false, response.hovered(), palette);
            let arrow = if expanded {
                Icon::ChevronDown
            } else {
                Icon::ChevronRight
            };
            arrow.paint(
                ui,
                rect.left_center() + Vec2::new(9. + indent, 0.),
                14.,
                palette.muted,
            );
            Icon::Folder.paint(
                ui,
                rect.left_center() + Vec2::new(27. + indent, 0.),
                16.,
                gold(palette),
            );
            let count = ui.painter().text(
                rect.right_center() - Vec2::new(5., 0.),
                egui::Align2::RIGHT_CENTER,
                group.count,
                egui::FontId::proportional(11.),
                palette.muted,
            );
            let mut label = rect;
            label.min.x += 41. + indent;
            label.max.x = count.left() - 4.;
            text(ui, label, name, fonts::medium(12.), palette.muted);
            if response.clicked() && !searching && !sidebar.collapsed.remove(&key) {
                sidebar.collapsed.insert(key.clone());
            }
            if expanded {
                group.show(ui, sidebar, &key, depth + 1, palette, row);
            }
        }
        for session in &self.sessions {
            if row(
                session,
                sidebar.selected.as_ref() == Some(&session.id),
                indent + 9.,
                ui,
            ) {
                sidebar.selected = Some(session.id.clone());
            }
        }
    }
}

pub(super) fn green(p: Palette) -> Color32 {
    if p.light {
        Color32::from_rgb(13, 128, 89)
    } else {
        Color32::from_rgb(141, 227, 191)
    }
}

fn gold(p: Palette) -> Color32 {
    if p.light {
        Color32::from_rgb(152, 100, 23)
    } else {
        Color32::from_rgb(240, 207, 149)
    }
}

fn highlight(ui: &Ui, rect: Rect, selected: bool, hovered: bool, p: Palette) {
    if selected || hovered {
        let fill = if selected {
            p.page.lerp_to_gamma(p.accent, 0.22)
        } else {
            p.hover
        };
        ui.painter().rect_filled(rect, 4., fill);
    }
}

pub(super) fn text(ui: &Ui, rect: Rect, value: &str, font: FontId, color: Color32) {
    let mut job = egui::text::LayoutJob::simple_singleline(value.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(rect.width());
    let galley = ui.painter().layout_job(job);
    ui.painter_at(rect).galley(
        rect.left_center() - Vec2::new(0., galley.size().y / 2.),
        galley,
        color,
    );
}

pub(super) fn footer(ui: &mut Ui, value: &str, palette: Palette) {
    let (rect, response) =
        ui.allocate_exact_size(Vec2::new(ui.available_width(), 29.), Sense::hover());
    ui.painter().hline(
        rect.x_range(),
        rect.top(),
        egui::Stroke::new(1.0_f32, palette.line),
    );
    text(
        ui,
        rect.shrink(3.),
        value,
        FontId::proportional(11.),
        palette.muted,
    );
    response.on_hover_text(value);
}

pub(super) fn file_label(
    ui: &mut Ui,
    entry: &crate::files::Entry,
    depth: usize,
    selected: bool,
    expanded: bool,
    palette: Palette,
) -> (egui::Response, bool) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), ROW), Sense::hover());
    let indent = (depth * 10).min(60) as f32;
    let mut label = rect;
    label.min.x += indent + 17.;
    let response = ui.interact(label, ui.id().with(&entry.path), Sense::click_and_drag());
    highlight(ui, rect, selected, response.hovered(), palette);
    let mut toggle = false;
    if entry.directory {
        let mut arrow_rect = rect;
        arrow_rect.max.x = label.left();
        let arrow = if expanded {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let button = ui
            .interact(arrow_rect, response.id.with("expand"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(if expanded {
                "收起目录"
            } else {
                "展开目录"
            });
        arrow.paint(
            ui,
            arrow_rect.right_center() - Vec2::new(8., 0.),
            14.,
            palette.muted,
        );
        toggle = button.clicked();
    }
    let (icon, color) = if entry.directory {
        (Icon::Folder, gold(palette))
    } else if entry.symlink {
        (Icon::Link, palette.muted)
    } else {
        (Icon::File, palette.muted)
    };
    icon.paint(ui, label.left_center() + Vec2::new(8., 0.), 16., color);
    label.min.x += 20.;
    text(
        ui,
        label,
        &entry.name,
        FontId::proportional(12.),
        palette.ink,
    );
    (response.on_hover_text(&entry.path), toggle)
}
