const fs = require("node:fs/promises");
const path = require("node:path");
const os = require("node:os");
const { createHash } = require("node:crypto");
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { utils } = require("ssh2");

async function protectPrivateFile(file) {
  if (process.platform !== "win32") return;
  // Apply an owner-only DACL before writing any private bytes. Node's mode
  // does not remove inherited Windows ACLs; OpenSSH rejects those files.
  const script = `$ErrorActionPreference = 'Stop'
$identity = [Security.Principal.WindowsIdentity]::GetCurrent()
$acl = New-Object Security.AccessControl.FileSecurity
$acl.SetOwner($identity.User)
$acl.SetAccessRuleProtection($true, $false)
$rule = New-Object Security.AccessControl.FileSystemAccessRule($identity.User, 'FullControl', 'Allow')
$acl.AddAccessRule($rule)
Set-Acl -LiteralPath $env:JAYXTERM_PRIVATE_KEY_FILE -AclObject $acl`;
  const powershell = path.join(process.env.SystemRoot || "C:\\Windows", "System32/WindowsPowerShell/v1.0/powershell.exe");
  // PowerShell 7 can pass its Core-only modules through Node/Electron to 5.1.
  // Set-Acl must load the Windows PowerShell module matching this executable.
  const env = Object.fromEntries(Object.entries(process.env).filter(([name]) => name.toLowerCase() !== "psmodulepath"));
  env.PSModulePath = path.join(path.dirname(powershell), "Modules");
  env.JAYXTERM_PRIVATE_KEY_FILE = file;
  await promisify(execFile)(powershell,
    ["-NoProfile", "-NonInteractive", "-EncodedCommand", Buffer.from(script, "utf16le").toString("base64")], {
      windowsHide: true, timeout: 15000, env,
    });
}

function keyPath(value) {
  if (typeof value !== "string" || !value.trim() || value.length > 4096 || /[\x00-\x1f]/.test(value))
    throw new Error("请选择本机的 SSH 私钥文件");
  const file = value.startsWith("~/") || value.startsWith("~\\")
    ? path.join(os.homedir(), value.slice(2)) : value;
  if (!path.isAbsolute(file)) throw new Error("私钥文件须使用绝对路径");
  return path.normalize(file);
}

async function readKey(file, passphrase = "", allowLocked = false) {
  file = keyPath(file);
  let handle, bytes;
  try {
    handle = await fs.open(file, "r");
    const stat = await handle.stat();
    if (!stat.isFile() || stat.size > 1024 * 1024) throw new Error("size");
    // Bound the read even if another process replaces or grows the file.
    const buffer = Buffer.alloc(1024 * 1024 + 1);
    const { bytesRead } = await handle.read(buffer, 0, buffer.length, 0);
    if (bytesRead > 1024 * 1024) throw new Error("size");
    bytes = buffer.subarray(0, bytesRead).toString("utf8");
  } catch (error) {
    throw new Error(error.message === "size" ? "私钥必须是小于 1 MiB 的普通文件" :
      "无法读取私钥文件，请检查路径和读取权限", { cause: error });
  } finally { await handle?.close(); }
  let parsed = utils.parseKey(bytes);
  const encrypted = parsed instanceof Error && /no passphrase given/i.test(parsed.message);
  if (encrypted) {
    if (!passphrase && allowLocked) return { path: file, encrypted: true };
    if (!passphrase) throw new Error("请输入私钥保护口令");
    parsed = utils.parseKey(bytes, passphrase);
  }
  if (parsed instanceof Error)
    throw new Error(encrypted ? "无法解锁私钥，请检查保护口令或私钥文件" :
      "无法读取此私钥格式，请选择 OpenSSH / PEM 私钥；PuTTY 新版密钥请先转换为 OpenSSH 格式");
  if (Array.isArray(parsed)) {
    if (parsed.length !== 1) throw new Error("请选择只包含一把私钥的文件");
    parsed = parsed[0];
  }
  if (!parsed.isPrivateKey()) throw new Error("选择的是公钥，请选择不带 .pub 后缀的私钥文件");
  const publicBytes = parsed.getPublicSSH();
  return {
    path: file, encrypted, privateKey: bytes,
    publicKey: `${parsed.type} ${publicBytes.toString("base64")}${parsed.comment ? " " + parsed.comment.replace(/[\r\n]/g, " ") : ""}`,
    fingerprint: "SHA256:" + createHash("sha256").update(publicBytes).digest("base64").replace(/=+$/, ""),
  };
}

async function generateKey(file, { type = "ed25519", passphrase = "", comment = "" } = {}) {
  file = keyPath(file);
  if (!["ed25519", "rsa"].includes(type)) throw new Error("请选择 Ed25519 或 RSA 4096");
  if (typeof passphrase !== "string" || passphrase.length > 4096 ||
      typeof comment !== "string" || comment.length > 200 || /[\r\n\x00]/.test(comment))
    throw new Error("密钥备注或保护口令无效");
  if (/\.pub$/i.test(file)) throw new Error("请选择私钥文件名，不要使用 .pub 后缀");
  const pair = await new Promise((resolve, reject) => utils.generateKeyPair(type, {
    bits: 4096, comment, ...(passphrase ? { passphrase, cipher: "aes256-ctr", rounds: 32 } : {}),
  }, (error, result) => error ? reject(error) : resolve(result)));
  let privateFile, publicFile;
  try {
    // Exclusive creation also protects a pre-existing .pub sibling and symlinks.
    privateFile = await fs.open(file, "wx", 0o600);
    publicFile = await fs.open(file + ".pub", "wx", 0o644);
    await protectPrivateFile(file);
    await privateFile.writeFile(pair.private);
    await publicFile.writeFile(pair.public + "\n");
  } catch (error) {
    await privateFile?.close();
    await publicFile?.close();
    if (privateFile) await fs.unlink(file).catch(() => {});
    if (publicFile) await fs.unlink(file + ".pub").catch(() => {});
    throw new Error(error.code === "EEXIST" ? "私钥或同名公钥已存在，请选择新文件名，不会覆盖已有密钥" :
      "无法保存密钥，请选择可写的文件夹", { cause: error });
  }
  await privateFile.close();
  await publicFile.close();
  return { path: file, publicKey: pair.public, encrypted: Boolean(passphrase) };
}

function decryptSecret(storage, encrypted, label = "密码") {
  if (!encrypted) return "";
  try { return storage.decryptString(Buffer.from(encrypted, "base64")); }
  catch { throw new Error(`无法读取已保存的${label}，请编辑会话重新输入并保存`); }
}

function encryptSecret(storage, secret) {
  if (!storage.isEncryptionAvailable() ||
      (process.platform === "linux" && storage.getSelectedStorageBackend() === "basic_text"))
    throw new Error("系统安全存储不可用，无法保存密码或私钥保护口令");
  return storage.encryptString(secret).toString("base64");
}

function savedPassphrase(session, previous, storage) {
  return previous?.authType === "key" && session.privateKeyPath === previous.privateKeyPath
    ? decryptSecret(storage, previous.passphrase, "私钥保护口令") : "";
}

async function credentials(session, input, previous, storage) {
  if (session.authType !== "key") return { password: input.password ||
    (previous?.authType !== "key" ? decryptSecret(storage, previous?.password) : "") };
  const passphrase = input.passphrase || savedPassphrase(session, previous, storage);
  const key = await readKey(session.privateKeyPath, passphrase);
  return { privateKey: key.privateKey, ...(key.encrypted ? { passphrase } : {}) };
}

async function persistAuth(session, input, previous, storage) {
  if (session.authType === "key") {
    const passphrase = input.passphrase || (input.rememberPassphrase ? savedPassphrase(session, previous, storage) : "");
    const key = await readKey(session.privateKeyPath, passphrase, true);
    if (key.encrypted && input.rememberPassphrase && passphrase)
      session.passphrase = encryptSecret(storage, passphrase);
  } else if (input.remember) {
    const password = input.password || (previous?.authType !== "key" ? decryptSecret(storage, previous?.password) : "");
    if (password) session.password = encryptSecret(storage, password);
  }
  return session;
}

module.exports = { keyPath, readKey, generateKey, credentials, persistAuth, savedPassphrase };
