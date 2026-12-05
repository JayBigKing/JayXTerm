const { test } = require("node:test");
const assert = require("node:assert/strict");
const { createNavigation, commitNavigation, parentDirectory, pathSegments } = require("./file-navigation.mjs");

test("directory history preserves forward visits on refresh and branches on a new destination", () => {
  const history = createNavigation();
  for (const path of ["/home/jay", "/var/log", "/etc"]) commitNavigation(history, path);
  commitNavigation(history, "/var/log", 1);
  commitNavigation(history, "/var/log");
  assert.deepEqual(history, { entries: ["/home/jay", "/var/log", "/etc"], index: 1 });
  commitNavigation(history, "/opt/project");
  assert.deepEqual(history, { entries: ["/home/jay", "/var/log", "/opt/project"], index: 2 });
  commitNavigation(history, "/home/jay", 0);
  commitNavigation(history, "/var/log", 1);
  assert.equal(history.index, 1);
});

test("history moves between windows by value, rejects invalid snapshots and stays bounded", () => {
  const history = createNavigation();
  for (let i = 0; i < 120; i++) commitNavigation(history, "/" + i);
  const restored = createNavigation(history);
  assert.equal(restored.entries.length, 100);
  assert.equal(restored.entries[0], "/20");
  commitNavigation(restored, "/21", 1);
  assert.equal(history.index, 99);
  for (const invalid of [{ entries: ["relative"], index: 0 }, { entries: ["/"], index: 10 }, { entries: ["/"], index: -1 }])
    assert.deepEqual(createNavigation(invalid), { entries: [], index: -1 });
});

test("parents and breadcrumbs handle the root and literal Unicode and special characters", () => {
  assert.equal(parentDirectory("/"), "/");
  assert.equal(parentDirectory("/home/jay/"), "/home");
  assert.equal(parentDirectory("/home"), "/");
  assert.deepEqual(pathSegments("/home/测试 100%/<项目>"), [
    { label: "根目录", path: "/" }, { label: "home", path: "/home" },
    { label: "测试 100%", path: "/home/测试 100%" }, { label: "<项目>", path: "/home/测试 100%/<项目>" },
  ]);
});
