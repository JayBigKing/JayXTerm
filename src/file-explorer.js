import { parentDirectory, pathSegments } from "./file-navigation.mjs";
import { fileIcon } from "./file-icons.js";

const element = (tag, className, text) => {
  const node = document.createElement(tag);
  node.className = className;
  if (text) node.textContent = text;
  return node;
};
const drawings = {
  back: "m11 4-6 6 6 6M5 10h11",
  forward: "m9 4 6 6-6 6M4 10h11",
  up: "m4 10 6-6 6 6M10 4v12",
  refresh: "M16 7a6.5 6.5 0 1 0 .5 5M16 3v4h-4",
  pin: "m7 2 7 2-2 4 2 4-5-1-3 3-1-5 3-2ZM6 14l-3 3",
  quick: "m10 2 2.5 5.1 5.6.8-4 4 .9 5.6-5-2.6-5 2.6.9-5.6-4-4 5.6-.8Z",
  edit: "m12 3 5 5M3 17l1-5L14 2l4 4L8 16Z",
  remove: "m5 5 10 10M15 5 5 15",
};
function button(action, title, label) {
  const node = element("button", "explorer-button");
  node.type = "button";
  node.dataset.action = action;
  node.title = title;
  node.setAttribute("aria-label", title);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  for (const [key, value] of Object.entries({ viewBox: "0 0 20 20", fill: "none", stroke: "currentColor", "stroke-width": "1.5", "stroke-linecap": "round", "stroke-linejoin": "round", "aria-hidden": "true" })) svg.setAttribute(key, value);
  const path = document.createElementNS(svg.namespaceURI, "path");
  path.setAttribute("d", drawings[action]);
  svg.append(path);
  node.append(svg);
  if (label) node.append(element("span", "", label));
  return node;
}
const sessionKey = (tab) => tab && JSON.stringify([tab.id, tab.moving, tab.session.id, tab.session.host, tab.session.port, tab.session.username]);
const bookmarkContext = tab => ({ sessionId: tab.session.id, connectionId: tab.id });

export function createFileExplorer({ mount, scope, getTab, navigate, api, toast, sidebar = false }) {
  mount.classList.add("explorer-tools");
  scope.tabIndex = -1;
  const toolbar = element("div", "explorer-toolbar");
  toolbar.setAttribute("role", "group");
  toolbar.setAttribute("aria-label", "目录导航");
  const back = button("back", "后退（Alt+←）");
  const forward = button("forward", "前进（Alt+→）");
  const up = button("up", "上一级（Alt+↑）");
  const refresh = button("refresh", "刷新（F5）");
  const pin = button("pin", "固定当前目录到快速访问", "固定");
  toolbar.append(back, forward, up, refresh, pin);
  const form = element("form", "pathbar explorer-address");
  const crumbs = element("div", "explorer-breadcrumbs");
  crumbs.tabIndex = 0;
  crumbs.setAttribute("role", "group");
  crumbs.setAttribute("aria-label", "目录路径，按 Enter 编辑");
  const input = element("input", "explorer-path-input");
  input.setAttribute("aria-label", "远程目录");
  input.autocomplete = "off";
  input.spellcheck = false;
  input.value = ".";
  const go = element("button", "explorer-go", "↵");
  go.title = "打开目录";
  go.setAttribute("aria-label", "打开目录");
  const edit = button("edit", "编辑路径（Ctrl+L）");
  input.hidden = go.hidden = true;
  const quickButton = button("quick", "快速访问");
  const quick = element("div", "explorer-quick");
  quick.popover = "auto";
  quick.setAttribute("role", "group");
  quick.setAttribute("aria-label", "快速访问");
  quickButton.popoverTargetElement = quick;
  form.append(crumbs, input, go, edit, quickButton);
  const shortcuts = element("div", "explorer-shortcuts");
  quick.append(element("div", "explorer-quick-title", "快速访问"), shortcuts);
  const notice = element("div", "explorer-notice");
  notice.setAttribute("role", "status");
  notice.hidden = true;
  mount.append(notice, form, quick, toolbar);
  if (sidebar) {
    for (const [node, id] of [[form, "path-form"], [input, "remote-path"], [back, "file-back"],
      [forward, "file-forward"], [up, "up"], [refresh, "refresh"], [pin, "file-pin"]]) node.id = id;
  }
  let displayedTab = null, displayedPath, bookmarkKey, items = [], requestVersion = 0, pending = false;
  let bookmarksReady = false, bookmarkError = "", quickStamp;
  const ready = () => {
    const tab = getTab();
    return tab?.state === "已连接" && !tab.local && !tab.moving && !tab.loading && !tab.removing;
  };
  const editing = () => !input.hidden;
  function editAddress(show = true) {
    if (show && !ready()) return;
    input.hidden = go.hidden = !show;
    crumbs.hidden = edit.hidden = show;
    input.value = getTab()?.path || "";
    if (show) {
      quick.hidePopover();
      input.focus();
      input.select();
    }
  }
  function visit(path, options) {
    if (ready()) void navigate(getTab(), path, options);
  }
  function step(offset) {
    const tab = getTab();
    const index = (tab?.navigation?.index ?? -1) + offset;
    const path = tab?.navigation?.entries[index];
    if (path) visit(path, { historyIndex: index });
  }
  back.onclick = () => step(-1);
  forward.onclick = () => step(1);
  up.onclick = () => visit(parentDirectory(getTab()?.path));
  refresh.onclick = () => visit(getTab()?.path);
  edit.onclick = () => editAddress();
  crumbs.onclick = event => { if (!event.target.closest("button")) editAddress(); };
  crumbs.onkeydown = event => {
    if (event.key === "Enter" && event.target === crumbs) { event.preventDefault(); editAddress(); }
  };
  form.onsubmit = event => {
    event.preventDefault();
    const path = input.value;
    if (!path || !ready()) return;
    editAddress(false);
    visit(path);
  };
  form.addEventListener("focusout", () => {
    // Hiding the focused breadcrumb can emit a blur before the input receives
    // focus. Decide after that synchronous focus transition has completed.
    queueMicrotask(() => { if (!form.contains(document.activeElement)) editAddress(false); });
  });
  scope.addEventListener("keydown", event => {
    if (event.defaultPrevented || event.isComposing || event.shiftKey) return;
    // Inline bookmark naming keeps normal input keyboard behavior.
    if (event.target.closest(".bookmark-editor")) return;
    let action;
    if (event.altKey && !event.ctrlKey && !event.metaKey) {
      if (event.key === "ArrowLeft") action = () => step(-1);
      if (event.key === "ArrowRight") action = () => step(1);
      if (event.key === "ArrowUp") action = () => up.click();
    } else if (!event.altKey && (event.ctrlKey || event.metaKey) && event.code === "KeyL") action = () => editAddress();
    else if (!event.altKey && !event.ctrlKey && !event.metaKey && event.key === "F5") action = () => refresh.click();
    else if (event.key === "Escape" && editing()) action = () => { editAddress(false); crumbs.focus(); };
    if (action) { event.preventDefault(); event.stopPropagation(); action(); }
  });
  async function reloadBookmarks(sessionId) {
    const tab = getTab();
    if (!tab || tab.local || tab.moving || (sessionId && sessionId !== tab.session.id)) return;
    const key = sessionKey(tab), version = ++requestVersion;
    try {
      const result = await api.fileBookmarks.list(bookmarkContext(tab));
      if (version !== requestVersion || key !== sessionKey(getTab())) return;
      items = result;
      bookmarksReady = true;
      bookmarkError = "";
    } catch (error) {
      if (version !== requestVersion || key !== sessionKey(getTab())) return;
      bookmarkError = "快速访问读取失败，点击重试";
      bookmarksReady = false;
    }
    render();
  }
  async function changeBookmark(operation) {
    if (pending) return;
    pending = true;
    render();
    try {
      await operation();
      await reloadBookmarks();
    } catch (error) { toast(error.message); }
    finally { pending = false; render(); }
  }
  pin.onclick = () => {
    const tab = getTab();
    if (!ready() || !bookmarksReady || pending || !tab.path.startsWith("/")) return;
    const context = bookmarkContext(tab), path = tab.path;
    void changeBookmark(() => items.some(item => item.path === path)
      ? api.fileBookmarks.remove({ ...context, path })
      : api.fileBookmarks.save({ ...context, path }));
  };
  function renameBookmark(row, item, context) {
    const editor = element("form", "bookmark-editor");
    const name = element("input", "");
    name.value = item.label;
    name.maxLength = 80;
    name.required = true;
    name.setAttribute("aria-label", "快速访问名称");
    const save = element("button", "", "保存");
    const cancel = element("button", "", "取消");
    cancel.type = "button";
    const restore = () => { quickStamp = null; render(); };
    cancel.onclick = restore;
    editor.onkeydown = event => { if (event.key === "Escape") { event.preventDefault(); restore(); } };
    editor.onsubmit = event => {
      event.preventDefault();
      const label = name.value;
      void changeBookmark(() => api.fileBookmarks.save({ ...context, path: item.path, label }));
    };
    editor.append(name, save, cancel);
    row.replaceChildren(editor);
    name.focus(); name.select();
  }
  function renderQuick(tab) {
    const enabled = ready();
    const stamp = JSON.stringify([bookmarkKey, items, enabled, pending, bookmarkError, bookmarksReady, tab?.path]);
    if (stamp === quickStamp) return;
    quickStamp = stamp;
    const hadFocus = shortcuts.contains(document.activeElement);
    shortcuts.replaceChildren();
    const add = (label, path, pinned = false) => {
      const row = element("div", "explorer-shortcut");
      const open = element("button", "shortcut-open");
      open.type = "button";
      open.title = pinned ? path : label === "主目录" ? "服务器的默认 SFTP 目录" : path;
      open.dataset.path = path;
      open.disabled = !enabled;
      if (path === tab?.path) open.setAttribute("aria-current", "location");
      open.append(fileIcon({ directory: true, name: label }), element("span", "", label));
      open.onclick = () => {
        quick.hidePopover();
        visit(path);
      };
      row.append(open);
      if (pinned) {
        row.dataset.bookmarkPath = path;
        const rename = button("edit", "修改快速访问名称");
        const remove = button("remove", "取消固定 " + label);
        rename.disabled = remove.disabled = pending;
        const context = bookmarkContext(tab);
        rename.onclick = () => renameBookmark(row, { path, label }, context);
        remove.onclick = () => { void changeBookmark(() => api.fileBookmarks.remove({ ...context, path })); };
        row.append(rename, remove);
      }
      shortcuts.append(row);
    };
    add("主目录", ".");
    add("根目录", "/");
    for (const item of items) add(item.label, item.path, true);
    if (bookmarkError) {
      const retry = element("button", "bookmark-retry", bookmarkError);
      retry.type = "button";
      retry.onclick = () => { void reloadBookmarks(); };
      shortcuts.append(retry);
    }
    if (hadFocus) quickButton.focus({ preventScroll: true });
  }
  function render() {
    const hadFocus = scope.contains(document.activeElement);
    const tab = getTab(), enabled = ready();
    const key = sessionKey(tab);
    if (key !== bookmarkKey) {
      bookmarkKey = key; items = []; bookmarksReady = false; bookmarkError = "";
      requestVersion++;
      if (tab && !tab.local) void reloadBookmarks();
    }
    if (tab !== displayedTab || tab?.path !== displayedPath) {
      quick.hidePopover();
      displayedTab = tab; displayedPath = tab?.path;
      editAddress(false);
      crumbs.replaceChildren();
      for (const segment of pathSegments(tab?.path)) {
        if (crumbs.childNodes.length) crumbs.append(element("span", "breadcrumb-separator", "›"));
        const part = element("button", "breadcrumb", segment.label);
        part.type = "button";
        part.title = segment.path;
        part.dataset.path = segment.path;
        if (segment.path === tab.path) part.setAttribute("aria-current", "location");
        part.onclick = () => visit(segment.path);
        crumbs.append(part);
      }
      if (!crumbs.childNodes.length) crumbs.append(element("span", "", "连接服务器后浏览文件"));
      requestAnimationFrame(() => { crumbs.scrollLeft = crumbs.scrollWidth; });
    }
    const history = tab?.navigation;
    back.disabled = !enabled || !(history?.index > 0);
    forward.disabled = !enabled || !history || history.index >= history.entries.length - 1;
    up.disabled = !enabled || !tab?.path?.startsWith("/") || tab.path === "/";
    refresh.disabled = edit.disabled = quickButton.disabled = !enabled;
    input.disabled = go.disabled = !enabled;
    for (const part of crumbs.querySelectorAll("button")) part.disabled = !enabled;
    const pinned = items.some(item => item.path === tab?.path);
    pin.disabled = !enabled || pending || !bookmarksReady || !tab?.path?.startsWith("/");
    pin.setAttribute("aria-pressed", String(pinned));
    pin.title = pinned ? "取消固定当前目录" : "固定当前目录到快速访问";
    pin.setAttribute("aria-label", pin.title);
    pin.lastChild.textContent = pinned ? "已固定" : "固定";
    notice.textContent = tab?.loading ? "正在读取目录…" : tab?.fileError ? "无法读取目录：" + tab.fileError : "";
    notice.hidden = !notice.textContent;
    notice.classList.toggle("error", !!tab?.fileError);
    renderQuick(tab);
    if (hadFocus && !scope.contains(document.activeElement)) scope.focus({ preventScroll: true });
  }
  render();
  return { form, input, render, reloadBookmarks };
}

export function installSidebarResize(sidebar, handle) {
  const storageKey = "jayxterm.sidebarWidth";
  const maximum = () => Math.max(224, Math.min(560, window.innerWidth * 0.55));
  const setWidth = value => {
    const width = Math.round(Math.max(224, Math.min(maximum(), value)));
    sidebar.style.setProperty("--sidebar-width", width + "px");
    handle.setAttribute("aria-valuenow", width);
    handle.setAttribute("aria-valuemax", Math.floor(maximum()));
  };
  const persist = () => { try { localStorage.setItem(storageKey, sidebar.getBoundingClientRect().width); } catch {} };
  let saved;
  try { saved = Number(localStorage.getItem(storageKey)); } catch {}
  setWidth(saved >= 224 ? saved : 300);
  handle.onpointerdown = event => {
    if (event.button !== 0) return;
    event.preventDefault();
    handle.focus();
    handle.setPointerCapture(event.pointerId);
    document.body.classList.add("resizing-sidebar");
  };
  handle.onpointermove = event => {
    if (handle.hasPointerCapture(event.pointerId)) setWidth(event.clientX - sidebar.getBoundingClientRect().left);
  };
  handle.onpointerup = event => { if (handle.hasPointerCapture(event.pointerId)) handle.releasePointerCapture(event.pointerId); };
  handle.onlostpointercapture = handle.onpointercancel = () => { document.body.classList.remove("resizing-sidebar"); persist(); };
  handle.ondblclick = () => { setWidth(300); persist(); };
  handle.onkeydown = event => {
    let width = sidebar.getBoundingClientRect().width;
    if (event.key === "ArrowLeft") width -= 10;
    else if (event.key === "ArrowRight") width += 10;
    else if (event.key === "Home") width = 224;
    else if (event.key === "End") width = maximum();
    else return;
    event.preventDefault(); setWidth(width); persist();
  };
  window.addEventListener("resize", () => setWidth(sidebar.getBoundingClientRect().width));
}
