use crate::{config::Settings, connection::Command, icons::Icon};
use alacritty_terminal::{
    Term,
    event::{Event, EventListener},
    grid::{Dimensions, Scroll},
    index::{Column, Direction, Line, Point, Side},
    selection::{Selection, SelectionType},
    term::{Config, TermMode, cell::Flags, color::Colors, search::RegexSearch, test::TermSize},
    vte::{
        self,
        ansi::{Color, CursorShape, Processor, Rgb},
    },
};
use crossbeam_channel::{Receiver, Sender, unbounded};
use eframe::egui::emath::GuiRounding;
use eframe::egui::{self, Color32, FontId, Key, Pos2, Rect, Sense, Stroke, Vec2};
use std::{collections::HashMap, ops::RangeInclusive};

pub struct Listener(Sender<Event>);
impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        let _ = self.0.send(event);
    }
}
#[derive(Default)]
struct Directory {
    path: Option<String>,
}
impl vte::Perform for Directory {
    fn osc_dispatch(&mut self, params: &[&[u8]], _: bool) {
        if params.first().copied() != Some(b"7") {
            return;
        }
        let Some(uri) = params.get(1).and_then(|s| std::str::from_utf8(s).ok()) else {
            return;
        };
        let Some(path) = uri
            .strip_prefix("file://")
            .and_then(|s| s.find('/').map(|i| &s[i..]))
        else {
            return;
        };
        let mut bytes = Vec::new();
        let mut chars = path.as_bytes().iter().copied();
        while let Some(c) = chars.next() {
            if c == b'%' {
                let hex: String = chars.by_ref().take(2).map(char::from).collect();
                let Ok(c) = u8::from_str_radix(&hex, 16) else {
                    return;
                };
                bytes.push(c);
            } else {
                bytes.push(c);
            }
        }
        if let Ok(path) = String::from_utf8(bytes)
            && !path.chars().any(char::is_control)
        {
            self.path = Some(path);
        }
    }
}
pub struct Terminal {
    pub term: Term<Listener>,
    parser: Processor,
    directory_parser: vte::Parser,
    directory: Directory,
    events: Receiver<Event>,
    decoder: encoding_rs::Decoder,
    pub encoding: String,
    pub title: String,
    pub notice: String,
    pub search: String,
    pub search_open: bool,
    pub case_sensitive: bool,
    matches: Vec<RangeInclusive<Point>>,
    match_index: usize,
    preedit: String,
    pub cell: Vec2,
    pub cursor_rect: Rect,
    pub focus_requested: bool,
    prediction: crate::echo::Prediction,
    prediction_enabled: bool,
    scroll_remainder: f32,
}
impl Terminal {
    pub fn new(settings: &Settings, encoding: &str) -> Self {
        let (tx, events) = unbounded();
        Self {
            term: Term::new(
                Config {
                    scrolling_history: settings.scrollback,
                    ..Config::default()
                },
                &TermSize::new(100, 30),
                Listener(tx),
            ),
            parser: Processor::new(),
            directory_parser: vte::Parser::new(),
            directory: Directory::default(),
            events,
            decoder: codec(encoding).new_decoder_without_bom_handling(),
            encoding: encoding.into(),
            title: String::new(),
            notice: String::new(),
            search: String::new(),
            search_open: false,
            case_sensitive: false,
            matches: Vec::new(),
            match_index: 0,
            preedit: String::new(),
            cell: Vec2::new(8.0, 17.0),
            cursor_rect: Rect::NOTHING,
            focus_requested: true,
            prediction: crate::echo::Prediction::default(),
            prediction_enabled: false,
            scroll_remainder: 0.0,
        }
    }
    pub fn set_encoding(&mut self, encoding: &str) {
        if self.encoding != encoding {
            self.encoding = encoding.into();
            self.decoder = codec(encoding).new_decoder_without_bom_handling();
        }
    }
    pub fn write(&mut self, bytes: &[u8]) {
        self.prediction.output(bytes);
        let mut text = String::with_capacity(bytes.len() * 3 + 16);
        let (_, _, _) = self.decoder.decode_to_string(bytes, &mut text, false);
        self.parser.advance(&mut self.term, text.as_bytes());
        self.directory_parser
            .advance(&mut self.directory, text.as_bytes());
        // Output invalidates search positions because scrollback may have shifted.
        self.matches.clear();
    }
    pub fn directory(&self) -> Option<&str> {
        self.directory.path.as_deref()
    }
    pub fn input(&mut self, text: &str, tx: &Sender<Command>) {
        let mode = *self.term.mode();
        let eligible = self.prediction_enabled
            && mode.contains(TermMode::BRACKETED_PASTE)
            && !mode.intersects(TermMode::ALT_SCREEN | TermMode::APP_CURSOR | TermMode::APP_KEYPAD)
            && self.password_prompt().is_none();
        self.prediction.input(text, eligible);
        let (bytes, _, errors) = codec(&self.encoding).encode(text);
        if errors {
            self.notice = "输入包含当前编码无法表示的字符".into();
            return;
        }
        if bytes.is_empty() {
            return;
        }
        if tx.try_send(Command::Input(bytes.into_owned())).is_err() {
            self.notice = "输入队列繁忙，请稍后重试".into();
        }
        self.term.scroll_display(Scroll::Bottom);
    }
    pub fn paste(&mut self, text: &str, tx: &Sender<Command>) {
        self.prediction.reset();
        if text.len() > 1024 * 1024 {
            self.notice = "单次粘贴不能超过 1 MiB".into();
            return;
        }
        let text = text
            .replace('\x1b', "")
            .replace("\r\n", "\n")
            .replace('\n', "\r");
        let paste = if self.term.mode().contains(TermMode::BRACKETED_PASTE) {
            format!("\x1b[200~{text}\x1b[201~")
        } else {
            text
        };
        self.input(&paste, tx);
    }
    pub fn handle_events(&mut self, tx: &Sender<Command>) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::PtyWrite(text) => self.input(&text, tx),
                Event::Title(title) => self.title = title,
                Event::ColorRequest(index, format) => {
                    let c = palette(index, [30, 36, 46]);
                    self.input(
                        &format(Rgb {
                            r: c.r(),
                            g: c.g(),
                            b: c.b(),
                        }),
                        tx,
                    );
                }
                Event::TextAreaSizeRequest(format) => self.input(
                    &format(alacritty_terminal::event::WindowSize {
                        num_cols: self.term.columns() as u16,
                        num_lines: self.term.screen_lines() as u16,
                        cell_width: self.cell.x as u16,
                        cell_height: self.cell.y as u16,
                    }),
                    tx,
                ),
                Event::Bell => self.notice = "终端响铃".into(),
                // Remote applications cannot read/write the system clipboard without
                // a local user action. Copy/paste below is explicit and local.
                _ => {}
            }
        }
    }
    pub fn all_text(&self) -> String {
        let mut text = String::new();
        for line in self.term.topmost_line().0..self.term.screen_lines() as i32 {
            let row = &self.term.grid()[Line(line)];
            let mut content = String::new();
            for cell in row.into_iter() {
                if !cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    content.push(cell.c);
                    if let Some(extra) = cell.zerowidth() {
                        content.extend(extra);
                    }
                }
            }
            text.push_str(content.trim_end());
            if !row[Column(self.term.columns() - 1)]
                .flags
                .contains(Flags::WRAPLINE)
            {
                text.push('\n');
            }
        }
        text
    }
    pub fn password_prompt(&self) -> Option<String> {
        if self.term.mode().contains(TermMode::ALT_SCREEN) {
            return None;
        }
        let point = self.term.grid().cursor.point;
        let row = &self.term.grid()[point.line];
        let text: String = (0..point.column.0)
            .filter_map(|x| {
                let cell = &row[Column(x)];
                (!cell.flags.contains(Flags::WIDE_CHAR_SPACER)).then_some(cell.c)
            })
            .collect();
        let lower = text.trim().to_lowercase();
        if lower.len() <= 512
            && lower.ends_with([':', '：', '?', '？'])
            && !lower.contains(['$', '#', '>'])
            && (["password", "passphrase", "密码", "口令"]
                .iter()
                .any(|word| lower.contains(word)))
        {
            Some(text)
        } else {
            None
        }
    }
    fn search(&mut self, next: bool, backward: bool) {
        if self.search.is_empty() {
            self.matches.clear();
            return;
        }
        if self.matches.is_empty() {
            let escaped: String = self
                .search
                .chars()
                .flat_map(|c| {
                    if ".+*?()[]{}^$|\\".contains(c) {
                        vec!['\\', c]
                    } else {
                        vec![c]
                    }
                })
                .collect();
            let pattern = format!(
                "(?{}i){escaped}",
                if self.case_sensitive { "-" } else { "" }
            );
            if let Ok(mut regex) = RegexSearch::new(&pattern) {
                let mut origin = Point::new(self.term.topmost_line(), Column(0));
                while let Some(found) =
                    self.term
                        .search_next(&mut regex, origin, Direction::Right, Side::Left, None)
                {
                    if self
                        .matches
                        .last()
                        .is_some_and(|last| found.start() <= last.end())
                        || self.matches.len() >= 10_000
                    {
                        break;
                    }
                    let end = *found.end();
                    self.matches.push(found);
                    origin = if end.column.0 + 1 >= self.term.columns() {
                        Point::new(end.line + 1, Column(0))
                    } else {
                        Point::new(end.line, end.column + 1)
                    };
                    if origin.line >= self.term.screen_lines() as i32 {
                        break;
                    }
                }
            }
            self.match_index = 0;
        } else if next {
            self.match_index = (self.match_index
                + if backward { self.matches.len() - 1 } else { 1 })
                % self.matches.len();
        }
        if let Some(found) = self.matches.get(self.match_index) {
            let offset = (-found.start().line.0).max(0) as usize;
            let current = self.term.grid().display_offset();
            self.term
                .scroll_display(Scroll::Delta(offset as i32 - current as i32));
        }
    }
    pub fn ui(
        &mut self,
        ui: &mut egui::Ui,
        id: u64,
        settings: &Settings,
        tx: &Sender<Command>,
    ) -> bool {
        self.prediction_enabled = settings.predictive_echo;
        if !self.prediction_enabled {
            self.prediction.reset();
        }
        if self.search_open {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape)) {
                self.search_open = false;
                self.matches.clear();
                self.focus_requested = true;
            }
            ui.scope(|ui| {
                ui.spacing_mut().interact_size.y = 28.0;
                ui.spacing_mut().item_spacing = Vec2::splat(4.0);
                ui.spacing_mut().button_padding = Vec2::new(8.0, 4.0);
                let width = (ui.available_width() - 232.0).clamp(100.0, 220.0);
                ui.horizontal_wrapped(|ui| {
                    ui.label("查找");
                    let field = ui.add(
                        crate::theme::singleline(ui, &mut self.search, 12.0, 28.0, 9)
                            .desired_width(width - 18.0),
                    );
                    let changed =
                        field.changed() | ui.checkbox(&mut self.case_sensitive, "Aa").changed();
                    if changed {
                        self.matches.clear();
                        self.search(false, false);
                    }
                    // Wrap the navigation controls together in a narrow split.
                    if ui.available_size_before_wrap().x < 172.0 {
                        ui.end_row();
                    }
                    if ui.add(Icon::Up.button("上一个匹配")).clicked() {
                        self.search(true, true);
                    }
                    if ui.add(Icon::Down.button("下一个匹配")).clicked()
                        || (field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        self.search(true, ui.input(|i| i.modifiers.shift));
                    }
                    let current = if self.matches.is_empty() {
                        0
                    } else {
                        self.match_index + 1
                    };
                    let count = format!("{current} / {}", self.matches.len());
                    ui.add(egui::Label::new(count).extend());
                    if ui.add(Icon::Close.button("关闭搜索")).clicked() {
                        self.search_open = false;
                        self.matches.clear();
                        self.focus_requested = true;
                    }
                });
            });
        }
        let available = ui.available_size().max(Vec2::new(40.0, 30.0));
        let (outer, _) = ui.allocate_exact_size(available, Sense::hover());
        let rect = outer
            - egui::Margin {
                left: 14,
                right: 10,
                top: 12,
                bottom: 8,
            };
        let response = ui.interact(
            rect,
            ui.id().with(("terminal", id)),
            Sense::click_and_drag(),
        );
        if response.clicked() || self.focus_requested {
            response.request_focus();
            self.focus_requested = false;
        }
        let focused = response.has_focus();
        if focused {
            ui.memory_mut(|m| {
                m.set_focus_lock_filter(
                    response.id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
        let font = FontId::monospace(settings.font_size.clamp(8.0, 48.0));
        let (advance, line_height) = ui.fonts(|f| (f.glyph_width(&font, 'M'), f.row_height(&font)));
        // Match the DOM terminal's line spacing while keeping tall custom fonts intact.
        let height = (line_height.floor() * 1.15).floor().max(line_height);
        // Text is rasterized at physical pixel boundaries. Use that same advance
        // for drawing, hit-testing and PTY resize so fractional widths don't drift.
        let width = advance
            .round_to_pixels(ui.painter().pixels_per_point())
            .max(1.0);
        self.cell = Vec2::new(width, height);
        let text_offset = Vec2::new(0.0, (height - line_height) / 2.0);
        // Keep the same scrollback gutter as the fit addon, even at the live prompt.
        let gutter = if settings.scrollback > 0 { 14.0 } else { 0.0 };
        let cols = ((rect.width() - gutter) / self.cell.x).floor().max(2.0) as u16;
        let rows = (rect.height() / self.cell.y).floor().max(1.0) as u16;
        if self.term.columns() != usize::from(cols) || self.term.screen_lines() != usize::from(rows)
        {
            self.term.resize(TermSize::new(cols.into(), rows.into()));
            let _ = tx.try_send(Command::Resize(cols, rows));
            self.matches.clear();
        }
        let cell_size = self.cell;
        let to_point = |pos: Pos2, offset: usize| {
            Point::new(
                Line(
                    ((pos.y - rect.top()) / cell_size.y)
                        .floor()
                        .clamp(0.0, (rows - 1) as f32) as i32
                        - offset as i32,
                ),
                Column(
                    ((pos.x - rect.left()) / cell_size.x)
                        .floor()
                        .clamp(0.0, (cols - 1) as f32) as usize,
                ),
            )
        };
        let mouse_mode =
            self.term.mode().intersects(TermMode::MOUSE_MODE) && !ui.input(|i| i.modifiers.shift);
        if let Some(pos) = response.interact_pointer_pos() {
            let point = to_point(pos, self.term.grid().display_offset());
            if !mouse_mode {
                if response.drag_started() {
                    let start = ui
                        .input(|i| i.pointer.press_origin())
                        .map(|p| to_point(p, self.term.grid().display_offset()))
                        .unwrap_or(point);
                    self.term.selection =
                        Some(Selection::new(SelectionType::Simple, start, Side::Left));
                }
                if response.dragged()
                    && let Some(selection) = &mut self.term.selection
                {
                    selection.update(point, Side::Right);
                }
                if response.clicked() {
                    self.term.selection = None;
                }
                if response.double_clicked() {
                    self.term.selection =
                        Some(Selection::new(SelectionType::Semantic, point, Side::Left));
                }
                if response.triple_clicked() {
                    self.term.selection =
                        Some(Selection::new(SelectionType::Lines, point, Side::Left));
                }
            }
        }
        if !mouse_mode
            && settings.copy_on_select
            && (response.drag_stopped() || response.double_clicked() || response.triple_clicked())
            && let Some(text) = self.term.selection_to_string()
        {
            self.notice = format!("已复制 {} 字符", text.chars().count());
            ui.ctx().copy_text(text);
        }
        let scroll = if response.hovered() {
            ui.input(|i| i.smooth_scroll_delta.y)
        } else {
            0.0
        };
        if scroll.abs() > 0.1 {
            if mouse_mode {
                let pos = ui.input(|i| i.pointer.hover_pos()).unwrap_or(rect.min);
                let point = to_point(pos, 0);
                let message = mouse_sequence(
                    *self.term.mode(),
                    if scroll > 0.0 { 64 } else { 65 },
                    point,
                    true,
                );
                self.input(&message, tx);
            } else {
                self.prediction.reset();
                self.scroll_remainder += scroll / self.cell.y;
                let lines = self.scroll_remainder as i32;
                self.scroll_remainder -= lines as f32;
                self.term.scroll_display(Scroll::Delta(lines));
            }
        }
        if focused {
            let events = ui.input(|i| i.events.clone());
            let has_copy = events.iter().any(|e| matches!(e, egui::Event::Copy));
            let has_paste = events.iter().any(|e| matches!(e, egui::Event::Paste(_)));
            let has_cut = events.iter().any(|e| matches!(e, egui::Event::Cut));
            let modifiers = ui.input(|i| i.modifiers);
            for event in events {
                match event {
                    egui::Event::Text(text)
                        if self.preedit.is_empty() && !modifiers.ctrl && !modifiers.mac_cmd =>
                    {
                        self.input(
                            &if modifiers.alt {
                                format!("\x1b{text}")
                            } else {
                                text
                            },
                            tx,
                        );
                    }
                    egui::Event::Ime(egui::ImeEvent::Preedit(text)) => self.preedit = text,
                    egui::Event::Ime(egui::ImeEvent::Commit(text)) => {
                        self.preedit.clear();
                        self.input(&text, tx);
                    }
                    egui::Event::Ime(egui::ImeEvent::Disabled) => self.preedit.clear(),
                    egui::Event::Paste(text) => {
                        if settings.ctrl_v_paste || modifiers.shift || modifiers.mac_cmd {
                            self.paste(&text, tx);
                        } else {
                            self.input("\x16", tx);
                        }
                    }
                    egui::Event::Copy => {
                        if modifiers.shift || modifiers.mac_cmd {
                            if let Some(text) = self.term.selection_to_string() {
                                ui.ctx().copy_text(text);
                            }
                        } else {
                            self.input("\x03", tx);
                        }
                    }
                    egui::Event::Cut => self.input("\x18", tx),
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } if self.preedit.is_empty() => {
                        if key == Key::C && has_copy {
                            continue;
                        }
                        if (key == Key::V && has_paste) || (key == Key::X && has_cut) {
                            continue;
                        }
                        if let Some(text) = key_sequence(key, modifiers, *self.term.mode()) {
                            self.input(&text, tx);
                        }
                    }
                    egui::Event::PointerButton {
                        pos,
                        button,
                        pressed,
                        ..
                    } if mouse_mode && rect.contains(pos) => {
                        let point = to_point(pos, 0);
                        let code = match button {
                            egui::PointerButton::Primary => 0,
                            egui::PointerButton::Middle => 1,
                            _ => 2,
                        };
                        self.input(&mouse_sequence(*self.term.mode(), code, point, pressed), tx);
                    }
                    egui::Event::PointerMoved(pos) if mouse_mode && rect.contains(pos) => {
                        let down = ui.input(|i| i.pointer.primary_down());
                        if self.term.mode().contains(TermMode::MOUSE_MOTION)
                            || (down && self.term.mode().contains(TermMode::MOUSE_DRAG))
                        {
                            self.input(
                                &mouse_sequence(
                                    *self.term.mode(),
                                    if down { 32 } else { 35 },
                                    to_point(pos, 0),
                                    true,
                                ),
                                tx,
                            );
                        }
                    }
                    _ => {}
                }
            }
        }
        response.context_menu(|ui| {
            if ui.button("复制选中内容").clicked() {
                if let Some(text) = self.term.selection_to_string() {
                    ui.ctx().copy_text(text);
                }
                ui.close_menu();
            }
            if ui.button("粘贴").clicked() {
                ui.ctx()
                    .send_viewport_cmd(egui::ViewportCommand::RequestPaste);
                ui.close_menu();
            }
            if ui.button("复制全部终端内容").clicked() {
                ui.ctx().copy_text(self.all_text());
                ui.close_menu();
            }
            if ui.button("全选").clicked() {
                let mut selection = Selection::new(
                    SelectionType::Simple,
                    Point::new(self.term.topmost_line(), Column(0)),
                    Side::Left,
                );
                selection.update(
                    Point::new(
                        Line(self.term.screen_lines() as i32 - 1),
                        Column(self.term.columns() - 1),
                    ),
                    Side::Right,
                );
                self.term.selection = Some(selection);
                ui.close_menu();
            }
            if ui.button("查找").clicked() {
                self.search_open = true;
                ui.close_menu();
            }
        });
        let painter = ui.painter().with_clip_rect(rect);
        let theme = crate::theme::Palette::new(settings.background);
        let bg = theme.terminal;
        let [r, g, b, _] = bg.to_array();
        let terminal_background = [r, g, b];
        painter.rect_filled(outer, 0.0, bg);
        let content = self.term.renderable_content();
        let offset = content.display_offset;
        if offset > 0 && gutter > 0.0 {
            let history = self.term.history_size() as f32;
            let thumb = (rect.height() * f32::from(rows) / (history + f32::from(rows)))
                .max(12.0)
                .min(rect.height());
            let y = rect.bottom() - thumb - (rect.height() - thumb) * offset as f32 / history;
            let marker =
                Rect::from_min_size(Pos2::new(rect.right() - 6.0, y), Vec2::new(4.0, thumb));
            painter.rect_filled(marker, 2.0, theme.muted);
        }
        let cursor = content.cursor.point;
        let shape = content.cursor.shape;
        let cells: Vec<_> = content.display_iter.collect();
        let keyword_colors =
            if settings.highlight_keywords && !content.mode.contains(TermMode::ALT_SCREEN) {
                keyword_colors(&cells)
            } else {
                HashMap::new()
            };
        for indexed in cells {
            let cell = indexed.cell;
            let point = indexed.point;
            let position = rect.min
                + Vec2::new(
                    point.column.0 as f32 * self.cell.x,
                    (point.line.0 + offset as i32) as f32 * self.cell.y,
                );
            let cell_rect = Rect::from_min_size(position, self.cell);
            let mut fg = color(cell.fg, content.colors, terminal_background);
            let mut cell_bg = color(cell.bg, content.colors, terminal_background);
            if cell.flags.contains(Flags::BOLD)
                && let Color::Named(named) = cell.fg
                && (named as usize) < 8
            {
                fg = palette(named as usize + 8, terminal_background);
            }
            if cell.flags.contains(Flags::INVERSE) {
                std::mem::swap(&mut fg, &mut cell_bg);
            }
            if let Some(tint) = keyword_colors.get(&(point.line.0, point.column.0)) {
                fg = *tint;
            }
            if content.selection.is_some_and(|s| s.contains(point)) {
                cell_bg = Color32::from_rgb(65, 89, 126);
            }
            if self.search_open && self.matches.iter().any(|m| m.contains(&point)) {
                cell_bg = Color32::from_rgb(113, 86, 28);
                fg = Color32::WHITE;
            }
            if point == cursor && shape == CursorShape::Block && focused {
                cell_bg = Color32::from_rgb(204, 215, 226);
                fg = bg;
            }
            if cell_bg != bg {
                painter.rect_filled(cell_rect, 0.0, cell_bg);
            }
            if !cell.flags.intersects(
                Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER | Flags::HIDDEN,
            ) && cell.c != ' '
            {
                let mut text = cell.c.to_string();
                if let Some(extra) = cell.zerowidth() {
                    text.extend(extra);
                }
                if cell.flags.contains(Flags::DIM) {
                    fg = fg.gamma_multiply(0.65);
                }
                painter.text(
                    position + text_offset,
                    egui::Align2::LEFT_TOP,
                    &text,
                    font.clone(),
                    fg,
                );
                if cell.flags.contains(Flags::BOLD) {
                    painter.text(
                        position + text_offset + Vec2::new(0.35, 0.0),
                        egui::Align2::LEFT_TOP,
                        text,
                        font.clone(),
                        fg,
                    );
                }
            }
            if cell.flags.intersects(Flags::ALL_UNDERLINES) {
                painter.line_segment(
                    [cell_rect.left_bottom(), cell_rect.right_bottom()],
                    Stroke::new(1.0_f32, fg),
                );
            }
            if cell.flags.contains(Flags::STRIKEOUT) {
                painter.line_segment(
                    [cell_rect.left_center(), cell_rect.right_center()],
                    Stroke::new(1.0_f32, fg),
                );
            }
        }
        self.cursor_rect = Rect::from_min_size(
            rect.min
                + Vec2::new(
                    cursor.column.0 as f32 * self.cell.x,
                    (cursor.line.0 + offset as i32) as f32 * self.cell.y,
                ),
            self.cell,
        );
        if shape != CursorShape::Hidden && rect.contains(self.cursor_rect.center()) {
            match shape {
                CursorShape::Beam => {
                    painter.line_segment(
                        [self.cursor_rect.left_top(), self.cursor_rect.left_bottom()],
                        Stroke::new(2.0_f32, Color32::LIGHT_GRAY),
                    );
                }
                CursorShape::Underline => {
                    painter.line_segment(
                        [
                            self.cursor_rect.left_bottom(),
                            self.cursor_rect.right_bottom(),
                        ],
                        Stroke::new(2.0_f32, Color32::LIGHT_GRAY),
                    );
                }
                _ if !focused => {
                    painter.rect_stroke(
                        self.cursor_rect,
                        0.0,
                        Stroke::new(1.0_f32, Color32::GRAY),
                        egui::StrokeKind::Inside,
                    );
                }
                _ => {}
            }
        }
        if focused {
            ui.output_mut(|o| {
                o.ime = Some(egui::output::IMEOutput {
                    rect,
                    cursor_rect: self.cursor_rect,
                })
            });
            let preview = self.prediction.text().to_owned();
            if !preview.is_empty()
                && offset == 0
                && cursor.column.0 + preview.len() < self.term.columns()
                && (cursor.column.0..self.term.columns())
                    .all(|x| self.term.grid()[cursor.line][Column(x)].c == ' ')
            {
                for (index, c) in preview.chars().enumerate() {
                    let position =
                        self.cursor_rect.min + Vec2::new(index as f32 * self.cell.x, 0.0);
                    painter.rect_filled(Rect::from_min_size(position, self.cell), 0.0, bg);
                    painter.text(
                        position + text_offset,
                        egui::Align2::LEFT_TOP,
                        c,
                        font.clone(),
                        Color32::LIGHT_GRAY,
                    );
                }
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100));
            }
            if !self.preedit.is_empty() {
                let position = self.cursor_rect.left_top();
                let galley = painter.layout_no_wrap(self.preedit.clone(), font, Color32::WHITE);
                painter.rect_filled(Rect::from_min_size(position, galley.size()), 0.0, bg);
                painter.galley(position, galley, Color32::WHITE);
            }
        }
        focused
    }
}
fn codec(encoding: &str) -> &'static encoding_rs::Encoding {
    if encoding == "utf-8" {
        encoding_rs::UTF_8
    } else {
        encoding_rs::GBK
    }
}
fn mouse_sequence(mode: TermMode, button: u8, point: Point, pressed: bool) -> String {
    let x = point.column.0 + 1;
    let y = point.line.0.max(0) as usize + 1;
    if mode.contains(TermMode::SGR_MOUSE) {
        format!("\x1b[<{button};{x};{y}{}", if pressed { 'M' } else { 'm' })
    } else if x < 224 && y < 224 {
        format!(
            "\x1b[M{}{}{}",
            char::from(if pressed { button + 32 } else { 35 }),
            char::from(x as u8 + 32),
            char::from(y as u8 + 32)
        )
    } else {
        String::new()
    }
}
pub fn key_sequence(key: Key, modifiers: egui::Modifiers, mode: TermMode) -> Option<String> {
    let modifier =
        1 + u8::from(modifiers.shift) + 2 * u8::from(modifiers.alt) + 4 * u8::from(modifiers.ctrl);
    if modifiers.ctrl {
        let name = format!("{key:?}");
        if name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase() {
            return Some(char::from(name.as_bytes()[0] - b'A' + 1).to_string());
        }
        if key == Key::Space {
            return Some("\0".into());
        }
        if key == Key::OpenBracket {
            return Some("\x1b".into());
        }
        if key == Key::Backslash {
            return Some("\x1c".into());
        }
        if key == Key::CloseBracket {
            return Some("\x1d".into());
        }
    }
    let suffix = match key {
        Key::ArrowUp => Some('A'),
        Key::ArrowDown => Some('B'),
        Key::ArrowRight => Some('C'),
        Key::ArrowLeft => Some('D'),
        Key::Home => Some('H'),
        Key::End => Some('F'),
        _ => None,
    };
    if let Some(suffix) = suffix {
        return Some(if modifier != 1 {
            format!("\x1b[1;{modifier}{suffix}")
        } else {
            format!(
                "\x1b{}{suffix}",
                if mode.contains(TermMode::APP_CURSOR) {
                    'O'
                } else {
                    '['
                }
            )
        });
    }
    let text = match key {
        Key::Enter => "\r".into(),
        Key::Backspace => if modifiers.ctrl { "\x08" } else { "\x7f" }.into(),
        Key::Tab => if modifiers.shift { "\x1b[Z" } else { "\t" }.into(),
        Key::Escape => "\x1b".into(),
        Key::Insert
        | Key::Delete
        | Key::PageUp
        | Key::PageDown
        | Key::F5
        | Key::F6
        | Key::F7
        | Key::F8
        | Key::F9
        | Key::F10
        | Key::F11
        | Key::F12 => {
            let n = match key {
                Key::Insert => 2,
                Key::Delete => 3,
                Key::PageUp => 5,
                Key::PageDown => 6,
                Key::F5 => 15,
                Key::F6 => 17,
                Key::F7 => 18,
                Key::F8 => 19,
                Key::F9 => 20,
                Key::F10 => 21,
                Key::F11 => 23,
                _ => 24,
            };
            if modifier == 1 {
                format!("\x1b[{n}~")
            } else {
                format!("\x1b[{n};{modifier}~")
            }
        }
        Key::F1 | Key::F2 | Key::F3 | Key::F4 => {
            let suffix = match key {
                Key::F1 => 'P',
                Key::F2 => 'Q',
                Key::F3 => 'R',
                _ => 'S',
            };
            if modifier == 1 {
                format!("\x1bO{suffix}")
            } else {
                format!("\x1b[1;{modifier}{suffix}")
            }
        }
        _ => return None,
    };
    Some(
        if modifiers.alt && matches!(key, Key::Enter | Key::Backspace) {
            format!("\x1b{text}")
        } else {
            text
        },
    )
}
fn color(value: Color, overrides: &Colors, background: [u8; 3]) -> Color32 {
    match value {
        Color::Spec(rgb) => Color32::from_rgb(rgb.r, rgb.g, rgb.b),
        Color::Named(name) => overrides[name]
            .map(|v| Color32::from_rgb(v.r, v.g, v.b))
            .unwrap_or_else(|| palette(name as usize, background)),
        Color::Indexed(index) => overrides[index as usize]
            .map(|v| Color32::from_rgb(v.r, v.g, v.b))
            .unwrap_or_else(|| palette(index as usize, background)),
    }
}
fn palette(index: usize, background: [u8; 3]) -> Color32 {
    const ANSI: [[u8; 3]; 16] = [
        [27, 32, 40],
        [224, 108, 117],
        [152, 195, 121],
        [229, 192, 123],
        [97, 175, 239],
        [198, 120, 221],
        [86, 182, 194],
        [210, 218, 230],
        [92, 99, 112],
        [255, 133, 133],
        [175, 224, 140],
        [255, 216, 151],
        [126, 198, 255],
        [218, 154, 255],
        [119, 223, 232],
        [245, 247, 250],
    ];
    let rgb = match index {
        0..=15 => ANSI[index],
        16..=231 => {
            let n = index - 16;
            let component = |v: usize| if v == 0 { 0 } else { (55 + v * 40) as u8 };
            [component(n / 36), component(n / 6 % 6), component(n % 6)]
        }
        232..=255 => [8 + (index as u8 - 232) * 10; 3],
        257 | 268 => background,
        259..=266 => ANSI[index - 259].map(|v| v / 2),
        _ => {
            if u32::from(background[0]) * 3
                + u32::from(background[1]) * 6
                + u32::from(background[2])
                > 1400
            {
                [30, 36, 46]
            } else {
                [218, 226, 237]
            }
        }
    };
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}
fn keyword_colors(
    cells: &[alacritty_terminal::grid::Indexed<&alacritty_terminal::term::cell::Cell>],
) -> HashMap<(i32, usize), Color32> {
    let mut rows = HashMap::<i32, Vec<_>>::new();
    for indexed in cells {
        rows.entry(indexed.point.line.0).or_default().push(indexed);
    }
    let mut colors = HashMap::new();
    for row in rows.values() {
        let mut text = String::new();
        let mut spans = Vec::new();
        for indexed in row {
            if indexed.cell.flags.contains(Flags::WIDE_CHAR_SPACER) {
                continue;
            }
            let start = text.len();
            text.extend(indexed.cell.c.to_lowercase());
            spans.push((start..text.len(), indexed.point));
        }
        for (words, color) in [
            ("success|passed|成功", Color32::from_rgb(139, 204, 133)),
            (
                "fail|error|fatal|失败|错误",
                Color32::from_rgb(245, 131, 136),
            ),
            (
                "warning|timeout|警告|超时",
                Color32::from_rgb(234, 194, 125),
            ),
            ("info|debug", Color32::from_rgb(123, 188, 241)),
        ] {
            for word in words.split('|') {
                for (start, _) in text.match_indices(word) {
                    for (range, point) in &spans {
                        if range.start >= start && range.start < start + word.len() {
                            colors.insert((point.line.0, point.column.0), color);
                        }
                    }
                }
            }
        }
    }
    colors
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn utf8_and_gbk_chunks_preserve_wide_cells_and_escape_sequences() {
        for encoding in ["utf-8", "gbk"] {
            let mut terminal = Terminal::new(&Settings::default(), encoding);
            let (bytes, _, _) = codec(encoding).encode("\x1b[31m中文\x1b[0mZ");
            for byte in bytes.iter() {
                terminal.write(&[*byte]);
            }
            assert!(terminal.all_text().starts_with("中文Z"));
            assert_eq!(terminal.term.grid().cursor.point.column.0, 5);
            terminal.write(b"\x1b[?1049hALT\x1b[?1049l");
            assert!(terminal.all_text().starts_with("中文Z"));
        }
    }
    #[test]
    fn input_supports_application_cursor_and_modifiers() {
        assert_eq!(
            key_sequence(Key::ArrowUp, egui::Modifiers::NONE, TermMode::APP_CURSOR).unwrap(),
            "\x1bOA"
        );
        assert_eq!(
            key_sequence(Key::ArrowLeft, egui::Modifiers::CTRL, TermMode::NONE).unwrap(),
            "\x1b[1;5D"
        );
        assert_eq!(
            key_sequence(Key::C, egui::Modifiers::CTRL, TermMode::NONE).unwrap(),
            "\x03"
        );
    }
    #[test]
    fn osc_directory_and_wrapped_search() {
        let mut terminal = Terminal::new(&Settings::default(), "utf-8");
        for bytes in [b"\x1b]7;file://host/home/".as_slice(), b"a%20b\x07"] {
            terminal.write(bytes);
        }
        assert_eq!(terminal.directory(), Some("/home/a b"));
        terminal.write(format!("{}中文target", "x".repeat(98)).as_bytes());
        terminal.search = "中文target".into();
        terminal.search(false, false);
        assert_eq!(terminal.matches.len(), 1);
    }
}
