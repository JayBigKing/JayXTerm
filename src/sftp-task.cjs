// A transfer owns its SFTP channels so cancellation leaves the shell and the
// file browser connected. Pending callbacks must also settle on channel loss.
function createSftpTask(activity = () => {}) {
  const channels = new Set(), pending = new Set(), streams = new Set();
  let failure, closing = false;
  function cancel(message = "文件传输已取消") {
    if (failure || closing) return;
    failure = new Error(message);
    for (const done of [...pending]) done(failure);
    for (const stream of streams) stream.destroy(failure);
    for (const channel of channels) channel.destroy();
  }
  async function open(connection) {
    if (failure) throw failure;
    if (!connection?.stream) throw new Error("SSH 已断开");
    const channel = await new Promise((resolve, reject) => {
      pending.add(reject);
      connection.client.sftp((error, channel) => {
        pending.delete(reject);
        if (failure) { channel?.destroy(); return reject(failure); }
        if (error) return reject(error);
        channels.add(channel);
        channel.on("error", error => cancel(error.message));
        channel.on("close", () => cancel("SFTP 通道已关闭，文件传输已停止"));
        resolve(channel);
      });
    });
    activity();
    return new Proxy(channel, { get(target, property) {
      const method = target[property];
      if (typeof method !== "function") return method;
      return (...args) => {
        if (failure) throw failure;
        const callback = args.at(-1);
        if (typeof callback === "function") {
          let finished = false;
          const done = (error, ...values) => {
            if (finished) return;
            finished = true;
            pending.delete(done);
            activity();
            callback(failure || error, ...values);
          };
          pending.add(done);
          args[args.length - 1] = done;
          try { return method.apply(target, args); }
          catch (error) { done(error); }
        } else {
          const value = method.apply(target, args);
          if (property === "createReadStream" || property === "createWriteStream") {
            streams.add(value);
            value.once("close", () => streams.delete(value));
          }
          return value;
        }
      };
    } });
  }
  return { open, cancel, close() { closing = true; for (const channel of channels) channel.end(); } };
}
module.exports = { createSftpTask };
