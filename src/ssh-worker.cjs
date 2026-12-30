const { Client } = require("ssh2");
const { TerminalCodec } = require("./codec.cjs");
const crypto = require("node:crypto");
const { transferTree, relayTree, virtualDragManifest, previewRemoteRemoval, removeRemote } = require("./transfers.cjs");
const { readRemoteText, saveRemoteText } = require("./remote-text.cjs");
const { createSftpTask } = require("./sftp-task.cjs");
const connections = new Map();
const transferTasks = new Map();
const send = (m) => process.connected && process.send(m);
// OpenSSH forks both channel processes from its per-connection daemon. Only
// read a directory if that daemon has exactly one interactive PTY child.
const directoryMarker = Buffer.from("JAYXTERM_PTY_CWD\0");
const directoryProbe = String.raw`
parent=$PPID
case "$parent" in ''|*[!0-9]*) exit 1;; esac
IFS= read -r daemon < "/proc/$parent/comm" || exit 1
case "$daemon" in sshd|sshd-session) ;; *) exit 1;; esac
pid=$(LC_ALL=C ps -o pid=,tty= --ppid "$parent" |
  LC_ALL=C awk '$2 ~ /^pts\/[0-9]+$/ { n++; pid=$1 } END { if (n == 1) print pid; else exit 1 }') || exit 1
case "$pid" in ''|*[!0-9]*) exit 1;; esac
printf 'JAYXTERM_PTY_CWD\000'
readlink -z "/proc/$pid/cwd"
`;
function shellDirectory(connection) {
  if (!connection?.stream) return null;
  connection.directoryQuery ??= new Promise((resolve) => {
    let channel, finished = false, bytes = 0, exit;
    const chunks = [];
    function finish(directory = null) {
      if (finished) return;
      finished = true;
      clearTimeout(timer);
      resolve(directory);
    }
    const timer = setTimeout(() => {
      finish();
      channel?.close();
    }, 2600);
    connection.client.exec(directoryProbe, (error, stream) => {
      if (error) return finish();
      if (finished) return stream.close();
      channel = stream;
      stream.stderr.resume();
      stream.on("error", () => finish());
      stream.on("data", (chunk) => {
        if (finished) return;
        bytes += chunk.length;
        if (bytes > 16384) {
          finish();
          stream.close();
        } else chunks.push(chunk);
      });
      stream.on("exit", (code) => { exit = code; });
      stream.once("close", () => {
        const output = Buffer.concat(chunks);
        const start = output.indexOf(directoryMarker);
        if (exit !== 0 || start < 0) return finish();
        const from = start + directoryMarker.length;
        const end = output.indexOf(0, from);
        if (end < 0) return finish();
        // SFTP paths use UTF-8 independently of the terminal's input/output codec.
        const directory = output.toString("utf8", from, end);
        if (!directory.startsWith("/") || /[\x00-\x1f\x7f\ufffd]/.test(directory) || directory.endsWith(" (deleted)"))
          return finish();
        finish(directory);
      });
    });
  }).finally(() => { connection.directoryQuery = null; });
  return connection.directoryQuery;
}
function getSftp(connection) {
  if (!connection?.stream) throw new Error("SSH 尚未连接");
  if (!connection.sftpPromise) {
    const opening = new Promise((resolve, reject) =>
      connection.client.sftp((error, sftp) =>
        error ? reject(error) : resolve(sftp),
      ),
    );
    connection.sftpPromise = opening;
    const reset = () => {
      if (connection.sftpPromise === opening) connection.sftpPromise = null;
    };
    opening.then((sftp) => {
      sftp.once("end", () => {
        reset();
        sftp.end();
      });
      sftp.once("close", reset);
      sftp.on("error", reset);
    }, reset);
  }
  return connection.sftpPromise;
}
process.on("message", async (m) => {
  let c = connections.get(m.id);
  try {
    if (m.type === "cancel-request") {
      transferTasks.get(m.rid)?.task.cancel("文件传输无响应或已取消，请重试");
      return;
    }
    if (m.type === "duplicate") {
      const source = connections.get(m.source);
      if (!source?.stream || source.stream.destroyed) throw new Error("原 SSH 连接已断开");
      m = { ...m, type: "connect", config: { ...source.config, encoding: source.codec.encoding },
        ...source.auth };
    }
    if (m.type === "connect") {
      if (c) return;
      c = {
        client: new Client(),
        config: { ...m.config },
        auth: m.privateKey ? { privateKey: m.privateKey, passphrase: m.passphrase } : { password: m.password },
        pending: 0,
        codec: new TerminalCodec(m.config.encoding),
        size: { cols: m.cols || 100, rows: m.rows || 30 },
      };
      connections.set(m.id, c);
      const finish = () => {
        for (const { task, ids } of transferTasks.values())
          if (ids.includes(m.id)) task.cancel("SSH 已断开，文件传输已停止");
        if (connections.delete(m.id)) send({ type: "closed", id: m.id });
      };
      c.client.on("error", (e) => {
        const message = m.privateKey && /All configured authentication methods failed/.test(e.message)
          ? "服务器未接受此 SSH 密钥，请确认公钥已添加到对应账户，并检查用户名" : e.message;
        if (connections.has(m.id)) send({ type: "error", id: m.id, message });
      });
      c.client.on("close", finish);
      c.client.on("ready", () => {
        // Interactive input must not wait for TCP's small-packet coalescing.
        c.client.setNoDelay(true);
        if (m.test) {
          c.client.sftp((error, sftp) => {
            send({
              type: "test-result",
              id: m.id,
              result: {
                ssh: true,
                sftp: !error,
                message: error
                  ? "SSH 认证成功；SFTP 不可用：" + error.message
                  : "SSH 认证和 SFTP 均成功",
              },
            });
            sftp?.end();
            c.client.end();
          });
          return;
        }
        c.client.shell({ term: "xterm-256color", ...c.size }, (err, stream) => {
          if (err) {
            send({ type: "error", id: m.id, message: err.message });
            return c.client.end();
          }
          c.stream = stream;
          // A resize can arrive while SSH is opening the shell channel.
          stream.setWindow(c.size.rows, c.size.cols, 0, 0);
          stream.on("data", (data) => {
            c.pending += data.length;
            send({
              type: "data",
              id: m.id,
              data: c.codec.decode(data).toString("base64"),
              bytes: data.length,
            });
            if (c.pending > 262144) stream.pause();
          });
          const shellClosed = () => {
            if (!connections.has(m.id)) return;
            finish();
            c.client.destroy();
          };
          stream.once("end", shellClosed);
          stream.once("close", shellClosed);
          if (m.directory) {
            // ASCII shell input preserves UTF-8 filenames even in a GBK terminal.
            const octal = Array.from(Buffer.from(m.directory, "utf8"),
              (byte) => "\\" + byte.toString(8).padStart(3, "0")).join("");
            stream.write(`cd -- "$(printf '${octal}')"\r`);
          }
          send({ type: "ready", id: m.id, directory: m.directory });
        });
      });
      c.client.connect({
        host: m.config.host,
        port: m.config.port,
        username: m.config.username,
        ...c.auth,
        readyTimeout: 120000,
        keepaliveInterval: 15000,
        hostVerifier(key, callback) {
          const fingerprint =
            "SHA256:" +
            crypto
              .createHash("sha256")
              .update(key)
              .digest("base64")
              .replace(/=+$/, "");
          c.verify = callback;
          send({ type: "hostkey", id: m.id, fingerprint });
        },
      });
    } else if (m.type === "verify") {
      c?.verify?.(m.accept);
      if (c) c.verify = null;
    } else if (m.type === "input") {
      if (c?.stream) c.stream.write(c.codec.encode(m.data));
    } else if (m.type === "freeze") {
      if (!c?.stream) throw new Error("连接已断开");
      c.frozen = true;
      c.stream.pause();
      send({ type: "result", rid: m.rid, result: true });
    } else if (m.type === "thaw" && c) {
      c.frozen = false;
      if (c.pending < 65536) c.stream?.resume();
    } else if (m.type === "encoding" && c) {
      const tail = c.codec.setEncoding(m.encoding);
      if (tail.length)
        send({
          type: "data",
          id: m.id,
          data: tail.toString("base64"),
          bytes: 0,
        });
      send({
        type: "result",
        rid: m.rid,
        result: { encoding: c.codec.encoding },
      });
    } else if (m.type === "resize" && c) {
      if (
        Number.isInteger(m.cols) &&
        m.cols >= 2 &&
        m.cols <= 1000 &&
        Number.isInteger(m.rows) &&
        m.rows >= 1 &&
        m.rows <= 1000
      ) {
        c.size = { cols: m.cols, rows: m.rows };
        c.stream?.setWindow(m.rows, m.cols, 0, 0);
      }
    } else if (m.type === "ack" && c) {
      c.pending = Math.max(0, c.pending - m.bytes);
      if (c.pending < 65536 && !c.frozen) c.stream?.resume();
    } else if (m.type === "disconnect") c?.client.destroy();
    else if (m.type === "shell-directory") {
      send({ type: "result", rid: m.rid, result: await shellDirectory(c) });
    } else if (m.type === "sftp") {
      if (["upload", "download", "relay", "drag-manifest"].includes(m.action)) {
        if (c?.transferring) throw new Error("请等待当前传输完成");
        if (!c?.stream) throw new Error("SSH 已断开");
        let lastActivity = 0;
        const task = createSftpTask(() => {
          if (Date.now() - lastActivity < 500) return;
          lastActivity = Date.now();
          send({ type: "transfer-activity", rid: m.rid });
        });
        transferTasks.set(m.rid, { task, ids: [m.id, m.source].filter(Boolean) });
        c.transferring = true;
        try {
          const target = await task.open(c);
          const progress = progress => send({ type: "progress", id: m.id, rid: m.rid, ...progress });
          const result = m.action === "drag-manifest"
            ? await virtualDragManifest(target, m.path)
            : m.action === "relay"
              ? await relayTree(await task.open(connections.get(m.source)), target, m.from, m.path, m.sameServer, progress)
              : await transferTree(target, m.action, m.local, m.path, progress, m.expectedFileSize);
          send({ type: "result", rid: m.rid, result });
        } finally {
          transferTasks.delete(m.rid);
          c.transferring = false;
          task.close();
        }
        return;
      }
      const s = await getSftp(c);
      let result;
      if (m.action === "read-text") {
        result = await readRemoteText(s, m.path, m.encoding);
      } else if (m.action === "remove-preview") {
        result = await previewRemoteRemoval(s, m.path);
      } else if (m.action === "remove") {
        result = await removeRemote(s, m.path, m.revision);
      } else if (m.action === "save-text") {
        result = await saveRemoteText(s, m.path, m.text, m.version, m.sourceEncoding, m.encoding, m.forceFormat);
      } else
        result = await new Promise((resolve, reject) => {
          const done = (e, r) => (e ? reject(e) : resolve(r));
          if (m.action === "list")
            s.realpath(m.path || ".", (e, real) =>
              e
                ? reject(e)
                : s.readdir(real, (e, files) =>
                    done(e, {
                      path: real,
                      files: files?.map((f) => ({
                        name: f.filename,
                        directory: f.attrs.isDirectory(),
                        symlink: f.attrs.isSymbolicLink(),
                        size: f.attrs.size,
                        modified: f.attrs.mtime,
                      })),
                    }),
                  ),
            );
          else if (m.action === "mkdir") s.mkdir(m.path, done);
          else if (m.action === "rename") s.rename(m.path, m.target, done);
          else if (m.action === "stat")
            s.lstat(m.path, (e, attrs) =>
              e && e.code === 2
                ? resolve({ exists: false })
                : done(e, { exists: true, directory: attrs?.isDirectory() }),
            );
          else reject(new Error("未知文件操作"));
        });
      send({ type: "result", rid: m.rid, result });
    }
  } catch (e) {
    if (m.type === "connect") {
      connections.delete(m.id);
      c?.client.destroy();
    }
    send({
      type: m.rid ? "result" : "error",
      rid: m.rid,
      id: m.id,
      error: e.message,
      message: e.message,
    });
  }
});
process.on("disconnect", () => {
  for (const c of connections.values()) c.client.destroy();
  process.exit();
});
