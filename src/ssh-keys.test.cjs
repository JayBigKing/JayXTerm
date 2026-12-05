const test = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs/promises");
const path = require("node:path");
const { execFileSync } = require("node:child_process");
const { utils } = require("ssh2");
const { keyPath, readKey, generateKey, credentials, persistAuth } = require("./ssh-keys.cjs");
const { validateSession } = require("./store.cjs");

async function folder(t) {
  const root = path.resolve(".codex-cache/tmp");
  await fs.mkdir(root, { recursive: true });
  const dir = await fs.mkdtemp(path.join(root, "key-auth-"));
  t.after(() => fs.rm(dir, { recursive: true, force: true }));
  return dir;
}
const storage = {
  isEncryptionAvailable: () => true,
  getSelectedStorageBackend: () => "test",
  encryptString: text => Buffer.from("encrypted:" + text),
  decryptString: bytes => bytes.toString().slice("encrypted:".length),
};

test("generated Ed25519 and RSA keys interoperate with OpenSSH and protect existing files", async t => {
  const dir = await folder(t);
  for (const type of ["ed25519", "rsa"]) {
    const file = path.join(dir, type + " 工作密钥");
    const result = await generateKey(file, { type, comment: "work", passphrase: "protect-me" });
    assert.equal(result.encrypted, true);
    const locked = await readKey(file, "", true);
    assert.equal(locked.privateKey, undefined);
    assert.equal(locked.encrypted, true);
    await assert.rejects(readKey(file), /保护口令/);
    await assert.rejects(readKey(file, "wrong"), /无法解锁/);
    const opened = await readKey(file, "protect-me");
    assert.equal(opened.publicKey, result.publicKey);
    assert.match(opened.fingerprint, /^SHA256:[A-Za-z0-9+/]{43}$/);
    const actual = execFileSync("ssh-keygen", ["-y", "-P", "protect-me", "-f", file], { encoding: "utf8", windowsHide: true });
    assert.equal(actual.trim().split(" ").slice(0, 2).join(" "), result.publicKey.split(" ").slice(0, 2).join(" "));
    const before = await fs.readFile(file);
    await assert.rejects(generateKey(file), /已存在/);
    assert.deepEqual(await fs.readFile(file), before);
    await assert.rejects(readKey(file + ".pub"), /选择的是公钥/);
  }
  const conflict = path.join(dir, "existing-public");
  await fs.writeFile(conflict + ".pub", "keep");
  await assert.rejects(generateKey(conflict), /已存在/);
  assert.equal(await fs.readFile(conflict + ".pub", "utf8"), "keep");
  await assert.rejects(fs.stat(conflict), { code: "ENOENT" });
  await assert.rejects(readKey(dir), /普通文件/);
  await assert.rejects(readKey(path.join(dir, "missing")), /无法读取/);
  assert.throws(() => keyPath("relative"), /绝对路径/);
});

test("Windows key permissions ignore incompatible modules inherited from the parent shell", { skip: process.platform !== "win32" }, async t => {
  const dir = await folder(t);
  const modules = path.join(dir, "modules");
  const module = path.join(modules, "Microsoft.PowerShell.Security");
  await fs.mkdir(module, { recursive: true });
  await fs.writeFile(path.join(module, "Microsoft.PowerShell.Security.psd1"),
    "@{ModuleVersion='7.0.0';RootModule='CoreOnly.psm1';FunctionsToExport=@('Set-Acl')}");
  await fs.writeFile(path.join(module, "CoreOnly.psm1"), "throw 'This module requires PowerShell Core'");
  const file = path.join(dir, "private");
  execFileSync(process.execPath, ["-e", `
    require(process.argv[1]).generateKey(process.argv[2]).catch(error => {
      console.error(error.cause?.stderr || error.message); process.exitCode = 1;
    });`, path.join(__dirname, "ssh-keys.cjs"), file], {
    env: { ...process.env, PSModulePath: modules }, windowsHide: true, timeout: 20000,
  });
  const opened = await readKey(file);
  const actual = execFileSync("ssh-keygen", ["-y", "-f", file], { encoding: "utf8", windowsHide: true });
  assert.equal(actual.trim(), opened.publicKey);
});

test("private-key credentials stay separate from passwords and only retain a matching saved passphrase", async t => {
  const dir = await folder(t);
  const encryptedPath = path.join(dir, "encrypted");
  const plainPath = path.join(dir, "plain");
  await generateKey(encryptedPath, { passphrase: "private-secret" });
  await generateKey(plainPath);
  const base = { host: "localhost", username: "jay", authType: "key", privateKeyPath: encryptedPath };
  const saved = await persistAuth(validateSession(base), { passphrase: "private-secret", rememberPassphrase: true }, undefined, storage);
  assert.equal(saved.password, undefined);
  assert.notEqual(saved.passphrase, "private-secret");
  const auth = await credentials(saved, { password: "not-a-key-passphrase" }, saved, storage);
  assert.equal(auth.password, undefined);
  assert.equal(auth.passphrase, "private-secret");
  assert.ok(!(utils.parseKey(auth.privateKey, auth.passphrase) instanceof Error));
  const retained = await persistAuth(validateSession(base), { rememberPassphrase: true }, saved, storage);
  assert.equal(retained.passphrase, saved.passphrase);
  const cleared = await persistAuth(validateSession(base), { rememberPassphrase: false }, saved, storage);
  assert.equal(cleared.passphrase, undefined);
  await assert.rejects(credentials(cleared, { password: "private-secret" }, cleared, storage), /请输入私钥保护口令/);
  const other = validateSession({ ...base, privateKeyPath: plainPath });
  assert.equal((await persistAuth(other, { rememberPassphrase: true }, saved, storage)).passphrase, undefined);
  assert.equal((await credentials(other, {}, saved, storage)).passphrase, undefined);
  const passwordSession = validateSession({ host: "localhost", username: "jay" });
  const switched = await persistAuth(passwordSession, { remember: true }, saved, storage);
  assert.equal(switched.passphrase, undefined);
  assert.equal(switched.password, undefined);
  assert.equal(switched.privateKeyPath, undefined);
  const unavailable = { ...storage, isEncryptionAvailable: () => false };
  await assert.rejects(persistAuth(validateSession(base), { passphrase: "private-secret", rememberPassphrase: true }, undefined, unavailable), /安全存储/);
  await assert.rejects(credentials(saved, { passphrase: "wrong" }, saved, storage), /无法解锁/);
  assert.throws(() => validateSession({ ...base, authType: "unknown" }), /认证方式/);
});
