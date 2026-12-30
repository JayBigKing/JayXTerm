import { icon } from "./icons.js";

const $ = selector => document.querySelector(selector);
const address = session => `${session.username}@${session.host}:${session.port}`;

export function sidebarMenu(event, actions) {
  event.preventDefault();
  const menu = $("#sidebar-menu");
  menu.replaceChildren();
  for (const [label, action] of actions) {
    const button = document.createElement("button");
    button.textContent = label;
    button.onclick = () => {
      menu.hidePopover();
      action();
    };
    menu.append(button);
  }
  menu.showPopover();
  menu.style.left = Math.min(event.clientX, innerWidth - menu.offsetWidth) + "px";
  menu.style.top = Math.min(event.clientY, innerHeight - menu.offsetHeight) + "px";
  menu.firstElementChild.focus({ preventScroll: true });
}

function groupSessions(sessions, query) {
  const root = { groups: new Map(), sessions: [], count: 0 };
  for (const session of sessions) {
    const path = (session.group || "").split("/").map(part => part.trim()).filter(Boolean);
    if (!path.length) path.push("未分组");
    if (query && ![session.name, path.join("/"), address(session)].join(" ").toLowerCase().includes(query)) continue;
    // Keep imported group paths bounded without dropping the rest of their names.
    if (path.length > 32) path.splice(31, Infinity, path.slice(31).join("/"));
    let group = root;
    group.count++;
    for (const part of path) {
      if (!group.groups.has(part)) group.groups.set(part, { groups: new Map(), sessions: [], count: 0 });
      group = group.groups.get(part);
      group.count++;
    }
    group.sessions.push(session);
  }
  return root;
}

export function installSidebar({ tabs, activeSshTab, connect, edit, remove, renderFiles }) {
  const sidebar = $(".sidebar");
  const list = $("#sessions");
  const detail = $("#session-detail");
  const search = $("#search");
  const fold = $("#sidebar-fold");
  const collapsed = new Set();
  let sessions = [];
  let selected, activeId, count = 0;
  let connections = false, folded = false;

  function describe(session = sessions.find(item => item.id === selected)) {
    detail.title = detail.textContent = session ? address(session) : `${count} 个连接`;
  }

  function updateRows() {
    const connected = new Set();
    for (const tab of tabs.values()) {
      if (!tab.local && tab.state === "已连接") connected.add(tab.session.id);
    }
    for (const row of list.querySelectorAll(".session")) {
      row.classList.toggle("selected", row.dataset.id === selected);
      row.classList.toggle("connected", connected.has(row.dataset.id));
    }
    describe();
    return connected.size;
  }

  function refresh() {
    const tab = activeSshTab();
    const changed = activeId !== tab?.id;
    if (changed) {
      $("#sidebar-menu").hidePopover();
      $("#upload-options").hidePopover();
      activeId = tab?.id;
      if (tab) selected = tab.session.id;
    }
    if (![...tabs.values()].some(item => !item.local)) {
      connections = folded = false;
    }
    const showRail = updateRows() > 0 && !!tab;
    const ready = tab?.state === "已连接";
    const compact = showRail && folded;
    const files = ready && !connections;
    sidebar.classList.toggle("folded", compact);
    $(".side-modes").classList.toggle("hidden", !showRail);
    $("#sidebar-resize").classList.toggle("hidden", compact);
    $("#session-panel").classList.toggle("hidden", compact || files);
    $("#files-panel").classList.toggle("hidden", compact || !files);
    $("#mode-files").disabled = !ready;
    $("#mode-files").setAttribute("aria-pressed", !compact && files);
    $("#mode-sessions").setAttribute("aria-pressed", !compact && !files);
    fold.setAttribute("aria-expanded", !compact);
    fold.title = compact ? "展开侧栏" : "收起侧栏";
    fold.setAttribute("aria-label", fold.title);
    if (compact || !files) {
      $("#upload-options").hidePopover();
      $("#files-panel .explorer-quick").hidePopover();
    }
    if (tab && (changed || (files && !compact))) renderFiles(tab);
  }

  function showConnections() {
    connections = true;
    folded = false;
    refresh();
  }
  $("#mode-sessions").onclick = showConnections;
  $("#mode-files").onclick = () => {
    connections = folded = false;
    refresh();
  };
  fold.onclick = () => {
    folded = !folded;
    refresh();
  };

  function sessionRow(session, depth) {
    const row = document.createElement("div");
    row.className = "session";
    row.tabIndex = 0;
    row.dataset.id = session.id;
    row.title = `${session.name}\n${address(session)}\n双击连接`;
    row.style.paddingLeft = Math.min(depth, 6) * 10 + 9 + "px";
    const name = document.createElement("strong");
    name.textContent = session.name;
    const tools = document.createElement("div");
    tools.className = "session-tools";
    const select = () => {
      selected = session.id;
      list.querySelector(".selected")?.classList.remove("selected");
      row.classList.add("selected");
      describe(session);
    };
    const actions = [
      ["连接", () => connect(session), "connect"],
      ["编辑", () => edit(session), "edit"],
      ["删除", () => remove(session), "trash"],
    ];
    for (const [label, action, drawing] of actions) {
      const button = document.createElement("button");
      button.append(icon(drawing));
      button.title = label;
      button.setAttribute("aria-label", label + " " + session.name);
      button.onclick = event => {
        event.stopPropagation();
        select();
        action();
      };
      tools.append(button);
    }
    row.append(icon("server"), name, tools);
    row.onmouseenter = () => describe(session);
    row.onmouseleave = () => describe();
    row.onclick = select;
    row.ondblclick = event => {
      if (!event.target.closest("button")) connect(session);
    };
    row.onkeydown = event => {
      if (event.target === row && event.key === "Enter" && !event.repeat) connect(session);
    };
    row.oncontextmenu = event => {
      select();
      sidebarMenu(event, actions);
    };
    return row;
  }

  function appendGroup(parent, group, prefix, depth, searching) {
    for (const name of [...group.groups.keys()].sort((a, b) => a.localeCompare(b, "zh-CN"))) {
      const child = group.groups.get(name);
      const key = prefix + "/" + name;
      const heading = document.createElement("button");
      heading.className = "group-heading";
      heading.style.paddingLeft = Math.min(depth, 6) * 10 + "px";
      heading.title = name;
      const label = document.createElement("span");
      label.textContent = name;
      const total = document.createElement("small");
      total.textContent = child.count;
      heading.append(icon("chevronRight"), icon("folder"), label, total);
      const children = document.createElement("div");
      children.hidden = !searching && collapsed.has(key);
      heading.setAttribute("aria-expanded", !children.hidden);
      heading.onclick = () => {
        children.hidden = !children.hidden;
        heading.setAttribute("aria-expanded", !children.hidden);
        if (!searching) {
          if (children.hidden) collapsed.add(key);
          else collapsed.delete(key);
        }
      };
      parent.append(heading, children);
      appendGroup(children, child, key, depth + 1, searching);
    }
    for (const session of group.sessions) parent.append(sessionRow(session, depth));
  }

  function render(items) {
    sessions = items;
    const query = search.value.trim().toLowerCase();
    const root = groupSessions(sessions, query);
    count = root.count;
    const content = document.createDocumentFragment();
    if (count) appendGroup(content, root, "", 0, !!query);
    else {
      const empty = document.createElement("div");
      empty.className = "empty";
      empty.textContent = query ? "没有匹配的连接" : "点击 + 新建会话";
      content.append(empty);
    }
    list.replaceChildren(content);
    updateRows();
  }
  search.oninput = () => {
    render(sessions);
    list.scrollTop = 0;
  };
  return { render, refresh, showConnections };
}
