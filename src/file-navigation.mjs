const historyLimit = 100;
const validPath = (path) => typeof path === "string" && path.startsWith("/") &&
  path.length <= 4096 && !/[\x00-\x1f\x7f]/.test(path);

export function createNavigation(saved) {
  if (!Array.isArray(saved?.entries) || !saved.entries.length ||
      saved.entries.length > historyLimit || !saved.entries.every(validPath) ||
      !Number.isInteger(saved.index) || saved.index < 0 || saved.index >= saved.entries.length)
    return { entries: [], index: -1 };
  return { entries: [...saved.entries], index: saved.index };
}

// Commit only after the current directory request succeeds. Refreshes of the
// same canonical path keep the forward branch, including automatic refreshes.
export function commitNavigation(history, path, historyIndex) {
  if (Number.isInteger(historyIndex) && historyIndex >= 0 && historyIndex < history.entries.length) {
    history.index = historyIndex;
    history.entries[historyIndex] = path;
  } else if (history.entries[history.index] !== path) {
    history.entries.splice(history.index + 1);
    history.entries.push(path);
    if (history.entries.length > historyLimit) history.entries.shift();
    history.index = history.entries.length - 1;
  }
}

export function parentDirectory(path) {
  return path?.replace(/\/+$/, "").replace(/\/[^/]*$/, "") || "/";
}

export function pathSegments(path) {
  if (!path?.startsWith("/")) return [];
  const segments = [{ label: "根目录", path: "/" }];
  let current = "";
  for (const label of path.split("/").filter(Boolean)) {
    current += "/" + label;
    segments.push({ label, path: current });
  }
  return segments;
}
