const { contextBridge, ipcRenderer, webUtils } = require("electron");
contextBridge.exposeInMainWorld("api", {
  readClipboard: () => ipcRenderer.invoke("clipboard:read"),
  writeClipboard: (text) => ipcRenderer.invoke("clipboard:write", text),
  clipboardMenu: (s) => ipcRenderer.invoke("clipboard:menu", s),
  windowReady: () => ipcRenderer.invoke("windows:ready"),
  newWindow: () => ipcRenderer.invoke("windows:new"),
  windows: () => ipcRenderer.invoke("windows:list"),
  focusWindow: (id) => ipcRenderer.invoke("windows:focus", id),
  moveTab: (s) => ipcRenderer.invoke("windows:move", s),
  startTabDrag: (id) => {
    const token = crypto.randomUUID();
    ipcRenderer.send("windows:drag-start", { id, token });
    return token;
  },
  dropTab: (token) => ipcRenderer.invoke("windows:drop-tab", token),
  tabMenu: (id) => ipcRenderer.invoke("windows:tab-menu", id),
  windowTitle: (name) => ipcRenderer.send("windows:title", name),
  windowTheme: (color) => ipcRenderer.send("window:theme", color),
  windowReply: (s) => ipcRenderer.send("window:reply", s),
  onWindow: (callback) => {
    const listener = (_e, m) => callback(m);
    ipcRenderer.on("window:event", listener);
    return () => ipcRenderer.removeListener("window:event", listener);
  },
  localTerminal: {
    profiles: () => ipcRenderer.invoke("local-terminal:profiles"),
    setDefault: (id) => ipcRenderer.invoke("local-terminal:default", id),
    start: (request) => ipcRenderer.invoke("local-terminal:start", request),
    send: (message) => ipcRenderer.send("local-terminal:send", message),
    onEvent: (callback) => {
      const listener = (_event, message) => callback(message);
      ipcRenderer.on("local-terminal:event", listener);
      return () => ipcRenderer.removeListener("local-terminal:event", listener);
    },
  },
  sessions: () => ipcRenderer.invoke("sessions:list"),
  previewSessionImport: (format) => ipcRenderer.invoke("sessions:import-preview", format),
  applySessionImport: (preview) => ipcRenderer.invoke("sessions:import-apply", preview),
  exportSshConfig: () => ipcRenderer.invoke("sessions:export-ssh"),
  settings: () => ipcRenderer.invoke("settings:get"),
  chooseCache: () => ipcRenderer.invoke("settings:choose-cache"),
  applySettings: (settings) => ipcRenderer.invoke("settings:apply", settings),
  passwordHistory: () => ipcRenderer.invoke("password-history:list"),
  historyPassword: (id) => ipcRenderer.invoke("password-history:select", id),
  quickPasswords: () => ipcRenderer.invoke("password-vault:list"),
  saveQuickPassword: (entry) => ipcRenderer.invoke("password-vault:save", entry),
  revealQuickPassword: (id) => ipcRenderer.invoke("password-vault:reveal", id),
  removeQuickPassword: (id) => ipcRenderer.invoke("password-vault:remove", id),
  fillQuickPassword: (selection) => ipcRenderer.invoke("password-vault:fill", selection),
  reveal: (id) => ipcRenderer.invoke("sessions:reveal", id),
  test: (s) => ipcRenderer.invoke("ssh:test", s),
  authInfo: (id) => ipcRenderer.invoke("ssh:auth-info", id),
  sshKeys: {
    choose: () => ipcRenderer.invoke("ssh-keys:choose"),
    generate: (options) => ipcRenderer.invoke("ssh-keys:generate", options),
    copyPublic: (input) => ipcRenderer.invoke("ssh-keys:copy-public", input),
  },
  encoding: (s) => ipcRenderer.invoke("ssh:encoding", s),
  save: (s) => ipcRenderer.invoke("sessions:save", s),
  remove: (id) => ipcRenderer.invoke("sessions:delete", id),
  connect: (s) => ipcRenderer.invoke("ssh:connect", s),
  duplicate: (s) => ipcRenderer.invoke("ssh:duplicate", s),
  send: (m) => ipcRenderer.send("ssh:send", m),
  list: (s) => ipcRenderer.invoke("sftp:list", s),
  fileBookmarks: {
    list: (id) => ipcRenderer.invoke("file-bookmarks:list", id),
    save: (entry) => ipcRenderer.invoke("file-bookmarks:save", entry),
    remove: (entry) => ipcRenderer.invoke("file-bookmarks:remove", entry),
  },
  removeRemote: (s) => ipcRenderer.invoke("sftp:remove", s),
  nameRemote: (s) => ipcRenderer.invoke("sftp:name", s),
  shellDirectory: (id) => ipcRenderer.invoke("ssh:directory", id),
  localDragAvailable: () => ipcRenderer.invoke("local-drag:available"),
  warmLocalDrag: () => ipcRenderer.send("local-drag:warm"),
  startLocalDrag: (s) => ipcRenderer.send("local-drag:start", s),
  armFinderDrag: (s) => ipcRenderer.send("finder-drag:arm", s),
  openRemoteEditor: (s) => ipcRenderer.invoke("editor:open", s),
  drop: (s, files) =>
    ipcRenderer.invoke("sftp:drop", {
      ...s,
      paths: Array.from(files, (file) => webUtils.getPathForFile(file)),
    }),
  remoteDrag: (s) => {
    const token = crypto.randomUUID();
    ipcRenderer.send("sftp:drag-token", { ...s, token });
    return token;
  },
  relay: (s) => ipcRenderer.invoke("sftp:relay", s),
  transfer: (s) => ipcRenderer.invoke("sftp:transfer", s),
  onEvent: (callback) => {
    const listener = (_e, m) => callback(m);
    ipcRenderer.on("ssh:event", listener);
    return () => ipcRenderer.removeListener("ssh:event", listener);
  },
});
