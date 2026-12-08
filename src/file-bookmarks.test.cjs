const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const { openFileBookmarks } = require("./file-bookmarks.cjs");

test("quick access survives restart, renames in place and isolates sessions and changed endpoints", () => {
  fs.mkdirSync(path.resolve(".codex-cache/tmp"), { recursive: true });
  const dir = fs.mkdtempSync(path.resolve(".codex-cache/tmp/bookmarks-"));
  try {
    const file = path.join(dir, "file-bookmarks.json");
    const session = { id: "one", host: "server", port: 22, username: "jay" };
    let bookmarks = openFileBookmarks(file);
    bookmarks.save(session, { path: "/项目/代码" });
    bookmarks.save(session, { path: "/var/log", label: "日志" });
    bookmarks = openFileBookmarks(file);
    assert.deepEqual(bookmarks.list(session), [{ path: "/项目/代码", label: "代码" }, { path: "/var/log", label: "日志" }]);
    bookmarks.save(session, { path: "/项目/代码/", label: "生产项目" });
    assert.equal(bookmarks.list(session)[0].label, "生产项目");
    assert.equal(bookmarks.list(session).length, 2);
    for (const changes of [{ id: "two" }, { host: "other" }, { port: 2222 }, { username: "root" }])
      assert.deepEqual(bookmarks.list({ ...session, ...changes }), []);
    bookmarks.remove(session, "/var/log");
    assert.equal(bookmarks.list(session).length, 1);
    bookmarks.removeSession(session.id);
    assert.deepEqual(openFileBookmarks(file).list(session), []);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});

test("invalid bookmarks cannot corrupt already saved entries", () => {
  fs.mkdirSync(path.resolve(".codex-cache/tmp"), { recursive: true });
  const dir = fs.mkdtempSync(path.resolve(".codex-cache/tmp/bookmarks-invalid-"));
  try {
    const bookmarks = openFileBookmarks(path.join(dir, "bookmarks.json"));
    const session = { id: "one", host: "server", port: 22, username: "jay" };
    bookmarks.save(session, { path: "/", label: "根目录" });
    for (const input of [{ path: "relative" }, { path: "/bad\0name" }, { path: "/home", label: " " }, { path: "/home", label: "x".repeat(81) }])
      assert.throws(() => bookmarks.save(session, input));
    assert.deepEqual(bookmarks.list(session), [{ path: "/", label: "根目录" }]);
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
});
