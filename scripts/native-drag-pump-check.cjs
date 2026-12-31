const { spawn } = require("node:child_process");
const readline = require("node:readline");
const path = require("node:path");
const assert = require("node:assert/strict");
const executable = path.resolve(process.argv[2] || ".codex-cache/rust-target/debug/jayxterm-drag.exe");
const child = spawn(executable, ["--pipe-pump-test"], { windowsHide: true, stdio: ["pipe", "pipe", "inherit"] });
const timer = setTimeout(() => child.kill(), 5000);
let responsive = false;
readline.createInterface({ input: child.stdout }).on("line", line => {
  if (line === "responsive" || line === "blocked") {
    responsive = line === "responsive";
    // Withhold the remote directory until after the cross-thread UI probe.
    child.stdin.end("entries\t1\n" + Buffer.from("empty-dir").toString("base64") + "\t1\t0\n");
  }
});
child.on("error", error => { clearTimeout(timer); throw error; });
child.on("exit", code => {
  clearTimeout(timer);
  assert.equal(code, 0, "Native drag blocked the UI while waiting for the SSH manifest");
  assert.ok(responsive);
  console.log("PASS: Windows OLE thread handles synchronous UI messages while remote data is delayed");
});
