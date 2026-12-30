import { parentDirectory } from "./file-navigation.mjs";

export function sortedFiles({ path, files }) {
  const prefix = path === "/" ? "/" : path + "/";
  return files
    .filter(file => file.name && file.name !== "." && file.name !== ".." && !/[\/\0]/.test(file.name))
    .map(file => ({ ...file, path: prefix + file.name }))
    .sort((a, b) => Number(b.directory) - Number(a.directory) || a.name.localeCompare(b.name));
}

// One tree per SSH tab. Reading a branch never changes navigation history.
export class FileTree {
  directories = new Map();
  collapsed = new Set();
  pending = new Map();
  selected = null;
  scrollTop = 0;
  reveal = false;

  update(path, files) {
    this.pending.delete(path);
    const previous = this.directories.get(path);
    if (previous) {
      const directories = new Set(files.filter(file => file.directory).map(file => file.path));
      for (const file of previous) {
        if (!file.directory || directories.has(file.path)) continue;
        const removed = file.path;
        for (const cache of [this.directories, this.pending, this.collapsed]) {
          for (const key of cache.keys()) {
            if (key === removed || key.startsWith(removed + "/")) cache.delete(key);
          }
        }
        if (this.selected?.startsWith(removed + "/")) this.selected = null;
      }
    }
    if (this.selected && parentDirectory(this.selected) === path && !files.some(file => file.path === this.selected))
      this.selected = null;
    this.directories.set(path, files);
  }

  navigate(path, files) {
    this.update(path, files);
    this.selected = null;
    this.reveal = true;
    this.collapsed.delete(path);
    while (path !== "/") {
      path = parentDirectory(path);
      this.collapsed.delete(path);
    }
  }

  expanded(path) {
    return this.directories.has(path) && !this.collapsed.has(path);
  }

  hasChild(parent, path) {
    return this.directories.get(parent)?.some(file => file.directory && file.path === path);
  }

  rows(path) {
    let root = path;
    while (root !== "/" && this.hasChild(parentDirectory(root), root)) root = parentDirectory(root);
    const rows = [];
    const stack = [{ entries: this.directories.get(root) || [], index: 0 }];
    while (stack.length) {
      const level = stack.at(-1);
      const file = level.entries[level.index++];
      if (!file) {
        stack.pop();
        continue;
      }
      rows.push({ file, depth: stack.length - 1 });
      if (file.directory && this.expanded(file.path))
        stack.push({ entries: this.directories.get(file.path), index: 0 });
    }
    return rows;
  }
}
