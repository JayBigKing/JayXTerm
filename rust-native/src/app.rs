mod file_tree;
mod sidebar;

use crate::{
    config::{self, Bookmark, PasswordLabel, Session, Settings, Store},
    connection::{self, Auth, Connection},
    files::{self, Operation, Outcome, TextFile},
    fonts,
    icons::Icon,
    terminal::Terminal,
    theme::{self, BUTTON_HEIGHT, FIELD_HEIGHT},
};
use alacritty_terminal::{grid::Dimensions, term::TermMode};
use crossbeam_channel::Sender;
use eframe::egui::{self, Color32, RichText, Vec2, ViewportId};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Duration,
};
use zeroize::Zeroizing;

struct Tab {
    id: u64,
    workspace: u64,
    group: usize,
    name: String,
    auth: Option<Auth>,
    shell: Option<String>,
    terminal: Terminal,
    connection: Connection,
    connected: bool,
    status: String,
    path: String,
    path_input: String,
    tree: file_tree::FileTree,
    history: Vec<String>,
    history_index: usize,
    navigating: Option<usize>,
    transfer: String,
    await_directory: bool,
    password_menu: PasswordMenu,
    path_editing: bool,
}
#[derive(Default)]
struct PasswordMenu {
    prompt: Option<String>,
    dismissed: bool,
    selected: usize,
}
#[derive(Default)]
struct Workspace {
    groups: usize,
    active: [Option<u64>; 4],
    focused: usize,
    files: bool,
    sidebar: sidebar::Sidebar,
}
struct SessionForm {
    session: Session,
    password: Zeroizing<String>,
    show_password: bool,
    workspace: u64,
    connect_only: bool,
    message: Option<(MessageKind, String)>,
}
enum MessageKind {
    Pending,
    Success,
    Error,
}
struct Trust {
    tab: u64,
    fingerprint: String,
    previous: Option<String>,
    answer: Sender<bool>,
}
struct Editor {
    id: u64,
    auth: Auth,
    file: TextFile,
    saved: String,
    status: String,
    search: String,
    replacement: String,
    search_index: usize,
    closing: bool,
}
#[derive(Clone, Copy, PartialEq)]
enum Target {
    Tab(u64),
    Editor(u64),
}
struct Running {
    target: Target,
    task: files::Task,
    description: String,
    refresh_parent: Option<String>,
}
enum Action {
    Local(u64, String),
    Connect(u64, Session, Zeroizing<String>),
    Open(u64, Session),
    Close(u64),
    Reconnect(u64),
    Duplicate(u64),
    Move(u64, u64, usize),
    NewWindow,
    Edit(u64, Session),
    RemoveSession(String),
    Files(u64, Operation),
    EditorSave(u64, bool),
    EditorReload(u64),
    EditorClose(u64),
    SaveSettings,
    Delete(u64, String),
    NewDirectory(u64),
    Rename(u64, String),
    ToggleBookmark(u64),
    SaveData,
}
#[derive(Clone)]
struct TabDrag(u64);
#[derive(Clone)]
struct RemoteDrag {
    tab: u64,
    path: String,
    name: String,
}

pub struct App {
    pub store: Store,
    tabs: BTreeMap<u64, Tab>,
    workspaces: BTreeMap<u64, Workspace>,
    editors: BTreeMap<u64, Editor>,
    next: u64,
    form: Option<SessionForm>,
    trust: Vec<Trust>,
    tasks: Vec<Running>,
    actions: Vec<Action>,
    settings: Option<Settings>,
    settings_page: usize,
    notice: String,
    import_preview: Option<Vec<Session>>,
    import_duplicates: u8,
    vault_open: bool,
    password_label: String,
    password_value: Zeroizing<String>,
    confirm_delete: Option<(u64, String)>,
    path_prompt: Option<(u64, String, String)>,
    pub smoke: Option<PathBuf>,
    preview_only: bool,
    smoke_frames: usize,
    key_generation: Option<crossbeam_channel::Receiver<KeyGeneration>>,
    drag: Option<crate::drag::Service>,
    smoke_stage: u8,
    smoke_mark: usize,
    smoke_sent: bool,
    smoke_started: std::time::Instant,
    close_confirm: bool,
    exit_confirmed: bool,
    directory_query: Option<u64>,
    probe: Option<(u64, Session, Connection)>,
    vault_edit: Option<String>,
    vault_reveal: bool,
    font_catalog: fonts::Catalog,
    font_filter: String,
    font_loader: Option<crossbeam_channel::Receiver<fonts::Catalog>>,
}
type KeyGeneration = (String, PathBuf, Result<String, String>);
impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        store: Store,
        smoke: Option<PathBuf>,
        preview_only: bool,
        preview_dialog: Option<String>,
    ) -> Self {
        let preview_only = preview_only || preview_dialog.is_some();
        fonts::load(&cc.egui_ctx, &store.data.settings);
        #[cfg(target_os = "macos")]
        fonts::pingfang::install(&cc.egui_ctx);
        let drag = crate::drag::Service::new(drag_cache(&store), cc.egui_ctx.clone());
        let mut app = Self {
            store,
            tabs: BTreeMap::new(),
            workspaces: BTreeMap::from([(
                0,
                Workspace {
                    groups: 1,
                    ..Workspace::default()
                },
            )]),
            editors: BTreeMap::new(),
            next: 1,
            form: None,
            trust: Vec::new(),
            tasks: Vec::new(),
            actions: Vec::new(),
            settings: None,
            settings_page: 0,
            notice: String::new(),
            import_preview: None,
            import_duplicates: 0,
            vault_open: false,
            password_label: String::new(),
            password_value: Zeroizing::new(String::new()),
            confirm_delete: None,
            path_prompt: None,
            smoke: smoke.clone(),
            preview_only,
            smoke_frames: 0,
            key_generation: None,
            drag,
            smoke_stage: 0,
            smoke_mark: 0,
            smoke_sent: false,
            smoke_started: std::time::Instant::now(),
            close_confirm: false,
            exit_confirmed: false,
            directory_query: None,
            probe: None,
            vault_edit: None,
            vault_reveal: false,
            font_catalog: Vec::new(),
            font_filter: String::new(),
            font_loader: None,
        };
        if smoke.is_some()
            && !preview_only
            && let Some((_, shell)) = connection::shell_profiles().into_iter().next()
        {
            app.actions.push(Action::Local(0, shell));
        }
        if smoke.is_some() {
            match preview_dialog.as_deref() {
                Some("settings") => app.settings = Some(app.store.data.settings.clone()),
                Some("session") => app.actions.push(Action::Edit(0, Session::default())),
                _ => {}
            }
        }
        app
    }
    fn save(&mut self) {
        if let Err(e) = self.store.save() {
            self.notice = format!("保存配置失败：{e:#}");
        }
    }
    fn id(&mut self) -> u64 {
        let id = self.next;
        self.next += 1;
        id
    }
    fn active(&self, workspace: u64) -> Option<u64> {
        self.workspaces
            .get(&workspace)
            .and_then(|w| w.active[w.focused])
    }
    fn busy(&self, target: Target) -> bool {
        self.tasks.iter().any(|t| t.target == target)
    }
    fn poll(&mut self, ctx: &egui::Context) {
        if let Some(catalog) = self.font_loader.as_ref().and_then(|rx| rx.try_recv().ok()) {
            self.font_catalog = catalog;
            self.font_loader = None;
        }
        let mut probe_result = None;
        if let Some((id, session, probe)) = &self.probe {
            while let Ok(event) = probe.events.try_recv() {
                match event {
                    connection::Event::Trust {
                        fingerprint,
                        previous,
                        answer,
                    } => self.trust.push(Trust {
                        tab: *id,
                        fingerprint,
                        previous,
                        answer,
                    }),
                    connection::Event::Connected { .. } => {
                        probe_result = Some((
                            session.id.clone(),
                            MessageKind::Success,
                            "SSH 认证与 SFTP 均成功".into(),
                        ));
                    }
                    connection::Event::Closed(message) => {
                        probe_result = Some((session.id.clone(), MessageKind::Error, message));
                    }
                    _ => {}
                }
            }
        }
        if let Some((id, kind, message)) = probe_result {
            self.probe = None;
            if let Some(form) = self.form.as_mut().filter(|f| f.session.id == id) {
                form.message = Some((kind, message));
            } else {
                self.notice = message;
            }
        }
        if let Some(drag) = &self.drag {
            while let Ok(notice) = drag.notices.try_recv() {
                self.notice = notice;
            }
        }
        if let Some((id, path, result)) = self
            .key_generation
            .as_ref()
            .and_then(|rx| rx.try_recv().ok())
        {
            self.key_generation = None;
            match result {
                Ok(public) => {
                    self.notice = format!("密钥已生成：{}", path.display());
                    ctx.copy_text(public);
                    if let Some(form) = self.form.as_mut().filter(|f| f.session.id == id) {
                        form.session.private_key_path = path.to_string_lossy().into_owned();
                        form.session.auth_type = "key".into();
                        form.message = Some((
                            MessageKind::Success,
                            "密钥已生成，公钥已复制到剪贴板".into(),
                        ));
                    }
                }
                Err(error) => {
                    if let Some(form) = self.form.as_mut().filter(|f| f.session.id == id) {
                        form.message = Some((MessageKind::Error, error.clone()));
                    }
                    self.notice = error;
                }
            }
        }
        let mut directories = Vec::new();
        let mut passwords = Vec::new();
        for tab in self.tabs.values_mut() {
            // Each backend is bounded. Yield to the UI after 512 KiB so output
            // cannot starve input, other terminals or the window event loop.
            let mut bytes = 0;
            while bytes < 512 * 1024 {
                let Ok(event) = tab.connection.events.try_recv() else {
                    break;
                };
                match event {
                    connection::Event::Data(data) => {
                        bytes += data.len();
                        tab.terminal.write(&data);
                    }
                    connection::Event::Connected { fingerprint } => {
                        tab.connected = true;
                        tab.status = "已连接".into();
                        if let Some(auth) = &mut tab.auth {
                            auth.fingerprint = fingerprint;
                            directories.push((tab.id, ".".to_owned()));
                        }
                        if let Some(auth) = tab
                            .auth
                            .as_ref()
                            .filter(|a| a.session.auth_type == "password")
                        {
                            passwords.push(auth.password.clone());
                        }
                        let _ = tab
                            .connection
                            .commands
                            .try_send(connection::Command::Resize(
                                tab.terminal.term.columns() as u16,
                                tab.terminal.term.screen_lines() as u16,
                            ));
                    }
                    connection::Event::Trust {
                        fingerprint,
                        previous,
                        answer,
                    } => self.trust.push(Trust {
                        tab: tab.id,
                        fingerprint,
                        previous,
                        answer,
                    }),
                    connection::Event::Closed(message) => {
                        tab.connected = false;
                        tab.status = message;
                    }
                }
            }
            if !tab.connection.events.is_empty() {
                ctx.request_repaint();
            }
            tab.terminal.handle_events(&tab.connection.commands);
            if tab.await_directory
                && let Some(path) = tab.terminal.directory()
            {
                directories.push((tab.id, path.to_owned()));
                tab.await_directory = false;
            }
        }
        for (id, path) in directories {
            self.start_file(id, Operation::Locate(path), ctx);
        }
        if self.store.data.settings.save_history && !passwords.is_empty() {
            for password in passwords {
                if let Err(e) = config::record_history(&mut self.store.data, &password) {
                    self.notice = format!("密码历史未保存：{e:#}");
                }
            }
            self.save();
        }
        let mut finished = Vec::new();
        for (index, running) in self.tasks.iter_mut().enumerate() {
            while let Ok(event) = running.task.events.try_recv() {
                match event {
                    files::Event::Progress { bytes, path } => {
                        let message = format!(
                            "{} · {:.1} KiB · {}",
                            running.description,
                            bytes as f64 / 1024.0,
                            path
                        );
                        if let Target::Tab(id) = running.target
                            && let Some(tab) = self.tabs.get_mut(&id)
                        {
                            tab.transfer = message;
                        }
                    }
                    files::Event::Finished(outcome) => {
                        finished.push((index, running.target, outcome));
                        break;
                    }
                }
            }
        }
        let mut refresh = Vec::new();
        for (index, target, outcome) in finished.into_iter().rev() {
            let running = self.tasks.remove(index);
            match (target, outcome) {
                (
                    Target::Tab(id),
                    Outcome::List {
                        path,
                        entries,
                        parents,
                    },
                ) => {
                    if let Some(tab) = self.tabs.get_mut(&id) {
                        if let Some(index) = tab.navigating.take() {
                            tab.history_index = index;
                        } else if tab.path != path || tab.history.is_empty() {
                            tab.history.truncate(tab.history_index + 1);
                            tab.history.push(path.clone());
                            tab.history_index = tab.history.len() - 1;
                        }
                        tab.path = path.clone();
                        tab.path_input = path;
                        tab.tree.navigate(&tab.path, entries, parents);
                        tab.transfer.clear();
                    }
                }
                (Target::Tab(id), Outcome::Expanded(path, entries)) => {
                    if let Some(tab) = self.tabs.get_mut(&id) {
                        tab.tree.expand(path, entries);
                        tab.transfer.clear();
                    }
                }
                (Target::Tab(id), Outcome::Text(file)) => {
                    if let Some(tab) = self.tabs.get_mut(&id)
                        && let Some(auth) = tab.auth.clone()
                    {
                        tab.transfer.clear();
                        let id = self.id();
                        self.editors.insert(
                            id,
                            Editor {
                                id,
                                auth,
                                saved: file.text.clone(),
                                file,
                                status: String::new(),
                                search: String::new(),
                                replacement: String::new(),
                                search_index: 0,
                                closing: false,
                            },
                        );
                    }
                }
                (Target::Editor(id), Outcome::Text(file)) => {
                    if let Some(editor) = self.editors.get_mut(&id) {
                        editor.saved = file.text.clone();
                        editor.file = file;
                        editor.status = "已保存 / 已加载".into();
                    }
                }
                (Target::Editor(id), Outcome::Saved(file)) => {
                    if let Some(editor) = self.editors.get_mut(&id) {
                        editor.saved = file.text;
                        editor.file.digest = file.digest;
                        editor.status = "已保存".into();
                    }
                }
                (Target::Editor(id), Outcome::Error(error)) => {
                    if let Some(editor) = self.editors.get_mut(&id) {
                        editor.status = error;
                    }
                }
                (Target::Tab(id), Outcome::Error(error)) => {
                    if let Some(tab) = self.tabs.get_mut(&id) {
                        tab.transfer = error;
                        tab.navigating = None;
                        tab.path_input = tab.path.clone();
                    }
                }
                (Target::Tab(id), Outcome::Done(message)) => {
                    if let Some(tab) = self.tabs.get_mut(&id) {
                        tab.transfer = message;
                        tab.tree.selected = None;
                        let operation = match running.refresh_parent {
                            Some(path) if path != tab.path => Operation::Expand(path),
                            _ => Operation::List(tab.path.clone()),
                        };
                        refresh.push((id, operation));
                    }
                }
                _ => {}
            }
        }
        for (id, operation) in refresh {
            self.start_file(id, operation, ctx);
        }
    }
    fn start_file(&mut self, id: u64, operation: Operation, ctx: &egui::Context) {
        if self.busy(Target::Tab(id)) {
            self.notice = "请等待当前文件操作完成，或先取消".into();
            return;
        }
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(auth) = tab.auth.clone().filter(|_| tab.connected) else {
            self.notice = "请先建立 SSH 连接".into();
            return;
        };
        let refresh_parent = match &operation {
            Operation::Delete(path) | Operation::Rename { source: path, .. } => {
                Some(files::parent(path))
            }
            _ => None,
        };
        let description = match operation {
            Operation::List(_) | Operation::Locate(_) | Operation::Expand(_) => "读取目录",
            Operation::Upload { .. } => "上传",
            Operation::Download { .. } => "下载",
            Operation::Delete(_) => "删除",
            Operation::ReadText(_) => "打开文本",
            Operation::SaveText { .. } => "保存文本",
            Operation::Relay { .. } => "跨会话复制",
            _ => "文件操作",
        };
        tab.transfer = format!("{description}…");
        self.tasks.push(Running {
            target: Target::Tab(id),
            task: files::start(auth, operation, ctx.clone()),
            description: description.into(),
            refresh_parent,
        });
    }
    fn open_session(&mut self, workspace: u64, session: Session, ctx: &egui::Context) {
        let password = match config::secret(&session.id) {
            Ok(p) => p,
            Err(e) => {
                self.notice = format!("{e:#}");
                String::new()
            }
        };
        if password.is_empty()
            && (session.auth_type == "password"
                || (session.auth_type == "key"
                    && crate::keys::encrypted(Path::new(&session.private_key_path))))
        {
            self.form = Some(SessionForm {
                session,
                password: Zeroizing::new(String::new()),
                show_password: false,
                workspace,
                connect_only: true,
                message: None,
            });
        } else {
            self.connect(workspace, session, Zeroizing::new(password), None, ctx);
        }
    }
    fn connect(
        &mut self,
        workspace: u64,
        session: Session,
        password: Zeroizing<String>,
        directory: Option<String>,
        ctx: &egui::Context,
    ) {
        let id = self.id();
        let group = self
            .workspaces
            .get(&workspace)
            .map(|w| w.focused)
            .unwrap_or(0);
        let auth = Auth {
            fingerprint: self.store.data.hosts.get(&session.endpoint()).cloned(),
            session: session.clone(),
            password,
        };
        let connection = connection::ssh(auth.clone(), ctx.clone(), directory);
        self.tabs.insert(
            id,
            Tab {
                id,
                workspace,
                group,
                name: session.name.clone(),
                auth: Some(auth),
                shell: None,
                terminal: Terminal::new(&self.store.data.settings, &session.encoding),
                connection,
                connected: false,
                status: "连接中…".into(),
                path: ".".into(),
                path_input: ".".into(),
                tree: file_tree::FileTree::default(),
                history: Vec::new(),
                history_index: 0,
                navigating: None,
                transfer: String::new(),
                await_directory: false,
                password_menu: PasswordMenu::default(),
                path_editing: false,
            },
        );
        if let Some(w) = self.workspaces.get_mut(&workspace) {
            w.active[group] = Some(id);
        }
    }
    fn local(&mut self, workspace: u64, shell: String, ctx: &egui::Context) {
        let id = self.id();
        let group = self
            .workspaces
            .get(&workspace)
            .map(|w| w.focused)
            .unwrap_or(0);
        let name = Path::new(&shell)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        self.tabs.insert(
            id,
            Tab {
                id,
                workspace,
                group,
                name,
                auth: None,
                shell: Some(shell.clone()),
                terminal: Terminal::new(&self.store.data.settings, "utf-8"),
                connection: connection::local(shell, ctx.clone()),
                connected: false,
                status: "启动中…".into(),
                path: String::new(),
                path_input: String::new(),
                tree: file_tree::FileTree::default(),
                history: Vec::new(),
                history_index: 0,
                navigating: None,
                transfer: String::new(),
                await_directory: false,
                password_menu: PasswordMenu::default(),
                path_editing: false,
            },
        );
        if let Some(w) = self.workspaces.get_mut(&workspace) {
            w.active[group] = Some(id);
        }
    }
    fn repair_active(&mut self) {
        for (wid, workspace) in &mut self.workspaces {
            for group in 0..workspace.groups {
                if !workspace.active[group].is_some_and(|id| {
                    self.tabs
                        .get(&id)
                        .is_some_and(|t| t.workspace == *wid && t.group == group)
                }) {
                    workspace.active[group] = self
                        .tabs
                        .values()
                        .find(|t| t.workspace == *wid && t.group == group)
                        .map(|t| t.id);
                }
            }
        }
    }
    fn apply_actions(&mut self, ctx: &egui::Context) {
        for action in std::mem::take(&mut self.actions) {
            match action {
                Action::Local(w, shell) => self.local(w, shell, ctx),
                Action::Connect(w, session, password) => {
                    self.connect(w, session, password, None, ctx)
                }
                Action::Open(w, session) => self.open_session(w, session, ctx),
                Action::Close(id) => {
                    self.tabs.remove(&id);
                    self.tasks.retain(|t| t.target != Target::Tab(id));
                    self.trust.retain(|t| t.tab != id);
                    self.repair_active();
                }
                Action::Reconnect(id) => {
                    if let Some(tab) = self.tabs.get_mut(&id) {
                        self.tasks.retain(|t| t.target != Target::Tab(id));
                        self.trust.retain(|t| t.tab != id);
                        tab.terminal =
                            Terminal::new(&self.store.data.settings, &tab.terminal.encoding);
                        tab.connection = if let Some(auth) = &tab.auth {
                            connection::ssh(auth.clone(), ctx.clone(), None)
                        } else {
                            connection::local(tab.shell.clone().unwrap_or_default(), ctx.clone())
                        };
                        tab.connected = false;
                        tab.status = "重新连接…".into();
                        tab.history.clear();
                        tab.history_index = 0;
                        tab.path = ".".into();
                        tab.path_input = tab.path.clone();
                        tab.path_editing = false;
                        tab.navigating = None;
                        tab.transfer.clear();
                        tab.tree = file_tree::FileTree::default();
                    }
                }
                Action::Duplicate(id) => {
                    if let Some(tab) = self.tabs.get(&id) {
                        if let Some(auth) = tab.auth.clone() {
                            let w = tab.workspace;
                            let path = tab.terminal.directory().map(str::to_owned);
                            self.connect(w, auth.session, auth.password, path, ctx);
                        } else if let Some(shell) = tab.shell.clone() {
                            self.local(tab.workspace, shell, ctx);
                        }
                    }
                }
                Action::Move(id, workspace, group) => {
                    if group < 4 && self.workspaces.contains_key(&workspace) {
                        if let Some(tab) = self.tabs.get_mut(&id) {
                            tab.workspace = workspace;
                            tab.group = group;
                            tab.terminal.focus_requested = true;
                        }
                        let w = self.workspaces.get_mut(&workspace).unwrap();
                        w.groups = w.groups.max(group + 1);
                        w.active[group] = Some(id);
                        w.focused = group;
                        self.repair_active();
                    }
                }
                Action::NewWindow => {
                    let id = self.id();
                    self.workspaces.insert(
                        id,
                        Workspace {
                            groups: 1,
                            ..Workspace::default()
                        },
                    );
                }
                Action::Edit(w, session) => {
                    self.form = Some(SessionForm {
                        session,
                        password: Zeroizing::new(String::new()),
                        show_password: false,
                        workspace: w,
                        connect_only: false,
                        message: None,
                    })
                }
                Action::RemoveSession(id) => {
                    if let Err(e) = config::save_secret(&id, "") {
                        self.notice = format!("{e:#}");
                    }
                    self.store.data.sessions.retain(|s| s.id != id);
                    self.store.data.bookmarks.remove(&id);
                    self.save();
                }
                Action::Files(id, operation) => self.start_file(id, operation, ctx),
                Action::Delete(id, path) => self.confirm_delete = Some((id, path)),
                Action::NewDirectory(id) => {
                    self.path_prompt = Some((id, String::new(), String::new()))
                }
                Action::Rename(id, path) => {
                    let name = path.rsplit('/').next().unwrap_or("").to_owned();
                    self.path_prompt = Some((id, path, name));
                }
                Action::ToggleBookmark(id) => {
                    if let Some(tab) = self.tabs.get(&id)
                        && let Some(auth) = &tab.auth
                    {
                        let key = auth.session.id.clone();
                        let path = tab.path.clone();
                        let entries = self.store.data.bookmarks.entry(key).or_default();
                        if let Some(index) = entries.iter().position(|b| b.path == path) {
                            entries.remove(index);
                        } else {
                            entries.push(Bookmark {
                                name: path
                                    .rsplit('/')
                                    .next()
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("/")
                                    .into(),
                                path,
                            });
                        }
                        self.save();
                    }
                }
                Action::EditorSave(id, force) => {
                    if self.busy(Target::Editor(id)) {
                        continue;
                    }
                    if let Some(editor) = self.editors.get_mut(&id) {
                        editor.status = "保存中…".into();
                        self.tasks.push(Running {
                            target: Target::Editor(id),
                            refresh_parent: None,
                            task: files::start(
                                editor.auth.clone(),
                                Operation::SaveText {
                                    file: editor.file.clone(),
                                    force,
                                },
                                ctx.clone(),
                            ),
                            description: "保存".into(),
                        });
                    }
                }
                Action::EditorReload(id) => {
                    if self.busy(Target::Editor(id)) {
                        continue;
                    }
                    if let Some(editor) = self.editors.get(&id) {
                        self.tasks.push(Running {
                            target: Target::Editor(id),
                            refresh_parent: None,
                            task: files::start(
                                editor.auth.clone(),
                                Operation::ReadText(editor.file.path.clone()),
                                ctx.clone(),
                            ),
                            description: "重新加载".into(),
                        });
                    }
                }
                Action::EditorClose(id) => {
                    self.editors.remove(&id);
                    self.tasks.retain(|t| t.target != Target::Editor(id));
                }
                Action::SaveSettings => {
                    if let Some(settings) = self.settings.take() {
                        if !settings.save_history {
                            for item in std::mem::take(&mut self.store.data.history) {
                                if let Err(e) = config::save_secret(&item.id, "") {
                                    self.notice = format!("无法清除历史凭据：{e:#}");
                                }
                            }
                        }
                        self.store.data.settings = settings;
                        fonts::load(ctx, &self.store.data.settings);
                        self.drag = crate::drag::Service::new(drag_cache(&self.store), ctx.clone());
                        self.save();
                    }
                }
                Action::SaveData => self.save(),
            }
        }
    }
    fn workspace_ui(&mut self, ctx: &egui::Context, wid: u64) {
        let settings = self
            .settings
            .as_ref()
            .unwrap_or(&self.store.data.settings)
            .clone();
        let palette = crate::theme::apply(ctx, settings.background);
        let profiles = connection::shell_profiles();
        if let Some(w) = self.workspaces.get(&wid) {
            let mut local = false;
            let mut window = false;
            let mut search = false;
            let mut next_tab = false;
            let mut previous_tab = false;
            let mut next_window = false;
            ctx.input_mut(|i| {
                local = consume_shortcut(i, settings.shortcuts.get("local"));
                window = consume_shortcut(i, settings.shortcuts.get("window"));
                search = consume_shortcut(i, settings.shortcuts.get("search"));
                previous_tab = consume_shortcut(i, settings.shortcuts.get("previous_tab"));
                next_tab = consume_shortcut(i, settings.shortcuts.get("next_tab"));
                next_window = consume_shortcut(i, settings.shortcuts.get("next_window"));
            });
            if local && let Some(shell) = default_shell(&settings) {
                self.actions.push(Action::Local(wid, shell));
            }
            if window {
                self.actions.push(Action::NewWindow);
            }
            if search && let Some(tab) = w.active[w.focused].and_then(|id| self.tabs.get_mut(&id)) {
                tab.terminal.search_open = !tab.terminal.search_open;
            }
            if next_tab || previous_tab {
                let group = w.focused;
                let ids: Vec<_> = self
                    .tabs
                    .values()
                    .filter(|t| t.workspace == wid && t.group == group)
                    .map(|t| t.id)
                    .collect();
                if !ids.is_empty() {
                    let current = ids
                        .iter()
                        .position(|id| Some(*id) == w.active[group])
                        .unwrap_or(0);
                    let index =
                        (current + if previous_tab { ids.len() - 1 } else { 1 }) % ids.len();
                    self.workspaces.get_mut(&wid).unwrap().active[group] = Some(ids[index]);
                    self.tabs
                        .get_mut(&ids[index])
                        .unwrap()
                        .terminal
                        .focus_requested = true;
                }
            }
            if next_window {
                let windows: Vec<_> = self.workspaces.keys().copied().collect();
                let index = windows.iter().position(|id| *id == wid).unwrap_or(0);
                let next = windows[(index + 1) % windows.len()];
                let viewport = if next == 0 {
                    ViewportId::ROOT
                } else {
                    ViewportId::from_hash_of(("workspace", next))
                };
                ctx.send_viewport_cmd_to(viewport, egui::ViewportCommand::Focus);
            }
        }
        egui::TopBottomPanel::top("toolbar")
            .exact_height(54.0)
            .frame(crate::theme::frame(
                palette.chrome,
                egui::Margin::symmetric(14, 10),
            ))
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 30.5;
                ui.spacing_mut().button_padding = Vec2::new(12.0, 6.0);
                ui.horizontal_centered(|ui| {
                    let bar = ui.max_rect();
                    let (logo, _) = ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::hover());
                    ui.painter().rect_filled(logo, 7.0, palette.surface);
                    ui.painter().text(
                        logo.center(),
                        egui::Align2::CENTER_CENTER,
                        "J›",
                        egui::FontId::monospace(15.0),
                        palette.accent,
                    );
                    ui.add_space(1.0);
                    ui.label(RichText::new("JayXTerm").strong());
                    // Reserve the same space on each side of the title for the tools.
                    let title_width = (bar.width() - 632.0).min(bar.width() / 3.0);
                    if title_width >= 100.0 {
                        let title = self
                            .active(wid)
                            .and_then(|id| self.tabs.get(&id))
                            .map(|t| t.name.as_str())
                            .unwrap_or("概览");
                        let size = Vec2::new(title_width, bar.height());
                        let mut center = ui.new_child(
                            egui::UiBuilder::new()
                                .max_rect(egui::Rect::from_center_size(bar.center(), size)),
                        );
                        center.add_sized(
                            size,
                            egui::Label::new(
                                RichText::new(title)
                                    .font(fonts::medium(13.))
                                    .color(palette.muted),
                            )
                            .truncate(),
                        );
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        ui.add_space(4.0);
                        if ui
                            .add_sized([63.5, 30.5], egui::Button::new("设置"))
                            .clicked()
                        {
                            self.settings = Some(self.store.data.settings.clone());
                        }
                        if let Some(w) = self.workspaces.get_mut(&wid) {
                            if ui
                                .add_sized(
                                    [90.0, 30.5],
                                    egui::Button::new("文件空间").selected(w.files),
                                )
                                .clicked()
                            {
                                w.files = !w.files;
                            }
                            ui.spacing_mut().button_padding.x = 18.75;
                            ui.menu_button("分屏", |ui| {
                                if ui
                                    .add_enabled(w.groups < 4, Icon::Plus.text_button("增加分屏"))
                                    .clicked()
                                {
                                    w.groups += 1;
                                    ui.close_menu();
                                }
                                if ui
                                    .add_enabled(
                                        w.groups > 1,
                                        Icon::Minus.text_button("合并末尾分屏"),
                                    )
                                    .clicked()
                                {
                                    w.groups -= 1;
                                    w.focused = w.focused.min(w.groups - 1);
                                    for tab in self
                                        .tabs
                                        .values_mut()
                                        .filter(|t| t.workspace == wid && t.group >= w.groups)
                                    {
                                        tab.group = 0;
                                    }
                                    ui.close_menu();
                                }
                            });
                        }
                        ui.spacing_mut().button_padding.x = 15.0;
                        ui.menu_button("工作台", |ui| {
                            ui.set_min_width(215.0);
                            let shortcut =
                                |key: &str| settings.shortcuts.get(key).map_or("", String::as_str);
                            if ui
                                .add(egui::Button::new("本地终端").shortcut_text(shortcut("local")))
                                .clicked()
                                && let Some(shell) = default_shell(&settings)
                            {
                                self.actions.push(Action::Local(wid, shell));
                                ui.close_menu();
                            }
                            ui.menu_button("选择 Shell", |ui| {
                                for (name, shell) in &profiles {
                                    if ui.button(name).clicked() {
                                        self.actions.push(Action::Local(wid, shell.clone()));
                                        ui.close_menu();
                                    }
                                }
                            });
                            ui.separator();
                            if ui
                                .add(egui::Button::new("新窗口").shortcut_text(shortcut("window")))
                                .clicked()
                            {
                                self.actions.push(Action::NewWindow);
                                ui.close_menu();
                            }
                            ui.menu_button("切换窗口", |ui| {
                                for window in self.workspaces.keys() {
                                    if ui
                                        .selectable_label(
                                            *window == wid,
                                            format!("窗口 {}", window + 1),
                                        )
                                        .clicked()
                                    {
                                        let viewport = if *window == 0 {
                                            ViewportId::ROOT
                                        } else {
                                            ViewportId::from_hash_of(("workspace", *window))
                                        };
                                        ctx.send_viewport_cmd_to(
                                            viewport,
                                            egui::ViewportCommand::Focus,
                                        );
                                        ui.close_menu();
                                    }
                                }
                            });
                            ui.separator();
                            ui.label(RichText::new("会话迁移").small().color(palette.muted));
                            if ui.button("导入会话…").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_title("OpenSSH / Xshell / JayXTerm sessions.json")
                                    .pick_file()
                                {
                                    match config::import(&path) {
                                        Ok(sessions) => self.import_preview = Some(sessions),
                                        Err(e) => self.notice = format!("{e:#}"),
                                    }
                                }
                                ui.close_menu();
                            }
                            if ui.button("导出 OpenSSH…").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .set_file_name("jayxterm-ssh.config")
                                    .save_file()
                                    && let Err(e) = config::export_openssh(
                                        &self.store.data.sessions,
                                    )
                                    .and_then(|text| config::atomic_write(&path, text.as_bytes()))
                                {
                                    self.notice = format!("{e:#}");
                                }
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("快捷密码本").clicked() {
                                self.vault_open = true;
                                ui.close_menu();
                            }
                        });
                    });
                });
            });
        self.status_bar(ctx, wid, palette);
        let divider = 5;
        let inset = 5.0;
        let gap = 3.0;
        let count = self.workspaces[&wid].groups;
        let width = ctx.screen_rect().width();
        let mut sidebar_limit = (width * 0.55).min(560.0);
        if count > 1 {
            // Leave room for both columns, including the tab and search controls.
            let min_split_width = 2.0 * (200.0 + inset) + gap + f32::from(divider);
            sidebar_limit = sidebar_limit.min(width - min_split_width);
        }
        self.sidebar(ctx, wid, &settings, palette, sidebar_limit);
        self.repair_active();
        egui::CentralPanel::default()
            .frame(theme::frame(
                palette.page,
                egui::Margin {
                    left: divider,
                    ..egui::Margin::ZERO
                },
            ))
            .show(ctx, |ui| {
                let mut area = ui.available_rect_before_wrap();
                if count > 1 || self.active(wid).is_some() {
                    area = area.shrink(inset);
                }
                let columns = if count == 1 { 1 } else { 2 };
                let width = if columns == 1 {
                    area.width()
                } else {
                    (area.width() - gap) / 2.0
                };
                let height = if count <= 2 {
                    area.height()
                } else {
                    (area.height() - gap) / 2.0
                };
                for group in 0..count {
                    let size = Vec2::new(
                        if count == 3 && group == 2 {
                            area.width()
                        } else {
                            width
                        },
                        height,
                    );
                    let min = area.min
                        + Vec2::new(
                            (group % columns) as f32 * (width + gap),
                            (group / columns) as f32 * (height + gap),
                        );
                    ui.scope_builder(
                        egui::UiBuilder::new()
                            .max_rect(egui::Rect::from_min_size(min, size))
                            .id_salt(group),
                        |ui| self.group_ui(ui, wid, group, &settings),
                    );
                }
            });
        self.dialogs(ctx, wid);
    }
    fn status_bar(&mut self, ctx: &egui::Context, wid: u64, palette: theme::Palette) {
        egui::TopBottomPanel::bottom("status")
            .exact_height(29.0)
            .frame(crate::theme::frame(
                palette.chrome,
                egui::Margin::symmetric(16, 0),
            ))
            .show(ctx, |ui| {
                ui.spacing_mut().interact_size.y = 20.0;
                ui.spacing_mut().button_padding = Vec2::new(6.0, 2.0);
                ui.spacing_mut().icon_width = 12.0;
                for style in [
                    egui::TextStyle::Body,
                    egui::TextStyle::Button,
                    egui::TextStyle::Small,
                ] {
                    ui.style_mut()
                        .text_styles
                        .insert(style, egui::FontId::proportional(10.0));
                }
                ui.horizontal_centered(|ui| {
                    if self.active(wid).is_none() {
                        ui.label(RichText::new("●  就绪").color(palette.muted));
                    }
                    if let Some(id) = self.active(wid)
                        && let Some(tab) = self.tabs.get_mut(&id)
                    {
                        let lamp = if tab.connected {
                            palette.success
                        } else {
                            palette.muted
                        };
                        ui.label(RichText::new("●").color(lamp));
                        ui.scope(|ui| {
                            ui.set_max_width(150.0);
                            let status = RichText::new(&tab.status).color(palette.muted);
                            ui.add(egui::Label::new(status).truncate())
                                .on_hover_text(&tab.status);
                        });
                        egui::ComboBox::from_id_salt("encoding")
                            .selected_text(tab.terminal.encoding.to_uppercase())
                            .width(99.0)
                            .show_ui(ui, |ui| {
                                for encoding in ["utf-8", "gbk", "gb2312"] {
                                    if ui
                                        .selectable_label(
                                            tab.terminal.encoding == encoding,
                                            encoding.to_uppercase(),
                                        )
                                        .clicked()
                                    {
                                        tab.terminal.set_encoding(encoding);
                                    }
                                }
                            });
                        if ui.button("查找").clicked() {
                            tab.terminal.search_open = !tab.terminal.search_open;
                        }
                        if !tab.terminal.notice.is_empty() {
                            ui.scope(|ui| {
                                ui.set_max_width((ui.available_width() - 320.0).max(40.0));
                                ui.add(egui::Label::new(&tab.terminal.notice).truncate())
                                    .on_hover_text(&tab.terminal.notice);
                            });
                        }
                    }
                    if !self.notice.is_empty() {
                        ui.separator();
                        ui.scope(|ui| {
                            ui.set_max_width((ui.available_width() - 230.0).max(40.0));
                            let message =
                                RichText::new(&self.notice).color(ui.visuals().warn_fg_color);
                            ui.add(egui::Label::new(message).truncate())
                                .on_hover_text(&self.notice);
                        });
                        if ui.add(Icon::Close.button("关闭提示")).clicked() {
                            self.notice.clear();
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.menu_button("帮助", |ui| {
                            ui.label("Vim 编码");
                            ui.monospace(concat!(
                                ":set encoding=utf-8\n",
                                ":set fileencodings=utf-8,gbk\n",
                                ":e ++enc=gbk 文件名"
                            ));
                            ui.separator();
                            ui.label("在底栏切换当前连接编码。SSH 当前目录可在文件面板同步。");
                        });
                        ui.label(RichText::new("xterm-256color").small().color(palette.muted));
                        if ui.button("密码本").clicked() {
                            self.vault_open = true;
                        }
                    });
                });
            });
    }
    fn group_ui(&mut self, ui: &mut egui::Ui, wid: u64, group: usize, settings: &Settings) {
        let palette = crate::theme::Palette::new(settings.background);
        let mut active = self.workspaces[&wid].active[group];
        let tab_ids: Vec<_> = self
            .tabs
            .values()
            .filter(|t| t.workspace == wid && t.group == group)
            .map(|t| t.id)
            .collect();
        let area = ui.available_rect_before_wrap();
        ui.set_clip_rect(ui.clip_rect().intersect(area));
        let tab_height = 31.0;
        if active.is_some() {
            ui.painter().rect_filled(area, 5.0, palette.terminal);
            let header = egui::Rect::from_min_size(area.min, Vec2::new(area.width(), tab_height));
            ui.painter().rect_filled(header, 0.0, palette.chrome);
        }
        let row_spacing = ui.spacing().item_spacing.y;
        ui.spacing_mut().item_spacing.y = 0.0;
        egui::ScrollArea::horizontal()
            .id_salt("tabs")
            .max_height(tab_height)
            .show(ui, |ui| {
                ui.spacing_mut().interact_size.y = tab_height;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    for id in &tab_ids {
                        let tab = &self.tabs[id];
                        let mut title = egui::text::LayoutJob::simple_singleline(
                            tab.name.clone(),
                            egui::FontId::proportional(12.0),
                            palette.ink,
                        );
                        let max_width = area.width().clamp(80.0, 220.0);
                        title.wrap = egui::text::TextWrapping::truncate_at_width(max_width - 58.0);
                        let title = ui.painter().layout_job(title);
                        let width = (title.size().x + 58.0).clamp(80.0, max_width);
                        let (rect, response) = ui.allocate_exact_size(
                            Vec2::new(width, tab_height),
                            egui::Sense::click_and_drag(),
                        );
                        if title.elided {
                            response.clone().on_hover_text(&tab.name);
                        }
                        let selected = active == Some(*id);
                        ui.painter().rect_filled(
                            rect,
                            0.0,
                            if selected || response.hovered() {
                                palette.hover
                            } else {
                                palette.chrome
                            },
                        );
                        ui.painter().circle_filled(
                            rect.left_center() + Vec2::new(13.0, -1.0),
                            4.0,
                            if tab.connected {
                                Color32::from_rgb(133, 194, 162)
                            } else {
                                Color32::from_rgb(222, 155, 142)
                            },
                        );
                        let label_rect = rect.shrink2(Vec2::new(24.0, 0.0));
                        let text_pos =
                            label_rect.left_center() - Vec2::new(0.0, title.size().y / 2.0 + 1.0);
                        ui.painter()
                            .with_clip_rect(label_rect)
                            .galley_with_override_text_color(
                                text_pos,
                                title,
                                if selected { palette.ink } else { palette.muted },
                            );
                        if selected && self.workspaces[&wid].focused == group {
                            ui.painter().line_segment(
                                [rect.left_bottom(), rect.right_bottom()],
                                egui::Stroke::new(2.0_f32, palette.accent),
                            );
                        }
                        let close_rect = egui::Rect::from_center_size(
                            rect.right_center() - Vec2::new(12.5, 1.0),
                            Vec2::splat(22.0),
                        );
                        let close = ui.interact(
                            close_rect,
                            ui.id().with(("tab-close", id)),
                            egui::Sense::click(),
                        );
                        if close.hovered() {
                            ui.painter().rect_filled(close_rect, 4.0, palette.surface);
                        }
                        Icon::Close.paint(ui, close_rect.center(), 14., palette.muted);
                        response.dnd_set_drag_payload(TabDrag(*id));
                        if response.clicked() {
                            active = Some(*id);
                        }
                        if response.double_clicked() && !tab.connected {
                            self.actions.push(Action::Reconnect(*id));
                        }
                        response.context_menu(|ui| {
                            if ui.button("重新连接").clicked() {
                                self.actions.push(Action::Reconnect(*id));
                                ui.close_menu();
                            }
                            if ui.button("复制会话及当前目录").clicked() {
                                self.actions.push(Action::Duplicate(*id));
                                ui.close_menu();
                            }
                            for (other, w) in &self.workspaces {
                                ui.menu_button(format!("移动到窗口 {}", other + 1), |ui| {
                                    for g in 0..w.groups {
                                        if ui.button(format!("分屏 {}", g + 1)).clicked() {
                                            self.actions.push(Action::Move(*id, *other, g));
                                            ui.close_menu();
                                        }
                                    }
                                });
                            }
                            if ui.button("关闭").clicked() {
                                self.actions.push(Action::Close(*id));
                                ui.close_menu();
                            }
                        });
                        if close.clicked() {
                            self.actions.push(Action::Close(*id));
                        }
                    }
                });
            });
        ui.spacing_mut().item_spacing.y = row_spacing;
        if active != self.workspaces[&wid].active[group] {
            let w = self.workspaces.get_mut(&wid).unwrap();
            w.active[group] = active;
            w.focused = group;
            if let Some(tab) = active.and_then(|id| self.tabs.get_mut(&id)) {
                tab.terminal.focus_requested = true;
            }
        }
        let files = self.workspaces[&wid].files;
        if let Some(id) = active {
            if files {
                self.file_panel(ui, id, false);
            } else if let Some(tab) = self.tabs.get_mut(&id) {
                if !tab.connected
                    && !tab.status.starts_with("连接")
                    && !tab.status.starts_with("启动")
                {
                    theme::action_row(ui, &tab.status, |ui| {
                        if ui.add(Icon::Refresh.text_button("重连")).clicked() {
                            self.actions.push(Action::Reconnect(id));
                        }
                    });
                }
                let labels = &self.store.data.passwords;
                let prompt = tab.terminal.password_prompt();
                if prompt != tab.password_menu.prompt {
                    tab.password_menu = PasswordMenu {
                        prompt: prompt.clone(),
                        ..PasswordMenu::default()
                    };
                }
                let mut choice = None;
                let suggestions = settings.quick_passwords
                    && prompt.is_some()
                    && !labels.is_empty()
                    && !tab.password_menu.dismissed
                    && !tab.terminal.term.mode().contains(TermMode::ALT_SCREEN);
                if suggestions && ui.memory(|m| m.has_focus(ui.id().with(("terminal", id)))) {
                    ui.input_mut(|i| {
                        if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                            tab.password_menu.dismissed = true;
                        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown) {
                            tab.password_menu.selected =
                                (tab.password_menu.selected + 1) % labels.len();
                        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp) {
                            tab.password_menu.selected =
                                (tab.password_menu.selected + labels.len() - 1) % labels.len();
                        } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Enter) {
                            choice = Some(tab.password_menu.selected % labels.len());
                        } else if i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::Text(_) | egui::Event::Paste(_) | egui::Event::Ime(_)
                            )
                        }) {
                            tab.password_menu.dismissed = true;
                        }
                    });
                }
                if tab.terminal.ui(ui, id, settings, &tab.connection.commands) {
                    self.workspaces.get_mut(&wid).unwrap().focused = group;
                }
                if suggestions && !tab.password_menu.dismissed {
                    let pos = tab.terminal.cursor_rect.right_bottom();
                    egui::Area::new(egui::Id::new(("password-suggestions", id)))
                        .fixed_pos(pos)
                        .order(egui::Order::Foreground)
                        .show(ui.ctx(), |ui| {
                            egui::Frame::popup(ui.style()).show(ui, |ui| {
                                ui.label("↑↓ 选择 · Enter 填入 · Esc 关闭");
                                for (index, label) in labels.iter().enumerate() {
                                    if ui
                                        .selectable_label(
                                            index == tab.password_menu.selected,
                                            &label.label,
                                        )
                                        .clicked()
                                    {
                                        choice = Some(index);
                                    }
                                }
                            });
                        });
                }
                if let Some(choice) = choice {
                    match config::secret(&labels[choice].id) {
                        Ok(password) if !password.is_empty() => {
                            let password = Zeroizing::new(password);
                            tab.terminal.input(&password, &tab.connection.commands);
                            tab.terminal.input("\r", &tab.connection.commands);
                            tab.terminal.focus_requested = true;
                            tab.password_menu.dismissed = true;
                        }
                        Ok(_) => self.notice = "系统凭据库中没有此密码，请重新保存".into(),
                        Err(e) => self.notice = format!("{e:#}"),
                    }
                }
            }
        } else {
            self.welcome(ui, wid, group, settings, area);
        }
        if let Some(payload) = egui::DragAndDrop::payload::<TabDrag>(ui.ctx())
            && ui.rect_contains_pointer(area)
        {
            ui.painter().rect_stroke(
                area,
                0.0,
                egui::Stroke::new(2.0_f32, Color32::LIGHT_BLUE),
                egui::StrokeKind::Inside,
            );
            if ui.input(|i| i.pointer.any_released()) {
                self.actions.push(Action::Move(payload.0, wid, group));
                egui::DragAndDrop::clear_payload(ui.ctx());
            }
        }
    }
    fn welcome(
        &mut self,
        ui: &mut egui::Ui,
        wid: u64,
        group: usize,
        settings: &Settings,
        area: egui::Rect,
    ) {
        let palette = theme::Palette::new(settings.background);
        let split = self.workspaces[&wid].groups > 1;
        let mut add = false;
        let mut local = false;
        if split {
            let width = (area.width() - 16.0).min(170.0);
            let rect = egui::Rect::from_center_size(area.center(), Vec2::new(width, 110.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.add_sized(
                    [width, 20.0],
                    egui::Label::new(
                        RichText::new("拖入标签可移动到此分屏")
                            .small()
                            .color(palette.muted),
                    )
                    .truncate(),
                );
                let size = Vec2::new(width, BUTTON_HEIGHT);
                add = theme::primary(ui, "添加服务器", palette, size, Some(Icon::Plus)).clicked();
                local = ui
                    .add_sized(size, egui::Button::new("打开本地终端"))
                    .clicked();
            });
        } else {
            let gutter = ((area.width() - 350.0) / 2.0).clamp(16.0, 50.0);
            let width = (area.width() - gutter * 2.0).min(740.0);
            let title_size = (width / 8.0).min(42.0);
            let button_height = 44.5;
            let height = 14.0 + 19.0 + 59.0 + 14.0 + 20.0 + 29.0 + button_height;
            let rect = egui::Rect::from_center_size(area.center(), Vec2::new(width, height));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                theme::text_line(
                    ui,
                    14.0,
                    RichText::new("YOUR SERVERS. ONE WORKSPACE.")
                        .size(10.0)
                        .extra_letter_spacing(2.0)
                        .color(palette.muted),
                );
                ui.add_space(19.0);
                theme::text_line(
                    ui,
                    59.0,
                    fonts::semibold("连接，开始工作。")
                        .size(title_size)
                        .extra_letter_spacing(-1.0)
                        .color(palette.ink),
                );
                ui.add_space(14.0);
                theme::text_line(
                    ui,
                    20.0,
                    RichText::new("终端与文件并肩，专注每一次远程操作。")
                        .size(14.0)
                        .color(palette.muted),
                );
                ui.add_space(29.0);
                ui.horizontal(|ui| {
                    ui.set_height(button_height);
                    ui.spacing_mut().button_padding = Vec2::new(8.0, 6.0);
                    let size = Vec2::new(170.0, button_height);
                    add = theme::primary(ui, "添加第一台服务器", palette, size, Some(Icon::Plus))
                        .clicked();
                    let local_width = ui.available_width().min(124.0);
                    local = ui
                        .add_sized(
                            [local_width, button_height],
                            egui::Button::new("打开本地终端"),
                        )
                        .clicked();
                });
            });
        }
        if add || local {
            self.workspaces.get_mut(&wid).unwrap().focused = group;
        }
        if add {
            self.actions.push(Action::Edit(
                wid,
                Session {
                    encoding: settings.default_encoding.clone(),
                    ..Session::default()
                },
            ));
        }
        if local && let Some(shell) = default_shell(settings) {
            self.actions.push(Action::Local(wid, shell));
        }
    }
    fn file_panel(&mut self, ui: &mut egui::Ui, id: u64, tree: bool) {
        let busy = self.busy(Target::Tab(id));
        let Some(tab) = self.tabs.get_mut(&id) else {
            return;
        };
        let Some(auth) = &tab.auth else {
            ui.label("本地终端没有 SFTP 面板");
            return;
        };
        let palette = theme::Palette::new(
            self.settings
                .as_ref()
                .unwrap_or(&self.store.data.settings)
                .background,
        );
        let list_spacing = ui.spacing().item_spacing;
        ui.spacing_mut().interact_size.y = 30.0;
        ui.spacing_mut().button_padding = Vec2::new(5.0, 6.0);
        ui.spacing_mut().item_spacing = Vec2::splat(4.0);
        let area = ui.available_rect_before_wrap();
        let mut requested = None;
        let path_id = ui.id().with(("file-path", id));
        let quick_id = ui.make_persistent_id(("quick-access", id));
        let quick_open = ui.memory(|m| m.is_popup_open(quick_id));
        let keyboard = ui.rect_contains_pointer(area) || ui.memory(|m| m.has_focus(path_id));
        let (mut back, mut forward, mut up, mut refresh, mut edit_path) =
            (false, false, false, false, false);
        if keyboard && !busy && !quick_open {
            ui.input_mut(|i| {
                back = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowLeft);
                forward = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowRight);
                up = i.consume_key(egui::Modifiers::ALT, egui::Key::ArrowUp);
                refresh = i.consume_key(egui::Modifiers::NONE, egui::Key::F5);
                edit_path = i.consume_key(egui::Modifiers::CTRL, egui::Key::L);
                if tab.path_editing && i.key_pressed(egui::Key::Escape) {
                    tab.path_editing = false;
                }
            });
        }
        if edit_path {
            tab.path_editing = true;
        }
        let mut sync_directory = false;
        ui.horizontal_wrapped(|ui| {
            if tree {
                let size = Vec2::new(ui.available_width() - 46., 28.);
                let (mut rect, response) = ui.allocate_exact_size(size, egui::Sense::hover());
                ui.painter().circle_filled(
                    rect.left_center() + Vec2::new(6., 0.),
                    3.,
                    palette.success,
                );
                rect.min.x += 15.;
                let protocol = ui.painter().text(
                    rect.right_center(),
                    egui::Align2::RIGHT_CENTER,
                    "SFTP",
                    egui::FontId::proportional(11.),
                    palette.muted,
                );
                rect.max.x = protocol.left() - 5.;
                sidebar::text(ui, rect, &tab.name, fonts::medium(12.), palette.ink);
                response.on_hover_text(&tab.name);
            }
            if !tree || !busy {
                ui.add_enabled_ui(!busy && tab.connected, |ui| {
                    ui.spacing_mut().button_padding.x = if tree { 19. } else { 22. };
                    let upload = ui.menu_button(if tree { "" } else { "上传" }, |ui| {
                        ui.spacing_mut().button_padding.x = 7.;
                        let sources = if ui.button("上传文件…").clicked() {
                            ui.close_menu();
                            rfd::FileDialog::new().pick_files()
                        } else if ui.button("上传目录…").clicked() {
                            ui.close_menu();
                            rfd::FileDialog::new().pick_folder().map(|dir| vec![dir])
                        } else {
                            None
                        };
                        if let Some(sources) = sources {
                            requested = Some(Operation::Upload {
                                sources,
                                destination: tab.path.clone(),
                            });
                        }
                        if tree {
                            ui.separator();
                            if ui.button("新建目录").clicked() {
                                self.actions.push(Action::NewDirectory(id));
                                ui.close_menu();
                            }
                            if ui.button("同步 SSH 目录").clicked() {
                                sync_directory = true;
                                ui.close_menu();
                            }
                        }
                    });
                    let rect = upload.response.rect;
                    if tree {
                        upload
                            .response
                            .on_hover_text("上传、新建目录或同步 SSH 目录");
                    }
                    let color = ui.visuals().text_color();
                    Icon::Upload.paint(ui, rect.left_center() + Vec2::new(12., 0.), 16., color);
                    Icon::ChevronDown.paint(
                        ui,
                        rect.right_center() - Vec2::new(11., 0.),
                        14.,
                        color,
                    );
                });
            }
            if !tree
                && ui
                    .add_enabled(!busy, egui::Button::new("新建目录"))
                    .clicked()
            {
                self.actions.push(Action::NewDirectory(id));
            }
            if sync_directory || (!tree && ui.button("SSH 目录").clicked()) {
                if let Some(path) = tab.terminal.directory() {
                    requested = Some(Operation::Locate(path.into()));
                } else if tab.terminal.term.mode().contains(TermMode::ALT_SCREEN) {
                    self.notice = "请先退出全屏程序，再同步 Shell 目录".into();
                } else {
                    self.directory_query = Some(id);
                }
            }
            if busy && ui.button("取消").clicked() {
                for t in self.tasks.iter().filter(|t| t.target == Target::Tab(id)) {
                    t.task.cancel.store(true, Ordering::Release);
                }
            }
        });
        if !tree && !tab.transfer.is_empty() {
            ui.add(egui::Label::new(RichText::new(&tab.transfer).small()).truncate())
                .on_hover_text(&tab.transfer);
        }
        let star = ui
            .horizontal(|ui| {
                let control = Vec2::splat(30.0);
                let path_width =
                    ui.available_width() - 2.0 * (control.x + ui.spacing().item_spacing.x);
                if tab.path_editing {
                    let response = ui.add_sized(
                        [path_width, control.y],
                        theme::singleline(ui, &mut tab.path_input, 12.0, control.y, 8).id(path_id),
                    );
                    if edit_path {
                        response.request_focus();
                    }
                    if ui
                        .add_sized(control, Icon::Enter.button("打开目录"))
                        .clicked()
                        || (response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        requested = Some(Operation::Locate(tab.path_input.clone()));
                        tab.path_editing = false;
                    }
                } else if tree {
                    let size = Vec2::new(
                        path_width + control.x + ui.spacing().item_spacing.x,
                        control.y,
                    );
                    let (rect, path) = ui.allocate_exact_size(size, egui::Sense::click());
                    ui.painter().rect_filled(rect, 5., palette.terminal);
                    let inner = rect.shrink2(Vec2::new(7., 0.));
                    let label = ui.painter().layout_no_wrap(
                        tab.path.clone(),
                        egui::FontId::monospace(12.),
                        palette.ink,
                    );
                    let offset = Vec2::new(
                        (inner.width() - label.size().x).min(0.),
                        -label.size().y / 2.,
                    );
                    ui.painter().with_clip_rect(inner).galley(
                        inner.left_center() + offset,
                        label,
                        palette.ink,
                    );
                    if path
                        .on_hover_cursor(egui::CursorIcon::Text)
                        .on_hover_text(format!("{}\n点击编辑路径 Ctrl+L", tab.path))
                        .clicked()
                    {
                        tab.path_input = tab.path.clone();
                        tab.path_editing = true;
                        ui.memory_mut(|m| m.request_focus(path_id));
                    }
                } else {
                    egui::ScrollArea::horizontal()
                        .id_salt(("breadcrumbs", id))
                        .max_width(path_width)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                if ui.small_button("/").clicked() {
                                    requested = Some(Operation::List("/".into()));
                                }
                                let mut path = String::new();
                                for part in tab.path.split('/').filter(|p| !p.is_empty()) {
                                    path.push('/');
                                    path.push_str(part);
                                    if ui.small_button(part).clicked() {
                                        requested = Some(Operation::List(path.clone()));
                                    }
                                    ui.label("/");
                                }
                            });
                        });
                    if ui
                        .add_sized(control, Icon::Edit.button("编辑路径 Ctrl+L"))
                        .clicked()
                    {
                        tab.path_editing = true;
                    }
                }
                ui.add_sized(control, Icon::Star.toggle("快速访问", quick_open))
            })
            .inner;
        if star.clicked() {
            ui.memory_mut(|m| m.toggle_popup(quick_id));
        }
        // Anchor the popup to the right end of the path bar, even in a wide split.
        let mut anchor = star.rect;
        anchor.set_left((anchor.right() - 272.0).max(area.left()));
        let screen = ui.ctx().screen_rect();
        let above = anchor.top() - screen.top();
        let below = screen.bottom() - anchor.bottom();
        let side = if below >= above {
            egui::AboveOrBelow::Below
        } else {
            egui::AboveOrBelow::Above
        };
        let bookmarks = self.store.data.bookmarks.get_mut(&auth.session.id);
        let pinned = bookmarks
            .as_ref()
            .is_some_and(|items| items.iter().any(|b| b.path == tab.path));
        if let Some(path) = egui::popup::popup_above_or_below_widget(
            ui,
            quick_id,
            &star.with_new_rect(anchor),
            side,
            egui::popup::PopupCloseBehavior::CloseOnClickOutside,
            |ui| {
                let margin = egui::Frame::popup(ui.style()).total_margin().sum().y;
                ui.set_max_height(above.max(below) - margin);
                quick_access_menu(ui, bookmarks, &mut self.actions)
            },
        )
        .flatten()
        {
            ui.memory_mut(|m| m.close_popup());
            tab.path_editing = false;
            requested = Some(Operation::Locate(path));
        }
        ui.horizontal(|ui| {
            if tree {
                ui.spacing_mut().interact_size.y = 22.;
                ui.spacing_mut().button_padding = Vec2::new(2., 3.);
                ui.spacing_mut().item_spacing.x = 3.;
            }
            if ui
                .add_enabled(
                    !busy && tab.history_index > 0,
                    Icon::Back.button("后退 Alt+←"),
                )
                .clicked()
                || (back && tab.history_index > 0)
            {
                let index = tab.history_index - 1;
                tab.navigating = Some(index);
                requested = Some(Operation::List(tab.history[index].clone()));
            }
            if ui
                .add_enabled(
                    !busy && tab.history_index + 1 < tab.history.len(),
                    Icon::Forward.button("前进 Alt+→"),
                )
                .clicked()
                || (forward && tab.history_index + 1 < tab.history.len())
            {
                let index = tab.history_index + 1;
                tab.navigating = Some(index);
                requested = Some(Operation::List(tab.history[index].clone()));
            }
            if ui.add(Icon::Up.button("上一级 Alt+↑")).clicked() || up {
                requested = Some(Operation::List(files::parent(&tab.path)));
            }
            if tree && ui.add(Icon::Home.button("主目录")).clicked() {
                requested = Some(Operation::Locate(".".into()));
            }
            if ui.add(Icon::Refresh.button("刷新 F5")).clicked() || refresh {
                requested = Some(Operation::List(tab.path.clone()));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let label = if pinned { "已固定" } else { "固定" };
                if ui
                    .add_enabled(
                        tab.path.starts_with('/'),
                        egui::Button::new(label).selected(pinned),
                    )
                    .on_hover_text(if pinned {
                        "取消固定当前目录"
                    } else {
                        "固定当前目录到快速访问"
                    })
                    .clicked()
                {
                    self.actions.push(Action::ToggleBookmark(id));
                }
            });
        });
        ui.spacing_mut().item_spacing = if tree {
            Vec2::new(2., 0.)
        } else {
            list_spacing
        };
        ui.spacing_mut().button_padding.x = if tree { 3. } else { 9. };
        if tree {
            ui.spacing_mut().interact_size.y = sidebar::ROW;
            ui.add_space(4.);
            ui.separator();
        }
        let destination = tab.path.clone();
        let mut toggle = None;
        let mut select_file = None;
        let mut scroll = egui::ScrollArea::vertical().id_salt(("files", id));
        if tree {
            // The tree touches the header and footer rules. egui normally
            // paints a few extra pixels outside a scroll area's viewport.
            ui.visuals_mut().clip_rect_margin = 0.0;
            scroll = scroll
                .auto_shrink([false, false])
                .max_height(ui.available_height() - 30.);
        }
        let entries = tab.tree.rows(&tab.path, tree);
        let row_height = ui.spacing().interact_size.y;
        scroll.show_rows(ui, row_height, entries.len(), |ui, visible| {
            if entries.is_empty() && !busy {
                ui.label(RichText::new("空目录").color(palette.muted));
            }
            let row_size = Vec2::new(ui.available_width(), row_height);
            if tree && tab.tree.reveal {
                let index = entries
                    .iter()
                    .position(|(entry, _)| entry.path == tab.path)
                    .unwrap_or(0);
                let y = (index as f32 - visible.start as f32) * row_height;
                let top = ui.max_rect().min + Vec2::new(0., y);
                ui.scroll_to_rect(egui::Rect::from_min_size(top, row_size), None);
            }
            for &(entry, depth) in &entries[visible] {
                // Lay out the controls first so a long name cannot push download out of view.
                ui.allocate_ui_with_layout(
                    row_size,
                    egui::Layout::right_to_left(egui::Align::Center),
                    |ui| {
                        if let Some(drag) = &self.drag {
                            let (rect, response) =
                                ui.allocate_exact_size(Vec2::new(20., 22.), egui::Sense::drag());
                            Icon::Grip.paint(ui, rect.center(), 16., ui.visuals().text_color());
                            let response = response
                                .on_hover_cursor(egui::CursorIcon::Grab)
                                .on_hover_text("按住并拖到桌面或资源管理器");
                            if response.drag_started()
                                && let Err(e) = drag.start(auth.clone(), entry.path.clone())
                            {
                                self.notice = format!("{e:#}");
                            }
                        }
                        let download = ui
                            .add(Icon::Download.button(if entry.directory {
                                "下载整个目录"
                            } else {
                                "下载文件"
                            }))
                            .on_hover_cursor(egui::CursorIcon::PointingHand);
                        if download.hovered() {
                            ui.painter().rect_stroke(
                                download.rect,
                                ui.visuals().widgets.hovered.corner_radius,
                                ui.visuals().selection.stroke,
                                egui::StrokeKind::Inside,
                            );
                        }
                        if download.clicked() {
                            let path = if entry.directory {
                                rfd::FileDialog::new()
                                    .pick_folder()
                                    .map(|p| p.join(&entry.name))
                            } else {
                                rfd::FileDialog::new()
                                    .set_file_name(&entry.name)
                                    .save_file()
                            };
                            if let Some(destination) = path {
                                requested = Some(Operation::Download {
                                    source: entry.path.clone(),
                                    destination,
                                });
                            }
                        }
                        if !tree && !entry.directory {
                            ui.label(
                                RichText::new(entry.size.to_string())
                                    .small()
                                    .color(palette.muted),
                            );
                        }
                        let response = if tree {
                            let selected =
                                tab.tree.selected.as_ref().unwrap_or(&tab.path) == &entry.path;
                            let (label, clicked) = sidebar::file_label(
                                ui,
                                entry,
                                depth,
                                selected,
                                tab.tree.expanded(&entry.path),
                                palette,
                            );
                            if clicked {
                                toggle = Some(entry.path.clone());
                            }
                            label
                        } else {
                            ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                let icon = if entry.symlink {
                                    Icon::Link
                                } else if entry.directory {
                                    Icon::Folder
                                } else {
                                    Icon::File
                                };
                                icon.with_text(ui, &entry.name, |ui, text| {
                                    ui.add(
                                        egui::Label::new(text).sense(egui::Sense::click_and_drag()),
                                    )
                                })
                            })
                            .inner
                        };
                        response.dnd_set_drag_payload(RemoteDrag {
                            tab: id,
                            path: entry.path.clone(),
                            name: entry.name.clone(),
                        });
                        if tree && response.clicked() && !entry.directory {
                            select_file = Some(entry.path.clone());
                        }
                        if response.double_clicked()
                            || (tree && entry.directory && response.clicked())
                        {
                            requested = Some(if entry.directory {
                                Operation::List(entry.path.clone())
                            } else {
                                Operation::ReadText(entry.path.clone())
                            });
                        }
                        response.context_menu(|ui| {
                            if ui
                                .button(if entry.directory {
                                    "打开目录"
                                } else {
                                    "编辑文本"
                                })
                                .clicked()
                            {
                                requested = Some(if entry.directory {
                                    Operation::List(entry.path.clone())
                                } else {
                                    Operation::ReadText(entry.path.clone())
                                });
                                ui.close_menu();
                            }
                            if ui.button("复制路径").clicked() {
                                ui.ctx().copy_text(entry.path.clone());
                                ui.close_menu();
                            }
                            if entry.directory
                                && (entry.path == tab.path
                                    || tab
                                        .path
                                        .strip_prefix(&entry.path)
                                        .is_some_and(|rest| rest.starts_with('/')))
                            {
                                return;
                            }
                            if ui.button("重命名").clicked() {
                                self.actions.push(Action::Rename(id, entry.path.clone()));
                                ui.close_menu();
                            }
                            if ui.button("删除…").clicked() {
                                self.actions.push(Action::Delete(id, entry.path.clone()));
                                ui.close_menu();
                            }
                        });
                    },
                );
            }
        });
        if tree {
            tab.tree.reveal = false;
            if select_file.is_some() {
                tab.tree.selected = select_file;
            }
            if let Some(path) = toggle {
                requested = tab.tree.toggle(&path);
            }
            let info = if tab.transfer.is_empty() {
                tab.tree
                    .selected
                    .as_deref()
                    .unwrap_or("点箭头展开 · 点目录名定位")
            } else {
                &tab.transfer
            };
            ui.add_space(1.);
            sidebar::footer(ui, info, palette);
        }
        if ui.rect_contains_pointer(area) {
            let dropped: Vec<_> = ui.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .filter_map(|f| f.path.clone())
                    .collect()
            });
            if !dropped.is_empty() {
                requested = Some(Operation::Upload {
                    sources: dropped,
                    destination: destination.clone(),
                });
            }
            if let Some(payload) = egui::DragAndDrop::payload::<RemoteDrag>(ui.ctx())
                && ui.input(|i| i.pointer.any_released())
            {
                if let Some(source_auth) = self.tabs.get(&payload.tab).and_then(|t| t.auth.clone())
                    && let Ok(path) = files::join(&destination, &payload.name)
                    && (payload.tab != id || path != payload.path)
                {
                    requested = Some(Operation::Relay {
                        source_auth,
                        source: payload.path.clone(),
                        destination: path,
                    });
                }
                egui::DragAndDrop::clear_payload(ui.ctx());
            }
        }
        if let Some(operation) = requested {
            self.actions.push(Action::Files(id, operation));
        }
    }
    fn dialogs(&mut self, ctx: &egui::Context, wid: u64) {
        self.session_dialog(ctx, wid);
        if let Some(id) = self.directory_query {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("同步 SSH 当前目录").collapsible(false).show(ctx, |ui| {
                ui.label("当前 Shell 尚未报告目录。确认后会在当前终端执行目录报告命令，请确认 Shell 正在等待新命令。");
                ui.horizontal(|ui| { confirm = ui.button("执行目录查询").clicked(); cancel = ui.button("取消").clicked(); });
            });
            if confirm
                && let Some(tab) = self.tabs.get_mut(&id)
                && !tab.terminal.term.mode().contains(TermMode::ALT_SCREEN)
            {
                tab.await_directory = true;
                tab.terminal.input(
                    "printf '\\033]7;file://host%s\\007' \"$PWD\"\r",
                    &tab.connection.commands,
                );
            }
            if confirm || cancel {
                self.directory_query = None;
            }
        }
        if let Some(trust) = self.trust.first() {
            let mut answer = None;
            egui::Window::new(if trust.previous.is_some() {
                "服务器指纹已变化"
            } else {
                "确认服务器指纹"
            })
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                if let Some(tab) = self.tabs.get(&trust.tab) {
                    ui.label(&tab.name);
                }
                if let Some(previous) = &trust.previous {
                    ui.colored_label(
                        ui.visuals().error_fg_color,
                        "与以前记录的密钥不同，请向服务器管理员核对。",
                    );
                    ui.monospace(previous);
                }
                ui.label("服务器当前指纹：");
                ui.monospace(&trust.fingerprint);
                ui.horizontal(|ui| {
                    if ui.button("拒绝连接").clicked() {
                        answer = Some(false);
                    }
                    if ui.button("信任此指纹并连接").clicked() {
                        answer = Some(true);
                    }
                });
            });
            if let Some(accepted) = answer {
                let trust = self.trust.remove(0);
                if accepted {
                    if let Some(auth) = self.tabs.get(&trust.tab).and_then(|t| t.auth.as_ref()) {
                        self.store
                            .data
                            .hosts
                            .insert(auth.session.endpoint(), trust.fingerprint);
                        self.save();
                    } else if let Some((id, session, _)) = &self.probe
                        && *id == trust.tab
                    {
                        self.store
                            .data
                            .hosts
                            .insert(session.endpoint(), trust.fingerprint);
                        self.save();
                    }
                }
                let _ = trust.answer.send(accepted);
            }
        }
        if self.settings.is_some() {
            self.settings_dialog(ctx);
        }
        if self.vault_open {
            self.vault_dialog(ctx, wid);
        }
        if let Some(sessions) = &mut self.import_preview {
            let mut import = false;
            let mut cancel = false;
            egui::Window::new("导入预览")
                .default_width(580.0)
                .default_height(510.0)
                .show(ctx, |ui| {
                    ui.label("旧版加密密码需要重新输入；不会覆盖旧版配置。");
                    ui.horizontal_wrapped(|ui| {
                        ui.label("主机 / 端口 / 用户重复时：");
                        ui.selectable_value(&mut self.import_duplicates, 0, "跳过");
                        ui.selectable_value(&mut self.import_duplicates, 1, "更新名称与分组");
                        ui.selectable_value(&mut self.import_duplicates, 2, "保留两条");
                    });
                    // egui caps the window body at the screen height minus the
                    // title bar. Reserve the frame and actions before the list.
                    let footer = BUTTON_HEIGHT + ui.spacing().item_spacing.y;
                    let frame = egui::Frame::window(ui.style()).total_margin().sum().y;
                    let list_height = ui.available_height() - frame - footer;
                    egui::ScrollArea::vertical()
                        .max_height(list_height.clamp(64.0, 350.0))
                        .show(ui, |ui| {
                            for s in sessions.iter() {
                                ui.label(format!(
                                    "{} · {}@{}:{}",
                                    s.name, s.username, s.host, s.port
                                ));
                            }
                        });
                    ui.horizontal(|ui| {
                        import = ui.button("确认导入").clicked();
                        cancel = ui.button("取消").clicked();
                    });
                });
            if import {
                let sessions = self.import_preview.take().unwrap();
                let count = self.store.merge_sessions(sessions, self.import_duplicates);
                self.notice = format!("已导入 {count} 个会话");
                self.save();
            }
            if cancel {
                self.import_preview = None;
            }
        }
        if let Some((id, path)) = self.confirm_delete.clone() {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new("删除远端文件")
                .collapsible(false)
                .show(ctx, |ui| {
                    if let Some(tab) = self.tabs.get(&id) {
                        ui.label(&tab.name);
                    }
                    ui.monospace(&path);
                    ui.label("目录将递归删除，无法撤销。");
                    ui.horizontal(|ui| {
                        cancel = ui.button("取消").clicked();
                        confirm = ui.button("确认删除").clicked();
                    });
                });
            if confirm {
                self.actions
                    .push(Action::Files(id, Operation::Delete(path)));
            }
            if cancel || confirm {
                self.confirm_delete = None;
            }
        }
        if let Some((id, source, name)) = &mut self.path_prompt {
            let mut confirm = false;
            let mut cancel = false;
            egui::Window::new(if source.is_empty() {
                "新建目录"
            } else {
                "重命名"
            })
            .show(ctx, |ui| {
                ui.add(theme::field(ui, name));
                ui.horizontal(|ui| {
                    confirm = ui.button("确定").clicked();
                    cancel = ui.button("取消").clicked();
                });
            });
            if confirm && let Some(tab) = self.tabs.get(id) {
                let parent = if source.is_empty() {
                    tab.path.clone()
                } else {
                    files::parent(source)
                };
                match files::join(&parent, name) {
                    Ok(destination) => self.actions.push(Action::Files(
                        *id,
                        if source.is_empty() {
                            Operation::Mkdir(destination)
                        } else {
                            Operation::Rename {
                                source: source.clone(),
                                destination,
                            }
                        },
                    )),
                    Err(e) => self.notice = e.to_string(),
                }
            }
            if cancel || confirm {
                self.path_prompt = None;
            }
        }
    }
    fn session_dialog(&mut self, ctx: &egui::Context, wid: u64) {
        let Some(form) = &mut self.form else {
            return;
        };
        if form.workspace != wid {
            return;
        }
        let mut save = false;
        let mut connect = false;
        let mut cancel = false;
        let mut generate = None;
        let mut test = false;
        let title = if form.connect_only {
            "连接认证"
        } else {
            "SSH 会话"
        };
        let palette = crate::theme::Palette::new(self.store.data.settings.background);
        let padding = egui::Margin {
            bottom: 40,
            ..egui::Margin::same(28)
        };
        theme::dialog(ctx, title, Vec2::new(540.0, 782.0), padding).show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            if !form.connect_only {
                theme::text_line(
                    ui,
                    14.0,
                    RichText::new("CONNECTION")
                        .size(10.0)
                        .extra_letter_spacing(2.0)
                        .color(palette.muted),
                );
                ui.add_space(9.0);
            }
            theme::text_line(ui, 32.5, fonts::semibold(title).size(23.0));
            if !form.connect_only {
                ui.add_space(9.0);
                theme::text_line(
                    ui,
                    19.0,
                    RichText::new("配置一次，下次直接连接。")
                        .size(12.0)
                        .color(palette.muted),
                );
            }
            ui.add_space(26.0);
            if let Some((kind, message)) = &form.message {
                let color = match kind {
                    MessageKind::Pending => palette.muted,
                    MessageKind::Success => palette.success,
                    MessageKind::Error => ui.visuals().error_fg_color,
                };
                egui::ScrollArea::vertical()
                    .id_salt("session-status")
                    .max_height(60.0)
                    .show(ui, |ui| {
                        ui.colored_label(color, message);
                    });
            }
            let footer_gap = 24.0;
            let body_height = ui.available_height() - BUTTON_HEIGHT - footer_gap;
            egui::ScrollArea::vertical()
                .id_salt("session-body")
                .auto_shrink([false, form.connect_only])
                .max_height(body_height)
                .show(ui, |ui| {
                    ui.spacing_mut().interact_size.y = FIELD_HEIGHT;
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.spacing_mut().icon_width = 13.0;
                    ui.style_mut().drag_value_text_style = egui::TextStyle::Small;
                    let field_font = egui::FontId::proportional(11.0);
                    let line_height = ui
                        .fonts(|fonts| fonts.row_height(&field_font))
                        .max(ui.spacing().icon_width);
                    ui.spacing_mut().button_padding =
                        Vec2::new(12.0, ((FIELD_HEIGHT - line_height) / 2.0).max(0.0));
                    ui.style_mut()
                        .text_styles
                        .insert(egui::TextStyle::Button, field_font);

                    let label = |ui: &mut egui::Ui, text: &str| {
                        theme::text_line(
                            ui,
                            15.0,
                            RichText::new(text).small().color(palette.muted),
                        );
                        ui.add_space(7.0);
                    };
                    let hint = |text: &str| RichText::new(text).color(palette.muted);
                    let s = &mut form.session;
                    if !form.connect_only {
                        label(ui, "会话名称（选填）");
                        ui.add(
                            theme::session_field(ui, &mut s.name)
                                .hint_text(hint("留空则使用主机:端口 · 用户名")),
                        );
                        ui.add_space(14.0);
                        let port_width = 90.0;
                        let gap = ui.spacing().item_spacing.x;
                        let host_width = ui.available_width() - port_width - gap;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(host_width);
                                label(ui, "主机地址");
                                ui.add(
                                    theme::session_field(ui, &mut s.host)
                                        .hint_text(hint("192.168.1.10")),
                                );
                            });
                            ui.vertical(|ui| {
                                ui.set_width(port_width);
                                label(ui, "端口");

                                ui.add_sized(
                                    [port_width, FIELD_HEIGHT],
                                    egui::DragValue::new(&mut s.port).range(1..=65535),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        let half_width = (ui.available_width() - gap) / 2.0;
                        ui.horizontal_top(|ui| {
                            ui.vertical(|ui| {
                                ui.set_width(half_width);
                                label(ui, "用户名");
                                ui.add(theme::session_field(ui, &mut s.username));
                            });
                            ui.vertical(|ui| {
                                ui.set_width(half_width);
                                label(ui, "分组");
                                ui.add(
                                    theme::session_field(ui, &mut s.group)
                                        .hint_text(hint("例如：开发环境/应用服务")),
                                );
                            });
                        });
                        ui.add_space(14.0);
                        label(ui, "认证方式");
                        egui::ComboBox::from_id_salt("auth")
                            .width(ui.available_width())
                            .selected_text(match s.auth_type.as_str() {
                                "key" => "SSH 私钥",
                                "agent" => "SSH Agent",
                                _ => "密码",
                            })
                            .show_ui(ui, |ui| {
                                ui.selectable_value(&mut s.auth_type, "password".into(), "密码");
                                ui.selectable_value(&mut s.auth_type, "key".into(), "私钥");
                                ui.selectable_value(&mut s.auth_type, "agent".into(), "SSH Agent");
                            });
                    } else {
                        ui.label(format!("{}@{}:{}", s.username, s.host, s.port));
                    }
                    if s.auth_type == "key" {
                        ui.add_space(14.0);
                        label(ui, "私钥文件");
                        ui.horizontal(|ui| {
                            let choose_width = 72.0;
                            let path_width =
                                ui.available_width() - ui.spacing().item_spacing.x - choose_width;
                            ui.add_sized(
                                [path_width, FIELD_HEIGHT],
                                theme::session_field(ui, &mut s.private_key_path),
                            );
                            if ui
                                .add_sized([choose_width, FIELD_HEIGHT], egui::Button::new("选择…"))
                                .clicked()
                                && let Some(path) = rfd::FileDialog::new().pick_file()
                            {
                                s.private_key_path = path.to_string_lossy().into_owned();
                            }
                        });
                        ui.add_space(8.0);
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(
                                    self.key_generation.is_none(),
                                    egui::Button::new("生成 Ed25519…"),
                                )
                                .clicked()
                            {
                                generate = Some(false);
                            }
                            if ui
                                .add_enabled(
                                    self.key_generation.is_none(),
                                    egui::Button::new("生成 RSA 4096…"),
                                )
                                .clicked()
                            {
                                generate = Some(true);
                            }
                            if ui.button("复制公钥").clicked() {
                                match crate::keys::public_key(
                                    Path::new(&s.private_key_path),
                                    &form.password,
                                ) {
                                    Ok(public) => ui.ctx().copy_text(public),
                                    Err(e) => {
                                        form.message = Some((MessageKind::Error, format!("{e:#}")))
                                    }
                                }
                            }
                        });
                    }
                    if s.auth_type != "agent" {
                        ui.add_space(14.0);
                        label(
                            ui,
                            if s.auth_type == "key" {
                                "私钥保护口令"
                            } else {
                                "密码"
                            },
                        );
                        ui.add(
                            theme::session_field(ui, &mut form.password)
                                .password(!form.show_password)
                                .hint_text(hint("编辑时留空保留已保存的凭据")),
                        );
                        ui.add_space(14.0);
                        label(ui, "历史密码");
                        egui::ComboBox::from_id_salt("session-password")
                            .width(ui.available_width())
                            .selected_text("选择快捷密码 / 历史密码")
                            .show_ui(ui, |ui| {
                                for item in self
                                    .store
                                    .data
                                    .passwords
                                    .iter()
                                    .chain(&self.store.data.history)
                                {
                                    if ui.selectable_label(false, &item.label).clicked() {
                                        match config::secret(&item.id) {
                                            Ok(password) => {
                                                form.password = Zeroizing::new(password)
                                            }
                                            Err(e) => {
                                                form.message =
                                                    Some((MessageKind::Error, format!("{e:#}")))
                                            }
                                        }
                                        ui.close_menu();
                                    }
                                }
                            });
                        ui.add_space(14.0);
                        ui.scope(|ui| {
                            ui.spacing_mut().button_padding.y = 0.0;
                            ui.spacing_mut().interact_size.y = 15.0;
                            ui.horizontal(|ui| {
                                ui.checkbox(&mut form.show_password, RichText::new("显示").small());
                                ui.checkbox(
                                    &mut s.remember,
                                    RichText::new("保存在系统凭据库").small(),
                                );
                            });
                        });
                    }
                    if !form.connect_only {
                        ui.add_space(14.0);
                        label(ui, "终端编码");
                        egui::ComboBox::from_id_salt("session-encoding")
                            .width(ui.available_width())
                            .selected_text(s.encoding.to_uppercase())
                            .show_ui(ui, |ui| {
                                for e in ["utf-8", "gbk", "gb2312"] {
                                    ui.selectable_value(
                                        &mut s.encoding,
                                        e.into(),
                                        e.to_uppercase(),
                                    );
                                }
                            });
                    }
                });
            ui.add_space(footer_gap);
            theme::dialog_actions(ui, |ui| {
                let action = if form.connect_only {
                    "连接"
                } else {
                    "保存并连接"
                };
                let width = if form.connect_only { 53.0 } else { 92.5 };
                connect =
                    theme::primary(ui, action, palette, Vec2::new(width, BUTTON_HEIGHT), None)
                        .clicked();
                if !form.connect_only {
                    save = ui
                        .add_sized([79.0, BUTTON_HEIGHT], egui::Button::new("保存会话"))
                        .clicked();
                }
                cancel = ui
                    .add_sized([53.0, BUTTON_HEIGHT], egui::Button::new("取消"))
                    .clicked();
                test = ui
                    .add_enabled_ui(self.probe.is_none(), |ui| {
                        ui.add_sized([79.0, BUTTON_HEIGHT], egui::Button::new("测试连接"))
                    })
                    .inner
                    .clicked();
            });
        });
        if let Some(rsa) = generate
            && let Some(path) = rfd::FileDialog::new()
                .set_file_name(if rsa { "id_rsa" } else { "id_ed25519" })
                .save_file()
        {
            let password = form.password.clone();
            let id = form.session.id.clone();
            let comment = form.session.username.clone();
            let ctx = ctx.clone();
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.key_generation = Some(rx);
            form.message = Some((MessageKind::Pending, "正在生成密钥…".into()));
            std::thread::spawn(move || {
                let result = crate::keys::generate(&path, rsa, &password, &comment)
                    .and_then(|_| crate::keys::public_key(&path, &password))
                    .map_err(|e| format!("{e:#}"));
                let _ = tx.send((id, path, result));
                ctx.request_repaint();
            });
        }
        if test {
            let result = (|| -> anyhow::Result<Auth> {
                let mut session = form.session.clone();
                session.validate()?;
                let password = if form.password.is_empty() {
                    Zeroizing::new(saved_credential(&self.store, &session)?)
                } else {
                    form.password.clone()
                };
                Ok(Auth {
                    fingerprint: self.store.data.hosts.get(&session.endpoint()).cloned(),
                    session,
                    password,
                })
            })();
            match result {
                Ok(auth) => {
                    form.message = Some((MessageKind::Pending, "正在测试 SSH 认证与 SFTP…".into()));
                    let id = self.next;
                    self.next += 1;
                    self.probe = Some((
                        id,
                        auth.session.clone(),
                        connection::probe(auth, ctx.clone()),
                    ));
                }
                Err(e) => form.message = Some((MessageKind::Error, format!("{e:#}"))),
            }
        }
        if save || connect {
            let result = (|| -> anyhow::Result<()> {
                form.session.validate()?;
                if form.password.is_empty() {
                    *form.password = saved_credential(&self.store, &form.session)?;
                }
                if form.session.remember {
                    config::save_secret(&form.session.id, &form.password)?;
                } else {
                    config::save_secret(&form.session.id, "")?;
                }
                Ok(())
            })();
            if let Err(e) = result {
                form.message = Some((MessageKind::Error, format!("{e:#}")));
                return;
            }
            let form = self.form.take().unwrap();
            if !form.connect_only {
                if let Some(old) = self
                    .store
                    .data
                    .sessions
                    .iter_mut()
                    .find(|s| s.id == form.session.id)
                {
                    *old = form.session.clone();
                } else {
                    self.store.data.sessions.push(form.session.clone());
                }
                self.save();
            }
            if connect {
                self.actions
                    .push(Action::Connect(form.workspace, form.session, form.password));
            }
        }
        if cancel {
            self.form = None;
            if let Some((id, _, _)) = self.probe.take() {
                self.trust.retain(|t| t.tab != id);
            }
        }
    }
    fn settings_dialog(&mut self, ctx: &egui::Context) {
        if self.font_catalog.is_empty() && self.font_loader.is_none() {
            let (tx, rx) = crossbeam_channel::bounded(1);
            self.font_loader = Some(rx);
            let ctx = ctx.clone();
            std::thread::spawn(move || {
                let _ = tx.send(fonts::scan());
                ctx.request_repaint();
            });
        }
        let settings = self.settings.as_mut().unwrap();
        let mut save = false;
        let mut cancel = false;
        let palette = crate::theme::Palette::new(settings.background);
        crate::theme::dialog(
            ctx,
            "设置",
            Vec2::new(800.0, 520.0),
            egui::Margin::ZERO,
        )
        .show(ctx, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::ZERO;
            let sides = egui::Margin::symmetric(26, 0);
            egui::Frame::new().inner_margin(sides).show(ui, |ui| {
                ui.add_space(22.0);
                theme::text_line(ui, 32.5, fonts::semibold("设置").size(23.0));
                ui.add_space(8.0);
                theme::text_line(ui, 19.0, RichText::new("配置你的工作空间与终端。").size(12.0).color(palette.muted));
                ui.add_space(18.0);
            });
            ui.add(egui::Separator::default().spacing(1.0));
            let footer_height = 1.0 + 22.0 + BUTTON_HEIGHT + 18.0;
            let content_height = ui.available_height() - footer_height;
            ui.horizontal_top(|ui| {
                ui.set_height(content_height);
                let pages = ["外观", "终端", "快捷键", "文件与存储", "密码"];
                ui.vertical(|ui| {
                    ui.set_width(149.0);
                    ui.add_space(18.0);
                    ui.spacing_mut().item_spacing.y = 5.0;
                    ui.spacing_mut().interact_size.y = 34.5;
                    ui.spacing_mut().button_padding = Vec2::new(12.0, 6.0);
                    for (index, label) in pages.iter().enumerate() {
                        let selected = self.settings_page == index;
                        let color = if selected { palette.accent } else { palette.ink };
                        let button = egui::Button::new(RichText::new(*label).color(color))
                            .min_size(Vec2::new(125.0, 34.5))
                            .selected(selected)
                            .corner_radius(6)
                            .stroke(egui::Stroke::NONE);
                        let item = egui::Frame::new()
                            .inner_margin(egui::Margin::symmetric(12, 0))
                            .show(ui, |ui| ui.add(button));
                        if item.inner.clicked() {
                            self.settings_page = index;
                        }
                    }
                });
                ui.add(egui::Separator::default().vertical().spacing(1.0));
                ui.add_space(26.0);
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 26.0);
                    ui.set_height(content_height);
                    egui::ScrollArea::vertical()
                        .id_salt(("settings-page", self.settings_page))
                        .max_height(content_height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(22.0);
                            theme::text_line(ui, 22.5, fonts::semibold(pages[self.settings_page]).size(16.0));
                            ui.add_space(22.0);
                            ui.spacing_mut().item_spacing = Vec2::splat(8.0);
                            ui.spacing_mut().text_edit_width =
                                (ui.available_width() - 260.0).clamp(100.0, 280.0);
                            if self.settings_page == 0 {
                                theme::text_line(ui, 18.5, RichText::new("整体界面颜色"));
                                ui.add_space(8.0);
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().interact_size = Vec2::new(44.0, 31.0);
                                    ui.color_edit_button_srgb(&mut settings.background);
                                    let [r, g, b] = settings.background;
                                    ui.monospace(format!("#{r:02X}{g:02X}{b:02X}"));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if ui.add_sized([105.5, BUTTON_HEIGHT], egui::Button::new("恢复默认颜色")).clicked() {
                                            settings.background = Settings::default().background;
                                        }
                                    });
                                });
                                ui.add_space(12.0);
                                ui.label(RichText::new("选择整体界面颜色，保存后应用到所有窗口。").size(12.0).color(palette.muted));
                            }
                            if self.settings_page == 1 {
                                ui.add(
                                    egui::Slider::new(&mut settings.font_size, 8.0..=48.0)
                                        .text("终端字号"),
                                );
                                ui.horizontal(|ui| {
                                    ui.label("搜索本机字体");
                                    ui.add(theme::field(ui, &mut self.font_filter));
                                    if ui.button("重新读取").clicked() {
                                        self.font_catalog.clear();
                                    }
                                });
                                for (label, field) in [
                                    ("西文字体文件", &mut settings.font_file),
                                    ("中文字体文件", &mut settings.cjk_font_file),
                                ] {
                                    ui.horizontal(|ui| {
                                        ui.label(label);
                                        ui.add(theme::field(ui, field));
                                        ui.menu_button("本机字体", |ui| {
                                            let filter = self.font_filter.to_lowercase();
                                            egui::ScrollArea::vertical().max_height(240.0).show(
                                                ui,
                                                |ui| {
                                                    for (name, path) in
                                                        self.font_catalog.iter().filter(|(n, _)| {
                                                            n.to_lowercase().contains(&filter)
                                                        })
                                                    {
                                                        if ui
                                                            .selectable_label(field == path, name)
                                                            .clicked()
                                                        {
                                                            *field = path.clone();
                                                            ui.close_menu();
                                                        }
                                                    }
                                                },
                                            );
                                        });
                                        if ui.button("选择").clicked()
                                            && let Some(path) = rfd::FileDialog::new()
                                                .add_filter("字体", &["ttf", "otf", "ttc"])
                                                .pick_file()
                                        {
                                            *field = path.to_string_lossy().into_owned();
                                        }
                                    });
                                }
                                ui.label("留空使用系统等宽字体和中文字体。");
                                if ui.button("预览字体").clicked() {
                                    fonts::load(ctx, settings);
                                }
                                ui.monospace("JayXTerm 0123456789 · 中文字体预览");
                                ui.add(
                                    egui::Slider::new(&mut settings.scrollback, 100..=100_000)
                                        .logarithmic(true)
                                        .text("新终端历史行数"),
                                );
                                ui.checkbox(&mut settings.highlight_keywords, "高亮日志关键词");
                                ui.checkbox(&mut settings.copy_on_select, "鼠标选择后自动复制");
                                ui.checkbox(
                                    &mut settings.ctrl_v_paste,
                                    "Ctrl+V 粘贴（关闭后交给终端程序）",
                                );
                                ui.checkbox(
                                    &mut settings.quick_passwords,
                                    "密码提示旁显示快捷密码候选",
                                );
                                ui.checkbox(
                                    &mut settings.predictive_echo,
                                    "预测输入回显（仅对已确认回显的英文命令生效）",
                                );
                                ui.horizontal(|ui| {
                                    ui.label("新会话编码");
                                    egui::ComboBox::from_id_salt("default-encoding")
                                        .selected_text(&settings.default_encoding)
                                        .show_ui(ui, |ui| {
                                            for e in ["utf-8", "gbk", "gb2312"] {
                                                ui.selectable_value(
                                                    &mut settings.default_encoding,
                                                    e.into(),
                                                    e,
                                                );
                                            }
                                        });
                                });
                                ui.horizontal(|ui| {
                                    ui.label("默认 Shell");
                                    let shell = egui::ComboBox::from_id_salt("default-shell")
                                        .truncate()
                                        .selected_text(if settings.local_shell.is_empty() {
                                            "自动"
                                        } else {
                                            &settings.local_shell
                                        })
                                        .show_ui(ui, |ui| {
                                            ui.selectable_value(
                                                &mut settings.local_shell,
                                                String::new(),
                                                "自动",
                                            );
                                            for (name, path) in connection::shell_profiles() {
                                                ui.selectable_value(
                                                    &mut settings.local_shell,
                                                    path,
                                                    name,
                                                );
                                            }
                                        });
                                    if !settings.local_shell.is_empty() {
                                        shell.response.on_hover_text(&settings.local_shell);
                                    }
                                });
                            }
                            if self.settings_page == 2 {
                                let fields = egui::Grid::new("shortcut-fields")
                                    .num_columns(2)
                                    .spacing([14.0, 4.0]);
                                fields.show(ui, |ui| {
                                    for (name, label) in [
                                        ("local", "打开本地终端"),
                                        ("window", "新窗口"),
                                        ("search", "终端查找"),
                                        ("next_tab", "下一个标签"),
                                        ("previous_tab", "上一个标签"),
                                        ("next_window", "下一个窗口"),
                                    ] {
                                        ui.label(label);
                                        let value = settings.shortcuts.entry(name.into()).or_default();
                                        ui.add(theme::field(ui, value));
                                        ui.end_row();
                                    }
                                });
                                let help = "快捷键支持 Ctrl、Alt、Shift、Tab 和方向键，例如 Ctrl+Shift+T。留空禁用。";
                                ui.label(RichText::new(help).size(12.0).color(palette.muted));
                            }
                            if self.settings_page == 3 {
                                ui.label("拖放缓存目录（留空使用配置目录下的 drag-cache）");
                                ui.horizontal(|ui| {
                                    ui.add(theme::field(ui, &mut settings.cache_directory));
                                    if ui.button("选择目录").clicked()
                                        && let Some(path) = rfd::FileDialog::new().pick_folder()
                                    {
                                        settings.cache_directory =
                                            path.to_string_lossy().into_owned();
                                    }
                                });
                                ui.label(format!("配置位置：{}", self.store.path.display()));
                            }
                            if self.settings_page == 4 {
                                ui.checkbox(
                                    &mut settings.save_history,
                                    "加密保存成功连接的历史密码（最多 50 条）",
                                );
                                ui.label(
                                    "关闭并保存会清空历史密码。会话凭据和快捷密码本独立管理。",
                                );
                                ui.add_space(15.0);
                                if ui.button("打开快捷密码本").clicked() {
                                    self.vault_open = true;
                                }
                                ui.label("密码保存在操作系统凭据库中。");
                            }
                            ui.add_space(14.0);
                        });
                });
            });
            ui.add(egui::Separator::default().spacing(1.0));
            ui.add_space(22.0);
            egui::Frame::new().inner_margin(sides).show(ui, |ui| {
                theme::dialog_actions(ui, |ui| {
                    save = theme::primary(ui, "保存设置", palette, Vec2::new(79.0, BUTTON_HEIGHT), None).clicked();
                    cancel = ui.add_sized([53.0, BUTTON_HEIGHT], egui::Button::new("取消")).clicked();
                });
            });
            ui.add_space(18.0);
        });
        if save {
            let mut bindings = std::collections::HashSet::new();
            let valid = settings.shortcuts.values().all(|value| {
                value.is_empty()
                    || (parse_shortcut(value).is_some() && bindings.insert(value.to_lowercase()))
            });
            if valid {
                self.actions.push(Action::SaveSettings);
            } else {
                self.notice = "快捷键无效或重复".into();
            }
        }
        if cancel {
            self.settings = None;
            fonts::load(ctx, &self.store.data.settings);
        }
    }
    fn vault_dialog(&mut self, ctx: &egui::Context, wid: u64) {
        let mut open = self.vault_open;
        let mut remove = None;
        let mut fill = None;
        let mut edit = None;
        let mut changed = false;
        egui::Window::new("快捷密码本")
            .open(&mut open)
            .default_width(430.0)
            .min_width(340.0)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.scope(|ui| {
                    ui.spacing_mut().button_padding.x = 6.0;
                    ui.spacing_mut().interact_size.y = 24.0;
                    for password in &self.store.data.passwords {
                        theme::action_row(ui, &password.label, |ui| {
                            if ui.small_button("删除").clicked() {
                                remove = Some(password.id.clone());
                            }
                            if ui.small_button("编辑 / 显示").clicked() {
                                edit = Some(password.clone());
                            }
                            if ui.small_button("填入终端").clicked() {
                                fill = Some(password.id.clone());
                            }
                            ui.label("••••••••");
                        });
                    }
                });
                ui.separator();
                ui.label("描述");
                ui.add(theme::session_field(ui, &mut self.password_label));
                ui.label("密码");
                ui.add(
                    theme::session_field(ui, &mut self.password_value).password(!self.vault_reveal),
                );
                ui.checkbox(&mut self.vault_reveal, "显示当前编辑的密码");
                if ui
                    .add_enabled(
                        !self.password_label.trim().is_empty() && !self.password_value.is_empty(),
                        egui::Button::new(if self.vault_edit.is_some() {
                            "保存修改"
                        } else {
                            "添加到密码本"
                        }),
                    )
                    .clicked()
                {
                    let id = self
                        .vault_edit
                        .clone()
                        .unwrap_or_else(|| format!("vault-{}", uuid::Uuid::new_v4()));
                    match config::save_secret(&id, &self.password_value) {
                        Ok(()) => {
                            self.store.data.passwords.retain(|p| p.id != id);
                            self.store.data.passwords.push(PasswordLabel {
                                id,
                                label: self.password_label.trim().into(),
                            });
                            self.password_label.clear();
                            self.password_value = Zeroizing::new(String::new());
                            self.vault_edit = None;
                            self.vault_reveal = false;
                            changed = true;
                        }
                        Err(e) => self.notice = format!("{e:#}"),
                    }
                }
            });
        self.vault_open = open;
        if !open {
            self.password_value = Zeroizing::new(String::new());
            self.vault_edit = None;
            self.vault_reveal = false;
        }
        if let Some(item) = edit {
            match config::secret(&item.id) {
                Ok(password) => {
                    self.password_value = Zeroizing::new(password);
                    self.password_label = item.label;
                    self.vault_edit = Some(item.id);
                    self.vault_reveal = false;
                }
                Err(e) => self.notice = format!("{e:#}"),
            }
        }
        if let Some(id) = remove {
            match config::save_secret(&id, "") {
                Ok(()) => {
                    self.store.data.passwords.retain(|p| p.id != id);
                    changed = true;
                }
                Err(e) => self.notice = format!("{e:#}"),
            }
        }
        if changed {
            self.save();
        }
        if let Some(id) = fill
            && let Some(tab) = self.active(wid).and_then(|id| self.tabs.get_mut(&id))
        {
            match config::secret(&id) {
                Ok(password) => {
                    let password = Zeroizing::new(password);
                    tab.terminal.input(&password, &tab.connection.commands);
                    tab.terminal.focus_requested = true;
                }
                Err(e) => self.notice = format!("{e:#}"),
            }
        }
    }
    fn editor_ui(&mut self, ctx: &egui::Context, id: u64) {
        let busy = self.busy(Target::Editor(id));
        let editor = self.editors.get_mut(&id).unwrap();
        let mut jump = None;
        let editor_id = egui::Id::new(("editor-text", id));
        if ctx.input(|i| i.viewport().close_requested()) {
            if editor.file.text != editor.saved {
                editor.closing = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            } else {
                self.actions.push(Action::EditorClose(id));
            }
        }
        egui::TopBottomPanel::top("editor-tools").show(ctx, |ui| {
            let title = if editor.saved != editor.file.text {
                format!("● {}", editor.file.path)
            } else {
                editor.file.path.clone()
            };
            let mut actions = |ui: &mut egui::Ui| {
                egui::ComboBox::from_id_salt("editor-encoding")
                    .selected_text(&editor.file.encoding)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut editor.file.encoding, "utf-8".into(), "UTF-8");
                        ui.selectable_value(&mut editor.file.encoding, "gbk".into(), "GBK");
                    });
                if ui
                    .add_enabled(!busy, egui::Button::new("重新加载"))
                    .clicked()
                {
                    if editor.saved == editor.file.text {
                        self.actions.push(Action::EditorReload(id));
                    } else {
                        editor.status =
                            "有未保存修改；请先保存，或在冲突提示中明确选择重新加载".into();
                    }
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("保存 Ctrl+S"))
                    .clicked()
                {
                    self.actions.push(Action::EditorSave(id, false));
                }
            };
            if ui.available_width() < 420.0 {
                ui.add(egui::Label::new(&title).truncate())
                    .on_hover_text(&title);
                ui.horizontal_wrapped(&mut actions);
            } else {
                theme::action_row(ui, &title, actions);
            }
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::Label::new("查找").extend());
                let search = ui.add(
                    theme::singleline(ui, &mut editor.search, 13.0, BUTTON_HEIGHT, 13)
                        .desired_width(124.0),
                );
                if search.changed() {
                    editor.search_index = 0;
                }
                let previous = ui.add(Icon::Up.button("上一个匹配")).clicked();
                let next = ui.add(Icon::Down.button("下一个匹配")).clicked()
                    || (search.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                if !editor.search.is_empty() && (previous || next) {
                    let positions: Vec<_> = editor
                        .file
                        .text
                        .match_indices(&editor.search)
                        .map(|(i, _)| i)
                        .collect();
                    if !positions.is_empty() {
                        if previous {
                            editor.search_index =
                                (editor.search_index + positions.len() - 1) % positions.len();
                        }
                        let start = positions[editor.search_index % positions.len()];
                        let a = editor.file.text[..start].chars().count();
                        let b = a + editor.search.chars().count();
                        jump = Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(a),
                            egui::text::CCursor::new(b),
                        ));
                        if next {
                            editor.search_index = (editor.search_index + 1) % positions.len();
                        }
                    }
                }
                if ui.available_size_before_wrap().x < 280.0 {
                    ui.end_row();
                }
                ui.add(egui::Label::new("替换").extend());
                ui.add(
                    theme::singleline(ui, &mut editor.replacement, 13.0, BUTTON_HEIGHT, 13)
                        .desired_width(124.0),
                );
                if ui
                    .add_enabled(!editor.search.is_empty(), egui::Button::new("全部替换"))
                    .clicked()
                {
                    editor.file.text = editor
                        .file
                        .text
                        .replace(&editor.search, &editor.replacement);
                }
                if !editor.search.is_empty() {
                    let count = editor.file.text.matches(&editor.search).count();
                    ui.add(egui::Label::new(format!("{count} 处")).extend());
                }
            });
            if !editor.status.is_empty() {
                ui.label(&editor.status);
            }
            if editor.status.contains("保存冲突") {
                ui.horizontal_wrapped(|ui| {
                    if ui.button("放弃本地修改并重新加载").clicked() {
                        self.actions.push(Action::EditorReload(id));
                    }
                    if ui.button("确认覆盖远端修改").clicked() {
                        self.actions.push(Action::EditorSave(id, true));
                    }
                });
            }
        });
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
            self.actions.push(Action::EditorSave(id, false));
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            let theme = if ui.visuals().dark_mode {
                egui_extras::syntax_highlighting::CodeTheme::dark(14.0)
            } else {
                egui_extras::syntax_highlighting::CodeTheme::light(14.0)
            };
            let language = Path::new(&editor.file.path)
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("txt")
                .to_owned();
            let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                let mut job = egui_extras::syntax_highlighting::highlight(
                    ui.ctx(),
                    ui.style(),
                    &theme,
                    text,
                    &language,
                );
                job.wrap.max_width = wrap_width;
                ui.fonts(|f| f.layout_job(job))
            };
            egui::ScrollArea::both().show(ui, |ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    let mut output = egui::TextEdit::multiline(&mut editor.file.text)
                        .id(editor_id)
                        .code_editor()
                        .desired_rows(35)
                        .desired_width(f32::INFINITY)
                        .layouter(&mut layouter)
                        .show(ui);
                    if let Some(range) = jump {
                        output.state.cursor.set_char_range(Some(range));
                        output.state.store(ctx, editor_id);
                        output.response.request_focus();
                        let cursor = output.galley.from_ccursor(range.primary);
                        let rect = output
                            .galley
                            .pos_from_cursor(&cursor)
                            .translate(output.galley_pos.to_vec2());
                        ui.scroll_to_rect(rect, Some(egui::Align::Center));
                    }
                });
            });
        });
        if editor.closing {
            egui::Window::new("保留未保存修改？")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("关闭将丢弃本地尚未保存的编辑内容。");
                    if ui.button("继续编辑").clicked() {
                        editor.closing = false;
                    }
                    if ui.button("放弃修改并关闭").clicked() {
                        self.actions.push(Action::EditorClose(id));
                    }
                });
        }
    }
}
impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        if self.smoke.is_none()
            && ctx.input(|i| i.viewport().close_requested())
            && !self.exit_confirmed
            && (!self.tabs.is_empty() || self.editors.values().any(|e| e.saved != e.file.text))
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.close_confirm = true;
        }
        self.poll(ctx);
        self.apply_actions(ctx);
        self.workspace_ui(ctx, 0);
        self.apply_actions(ctx);
        let windows: Vec<_> = self
            .workspaces
            .keys()
            .copied()
            .filter(|id| *id != 0)
            .collect();
        let mut closed = Vec::new();
        for id in windows {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of(("workspace", id)),
                egui::ViewportBuilder::default()
                    .with_title(format!("JayXTerm · 窗口 {}", id + 1))
                    .with_inner_size([1180.0, 780.0])
                    .with_min_inner_size(crate::MIN_WORKSPACE_SIZE),
                |ctx, _| {
                    self.workspace_ui(ctx, id);
                    if ctx.input(|i| i.viewport().close_requested()) {
                        closed.push(id);
                    }
                },
            );
        }
        for id in closed {
            self.workspaces.remove(&id);
            let tabs: Vec<_> = self
                .tabs
                .values()
                .filter(|t| t.workspace == id)
                .map(|t| t.id)
                .collect();
            for tab in tabs {
                self.actions.push(Action::Move(tab, 0, 0));
            }
        }
        let editors: Vec<_> = self
            .editors
            .values()
            .map(|e| (e.id, e.file.path.clone()))
            .collect();
        for (id, path) in editors {
            ctx.show_viewport_immediate(
                ViewportId::from_hash_of(("editor", id)),
                egui::ViewportBuilder::default()
                    .with_title(format!("{} · JayXTerm", path))
                    .with_inner_size([950.0, 720.0]),
                |ctx, _| self.editor_ui(ctx, id),
            );
        }
        self.apply_actions(ctx);
        if self.close_confirm {
            egui::Window::new("退出 JayXTerm")
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.label("将关闭所有原生窗口和终端连接。远程编辑器中尚未保存的修改会丢失。");
                    if ui.button("继续工作").clicked() {
                        self.close_confirm = false;
                    }
                    if ui.button("确认退出").clicked() {
                        self.exit_confirmed = true;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
        }
        if let Some(path) = self.smoke.clone() {
            self.smoke_frames += 1;
            if self.preview_only && self.smoke_frames == 10 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
            }
            if !self.smoke_sent
                && let Some(tab) = self.tabs.values_mut().next()
                && shell_ready(&tab.terminal)
            {
                self.smoke_sent = true;
                tab.terminal.input(
                    "printf '\\033[32mRUST_NATIVE_OK 中文\\033[0m\\n'\r",
                    &tab.connection.commands,
                );
            }
            let echoed = self.tabs.values().any(|t| {
                t.terminal
                    .all_text()
                    .lines()
                    .any(|line| line.trim() == "RUST_NATIVE_OK 中文")
            });
            if self.smoke_stage == 0 && self.smoke_frames > 50 && echoed {
                if let Some(shell) = default_shell(&self.store.data.settings) {
                    self.workspaces.get_mut(&0).unwrap().groups = 4;
                    for group in 1..4 {
                        self.workspaces.get_mut(&0).unwrap().focused = group;
                        self.local(0, shell.clone(), ctx);
                    }
                    self.smoke_stage = 1;
                }
            } else if self.smoke_stage == 1
                && self.tabs.len() == 4
                && self
                    .tabs
                    .values()
                    .all(|t| t.connected && shell_ready(&t.terminal))
            {
                for tab in self.tabs.values_mut() {
                    tab.terminal.input("printf '\\033[32mSuccess\\033[0m 中文日志 0123\\n\\033[33mWarning\\033[0m native wgpu terminal\\n'\r", &tab.connection.commands);
                }
                let first = *self.tabs.keys().next().unwrap();
                self.workspaces.insert(
                    1000,
                    Workspace {
                        groups: 1,
                        ..Workspace::default()
                    },
                );
                self.actions.push(Action::Move(first, 1000, 0));
                self.smoke_stage = 2;
                self.smoke_mark = self.smoke_frames;
            } else if self.smoke_stage == 2 && self.smoke_frames > self.smoke_mark + 20 {
                let first = *self.tabs.keys().next().unwrap();
                self.actions.push(Action::Move(first, 0, 0));
                self.workspaces.remove(&1000);
                self.smoke_stage = 3;
                self.smoke_mark = self.smoke_frames;
            } else if self.smoke_stage == 3
                && self.smoke_frames > self.smoke_mark + 20
                && echoed
                && self.tabs.values().all(|t| {
                    t.terminal
                        .all_text()
                        .lines()
                        .any(|line| line.trim() == "Success 中文日志 0123")
                })
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::UserData::default()));
                self.smoke_stage = 4;
            }
            for event in ctx.input(|i| i.events.clone()) {
                if let egui::Event::Screenshot { image, .. } = event {
                    let pixels = image.pixels.iter().flat_map(|p| p.to_array()).collect();
                    if let Some(image) = image::RgbaImage::from_raw(
                        image.width() as u32,
                        image.height() as u32,
                        pixels,
                    ) {
                        let _ = image.save(path.with_extension("png"));
                        let _ = config::atomic_write(
                            &path,
                            if self.preview_only {
                                b"native-ui-welcome-ok"
                            } else {
                                b"native-ui-four-pane-move-pty-ok"
                            },
                        );
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                }
            }
            if self.smoke_started.elapsed() > Duration::from_secs(45) {
                let _ = config::atomic_write(&path, b"native-ui-pty-timeout");
                let diagnostic = format!(
                    "stage {}\n{}",
                    self.smoke_stage,
                    self.tabs
                        .values()
                        .map(|t| format!("tab {} {}\n{}", t.id, t.status, t.terminal.all_text()))
                        .collect::<Vec<_>>()
                        .join("\n")
                );
                let _ = config::atomic_write(
                    &path.with_extension("diagnostic.txt"),
                    diagnostic.as_bytes(),
                );
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            ctx.request_repaint_after(Duration::from_millis(20));
        }
        if !self.tasks.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}
fn quick_access_menu(
    ui: &mut egui::Ui,
    bookmarks: Option<&mut Vec<Bookmark>>,
    actions: &mut Vec<Action>,
) -> Option<String> {
    let mut destination = None;
    // The popup remembers its last size, but the panel may have been resized.
    ui.shrink_width_to_current();
    ui.spacing_mut().item_spacing = Vec2::new(4.0, 3.0);
    ui.spacing_mut().button_padding = Vec2::new(6.0, 4.0);
    ui.spacing_mut().interact_size.y = 28.0;
    let muted = ui.visuals().noninteractive().fg_stroke.color;
    ui.label(RichText::new("快速访问").small().color(muted));
    for (label, path) in [("主目录", "."), ("根目录", "/")] {
        if ui.button(label).clicked() {
            destination = Some(path.into());
        }
    }
    let Some(bookmarks) = bookmarks.filter(|items| !items.is_empty()) else {
        return destination;
    };
    ui.separator();
    let mut remove = None;
    egui::ScrollArea::vertical()
        .max_height(220.0)
        .show(ui, |ui| {
            for (index, bookmark) in bookmarks.iter_mut().enumerate() {
                ui.horizontal(|ui| {
                    let name_id = ui.make_persistent_id(("bookmark-name", &bookmark.path));
                    let editing = ui.memory(|m| m.has_focus(name_id));
                    let control = Vec2::splat(26.0);
                    let width =
                        ui.available_width() - 2.0 * (control.x + ui.spacing().item_spacing.x);
                    let mut edit = false;
                    if editing {
                        let field = theme::singleline(ui, &mut bookmark.name, 13.0, control.y, 4)
                            .id(name_id);
                        if ui.add_sized([width, control.y], field).changed() {
                            actions.push(Action::SaveData);
                        }
                    } else {
                        let name = if bookmark.name.is_empty() {
                            &bookmark.path
                        } else {
                            &bookmark.name
                        };
                        let response = ui
                            .add_sized([width, control.y], egui::Button::new(name).truncate())
                            .on_hover_text(&bookmark.path);
                        if response.clicked() {
                            destination = Some(bookmark.path.clone());
                        }
                        edit = response.secondary_clicked();
                    }
                    if ui
                        .add_sized(control, Icon::Edit.button("修改收藏名称"))
                        .clicked()
                        || edit
                    {
                        ui.memory_mut(|m| m.request_focus(name_id));
                    }
                    if ui
                        .add_sized(control, Icon::Close.button("取消固定"))
                        .clicked()
                    {
                        remove = Some(index);
                    }
                });
            }
        });
    if let Some(index) = remove {
        bookmarks.remove(index);
        actions.push(Action::SaveData);
    }
    destination
}

fn shell_ready(terminal: &Terminal) -> bool {
    terminal
        .all_text()
        .lines()
        .any(|line| line.trim_end().ends_with(['$', '%', '>']))
}
fn saved_credential(store: &Store, session: &Session) -> anyhow::Result<String> {
    if store.data.sessions.iter().any(|old| {
        old.id == session.id
            && old.auth_type == session.auth_type
            && old.private_key_path == session.private_key_path
    }) {
        config::secret(&session.id)
    } else {
        Ok(String::new())
    }
}
fn drag_cache(store: &Store) -> PathBuf {
    if store.data.settings.cache_directory.is_empty() {
        store.path.parent().unwrap().join("drag-cache")
    } else {
        PathBuf::from(&store.data.settings.cache_directory).join("jayxterm-drag")
    }
}
fn default_shell(settings: &Settings) -> Option<String> {
    if !settings.local_shell.is_empty() {
        Some(settings.local_shell.clone())
    } else {
        connection::shell_profiles()
            .first()
            .map(|(_, path)| path.clone())
    }
}
fn parse_shortcut(value: &str) -> Option<egui::KeyboardShortcut> {
    let parts: Vec<_> = value.split('+').collect();
    let mut modifiers = egui::Modifiers::NONE;
    for part in &parts[..parts.len().saturating_sub(1)] {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" => modifiers.ctrl = true,
            "shift" => modifiers.shift = true,
            "alt" => modifiers.alt = true,
            _ => return None,
        }
    }
    let key = match parts.last()?.to_ascii_uppercase().as_str() {
        "A" => egui::Key::A,
        "B" => egui::Key::B,
        "C" => egui::Key::C,
        "D" => egui::Key::D,
        "E" => egui::Key::E,
        "F" => egui::Key::F,
        "G" => egui::Key::G,
        "H" => egui::Key::H,
        "I" => egui::Key::I,
        "J" => egui::Key::J,
        "K" => egui::Key::K,
        "L" => egui::Key::L,
        "M" => egui::Key::M,
        "N" => egui::Key::N,
        "O" => egui::Key::O,
        "P" => egui::Key::P,
        "Q" => egui::Key::Q,
        "R" => egui::Key::R,
        "S" => egui::Key::S,
        "T" => egui::Key::T,
        "U" => egui::Key::U,
        "V" => egui::Key::V,
        "W" => egui::Key::W,
        "X" => egui::Key::X,
        "Y" => egui::Key::Y,
        "Z" => egui::Key::Z,
        "TAB" => egui::Key::Tab,
        "LEFT" => egui::Key::ArrowLeft,
        "RIGHT" => egui::Key::ArrowRight,
        "UP" => egui::Key::ArrowUp,
        "DOWN" => egui::Key::ArrowDown,
        _ => return None,
    };
    if !modifiers.ctrl && !modifiers.alt {
        return None;
    }
    Some(egui::KeyboardShortcut::new(modifiers, key))
}
fn consume_shortcut(input: &mut egui::InputState, value: Option<&String>) -> bool {
    value
        .and_then(|v| parse_shortcut(v))
        .is_some_and(|s| input.consume_shortcut(&s))
}
