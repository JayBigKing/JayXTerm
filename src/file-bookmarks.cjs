const { posix } = require("node:path");
const { openStore } = require("./store.cjs");

const endpoint = (session) => JSON.stringify([
  session.host.toLowerCase(), session.port, session.username,
]);
function directoryPath(value) {
  if (typeof value !== "string" || !value.startsWith("/") || value.length > 4096 || /[\x00-\x1f\x7f]/.test(value))
    throw new Error("快速访问需要有效的远程绝对路径");
  return posix.normalize(value).replace(/\/$/, "") || "/";
}

function openFileBookmarks(file) {
  const store = openStore(file, { bookmarks: [] });
  const entries = () => store.get().bookmarks || [];
  const matches = (item, session) => item.sessionId === session.id && item.endpoint === endpoint(session);
  return {
    list(session) {
      return entries().filter(item => matches(item, session)).map(({ path, label }) => ({ path, label }));
    },
    save(session, input) {
      const path = directoryPath(input?.path);
      const label = input.label === undefined ? posix.basename(path) || "根目录" : input.label;
      if (typeof label !== "string" || !label.trim() || label.trim().length > 80 || /[\x00-\x1f\x7f]/.test(label))
        throw new Error("快速访问名称须为 1–80 个字符");
      const items = entries();
      const index = items.findIndex(item => matches(item, session) && item.path === path);
      if (index < 0 && this.list(session).length >= 100) throw new Error("每个会话最多固定 100 个目录");
      const next = [...items];
      const item = { sessionId: session.id, endpoint: endpoint(session), path, label: label.trim() };
      if (index < 0) next.push(item);
      else next[index] = item;
      store.write({ bookmarks: next });
      return this.list(session);
    },
    remove(session, value) {
      const path = directoryPath(value);
      store.write({ bookmarks: entries().filter(item => !matches(item, session) || item.path !== path) });
      return this.list(session);
    },
    removeSession(id) {
      store.write({ bookmarks: entries().filter(item => item.sessionId !== id) });
    },
  };
}
module.exports = { openFileBookmarks };
