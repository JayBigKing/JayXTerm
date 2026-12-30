import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { applyTheme } from "./theme.mjs";
import { installSettingsPanel } from "./settings-panel.js";
import { terminalDefaults, terminalFont } from "./terminal-settings.mjs";
import { prepareTerminalFont } from "./terminal-fonts.js";
import { installKeywordHighlights } from "./terminal-keywords.mjs";
import { installTerminalSearch } from "./terminal-search.js";
import { icon } from "./icons.js";
import { fileIcon } from "./file-icons.js";
import { installSidebar, sidebarMenu } from "./sidebar.js";
import { FileTree, sortedFiles } from "./file-tree.mjs";
import { createNavigation, commitNavigation, parentDirectory } from "./file-navigation.mjs";
import { createFileExplorer, installSidebarResize } from "./file-explorer.js";
import { installQuickPasswords } from "./quick-passwords.js";
import { installSessionKeys } from "./session-keys.js";
import { installTerminalEcho } from "./terminal-echo.mjs";
import { defaultShortcuts, formatShortcut, shortcutFromEvent } from "./shortcuts.mjs";
import "./style.css";
import "./file-explorer.css";

for (const placeholder of document.querySelectorAll("span[data-icon]")) {
  placeholder.replaceWith(icon(placeholder.dataset.icon));
}

const $ = (s) => document.querySelector(s);
const api = window.api;
let sessions = [],
  current = null,
  pendingDelete = null,
  passwordResolve;
let editorVersion = 0;
const sessionKeys = installSessionKeys({ api, changed: () => { editorVersion++; $("#test-connection").disabled = false; } });
const tabs = new Map();
const groups = [];
let groupMenuId = 0;
const terminalDragType = "application/x-jayxterm-terminal";
const windowTabDragType = "application/x-jayxterm-window-tab";
const remoteDragType = "application/x-jayxterm-sftp";
let focusedGroup;
let fileWorkspaceOpen = false;
let fileWorkspaceVersion = 0;
let fileOpen = "double";
let localDragAvailable = false;
let localDragWarmed = false;
let theme = applyTheme("#394351");
let fontPreferences = { ...terminalDefaults };
let fontOptions = terminalFont(fontPreferences);
let defaultEncoding = terminalDefaults.defaultEncoding;
let highlightKeywords = false;
let quickPasswordsEnabled = false;
let predictiveEcho = true;
let commandShortcuts = defaultShortcuts;
let copyOnSelect = terminalDefaults.copyOnSelect;
let ctrlVPaste = terminalDefaults.ctrlVPaste;
const el = (tag, cls, text) => {
  const n = document.createElement(tag);
  if (cls) n.className = cls;
  if (text !== undefined) n.textContent = text;
  return n;
};
const sshTab = (tab) => tab?.local ? undefined : tab;
const activeSshTab = () => sshTab(tabs.get(current));
const sendTerminal = (tab, message) => {
  const payload = { ...message, id: tab.id };
  if (tab.local) api.localTerminal.send(payload);
  else api.send(payload);
};
function toast(message) {
  $("#toast").textContent = message;
  $("#toast").style.display = "block";
  clearTimeout(toast.timer);
  toast.timer = setTimeout(() => ($("#toast").style.display = "none"), 6000);
}
function copiedNotice(text) {
  const notice = $("#clipboard-notice");
  notice.textContent = `已复制 ${Array.from(text).length} 字符`;
  notice.hidden = false;
  clearTimeout(copiedNotice.timer);
  copiedNotice.timer = setTimeout(() => { notice.hidden = true; }, 1800);
}
function renderBackground(color) {
  theme = applyTheme(color);
  for (const tab of tabs.values()) {
    tab.term.options.theme = theme.terminal;
    tab.highlights?.setTheme(theme);
  }
  terminalSearch.refreshTheme();
  api.windowTheme(color);
}
function renderTerminalFont(settings) {
  fontPreferences = { fontFamily: settings.fontFamily, cjkFontFamily: settings.cjkFontFamily, fontSize: settings.fontSize };
  const applied = fontPreferences;
  const ready = prepareTerminalFont(fontPreferences);
  const options = terminalFont(fontPreferences);
  // Measure only after the local CJK face is ready. Otherwise xterm caches
  // fallback glyph widths and mixed-script lines can retain incorrect spacing.
  ready.then(() => {
    if (fontPreferences !== applied) return;
    fontOptions = options;
    for (const tab of tabs.values()) {
      tab.term.options.fontFamily = options.fontFamily;
      tab.term.options.fontSize = options.fontSize;
    }
    requestAnimationFrame(() => {
      if (fontPreferences === applied) for (const tab of tabs.values()) fitTerminal(tab);
    });
  });
}
const settingsPanel = installSettingsPanel({ api, previewColor: renderBackground,
  previewFont: renderTerminalFont, previewKeywords: renderKeywordHighlights, onSave: updateSettings, toast });
function renderKeywordHighlights(enabled) {
  if (enabled === highlightKeywords) return;
  highlightKeywords = enabled;
  for (const tab of tabs.values()) {
    tab.highlights?.dispose();
    tab.highlights = enabled ? installKeywordHighlights(tab.term, theme) : null;
  }
}
function showTerminal() {
  if (fileWorkspaceOpen) toggleFileWorkspace(false);
}
const terminalSearch = installTerminalSearch({ getActiveTab: () => tabs.get(current), showTerminal, getTheme: () => theme });
const quickPasswords = installQuickPasswords({ api, getActiveTab: activeSshTab, showTerminal, toast });
function updateSettings(settings) {
  settingsPanel.setSaved(settings);
  commandShortcuts = settings.shortcuts;
  for (const [id, selector, label] of [
    ["openLocalTerminal", "#local-terminal-open", "打开默认本地 Shell"],
    ["newWindow", "#new-window", "新窗口"],
    ["switchWindow", "#window-picker", "切换窗口"],
  ]) {
    const control = $(selector);
    const binding = commandShortcuts[id];
    control.title = binding ? `${label}（${formatShortcut(binding)}）` : label;
    if (binding) control.setAttribute("aria-keyshortcuts", formatShortcut(binding, true));
    else control.removeAttribute("aria-keyshortcuts");
  }
  renderBackground(settings.backgroundColor);
  renderTerminalFont(settings);
  renderKeywordHighlights(settings.highlightKeywords);
  terminalSearch.setEnabled(settings.terminalSearchEnabled);
  if (quickPasswordsEnabled !== settings.quickPasswordsEnabled) {
    quickPasswordsEnabled = settings.quickPasswordsEnabled;
    quickPasswords.setEnabled(quickPasswordsEnabled);
    for (const tab of tabs.values()) {
      tab.passwordPrompt?.dispose();
      tab.passwordPrompt = quickPasswordsEnabled && !tab.local ? quickPasswords.watch(tab) : null;
    }
    if (quickPasswordsEnabled) quickPasswords.activate();
  }
  predictiveEcho = settings.predictiveEcho;
  copyOnSelect = settings.copyOnSelect;
  ctrlVPaste = settings.ctrlVPaste;
  for (const tab of tabs.values()) tab.echo?.setEnabled(predictiveEcho);
  defaultEncoding = settings.defaultEncoding;
  if (fileOpen === settings.fileOpen) return;
  fileOpen = settings.fileOpen;
  const tab = activeSshTab();
  if (tab) renderSidebarFiles(tab);
  for (const group of groups) {
    if (!group.filePanel) continue;
    group.filePanel.rendered = null;
    if (fileWorkspaceOpen) renderWorkspaceFiles(group);
  }
}
function passwordVisibility(field, button, visible) {
  field.type = visible ? "text" : "password";
  button.textContent = visible ? "隐藏" : "显示";
  button.setAttribute("aria-pressed", String(visible));
}
function passwordHistory(dialog, select, field, toggle) {
  let generation = 0;
  dialog.addEventListener("close", () => {
    generation++;
    select.replaceChildren(new Option("无密码记录", ""));
    select.disabled = true;
  });
  select.onchange = async () => {
    const id = select.value;
    if (!id) return;
    const version = generation;
    try {
      const value = await api.historyPassword(id);
      if (generation !== version || !dialog.open || select.value !== id) return;
      if (value) {
        field.value = value;
        passwordVisibility(field, toggle, false);
        field.focus();
      } else toast("这条历史密码已不可用");
    } catch (error) {
      toast(error.message);
    } finally {
      if (generation === version && select.value === id) select.value = "";
    }
  };
  return async () => {
    const version = ++generation;
    select.disabled = true;
    select.replaceChildren(new Option("读取历史密码…", ""));
    try {
      const { enabled, items } = await api.passwordHistory();
      if (generation !== version || !dialog.open) return;
      const label = items.length ? "选择历史密码" : enabled ? "无密码记录" : "无密码记录（未开启）";
      select.replaceChildren(new Option(label, ""), ...items.map((item) => new Option(item.label, item.id)));
      select.disabled = !items.length;
    } catch {
      if (generation === version && dialog.open)
        select.replaceChildren(new Option("无法读取历史密码", ""));
    }
  };
}
const loadSessionHistory = passwordHistory(
  $("#editor"), $("#session-password-history"), $("#session-form").elements.password, $("#toggle-password"),
);
const loadConnectHistory = passwordHistory(
  $("#password-dialog"), $("#connect-password-history"), $("#connect-password"), $("#toggle-connect-password"),
);
async function openRemoteEditor(t, file) {
  if (t.state !== "已连接" || t.moving) {
    toast("请先连接 SSH");
    return;
  }
  try {
    await api.openRemoteEditor({ id: t.id, path: file.path });
  } catch (error) {
    toast("打开文件失败：" + error.message.replace(/^Error invoking remote method '[^']+': Error: /, ""));
  }
}
const sidebar = installSidebar({
  tabs, activeSshTab, connect, edit, renderFiles: renderSidebarFiles,
  remove(session) {
    pendingDelete = session.id;
    $("#confirm-dialog").showModal();
  },
});
const groupInput = $("#session-group");
const groupPicker = $("#session-group-picker");
function updateGroupPicker() {
  const groups = [...new Set(sessions.map(session => session.group).filter(Boolean))].sort((a, b) => a.localeCompare(b, "zh-CN"));
  const placeholder = new Option("", "", true, true);
  placeholder.disabled = placeholder.hidden = true;
  groupPicker.replaceChildren(placeholder, ...groups.map(group => new Option(group, group)));
  groupPicker.disabled = !groups.length;
}
groupPicker.onchange = () => {
  if (!groupPicker.value) return;
  groupInput.value = groupPicker.value;
  groupPicker.selectedIndex = 0;
  groupInput.focus();
};
function renderSessions() {
  if ($("#editor").open) updateGroupPicker();
  $("#welcome-new span").textContent = sessions.length ? "新建会话" : "添加第一台服务器";
  sidebar.render(sessions);
}
function edit(s = {}) {
  const form = $("#session-form");
  form.reset();
  editorVersion++;
  passwordVisibility(form.elements.password, $("#toggle-password"), false);
  form.elements.encoding.value = s.encoding || (s.id ? "utf-8" : defaultEncoding);
  $("#test-status").textContent = "";
  $("#test-connection").disabled = false;
  for (const field of ["id", "name", "host", "port", "username", "group"])
    form.elements[field].value =
      s[field] ?? (field === "port" ? 22 : field === "username" ? "root" : "");
  updateGroupPicker();
  form.elements.remember.checked = s.id ? s.hasPassword : true;
  form.elements.password.placeholder = s.hasPassword
    ? "已保存 · 留空保留密码"
    : "输入连接密码";
  sessionKeys.reset(s);
  $("#editor-title").textContent = s.id ? "编辑会话" : "新建会话";
  $("#form-error").textContent = "";
  $("#editor").showModal();
  loadSessionHistory();
}
$("#toggle-password").onclick = async () => {
  const form = $("#session-form"),
    field = form.elements.password,
    button = $("#toggle-password");
  if (field.type === "text") {
    passwordVisibility(field, button, false);
    return;
  }
  const version = editorVersion;
  try {
    if (!field.value && form.elements.id.value) {
      const password = await api.reveal(form.elements.id.value);
      if (version !== editorVersion || !$("#editor").open) return;
      if (!field.value) field.value = password;
    }
    passwordVisibility(field, button, true);
  } catch (e) {
    $("#form-error").textContent = e.message;
  }
};
$("#editor").addEventListener("close", () => {
  editorVersion++;
  $("#session-form").elements.password.value = "";
  $("#session-form").elements.password.type = "password";
});
$("#test-connection").onclick = async () => {
  const form = $("#session-form");
  for (const field of ["host", "port", "username"])
    if (!form.elements[field].reportValidity()) return;
  const version = editorVersion;
  $("#test-connection").disabled = true;
  $("#test-status").textContent = "正在测试 SSH 认证和 SFTP…";
  $("#test-status").className = "";
  try {
    const result = await api.test(Object.fromEntries(new FormData(form)));
    if (version !== editorVersion) return;
    $("#test-status").textContent = result.message;
    $("#test-status").className = result.sftp ? "success" : "warning";
  } catch (e) {
    if (version === editorVersion) {
      $("#test-status").textContent = "连接失败：" + e.message;
      $("#test-status").className = "error";
    }
  } finally {
    if (version === editorVersion) $("#test-connection").disabled = false;
  }
};
$("#encoding-help").onclick = () => {
  $("#help-options").hidePopover();
  $("#encoding-dialog").showModal();
};
$("#cwd-help").onclick = () => {
  $("#help-options").hidePopover();
  showCwdDialog(activeSshTab());
};
for (const [menuId, buttonId, opensUp] of [
  ["#upload-options", "#upload", false],
  ["#help-options", "#help-menu", true],
]) {
  const menu = $(menuId);
  menu.addEventListener("beforetoggle", (event) => {
    if (event.newState !== "open") return;
    const bounds = $(buttonId).getBoundingClientRect();
    menu.style.left = opensUp ? "auto" : `${bounds.left}px`;
    menu.style.right = opensUp ? `${innerWidth - bounds.right}px` : "auto";
    menu.style.top = opensUp ? "auto" : `${bounds.bottom + 5}px`;
    menu.style.bottom = opensUp ? `${innerHeight - bounds.top + 5}px` : "auto";
  });
}
$("#encoding-close").onclick = () => $("#encoding-dialog").close();
$("#terminal-encoding").onchange = async () => {
  const t = activeSshTab();
  if (!t) return;
  const selector = $("#terminal-encoding");
  const encoding = selector.value;
  selector.disabled = true;
  try {
    await api.encoding({ id: t.id, encoding });
    t.encoding = encoding;
    sessions = await api.sessions();
    renderSessions();
    toast(
      "终端编码已切换为 " +
        encoding.toUpperCase() +
        "；仅影响后续输出，可按 Ctrl+L 重绘。",
    );
  } catch (e) {
    toast(e.message);
  } finally {
    const active = activeSshTab();
    selector.value = active?.encoding || "utf-8";
    selector.disabled = active?.state !== "已连接";
  }
};
$("#new").onclick = $("#welcome-new").onclick = () => edit();
$("#editor-cancel").onclick = () => $("#editor").close();
// Use explicit checkbox state; unchecked fields are absent from FormData.
let savingSession = false;
$("#session-form").onsubmit = async (e) => {
  e.preventDefault();
  if (savingSession) return;
  savingSession = true;
  const form = e.target;
  const version = editorVersion;
  try {
    const s = Object.fromEntries(new FormData(form));
    s.remember = form.elements.remember.checked;
    s.rememberPassphrase = form.elements.rememberPassphrase.checked;
    sessions = await api.save(s);
    renderSessions();
    if (version !== editorVersion || !$("#editor").open) return;
    $("#editor").close();
    if (e.submitter?.id === "save-and-connect") {
      const saved = sessions.find(item => item.id === s.id) || sessions.at(-1);
      await connect(saved, s.authType === "key" ? s.passphrase : s.password);
    }
  } catch (err) {
    $("#form-error").textContent = err.message;
  } finally { savingSession = false; }
};
$("#delete-cancel").onclick = () => $("#confirm-dialog").close();
$("#delete-confirm").onclick = async () => {
  try {
    sessions = await api.remove(pendingDelete);
    renderSessions();
    $("#confirm-dialog").close();
  } catch (e) {
    toast(e.message);
  }
};
$("#password-form").onsubmit = (e) => {
  e.preventDefault();
  const p = $("#connect-password").value;
  $("#password-dialog").close();
  passwordResolve?.(p);
  passwordResolve = null;
  $("#connect-password").value = "";
};
$("#password-dialog").addEventListener("cancel", () => {
  passwordResolve?.(null);
  passwordResolve = null;
});
$("#password-dialog").addEventListener("close", () => {
  $("#connect-password").value = "";
  passwordVisibility($("#connect-password"), $("#toggle-connect-password"), false);
});
$("#toggle-connect-password").onclick = () => {
  const field = $("#connect-password");
  passwordVisibility(field, $("#toggle-connect-password"), field.type === "password");
};
$("#password-cancel").onclick = () => {
  $("#password-dialog").close();
  passwordResolve?.(null);
  passwordResolve = null;
};
async function connectionPassword(session, supplied) {
  if (supplied) return supplied;
  if (!(await api.authInfo(session.id)).needsSecret) return undefined;
  const dialog = $("#password-dialog");
  if (dialog.open) return null;
  const key = session.authType === "key";
  dialog.dataset.authType = key ? "key" : "password";
  dialog.querySelector("h2").textContent = key ? "输入私钥保护口令" : "输入连接密码";
  $("#connect-password").placeholder = key ? "输入私钥保护口令" : "输入连接密码";
  $("#connect-password").setAttribute("aria-label", key ? "私钥保护口令" : "连接密码");
  $("#password-host").textContent = `${session.username}@${session.host}`;
  $("#connect-password").value = "";
  dialog.showModal();
  if (!key) loadConnectHistory();
  return new Promise(resolve => { passwordResolve = resolve; });
}
async function connect(session, supplied) {
  try {
    const password = await connectionPassword(session, supplied);
    if (password === null) return;
    const id = await api.connect({
      sessionId: session.id,
      ...(session.authType === "key" ? { passphrase: password } : { password }),
      cols: 100,
      rows: 30,
    });
    createTerminal(session, id);
  } catch (e) {
    toast(e.message);
  }
}
function resetRemoteView(tab, message = "") {
  clearCwdQuery(tab);
  tab.loadVersion++;
  tab.loading = false;
  tab.shellDirectory = null;
  tab.workspaceSyncVersion = undefined;
  tab.workspaceDirectoryNote = "";
  tab.path = ".";
  tab.navigation = createNavigation();
  tab.files = [];
  tab.tree = new FileTree();
  tab.fileError = message;
  tab.transferStatus = "";
}
function isDisconnected(tab) {
  return !tab.local && (tab.state === "已断开" || tab.state === "连接出错");
}
async function refreshTerminal(tab) {
  if (!tab || tab.local || tab.moving || tab.reconnecting ||
      !["已连接", "已断开", "连接出错"].includes(tab.state)) return;
  if (tab.state === "已连接" && (tab.transferring || tab.removing || tab.localDragging)) {
    toast("请等待当前文件操作结束后重连");
    return;
  }
  const session = sessions.find(({ id }) => id === tab.session.id);
  if (!session) {
    toast("原会话已删除，请新建会话后连接");
    return;
  }
  const previousId = tab.id;
  tab.reconnecting = true;
  renderTabIndicator(tab);
  try {
    const password = await connectionPassword(session);
    if (password === null || tabs.get(previousId) !== tab || tab.moving) return;
    const id = await api.connect({
      sessionId: session.id,
      ...(session.authType === "key" ? { passphrase: password } : { password }),
      encoding: tab.encoding,
      cols: tab.term.cols,
      rows: tab.term.rows,
      replacing: previousId,
    });
    if (tabs.get(previousId) !== tab || tab.moving) {
      api.send({ type: "disconnect", id });
      return;
    }
    // Use a new connection ID so a delayed event from the old SSH channel
    // cannot change the new connection, even though the tab stays in place.
    sendTerminal(tab, { type: "disconnect" });
    tab.passwordPrompt?.dispose();
    const ordered = [...tabs.values()];
    tabs.clear();
    tab.id = id;
    for (const entry of ordered) tabs.set(entry.id, entry);
    if (tab.group.shown === previousId) tab.group.shown = id;
    tab.session = session;
    tab.state = "连接中";
    tab.transferring = tab.removing = tab.localDragging = false;
    resetRemoteView(tab, "正在重新连接 SSH…");
    tab.passwordPrompt = quickPasswordsEnabled ? quickPasswords.watch(tab) : null;
    tab.echo.reset();
    tab.term.options.disableStdin = true;
    // Cancel any incomplete escape sequence, then reset both terminal buffers
    // in the write queue between the old output and the new connection.
    tab.term.writeln(`\x18\x1bc\x1b[32m正在重新连接 ${session.host}…\x1b[0m`);
    sendTerminal(tab, { type: "start" });
    renderTabIndicator(tab);
    if (current === previousId) activate(id, false);
    else {
      sidebar.refresh();
      if (fileWorkspaceOpen) renderWorkspaceFiles(tab.group);
    }
  } catch (error) {
    toast(error.message);
  } finally {
    tab.reconnecting = false;
    renderTabIndicator(tab);
  }
}
async function openLocalTerminal(profile) {
  showTerminal();
  const id = crypto.randomUUID();
  const tab = createTerminal({ name: `本地 · ${profile.name}` }, id, { local: true });
  fitTerminal(tab);
  try {
    await api.localTerminal.start({ id, profile: profile.id, cols: tab.term.cols, rows: tab.term.rows });
    if (tabs.get(id) !== tab) {
      sendTerminal(tab, { type: "disconnect" });
      return;
    }
    if (tab.state !== "启动中") return;
    tab.state = "已连接";
    tab.term.options.disableStdin = false;
    fitTerminal(tab);
    if (current === id) activate(id);
  } catch (error) {
    if (tabs.get(id) !== tab) return;
    closeTab(id);
    toast(error.message.replace(/^Error invoking remote method '[^']+': Error: /, ""));
  }
}
const workbenchMenu = $("#window-tools-options");
const workbenchPages = {
  main: $("#workbench-main"),
  shells: $("#workbench-shells"),
  defaults: $("#workbench-shell-defaults"),
};
const localProfiles = $("#local-terminal-profiles");
const localDefaults = $("#local-terminal-defaults");
const defaultChoices = $("#local-terminal-default-choices");
let workbenchPage = "main";
let workbenchRevision = 0;
let savingDefaultShell = false;
function showWorkbenchPage(next, focus) {
  workbenchPage = next;
  workbenchRevision++;
  for (const [name, panel] of Object.entries(workbenchPages)) panel.hidden = name !== next;
  if (focus) $(focus).focus();
  workbenchMenu.scrollTop = 0;
  return workbenchRevision;
}
function isCurrentWorkbench(revision) {
  return revision === workbenchRevision && workbenchMenu.matches(":popover-open");
}
workbenchMenu.addEventListener("beforetoggle", (event) => {
  if (event.newState !== "open") return;
  const bounds = $("#window-tools-menu").getBoundingClientRect();
  workbenchMenu.style.left = `min(${bounds.left}px, calc(100vw - var(--workbench-menu-width) - 8px))`;
  workbenchMenu.style.top = `${bounds.bottom + 6}px`;
  showWorkbenchPage("main");
});
workbenchMenu.addEventListener("keydown", (event) => {
  if (event.key !== "Escape" || workbenchPage === "main") return;
  event.preventDefault();
  if (workbenchPage === "defaults") showWorkbenchPage("shells", "#local-terminal-defaults");
  else showWorkbenchPage("main", "#local-terminal-menu");
});

async function openPreferredLocalTerminal() {
  workbenchMenu.hidePopover();
  try {
    const { available, selected } = await api.localTerminal.profiles();
    const profile = available.find(({ id }) => id === selected);
    if (profile) await openLocalTerminal(profile);
    else toast("没有可用的本地 Shell");
  } catch (error) { toast(error.message); }
}
function renderDefaultShell(preferred) {
  const choices = [...defaultChoices.children];
  const selected = choices.find(button => button.dataset.shell === preferred) || choices[0];
  $("#local-terminal-default-label").textContent = selected.dataset.shell ? selected.dataset.name : "自动";
  for (const button of choices) {
    button.setAttribute("aria-pressed", String(button === selected));
    button.lastElementChild.hidden = button !== selected;
  }
}
async function saveDefaultShell(id) {
  if (savingDefaultShell) return;
  savingDefaultShell = true;
  const revision = workbenchRevision;
  try {
    await api.localTerminal.setDefault(id);
    if (isCurrentWorkbench(revision)) {
      renderDefaultShell(id);
      showWorkbenchPage("shells", "#local-terminal-defaults");
    }
  } catch (error) { toast(error.message); }
  finally { savingDefaultShell = false; }
}
$("#local-terminal-open").onclick = openPreferredLocalTerminal;
$("#local-terminal-back").onclick = () => showWorkbenchPage("main", "#local-terminal-menu");
$("#local-terminal-default-back").onclick = () => showWorkbenchPage("shells", "#local-terminal-defaults");
localDefaults.onclick = () => showWorkbenchPage("defaults", "#local-terminal-default-back");
$("#local-terminal-menu").onclick = async () => {
  const revision = showWorkbenchPage("shells", "#local-terminal-back");
  localDefaults.disabled = true;
  localProfiles.replaceChildren(el("span", "window-menu-label", "正在读取本地 Shell…"));
  try {
    const { available, preferred } = await api.localTerminal.profiles();
    if (!isCurrentWorkbench(revision)) return;
    const profiles = available.map(profile => {
      const open = el("button", "", profile.name);
      open.type = "button";
      open.dataset.shell = profile.id;
      open.onclick = () => {
        workbenchMenu.hidePopover();
        openLocalTerminal(profile);
      };
      return open;
    });
    localProfiles.replaceChildren(...(profiles.length ? profiles : [el("span", "window-menu-label", "没有可用的本地 Shell")]));
    defaultChoices.replaceChildren(...[{ id: "", name: "自动选择" }, ...available].map(({ id, name }) => {
      const choice = el("button", "", name);
      choice.type = "button";
      choice.dataset.shell = id;
      choice.dataset.name = name;
      const check = el("span");
      check.append(icon("check"));
      choice.append(check);
      choice.onclick = () => saveDefaultShell(id);
      return choice;
    }));
    renderDefaultShell(preferred);
    localDefaults.disabled = false;
  } catch (error) {
    if (isCurrentWorkbench(revision)) localProfiles.replaceChildren(el("span", "window-menu-label", error.message));
  }
};
async function duplicateTab(tab) {
  if (!tab || tab.local || tab.moving || tab.duplicating || tab.state !== "已连接") return;
  tab.duplicating = true;
  try {
    const directory = await api.shellDirectory(tab.id).catch(() => null) || tab.shellDirectory;
    if (!directory) {
      toast("未能读取 SSH 当前目录，请先使用“同步 SSH 当前目录”，再复制会话");
      showCwdDialog(tab);
      return;
    }
    if (!tabs.has(tab.id) || tab.moving || tab.state !== "已连接") return;
    const id = await api.duplicate({ id: tab.id, directory, cols: tab.term.cols, rows: tab.term.rows });
    focusedGroup = tab.group;
    createTerminal({ ...tab.session, encoding: tab.encoding }, id);
  } catch (error) {
    toast(error.message);
  } finally {
    tab.duplicating = false;
  }
}
async function terminalClipboard(t, action, automatic = false) {
  if (!t || tabs.get(t.id) !== t || t.moving) return;
  const id = t.id;
  try {
    if (action === "copy") {
      const text = t.term.getSelection();
      if (text) {
        await api.writeClipboard(text);
        if (automatic) copiedNotice(text);
      }
    } else if (action === "paste") {
      if (t.state !== "已连接" || t.term.options.disableStdin) return;
      const text = await api.readClipboard();
      if (tabs.get(id) !== t || t.moving || t.state !== "已连接" || t.term.options.disableStdin) return;
      // xterm's paste API honors bracketed-paste mode and normalizes line breaks.
      // It uses the same onData path as typing, including GBK input conversion.
      if (typeof text === "string" && text) {
        t.term.clearSelection();
        t.term.paste(text);
      }
    } else if (action === "select-all") t.term.selectAll();
    if (!automatic && tabs.get(id) === t) t.term.focus();
  } catch (error) {
    toast(error.message);
  }
}
function createTerminal(session, id, { moving = false, local = false } = {}) {
  const pane = el("div", "terminal-pane");
  const viewport = el("div", "terminal-viewport");
  pane.append(viewport);
  const group = focusedGroup || addGroup();
  group.body.append(pane);
  const term = new Terminal({
    ...fontOptions,
    lineHeight: 1.15,
    scrollback: 3000,
    cursorBlink: false,
    theme: theme.terminal,
    disableStdin: local,
    // xterm's search and keyword decorations use its buffer/marker API.
    allowProposedApi: true,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  term.open(viewport);
  const tab = {
    moving,
    local,
    group,
    id,
    session,
    term,
    fit,
    pane,
    state: local ? "启动中" : "连接中",
    encoding: session.encoding || "utf-8",
    path: ".",
    navigation: createNavigation(),
    files: [],
    tree: new FileTree(),
    loadVersion: 0,
  };
  if (highlightKeywords) tab.highlights = installKeywordHighlights(term, theme);
  if (!local && quickPasswordsEnabled) tab.passwordPrompt = quickPasswords.watch(tab);
  if (!local) tab.echo = installTerminalEcho(tab, predictiveEcho);
  if (!local) term.parser.registerOscHandler(7, (value) => {
    const match = /^file:\/\/([^/]*)(\/[^\x00-\x1f]*)$/.exec(value);
    if (!match) return true;
    const [, host, path] = match;
    try {
      const decoded = decodeURIComponent(path);
      if (decoded.includes("\0")) return true;
      if (host.startsWith("jayxterm-query-")) {
        if (tab.cwdQuery?.host === host) {
          clearCwdQuery(tab);
          tab.shellDirectory = decoded;
          loadFiles(tab, decoded);
        }
      } else {
        tab.shellDirectory = decoded;
      }
    } catch {
      // A malformed URI should not replace the last known directory.
    }
    return true;
  });
  tabs.set(id, tab);
  pane.addEventListener("focusin", () => {
    if (current !== tab.id && !fileWorkspaceOpen && tab.group.shown === tab.id)
      activate(tab.id, false);
  });
  pane.addEventListener("dblclick", (event) => {
    if (event.button === 0 && isDisconnected(tab)) void refreshTerminal(tab);
  });
  // Handle clipboard access explicitly to avoid a second browser paste and
  // preserve Ctrl+C and, when its paste setting is off, terminal Ctrl+V.
  const blockBrowserClipboard = (event) => {
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  pane.addEventListener("copy", blockBrowserClipboard, true);
  pane.addEventListener("paste", blockBrowserClipboard, true);
  term.attachCustomKeyEventHandler((event) => {
    if (!ctrlVPaste || !event.ctrlKey || event.shiftKey || event.altKey || event.metaKey ||
        event.isComposing || event.key.toLowerCase() !== "v") return true;
    event.preventDefault();
    event.stopPropagation();
    if (event.type === "keydown" && !event.repeat) void terminalClipboard(tab, "paste");
    return false;
  });
  // Copy only a mouse selection, after xterm has handled mouseup on document.
  // Programmatic selections (search, restored tabs, output) must not copy.
  tab.clipboardEvents = new AbortController();
  const { signal } = tab.clipboardEvents;
  let selecting = false;
  pane.addEventListener("mousedown", (event) => {
    if (event.button === 0 && event.target.closest(".xterm-screen")) selecting = true;
  }, { capture: true, signal });
  window.addEventListener("mouseup", (event) => {
    if (event.button !== 0 || !selecting) return;
    selecting = false;
    if (copyOnSelect) void terminalClipboard(tab, "copy", true);
  }, { signal });
  window.addEventListener("blur", () => { selecting = false; }, { signal });
  pane.oncontextmenu = (event) => {
    event.preventDefault();
    api
      .clipboardMenu({
        id: tab.id,
        hasSelection: term.hasSelection(),
        canPaste: tab.state === "已连接" && !tab.moving,
      })
      .catch((error) => toast(error.message));
  };
  term.onData((data) => {
    if (!local && quickPasswordsEnabled) quickPasswords.userInput(tab);
    tab.echo?.input(data);
    if (!tab.moving && (!local || tab.state === "已连接")) sendTerminal(tab, { type: "input", data });
  });
  term.onResize(
    ({ cols, rows }) =>
      !tab.moving && (!local || tab.state === "已连接") && sendTerminal(tab, { type: "resize", cols, rows }),
  );
  if (!moving) {
    activate(id);
    if (!local) {
      term.writeln("\x1b[32m正在连接 " + session.host + "…\x1b[0m");
    }
  }
  return tab;
}
function dropWindowTab(event, group) {
  const token = event.dataTransfer.getData(windowTabDragType);
  if (!token) return;
  event.preventDefault();
  event.stopPropagation();
  setTimeout(async () => {
    try {
      const movedId = await api.dropTab(token);
      const moved = tabs.get(movedId);
      if (moved) {
        if (group && groups.includes(group)) moveToGroup(moved, group);
        activate(movedId);
      }
    } catch (error) { toast(error.message); }
  }, 0);
}
$("#welcome").addEventListener("dragover", event => {
  if (event.dataTransfer.types.includes(windowTabDragType)) {
    event.preventDefault(); event.dataTransfer.dropEffect = "move";
  }
});
$("#welcome").addEventListener("drop", event => dropWindowTab(event));
function addGroup() {
  if (groups.length >= 4) return null;
  const root = el("section", "terminal-group");
  const heading = el("header", "terminal-group-heading");
  const nav = el("nav", "tabs");
  const menuButton = el("button", "group-menu-button");
  menuButton.append(icon("more"));
  const menu = el("div", "action-popover group-menu");
  menu.id = "split-menu-" + ++groupMenuId;
  menu.setAttribute("popover", "");
  menu.setAttribute("aria-label", "分屏操作");
  menuButton.type = "button";
  menuButton.title = "分屏操作";
  menuButton.setAttribute("aria-label", "分屏操作");
  menuButton.setAttribute("popovertarget", menu.id);
  heading.append(nav, menuButton, menu);
  const body = el("div", "terminal-group-body");
  const empty = el("button", "group-empty", "拖入终端标签，或点击后连接会话");
  body.append(empty);
  root.append(heading, body);
  $("#terminal-area").append(root);
  terminalResize.observe(body);
  const group = { root, body, nav, menuButton, empty, shown: null };
  groups.push(group);
  const focusGroup = () => {
    focusedGroup = group;
    activate(group.shown);
    if (!group.shown) sidebar.showConnections();
  };
  empty.onclick = focusGroup;
  heading.addEventListener("click", (event) => {
    if (event.target === nav || event.target === heading) focusGroup();
  });
  menu.addEventListener("beforetoggle", (event) => {
    if (event.newState !== "open") return;
    const bounds = menuButton.getBoundingClientRect();
    menu.style.top = bounds.bottom + 4 + "px";
    menu.style.right = innerWidth - bounds.right + "px";
    menu.replaceChildren();
    for (const [index, target] of groups.entries()) {
      if (target === group) continue;
      const item = el("button", "", `合并到分屏 ${index + 1}`);
      item.type = "button";
      item.onclick = () => {
        menu.hidePopover();
        mergeGroup(group, target);
      };
      menu.append(item);
    }
  });
  root.addEventListener("dragover", (event) => {
    if (!event.dataTransfer.types.includes(terminalDragType) && !event.dataTransfer.types.includes(windowTabDragType)) return;
    event.preventDefault();
    event.dataTransfer.dropEffect = "move";
    root.classList.add("split-drop");
  });
  root.addEventListener("dragleave", (event) => {
    if (!root.contains(event.relatedTarget))
      root.classList.remove("split-drop");
  });
  root.addEventListener("drop", (event) => {
    const id = event.dataTransfer.getData(terminalDragType);
    root.classList.remove("split-drop");
    const tab = tabs.get(id);
    if (!tab) {
      dropWindowTab(event, group);
      return;
    }
    if (tab.moving) return;
    event.preventDefault();
    moveToGroup(tab, group);
    activate(id);
  });
  return group;
}
function nextInGroup(group) {
  return [...tabs.values()].find((tab) => tab.group === group)?.id || null;
}
function moveToGroup(tab, group) {
  const previous = tab.group;
  if (previous === group) return;
  tab.group = group;
  group.body.append(tab.pane);
  if (previous.shown === tab.id) {
    previous.shown = nextInGroup(previous);
    const replacement = tabs.get(previous.shown);
    if (replacement) requestAnimationFrame(() => fitTerminal(replacement));
  }
}
function mergeGroup(group, target) {
  if (!groups.includes(target)) return;
  const incoming = [...tabs.values()].filter((tab) => tab.group === group);
  if (incoming.some((tab) => tab.moving)) {
    toast("请等会话移动完成后再合并分屏");
    return;
  }
  const shown = group.shown;
  for (const tab of incoming) moveToGroup(tab, target);
  if (!target.shown) target.shown = shown || nextInGroup(target);
  groups.splice(groups.indexOf(group), 1);
  terminalResize.unobserve(group.body);
  group.root.remove();
  if (focusedGroup === group) focusedGroup = target;
  activate(current || target.shown || nextInGroup(target));
}
function syncGroups() {
  $("#terminal-area").dataset.count = groups.length;
  $("#split-add").disabled =
    !tabs.size || groups.length >= 4;
  $("#file-workspace-toggle").disabled = !fileWorkspaceOpen && ![...tabs.values()].some(tab => !tab.local);
  for (const [index, group] of groups.entries()) {
    group.root.classList.toggle("focused", group === focusedGroup);
    group.nav.setAttribute("aria-label", `分屏 ${index + 1} 的终端标签`);
    group.menuButton.hidden = groups.length === 1;
    group.empty.classList.toggle("hidden", !!group.shown || fileWorkspaceOpen);
    if (fileWorkspaceOpen) {
      group.filePanel ??= createWorkspacePanel(group);
      renderWorkspaceFiles(group);
      syncWorkspaceDirectory(tabs.get(group.shown));
    }
  }
  for (const tab of tabs.values())
    tab.pane.classList.toggle("active", tab.group.shown === tab.id);
}
$("#split-add").onclick = () => {
  if (!tabs.size) return;
  addGroup();
  activate(current, false);
};
function createTabElement(tab) {
  const element = el("div", "tab");
  const select = el("button", "tab-select");
  const dot = el("span", "dot");
  const label = el("span", "tab-name", tab.session.name);
  const reconnect = el("button", "tab-reconnect");
  reconnect.append(icon("refresh"));
  const close = el("button", "close");
  close.append(icon("close"));
  select.type = reconnect.type = close.type = "button";
  dot.setAttribute("aria-hidden", "true");
  select.append(dot, label);
  reconnect.title = "重新连接";
  reconnect.onclick = (event) => {
    event.stopPropagation();
    if (isDisconnected(tab)) void refreshTerminal(tab);
  };
  close.title = tab.local ? "关闭本地终端" : "关闭连接";
  close.setAttribute("aria-label", "关闭 " + tab.session.name);
  close.onclick = (event) => {
    event.stopPropagation();
    closeTab(tab.id);
  };
  element.append(select, reconnect, close);
  element.onclick = () => activate(tab.id);
  element.ondblclick = (event) => {
    if (event.button === 0 && isDisconnected(tab) && !event.target.closest(".close, .tab-reconnect"))
      void refreshTerminal(tab);
  };
  element.oncontextmenu = (event) => {
    event.preventDefault();
    if (tab.local) return;
    api.tabMenu(tab.id).catch((error) => toast(error.message));
  };
  element.onkeydown = (event) => {
    if (!tab.local && (
      event.key === "ContextMenu" ||
      (event.shiftKey && event.key === "F10")
    )) {
      event.preventDefault();
      api.tabMenu(tab.id).catch((error) => toast(error.message));
    }
  };
  element.ondragstart = (event) => {
    if (tab.moving || tab.reconnecting || event.target.closest(".close, .tab-reconnect")) {
      event.preventDefault();
      return;
    }
    event.dataTransfer.setData(terminalDragType, tab.id);
    if (!tab.local && tab.state === "已连接")
      event.dataTransfer.setData(windowTabDragType, api.startTabDrag(tab.id));
    event.dataTransfer.effectAllowed = "move";
  };
  element.ondragend = () => {
    for (const group of groups) group.root?.classList.remove("split-drop");
  };
  return { element, select, label, reconnect, close };
}
function renderTabIndicator(tab) {
  if (!tab.header) return;
  const { element, select, label, reconnect, close } = tab.header;
  const state = tab.state === "已连接" ? "ready" : tab.state === "连接出错" ? "error"
    : tab.state === "已断开" ? "closed" : tab.state === "已退出" ? "exited" : "connecting";
  const status = tab.local && state === "ready" ? "运行中" : tab.state;
  element.dataset.connectionState = state;
  element.dataset.connection = tab.id;
  element.title = `${tab.session.name} · ${status}`;
  select.setAttribute("aria-label", element.title);
  label.textContent = tab.session.name;
  reconnect.hidden = !isDisconnected(tab);
  reconnect.disabled = tab.moving || !!tab.reconnecting;
  reconnect.setAttribute("aria-label", "重新连接 " + tab.session.name);
  close.setAttribute("aria-label", "关闭 " + tab.session.name);
  element.draggable = !tab.moving && !tab.reconnecting;
}
function renderTabs() {
  for (const tab of tabs.values()) {
    tab.header ??= createTabElement(tab);
    renderTabIndicator(tab);
    const { element, select } = tab.header;
    if (element.parentElement !== tab.group.nav) tab.group.nav.append(element);
    const visible = tab.group.shown === tab.id;
    element.classList.toggle("active", visible);
    select.setAttribute("aria-pressed", String(visible));
  }
}
const terminalMeasure = new OffscreenCanvas(1, 1).getContext("2d");
function fitTerminal(t) {
  if (
    t.moving ||
    !tabs.has(t.id) ||
    fileWorkspaceOpen ||
    t.group.shown !== t.id
  )
    return;
  const dimensions = t.fit.proposeDimensions();
  if (dimensions) {
    // xterm's DOM canvas rounds the entire line to pixels. Dividing that width
    // by the old column count can lose a column after a fold or font preview.
    // Use the same unrounded W advance as xterm, reserving its 14px scrollbar.
    const { fontSize, fontFamily, overviewRuler } = t.term.options;
    terminalMeasure.font = `${fontSize}px ${fontFamily}`;
    const cellWidth = terminalMeasure.measureText("W").width;
    const available = t.term.element.clientWidth - (overviewRuler?.width || 14);
    const cols = cellWidth > 0 ? Math.max(2, Math.floor(available / cellWidth)) : dimensions.cols;
    if (cols !== t.term.cols || dimensions.rows !== t.term.rows)
      t.term.resize(cols, dimensions.rows);
  }
  t.pane.dataset.cols = t.term.cols;
  t.pane.dataset.rows = t.term.rows;
  // resize() emits nothing when the geometry is unchanged. Always resync a ready
  // shell, including the first fit that happened before SSH finished opening.
  if (t.state === "已连接")
    sendTerminal(t, {
      type: "resize",
      cols: t.term.cols,
      rows: t.term.rows,
    });
  t.highlights?.refresh();
}
function activate(id, focus = true) {
  current = id;
  const t = tabs.get(id);
  if (t) {
    focusedGroup = t.group;
    t.group.shown = id;
  }
  syncGroups();
  api.windowTitle(t?.session.name || "工作空间");
  const remote = sshTab(t);
  $("#focused-sftp").title = $("#focused-sftp").textContent = remote?.session.name || "";
  $("#move-tab").disabled = !remote || remote.moving || remote.state !== "已连接";
  $("#cwd-help").disabled = !!t?.local;
  $("#terminal-encoding").disabled = remote?.state !== "已连接";
  $("#terminal-encoding").value = t?.encoding || "utf-8";
  $("#welcome").classList.toggle("hidden", tabs.size > 0 || fileWorkspaceOpen);
  $("#connected").classList.toggle("hidden", !tabs.size && !fileWorkspaceOpen);
  $("#workspace-title").textContent = t ? t.session.name : "概览";
  renderTabs();
  terminalSearch.activate();
  quickPasswords.activate();
  sidebar.refresh();
  if (t) {
    if (!fileWorkspaceOpen)
      requestAnimationFrame(() => {
        if (current !== t.id || fileWorkspaceOpen) return;
        fitTerminal(t);
        if (focus) t.term.focus();
      });
    $("#status").textContent = t.local
      ? `${t.session.name} · ${t.state === "已连接" ? "运行中" : t.state}`
      : `${t.session.username}@${t.session.host} · ${t.state}`;
    $("#remote-path").value = remote?.path || "";
    if (!remote) $("#file-list").replaceChildren();
  } else {
    $("#status").textContent = "就绪";
    $("#file-list").replaceChildren(el("div", "empty", "请先连接一台服务器。"));
    $("#remote-path").value = "";
  }
}
function closeTab(id, disconnect = true) {
  const t = tabs.get(id);
  if (!t) return;
  if (t.moving && disconnect) {
    toast("会话正在移动，请稍后关闭");
    return;
  }
  if (disconnect) sendTerminal(t, { type: "disconnect" });
  clearCwdQuery(t);
  terminalSearch.remove(t);
  t.highlights?.dispose();
  t.passwordPrompt?.dispose();
  t.echo?.dispose();
  t.clipboardEvents.abort();
  t.term.dispose();
  t.pane.remove();
  t.header?.element.remove();
  tabs.delete(id);
  if (t.group.shown === id) {
    t.group.shown = nextInGroup(t.group);
    const replacement = tabs.get(t.group.shown);
    if (replacement) requestAnimationFrame(() => fitTerminal(replacement));
  }
  if (current === id)
    activate(
      t.group.shown || groups.find((group) => group.shown)?.shown || null,
    );
  else {
    syncGroups();
    renderTabs();
    sidebar.refresh();
  }
  if (!tabs.size && groups.length > 1) {
    for (const group of groups.splice(1)) {
      terminalResize.unobserve(group.body);
      group.root.remove();
    }
    focusedGroup = groups[0];
    syncGroups();
  }
}
let fitFrame;
const terminalResize = new ResizeObserver(() => {
  if (fileWorkspaceOpen || fitFrame) return;
  fitFrame = requestAnimationFrame(() => {
    fitFrame = null;
    for (const group of groups) {
      const tab = tabs.get(group.shown);
      if (tab) fitTerminal(tab);
    }
  });
});
api.onEvent((m) => {
  const t = sshTab(tabs.get(m.id));
  if (!t) return;
  if (m.type === "data") {
    const bytes = Uint8Array.from(atob(m.data), (c) => c.charCodeAt(0));
    const rendered = t.echo.output(bytes);
    t.term.write(bytes, () => {
      rendered();
      api.send({ type: "ack", id: m.id, bytes: m.bytes });
    });
  } else if (m.type === "ready") {
    t.state = "已连接";
    t.term.options.disableStdin = t.moving;
    renderTabIndicator(t);
    fitTerminal(t);
    loadFiles(t, m.directory || ".");
    if (fileWorkspaceOpen) syncWorkspaceDirectory(t);
    if (current === t.id) activate(t.id);
    else sidebar.refresh();
  } else if (m.type === "closed" || m.type === "error") {
    if (m.type === "closed" && t.state === "连接出错") return;
    t.echo.reset();
    t.state = m.type === "closed" ? "已断开" : "连接出错";
    t.term.options.disableStdin = true;
    resetRemoteView(t, "SSH 已断开，可右键标签刷新终端。");
    renderTabIndicator(t);
    quickPasswords.activate();
    if (fileWorkspaceOpen) renderWorkspaceFiles(t.group);
    t.term.writeln("\r\n\x1b[31m" + (m.message || "连接已关闭") + "\x1b[0m");
    if (current === t.id) activate(t.id, false);
    else sidebar.refresh();
  } else if (m.type === "progress" && (t.transferring || t.localDragging)) {
    const text = `${m.files || 0} 个文件完成 · ${m.name?.split("/").pop() || ""} ${m.total ? Math.round((m.current / m.total) * 100) : 0}%`;
    showTransfer(t, text);
  }
});
api.localTerminal.onEvent(({ id, type, data, exitCode }) => {
  const tab = tabs.get(id);
  if (!tab?.local) return;
  if (type === "data") {
    tab.term.write(data, () => sendTerminal(tab, { type: "ack", length: data.length }));
  } else if (type === "exit") {
    tab.state = "已退出";
    tab.term.options.disableStdin = true;
    renderTabIndicator(tab);
    tab.term.writeln(`\r\n\x1b[90m本地 Shell 已退出（退出码 ${exitCode}）。\x1b[0m`);
    if (current === id) activate(id, false);
  }
});
function size(n) {
  return n < 1024
    ? n + " B"
    : n < 1048576
      ? (n / 1024).toFixed(1) + " KB"
      : (n / 1048576).toFixed(1) + " MB";
}
async function readBranch(tab, path, { ancestor = false } = {}) {
  const { tree, id, loadVersion } = tab;
  const request = api.list({ id, path });
  tree.pending.set(path, request);
  try {
    const data = await request;
    if (tree.pending.get(path) !== request || tabs.get(id) !== tab || tab.tree !== tree ||
        tab.moving || (ancestor && tab.loadVersion !== loadVersion)) return false;
    if (data.path !== path) throw new Error("远程目录已变化，请重新打开目录");
    tree.update(path, sortedFiles(data));
    return true;
  } catch (error) {
    if (!ancestor && tree.pending.get(path) === request && tab.tree === tree && current === id)
      toast("无法读取目录 " + path + "：" + error.message);
    return false;
  } finally {
    if (tree.pending.get(path) === request) tree.pending.delete(path);
  }
}

// The current directory is already usable while we discover its accessible parents.
// Some accounts can open their home directory but cannot list /home or /.
async function locateDirectory(tab) {
  const { tree, loadVersion } = tab;
  let path = tab.path;
  let changed = false;
  for (let depth = 0; depth < 8 && path !== "/"; depth++) {
    const parent = parentDirectory(path);
    if (!tree.hasChild(parent, path)) {
      if (!await readBranch(tab, parent, { ancestor: true })) break;
      if (!tree.hasChild(parent, path)) break;
      changed = true;
    }
    path = parent;
  }
  if (changed && tab.loadVersion === loadVersion) {
    tree.reveal = true;
    if (current === tab.id) renderSidebarFiles(tab);
  }
}

async function toggleDirectory(tab, path) {
  if (tab.moving || tab.state !== "已连接") return;
  const tree = tab.tree;
  if (tree.expanded(path)) tree.collapsed.add(path);
  else if (tree.directories.has(path)) tree.collapsed.delete(path);
  else if (tree.pending.has(path)) tree.pending.delete(path);
  else {
    const pending = readBranch(tab, path);
    renderSidebarFiles(tab);
    await pending;
  }
  if (current === tab.id && tab.tree === tree) renderSidebarFiles(tab);
}

async function refreshDirectory(tab, path) {
  if (path === tab.path) return loadFiles(tab, path);
  if (!tab.tree.directories.has(path) && !tab.tree.pending.has(path)) return;
  if (await readBranch(tab, path) && current === tab.id) renderSidebarFiles(tab);
}

function renderSidebarFiles(tab) {
  sidebarExplorer.render();
  renderFiles(tab, $("#file-list"), true);
  $("#upload").disabled = tab.moving || tab.state !== "已连接";
  $("#new-directory").disabled = tab.loading || tab.removing || !tab.path.startsWith("/");
  const status = $("#transfer-status");
  status.title = status.textContent = tab.transferStatus || tab.tree.selected || "点箭头展开 · 点目录名定位";
}

$("#file-list").onscroll = event => {
  const tab = activeSshTab();
  if (tab && event.target.clientHeight) tab.tree.scrollTop = event.target.scrollTop;
};
function warmLocalDrag() {
  if (localDragAvailable !== true || localDragWarmed) return;
  localDragWarmed = true;
  api.warmLocalDrag();
}
function renderFiles(t, list, tree = false) {
  highlightDropTarget(null);
  const hadFocus = list.contains(document.activeElement);
  list.tabIndex = 0;
  list.setAttribute("aria-label", tree ? "远程文件树" : "远程文件列表");
  const focusedPath = document.activeElement.closest(".file-row")?.dataset.path;
  const focusedToggle = document.activeElement.classList.contains("tree-toggle");
  const location = JSON.stringify([t.id, t.path]);
  const scrollTop = list.dataset.location === location ? list.scrollTop : 0;
  list.dataset.location = location;
  list.setAttribute("aria-busy", String(!!t.loading));
  list.replaceChildren();
  const rows = tree ? t.tree.rows(t.path) : t.files.map(file => ({ file }));
  if (!rows.length)
    list.append(
      el(
        "div",
        "empty",
        t.loading
          ? "正在读取目录…"
          : t.fileError || "目录为空，可将本地文件或文件夹拖到这里上传。",
      ),
    );
  const selected = t.tree.selected || t.path;
  let focusTarget, currentRow;
  const content = document.createDocumentFragment();
  for (const { file: f, depth } of rows) {
    const row = el("div", "file-row");
    row.classList.toggle("selected", f.path === selected);
    row.dataset.path = f.path;
    if (tree) {
      row.style.paddingLeft = Math.min(depth * 10, 44) + "px";
      if (f.path === t.path) {
        currentRow = row;
        row.setAttribute("aria-current", "location");
      }
      if (f.directory) {
        const toggle = el("button", "tree-toggle");
        const expanded = t.tree.expanded(f.path);
        const pending = t.tree.pending.has(f.path);
        toggle.append(icon(pending ? "refresh" : expanded ? "chevronDown" : "chevronRight"));
        toggle.title = pending ? "取消展开" : expanded ? "收起目录" : "展开目录";
        toggle.setAttribute("aria-label", toggle.title + " " + f.name);
        toggle.setAttribute("aria-expanded", expanded);
        toggle.setAttribute("aria-busy", pending);
        toggle.onclick = event => {
          event.stopPropagation();
          toggleDirectory(t, f.path);
        };
        row.append(toggle);
      } else row.append(el("span", "tree-spacer"));
    }
    if (f.path === focusedPath) focusTarget = focusedToggle ? row.querySelector(".tree-toggle") : row;
    row.tabIndex = 0;
    row.setAttribute("role", "button");
    let localGesture = false;
    if (!f.symlink) {
      const finder = localDragAvailable === "finder";
      row.draggable = !finder;
      if (finder) row.classList.add("finder-draggable");
      row.onpointerenter = warmLocalDrag;
      row.onpointerdown = (event) => {
        localGesture = false;
        if (finder && event.isTrusted && event.pointerType === "mouse" && event.button === 0 &&
            !event.target.closest("button") && !t.localDragging && canDragRemote(t))
          api.armFinderDrag({ id: t.id, path: f.path, directory: f.directory });
      };
      row.ondragstart = (event) => {
        if (localGesture || (finder && event.isTrusted)) event.preventDefault();
        else localGesture = startRemoteDrag(event, t.id, f.path) === true;
      };
    }
    const single = !f.symlink && (fileOpen === "single" || (tree && f.directory));
    const gesture = single ? "单击" : "双击";
    row.title = f.directory
      ? gesture + "进入目录；点击右侧带底线的箭头下载整个目录"
      : f.symlink ? "双击下载文件" : gesture + "编辑；点击右侧带底线的箭头下载文件";
    if (localDragAvailable && !f.symlink)
      row.title += localDragAvailable === "finder"
        ? "；拖动可复制到 Finder 或其他 SSH 面板"
        : "；拖动可复制到 Windows 桌面、文件夹或其他 SSH 面板";
    if (f.directory) row.dataset.directory = f.path;
    row.title = f.path + "\n" + row.title;
    row.append(fileIcon(f), el("span", "filename", f.name));
    if (!tree) row.append(el("small", "", f.directory ? "目录" : size(f.size)));
    const download = el("button", "download-one");
    download.type = "button";
    download.append(icon("download"));
    download.title = f.directory ? "下载整个目录" : "下载文件";
    download.setAttribute("aria-label", "下载 " + f.name);
    download.onclick = (e) => {
      e.stopPropagation();
      transfer(t, "download", f.path, f.directory);
    };
    row.append(download);
    const remove = el("button", "delete-one");
    remove.append(icon("trash"));
    remove.type = "button";
    remove.title = f.directory ? "删除远端目录及其内容" : "删除远端文件";
    remove.setAttribute("aria-label", "删除 " + f.name);
    remove.disabled = t.removing || t.moving || t.loading || t.state !== "已连接";
    remove.onclick = (event) => {
      event.stopPropagation();
      deleteRemote(t, f.path);
    };
    const ancestor = f.directory && containsCurrentDirectory(t, f.path);
    if (!ancestor) row.append(remove);
    if (localDragAvailable === true && !f.symlink) {
      const grip = el("button", "local-drag");
      grip.append(icon("grip"));
      grip.type = "button";
      grip.tabIndex = -1;
      grip.title = "拖到 Windows 桌面或文件夹";
      grip.setAttribute("aria-label", grip.title);
      grip.onclick = (event) => event.stopPropagation();
      grip.onpointerenter = warmLocalDrag;
      let press;
      grip.onpointerdown = (event) => {
        if (event.button !== 0 || !event.isPrimary) return;
        localGesture = true;
        event.stopPropagation();
        event.preventDefault();
        grip.setPointerCapture(event.pointerId);
        press = { id: event.pointerId, x: event.clientX, y: event.clientY };
      };
      grip.onpointermove = (event) => {
        if (!press || event.pointerId !== press.id || !(event.buttons & 1) ||
            Math.max(Math.abs(event.clientX - press.x), Math.abs(event.clientY - press.y)) < 4) return;
        press = null;
        if (grip.hasPointerCapture(event.pointerId)) grip.releasePointerCapture(event.pointerId);
        if (t.loading || t.moving || t.state !== "已连接") return;
        api.startLocalDrag({ id: t.id, path: f.path });
      };
      grip.onpointerup = grip.onpointercancel = grip.onlostpointercapture = () => { press = null; };
      grip.ondragstart = (event) => {
        event.stopPropagation();
        event.preventDefault();
      };
      row.append(grip);
    }
    const open = () => {
      if (t.loading || t.moving || t.removing || t.state !== "已连接") return;
      if (f.directory) loadFiles(t, f.path, { reveal: tree });
      else if (f.symlink) transfer(t, "download", f.path);
      else openRemoteEditor(t, f);
    };
    row.onclick = (event) => {
      if (localGesture) return;
      if (!(tree && f.directory)) {
        t.tree.selected = f.path;
        list.querySelector(".file-row.selected")?.classList.remove("selected");
        row.classList.add("selected");
        if (tree && !t.transferStatus) $("#transfer-status").title = $("#transfer-status").textContent = f.path;
      }
      if (single && event.detail <= 1) open();
    };
    row.ondblclick = (event) => {
      if (!localGesture && !event.target.closest("button") && !single) open();
    };
    row.onkeydown = (e) => {
      if (e.key === "Enter" && e.target === row) {
        e.preventDefault();
        open();
      }
    };
    if (tree) row.oncontextmenu = event => {
      const actions = [
        [f.directory ? "打开目录" : f.symlink ? "下载文件" : "编辑文本", open],
        ["复制路径", () => api.writeClipboard(f.path).catch(error => toast(error.message))],
      ];
      if (!ancestor && !remove.disabled) {
        actions.push(["重命名…", () => showFileNameDialog(t, f)], ["删除…", () => remove.click()]);
      }
      sidebarMenu(event, actions);
    };
    content.append(row);
  }
  list.append(content);
  list.scrollTop = tree ? t.tree.scrollTop : scrollTop;
  if (tree && t.tree.reveal && list.clientHeight) {
    if (currentRow) currentRow.scrollIntoView({ block: "nearest" });
    else list.scrollTop = 0;
    t.tree.reveal = false;
  }
  if (hadFocus) (focusTarget || list.querySelector(".file-row.selected") || list).focus({ preventScroll: true });
}
async function loadFiles(t, path, { keepOnError = false, historyIndex, reveal = false } = {}) {
  if (t.state !== "已连接" || t.moving || t.local) return false;
  const v = ++t.loadVersion;
  t.loading = true;
  t.workspaceDirectoryNote = "";
  t.fileError = "";
  if (current === t.id) renderSidebarFiles(t);
  if (fileWorkspaceOpen) renderWorkspaceFiles(t.group);
  try {
    const data = await api.list({ id: t.id, path });
    if (v !== t.loadVersion || !tabs.has(t.id)) return;
    const changed = t.path !== data.path;
    commitNavigation(t.navigation, data.path, historyIndex);
    t.path = data.path;
    t.files = sortedFiles(data);
    if (changed || reveal || path !== t.path || !t.tree.directories.has(t.path)) {
      t.tree.navigate(t.path, t.files);
      void locateDirectory(t);
    } else t.tree.update(t.path, t.files);
    return true;
  } catch (e) {
    if (v !== t.loadVersion || !tabs.has(t.id)) return;
    if (keepOnError) return false;
    t.fileError = e.message;
    return false;
  } finally {
    if (v === t.loadVersion && tabs.has(t.id)) {
      t.loading = false;
      if (current === t.id) {
        $("#remote-path").value = t.path;
        renderSidebarFiles(t);
      }
      if (fileWorkspaceOpen) renderWorkspaceFiles(t.group);
    }
  }
}
function showTransfer(t, message) {
  t.transferStatus = message;
  if (current === t.id) $("#transfer-status").title = $("#transfer-status").textContent = message;
  if (t.group.filePanel && t.group.shown === t.id)
    t.group.filePanel.status.textContent = message;
}
async function deleteRemote(tab, path) {
  if (containsCurrentDirectory(tab, path)) return toast("请先离开该目录");
  if (tab.transferring || tab.removing) return toast("请等待当前文件操作完成");
  const id = tab.id;
  tab.removing = true;
  if (current === tab.id) renderSidebarFiles(tab);
  if (fileWorkspaceOpen) renderWorkspaceFiles(tab.group);
  try {
    const result = await api.removeRemote({ id, path });
    if (tabs.get(id) === tab && !result.cancelled) {
      showTransfer(tab, `已删除 ${result.files} 个文件、${result.directories} 个目录`);
      await refreshDirectory(tab, parentDirectory(path));
    }
  } catch (error) {
    if (tabs.get(id) === tab) {
      toast(error.message);
      showTransfer(tab, "删除失败：" + error.message);
      // A recursive delete may have completed some entries before an error.
      await refreshDirectory(tab, parentDirectory(path));
    }
  } finally {
    if (tabs.get(id) === tab) {
      tab.removing = false;
      if (current === tab.id) renderSidebarFiles(tab);
      if (fileWorkspaceOpen) renderWorkspaceFiles(tab.group);
    }
  }
}
async function transfer(
  t,
  action,
  path,
  directory = false,
  files = null,
  token = null,
) {
  const id = t.id;
  const tab = tabs.get(id);
  if (tab?.state !== "已连接" || tab.local || tab.moving) return toast("请先连接 SSH");
  if (tab.transferring || tab.removing) {
    toast("请等待当前传输完成");
    return;
  }
  tab.transferring = true;
  showTransfer(t, "准备传输…");
  try {
    const request = { id, path };
    const r = token
      ? await api.relay({ ...request, token })
      : files
        ? await api.drop(request, files)
        : await api.transfer({ ...request, action, directory });
    if (tabs.get(id) !== tab) return;
    showTransfer(
      t,
      r?.cancelled
        ? "已取消"
        : `完成 ${r?.files || 0} 个文件 · ${size(r?.bytes || 0)}${r?.skipped ? " · 跳过 " + r.skipped + " 项" : ""}`,
    );
    if (!r?.cancelled && (token || files || action.startsWith("upload")))
      await refreshDirectory(t, path);
  } catch (error) {
    if (tabs.get(id) === tab) {
      toast(error.message);
      showTransfer(t, "传输失败：" + error.message);
    }
  } finally {
    if (tabs.get(id) === tab) tab.transferring = false;
  }
}
const remoteTokenPrefix = "jayxterm-sftp:";
function canDragRemote(tab) {
  return tab?.state === "已连接" &&
    !tab.moving && !tab.loading && !tab.removing && !tab.transferring;
}
function startRemoteDrag(event, id, path) {
  if (!canDragRemote(tabs.get(id)) || event.target.closest("button")) {
    event.preventDefault();
    return;
  }
  const token = api.remoteDrag({ id, path });
  if (!token) {
    event.preventDefault();
    return;
  }
  event.dataTransfer.effectAllowed = "copy";
  event.dataTransfer.setData(remoteDragType, token);
  if (localDragAvailable === true) {
    event.dataTransfer.setData("text/plain", remoteTokenPrefix + token);
    // Cancel Chromium's text-only drag before the helper takes over. The native
    // data object carries this same token for drops back into an SSH panel.
    event.preventDefault();
    api.startLocalDrag({ id, path, token });
    return true;
  }
}
for (const type of ["dragover", "drop"])
  document.addEventListener(type, (event) => event.preventDefault());
let highlightedDropTarget;
function highlightDropTarget(target) {
  if (target === highlightedDropTarget) return;
  highlightedDropTarget?.classList.remove("drop-active");
  highlightedDropTarget = target;
  target?.classList.add("drop-active");
}
function addFileDropZone(zone, list, getEntry) {
  const targetAt = (element) =>
    element.closest(".file-row[data-directory]") || list;
  function allowed() {
    const tab = getEntry();
    return tab?.state === "已连接" && !tab.moving && !tab.loading && !tab.transferring;
  }
  zone.addEventListener("dragover", (event) => {
    event.preventDefault();
    const types = event.dataTransfer.types;
    const accepts =
      allowed() && !event.target.closest(".explorer-tools") &&
      (types.includes("Files") ||
        types.includes(remoteDragType) ||
        types.includes("text/plain"));
    highlightDropTarget(accepts ? targetAt(event.target) : null);
    event.dataTransfer.dropEffect = accepts ? "copy" : "none";
  });
  zone.addEventListener("dragleave", (event) => {
    if (!zone.contains(event.relatedTarget)) highlightDropTarget(null);
  });
  zone.addEventListener("drop", (event) => {
    event.preventDefault();
    highlightDropTarget(null);
    if (!allowed() || event.target.closest(".explorer-tools")) return;
    const t = getEntry();
    const to = targetAt(event.target).dataset.directory || t.path;
    const data = event.dataTransfer;
    let token = data.getData(remoteDragType);
    const text = data.getData("text/plain");
    if (!token && text.startsWith(remoteTokenPrefix))
      token = text.slice(remoteTokenPrefix.length);
    const files = Array.from(data.files);
    if (token || files.length)
      // Return from Windows' OLE Drop before opening overwrite dialogs or
      // starting IPC that may need the source window's message loop.
      setTimeout(() => transfer(t, "upload", to, false, files, token), 0);
  });
}
addFileDropZone($("#files-panel"), $("#file-list"), activeSshTab);
$("#upload-file").onclick = () => {
  $("#upload-options").hidePopover();
  const t = activeSshTab();
  if (t) transfer(t, "upload", t.path);
};
$("#upload-directory").onclick = () => {
  $("#upload-options").hidePopover();
  const t = activeSshTab();
  if (t) transfer(t, "upload-directory", t.path);
};
$("#new-directory").onclick = () => {
  $("#upload-options").hidePopover();
  const tab = activeSshTab();
  if (tab) showFileNameDialog(tab);
};
function containsCurrentDirectory(tab, path) {
  return tab.path === path || tab.path.startsWith(path + "/");
}
function showFileNameDialog(tab, file) {
  const dialog = $("#file-name-dialog");
  const field = $("#file-name");
  const parent = file ? parentDirectory(file.path) : tab.path;
  const id = tab.id;
  const action = file ? "重命名" : "新建目录";
  $("#file-name-title").textContent = action;
  $("#file-name-parent").textContent = tab.session.name + " · " + parent;
  field.value = file?.name || "";
  $("#file-name-cancel").onclick = () => dialog.close();
  $("#file-name-form").onsubmit = async event => {
    event.preventDefault();
    const name = field.value;
    dialog.close();
    if (name === file?.name) return;
    if (tabs.get(id) !== tab || tab.state !== "已连接" || tab.moving) return toast("连接已变化，请重试");
    if (file?.directory && containsCurrentDirectory(tab, file.path))
      return toast("请先离开该目录");
    try {
      await api.nameRemote({ id, parent, name, previous: file?.name });
      if (tabs.get(id) !== tab) return;
      showTransfer(tab, action + "成功：" + name);
      await refreshDirectory(tab, parent);
    } catch (error) {
      toast(action + "失败：" + error.message);
    }
  };
  dialog.showModal();
  field.select();
}
function clearCwdQuery(tab) {
  clearTimeout(tab.cwdQuery?.timer);
  tab.cwdQuery = null;
}
let cwdDialogTab;
function showCwdDialog(tab) {
  cwdDialogTab = tab;
  $("#cwd-dialog").showModal();
}
function cwdCommand(host) {
  const report = (name) =>
    String.raw`printf '\033]7;file://${name}%s\007' "$(command pwd -P | sed 's/%/%25/g')"`;
  const reporter = "__jayxterm_report_cwd() { " +
    '[ "${__jayxterm_last_cwd-}" = "$PWD" ] && return 0; ' +
    '__jayxterm_last_cwd=$PWD; ' +
    String.raw`printf '\033]7;file://jayxterm-shell%s\007' "` +
    '${PWD//\\%/%25}"; };';
  const bash = [
    reporter,
    "if (( BASH_VERSINFO[0] > 5 || (BASH_VERSINFO[0] == 5 && BASH_VERSINFO[1] >= 1) )); then",
    "PROMPT_COMMAND+=(__jayxterm_report_cwd);",
    'elif [[ -n "${PROMPT_COMMAND-}" ]]; then',
    String.raw`PROMPT_COMMAND+=$'\n'__jayxterm_report_cwd;`,
    "else PROMPT_COMMAND=__jayxterm_report_cwd; fi",
  ].join(" ");
  const zsh = reporter + " typeset -ga precmd_functions; precmd_functions+=(__jayxterm_report_cwd)";
  const quote = (script) => "'" + script.replaceAll("'", "'\\''") + "'";
  // Only install a prompt hook in the interactive shell that the user confirmed.
  // Other shells still get the one-shot result and can use their native OSC 7.
  return report(host) + [
    "; case $- in *i*)",
    'if [ -n "${BASH_VERSION-}" ]; then',
    `if ! declare -F __jayxterm_report_cwd >/dev/null; then eval ${quote(bash)}; fi;`,
    'elif [ -n "${ZSH_VERSION-}" ]; then',
    `if ! typeset -f __jayxterm_report_cwd >/dev/null; then eval ${quote(zsh)}; fi;`,
    "fi;; esac",
  ].join(" ");
}
$("#sync-cwd").onclick = () => {
  $("#upload-options").hidePopover();
  const t = activeSshTab();
  if (t?.state !== "已连接" || t.moving) {
    toast("请先连接 SSH");
    return;
  }
  if (t.shellDirectory) loadFiles(t, t.shellDirectory);
  else if (t.cwdQuery) toast("正在等候 Shell 返回目录");
  else showCwdDialog(t);
};
$("#cwd-query").onclick = () => {
  const dialog = $("#cwd-dialog");
  const tab = cwdDialogTab;
  if (tab?.state !== "已连接" || tabs.get(tab.id) !== tab || tab.moving || tab.term.options.disableStdin) {
    dialog.close();
    toast("请先连接 SSH");
    return;
  }
  if (tab.term.buffer.active.type === "alternate") {
    dialog.close();
    toast("请先退出 Vim 等全屏程序，回到 Shell 提示符后再同步");
    return;
  }
  if (tab.cwdQuery) {
    dialog.close();
    toast("正在等候 Shell 返回目录");
    return;
  }
  const host = `jayxterm-query-${crypto.randomUUID()}`;
  tab.cwdQuery = {
    host,
    timer: setTimeout(() => {
      clearCwdQuery(tab);
      if (current === tab.id)
        toast("未收到目录，请回到空白的 Shell 提示符后重试");
    }, 5000),
  };
  dialog.close();
  if (current === tab.id && !fileWorkspaceOpen) tab.term.focus();
  api.send({ type: "input", id: tab.id, data: cwdCommand(host) + "\r" });
};
const sidebarExplorer = createFileExplorer({
  mount: $("#file-explorer-tools"), scope: $("#files-panel"), getTab: activeSshTab,
  navigate: loadFiles, api, toast, sidebar: true,
});
installSidebarResize($(".sidebar"), $("#sidebar-resize"));
function createWorkspacePanel(group) {
  const root = el("section", "workspace-files");
  root.setAttribute("aria-label", "远程文件");
  const tools = el("div", "");
  const list = el("div", "file-list");
  const status = el("div", "transfer-status");
  const empty = el("button", "group-empty hidden");
  empty.type = "button";
  root.append(tools, list, status, empty);
  group.body.append(root);

  const tab = () => sshTab(tabs.get(group.shown));
  const focusGroup = () => {
    if (focusedGroup === group) return;
    focusedGroup = group;
    activate(group.shown, false);
  };
  root.addEventListener("focusin", focusGroup);
  root.addEventListener("pointerdown", focusGroup);
  empty.onclick = () => {
    focusGroup();
    if (!tab()) sidebar.showConnections();
  };
  const explorer = createFileExplorer({ mount: tools, scope: root, getTab: tab, navigate: loadFiles, api, toast });
  addFileDropZone(root, list, tab);
  return { form: explorer.form, input: explorer.input, tools, explorer, list, status, empty };
}
function renderWorkspaceFiles(group) {
  const panel = group.filePanel;
  if (!panel) return;
  const tab = tabs.get(group.shown);
  panel.explorer.render();
  const ready = !tab?.local && tab?.state === "已连接" && !tab.moving;
  const previous = panel.rendered;
  const state = { tab, ready, path: tab?.path, files: tab?.files, loading: tab?.loading,
    status: tab?.state, removing: tab?.removing, directoryNote: tab?.workspaceDirectoryNote, fileError: tab?.fileError };
  if (previous && Object.keys(state).every((key) => state[key] === previous[key])) return;
  panel.rendered = state;
  panel.tools.classList.toggle("hidden", !ready);
  panel.list.classList.toggle("hidden", !ready);
  panel.status.classList.toggle("hidden", !ready);
  panel.empty.classList.toggle("hidden", ready);
  panel.empty.textContent = tab?.moving
    ? "会话正在移动…"
    : tab?.local ? "此分屏是本地终端" : tab?.state || "拖入终端标签，或在左侧连接会话";
  if (!ready) {
    panel.list.replaceChildren();
    return;
  }
  if (previous?.tab !== tab || previous.path !== tab.path || tab.loading)
    panel.input.value = tab.path;
  panel.status.textContent = tab.workspaceDirectoryNote || tab.transferStatus || "拖到其他分屏或窗口即可复制";
  renderFiles(tab, panel.list);
}
async function syncWorkspaceDirectory(tab) {
  if (tab?.state !== "已连接" || tab.local || tab.moving || tab.group.shown !== tab.id ||
      tab.workspaceSyncVersion === fileWorkspaceVersion) return;
  const version = fileWorkspaceVersion;
  tab.workspaceSyncVersion = version;
  if (tab.workspaceDirectoryNote) {
    tab.workspaceDirectoryNote = "";
    renderWorkspaceFiles(tab.group);
  }
  const stillVisible = () => fileWorkspaceOpen && fileWorkspaceVersion === version &&
    tabs.get(tab.id) === tab && !tab.moving && tab.state === "已连接" && tab.group.shown === tab.id;
  const listVersion = tab.loadVersion;
  // Prefer a directory report from the interactive shell. Servers that do
  // not report one may expose the PTY process's directory on a separate channel.
  const directory = tab.shellDirectory || await api.shellDirectory(tab.id).catch(() => null);
  if (!stillVisible() || listVersion !== tab.loadVersion) return;
  const target = tab.shellDirectory || directory;
  if (target) {
    if (target === tab.path && !tab.loading && !tab.fileError) return;
    const loaded = await loadFiles(tab, target, { keepOnError: true });
    if (loaded !== false || !stillVisible() || tab.loadVersion !== listVersion + 1) return;
    if (tab.path === ".") {
      await loadFiles(tab, ".");
      if (tab.loadVersion !== listVersion + 2) return;
    }
  }
  if (!stillVisible()) return;
  tab.workspaceDirectoryNote = "未能同步 SSH 当前目录，已保留原目录";
  renderWorkspaceFiles(tab.group);
}
function toggleFileWorkspace(focus = true) {
  fileWorkspaceOpen = !fileWorkspaceOpen;
  fileWorkspaceVersion++;
  $("#terminal-area").classList.toggle("show-file-space", fileWorkspaceOpen);
  const button = $("#file-workspace-toggle");
  button.querySelector("svg").replaceWith(icon(fileWorkspaceOpen ? "shell" : "folder"));
  button.querySelector("span").textContent = fileWorkspaceOpen ? "返回终端" : "文件空间";
  button.setAttribute("aria-pressed", String(fileWorkspaceOpen));
  highlightDropTarget(null);
  activate(current, !fileWorkspaceOpen && focus);
  if (!fileWorkspaceOpen)
    requestAnimationFrame(() => {
      for (const group of groups) {
        const tab = tabs.get(group.shown);
        if (tab && tab.id !== current) fitTerminal(tab);
      }
    });
}
$("#file-workspace-toggle").onclick = () => toggleFileWorkspace();
function markMoving(t, moving) {
  t.echo.reset();
  t.moving = moving;
  t.term.options.disableStdin = moving || t.state !== "已连接";
  t.pane.classList.toggle("moving", moving);
  quickPasswords.activate();
  if (fileWorkspaceOpen) renderWorkspaceFiles(t.group);
  if (current === t.id) {
    $("#move-tab").disabled = moving || t.state !== "已连接";
    sidebarExplorer.render();
  }
}
api.onWindow(async (m) => {
  if (m.type === "file-bookmarks-changed") {
    void sidebarExplorer.reloadBookmarks(m.sessionId);
    for (const group of groups) void group.filePanel?.explorer.reloadBookmarks(m.sessionId);
    return;
  }
  if (m.type === "passwords-changed") {
    if (quickPasswordsEnabled) quickPasswords.refresh();
    return;
  }
  if (m.type === "duplicate-tab") {
    await duplicateTab(tabs.get(m.id));
    return;
  }
  if (m.type === "refresh-tab") {
    await refreshTerminal(tabs.get(m.id));
    return;
  }
  if (m.type === "local-drag-status") {
    const tab = tabs.get(m.id);
    if (tab) {
      tab.localDragging = m.active;
      if (m.message) showTransfer(tab, m.message);
    }
    return;
  }
  if (m.type === "settings-changed") {
    updateSettings(m.settings);
    if ($("#editor").open) loadSessionHistory();
    if ($("#password-dialog").open) loadConnectHistory();
    return;
  }
  if (m.type === "remote-text-saved") {
    const tab = tabs.get(m.id);
    if (tab) refreshDirectory(tab, m.directory);
    return;
  }
  if (m.type === "clipboard") {
    await terminalClipboard(tabs.get(m.id), m.action);
    return;
  }
  if (m.type === "sessions-changed") {
    sessions = await api.sessions();
    renderSessions();
    return;
  }
  if (m.type === "notice") {
    toast(m.message);
    return;
  }
  if (m.type === "settled") {
    const t = tabs.get(m.id);
    if (t) {
      markMoving(t, false);
      loadFiles(t, t.path);
    }
    return;
  }
  if (m.type !== "request") return;
  const { id } = m.payload;
  let result;
  try {
    if (m.action === "prepare") {
      const t = tabs.get(id);
      if (
        !t ||
        t.transferring ||
        t.loading ||
        t.cwdQuery ||
        t.state !== "已连接"
      )
        throw new Error("当前会话暂时无法移动");
      markMoving(t, true);
      // Drain received terminal output before the one-off snapshot. Never poll buffers.
      await new Promise((resolve) => t.term.write("", resolve));
      const { SerializeAddon } = await import("@xterm/addon-serialize");
      const serializer = new SerializeAddon();
      t.term.loadAddon(serializer);
      try {
        result = {
          session: t.session,
          encoding: t.encoding,
          path: t.path,
          navigation: t.navigation,
          shellDirectory: t.shellDirectory,
          cols: t.term.cols,
          rows: t.term.rows,
          distanceFromBottom:
            t.term.buffer.active.baseY - t.term.buffer.active.viewportY,
          screen: serializer.serialize({ scrollback: 3000 }),
        };
      } finally {
        serializer.dispose();
      }
    } else if (m.action === "restore") {
      if (tabs.has(id)) throw new Error("目标窗口已有该连接");
      const t = createTerminal(m.payload.session, id, { moving: true });
      t.encoding = m.payload.encoding;
      t.path = m.payload.path;
      t.navigation = createNavigation(m.payload.navigation);
      t.shellDirectory = m.payload.shellDirectory;
      t.state = "已连接";
      t.term.resize(m.payload.cols, m.payload.rows);
      await new Promise((resolve) => t.term.write(m.payload.screen, resolve));
      t.restoreDistance = m.payload.distanceFromBottom;
    } else if (m.action === "commit") {
      const t = tabs.get(id);
      if (!t) throw new Error("目标标签已关闭");
      markMoving(t, false);
      t.term.options.disableStdin = true;
      t.pane.classList.add("moving");
      activate(id);
      fitTerminal(t);
      t.term.scrollToLine(
        Math.max(0, t.term.buffer.active.baseY - (t.restoreDistance || 0)),
      );
      delete t.restoreDistance;
    } else if (m.action === "release" || m.action === "discard") {
      closeTab(id, false);
    } else if (m.action === "rollback") {
      const t = tabs.get(id);
      if (t) {
        markMoving(t, false);
        if (current === id) activate(id);
      }
    }
    api.windowReply({ token: m.token, result });
  } catch (error) {
    api.windowReply({ token: m.token, error: error.message });
  }
});
$("#new-window").onclick = () => {
  $("#window-tools-options").hidePopover();
  api.newWindow();
};
const importDialog = $("#session-import-dialog");
const importList = $("#session-import-rows");
const importSummary = $("#session-import-summary");
const applyImportButton = $("#session-import-apply");
const cancelImportButton = $("#session-import-cancel");
const importError = $("#session-import-error");
let importPreview, importChoices;
let exchangingSessions = false;
function renderImportSummary() {
  const added = importChoices.filter((choice) => choice === "add").length;
  const skipped = importChoices.filter((choice) => choice === "skip").length;
  const updated = importChoices.length - added - skipped;
  importSummary.value = `新增 ${added} · 更新 ${updated} · 跳过 ${skipped}`;
  applyImportButton.disabled = added + updated === 0;
}
function importRow(item, index) {
  const row = el("div", "session-import-row");
  row.setAttribute("role", "listitem");
  const heading = el("div", "import-item");
  heading.append(el("strong", "", item.name || "未命名会话"));
  row.append(heading);
  if (item.reason) {
    heading.append(el("small", "", item.reason));
    row.append(el("span", "import-skip", "跳过"));
    return row;
  }
  heading.append(el("small", "", `${item.username}@${item.host}:${item.port}${item.group ? " · " + item.group : ""}`));
  if (item.authType === "key") heading.append(el("small", "", "SSH 密钥 · " + item.privateKeyPath));
  const select = el("select", "import-action");
  select.setAttribute("aria-label", "处理会话 " + item.name);
  const possibleMatch = item.duplicate || item.matches.length > 0;
  select.append(new Option(possibleMatch ? "保留两条" : "新增", "add"), new Option("跳过", "skip"));
  for (const match of item.matches) {
    const detail = [match.group || "未分组", match.encoding?.toUpperCase() || "UTF-8",
      match.authType === "key" ? "SSH 密钥" : match.hasPassword ? "已保存密码" : "未保存密码"].join(" · ");
    select.append(new Option(`更新「${match.name}」 · ${detail}`, "update:" + match.id));
  }
  select.value = importChoices[index];
  row.append(select);
  if (possibleMatch) {
    const details = el("div", "import-details");
    const note = el("small", "", item.matches.length
      ? "可能重复 · 已有会话使用相同主机、端口和用户名"
      : "可能重复 · 本批次已有相同主机、端口和用户名的会话");
    const changes = el("div", "import-changes");
    changes.hidden = true;
    details.append(note, changes);
    row.append(details);
    select.onchange = () => {
      const match = item.matches.find(({ id }) => select.value === "update:" + id);
      changes.hidden = !match;
      if (match) {
        const rows = [];
        if (match.name !== item.name)
          rows.push(el("div", "", `名称　${match.name} → ${item.name}`));
        if (item.group && item.group !== match.group)
          rows.push(el("div", "", `分组　${match.group || "未分组"} → ${item.group}`));
        if (!rows.length) rows.push(el("div", "", "名称和分组相同"));
        rows.push(el("small", "", "继续使用已有会话的认证配置和终端编码"));
        changes.replaceChildren(...rows);
      }
      importChoices[index] = select.value;
      renderImportSummary();
    };
  } else {
    select.onchange = () => {
      importChoices[index] = select.value;
      renderImportSummary();
    };
  }
  return row;
}
async function chooseSessionImport(format) {
  if (exchangingSessions) return;
  exchangingSessions = true;
  $("#window-tools-options").hidePopover();
  try {
    const preview = await api.previewSessionImport(format);
    if (!preview) return;
    importPreview = preview;
    importChoices = preview.rows.map((item) =>
      item.reason || item.duplicate || item.matches.length ? "skip" : "add");
    $("#session-import-source").textContent = (format === "xshell" ? "Xshell · " : "OpenSSH · ") + preview.file;
    importList.replaceChildren(...preview.rows.map(importRow));
    importError.hidden = true;
    renderImportSummary();
    importDialog.showModal();
  } catch (error) {
    toast(error.message);
  } finally {
    exchangingSessions = false;
  }
}
$("#import-xshell").onclick = () => chooseSessionImport("xshell");
$("#import-openssh").onclick = () => chooseSessionImport("ssh");
cancelImportButton.onclick = () => importDialog.close();
importDialog.oncancel = (event) => { if (exchangingSessions) event.preventDefault(); };
importDialog.onclose = () => {
  // A native close event can arrive after the next file has already opened.
  if (importDialog.open) return;
  importPreview = null;
  importList.replaceChildren();
};
$("#session-import-form").onsubmit = async (event) => {
  event.preventDefault();
  if (!importPreview || exchangingSessions || applyImportButton.disabled) return;
  exchangingSessions = true;
  applyImportButton.disabled = cancelImportButton.disabled = true;
  importError.hidden = true;
  try {
    const result = await api.applySessionImport({ token: importPreview.token, choices: importChoices });
    sessions = result.sessions;
    renderSessions();
    importDialog.close();
    sidebar.showConnections();
    toast(`导入完成 · 新增 ${result.added} · 更新 ${result.updated} · 跳过 ${result.skipped}`);
  } catch (error) {
    importError.textContent = error.message;
    importError.hidden = false;
  } finally {
    exchangingSessions = false;
    cancelImportButton.disabled = false;
    if (importDialog.open) renderImportSummary();
  }
};
$("#export-openssh").onclick = async () => {
  if (exchangingSessions) return;
  exchangingSessions = true;
  $("#window-tools-options").hidePopover();
  try {
    const result = await api.exportSshConfig();
    if (result) toast(`已导出 ${result.count} 条会话${result.skipped ? "，跳过无效会话 " + result.skipped + " 条" : ""}`);
  } catch (error) {
    toast(error.message);
  } finally {
    exchangingSessions = false;
  }
};
$("#move-tab").onclick = async () => {
  $("#window-tools-options").hidePopover();
  if (activeSshTab())
    try {
      await api.moveTab({ id: current });
    } catch (e) {
      toast(e.message);
    }
};
$("#window-picker").onclick = async () => {
  $("#window-tools-options").hidePopover();
  const list = $("#window-list");
  list.replaceChildren();
  const windows = await api.windows();
  for (const w of windows) {
    const row = el("div", "window-row");
    row.append(el("span", "", w.title + " · " + w.count + " 个连接"));
    const focus = el("button", "", "切换");
    focus.onclick = () => {
      api.focusWindow(w.id);
      $("#windows-dialog").close();
    };
    row.append(focus);
    if (w.id !== windowId && activeSshTab()) {
      const move = el("button", "", "移到此窗口");
      move.onclick = async () => {
        const id = current;
        $("#windows-dialog").close();
        try {
          await api.moveTab({ id, target: w.id });
        } catch (e) {
          toast(e.message);
        }
      };
      row.append(move);
    }
    list.append(row);
  }
  $("#windows-dialog").showModal();
};
$("#windows-close").onclick = () => $("#windows-dialog").close();
function activateAdjacentTab(step) {
  const ids = [...tabs.values()].filter(tab => tab.group === focusedGroup).map(tab => tab.id);
  if (ids.length) activate(ids[(ids.indexOf(current) + step + ids.length) % ids.length]);
}
const shortcutActions = {
  openLocalTerminal: openPreferredLocalTerminal,
  newWindow: () => api.newWindow().catch(error => toast(error.message)),
  switchWindow: () => $("#window-picker").click(),
  previousTab: () => activateAdjacentTab(-1),
  nextTab: () => activateAdjacentTab(1),
};
document.addEventListener("keydown", (event) => {
  const binding = shortcutFromEvent(event);
  if (!binding || document.querySelector("dialog[open]")) return;
  const match = Object.entries(commandShortcuts).find(([, value]) => value === binding);
  if (!match) return;
  const [command] = match;
  event.preventDefault();
  event.stopPropagation();
  if (!event.repeat || command === "previousTab" || command === "nextTab") shortcutActions[command]();
}, true);
const { id: windowId, number: windowNumber } = await api.windowReady();
$("#window-label").textContent = "窗口 " + windowNumber;
try {
  const [savedSessions, settings, dragAvailable] = await Promise.all([
    api.sessions(), api.settings(), api.localDragAvailable(),
  ]);
  localDragAvailable = dragAvailable;
  sessions = savedSessions;
  updateSettings(settings);
  renderSessions();
} catch (e) {
  toast(e.message);
}
