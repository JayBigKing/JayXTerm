use crate::files::{self, Entry};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Default)]
pub(super) struct FileTree {
    directories: BTreeMap<String, Vec<Entry>>,
    collapsed: BTreeSet<String>,
    pub(super) selected: Option<String>,
    pub(super) reveal: bool,
}

impl FileTree {
    pub(super) fn navigate(
        &mut self,
        path: &str,
        entries: Vec<Entry>,
        parents: Vec<(String, Vec<Entry>)>,
    ) {
        for (parent, children) in parents {
            self.expand(parent, children);
        }
        self.expand(path.to_owned(), entries);
        let mut ancestor = path.to_owned();
        while ancestor != "/" {
            ancestor = files::parent(&ancestor);
            self.collapsed.remove(&ancestor);
        }
        self.selected = None;
        self.reveal = true;
    }

    pub(super) fn expand(&mut self, path: String, entries: Vec<Entry>) {
        self.collapsed.remove(&path);
        if let Some(previous) = self.directories.get(&path) {
            let current = entries
                .iter()
                .filter(|e| e.directory)
                .map(|e| &e.path)
                .collect::<BTreeSet<_>>();
            let removed: Vec<_> = previous
                .iter()
                .filter(|e| e.directory && !current.contains(&e.path))
                .map(|e| e.path.clone())
                .collect();
            for dir in removed {
                let prefix = format!("{dir}/");
                self.directories
                    .retain(|p, _| p != &dir && !p.starts_with(&prefix));
                self.collapsed
                    .retain(|p| p != &dir && !p.starts_with(&prefix));
            }
        }
        self.directories.insert(path, entries);
    }

    pub(super) fn expanded(&self, path: &str) -> bool {
        self.directories.contains_key(path) && !self.collapsed.contains(path)
    }

    // A cache miss needs an asynchronous SFTP read. Folding never changes the current path.
    pub(super) fn toggle(&mut self, path: &str) -> Option<files::Operation> {
        if !self.directories.contains_key(path) {
            return Some(files::Operation::Expand(path.into()));
        }
        if !self.collapsed.remove(path) {
            self.collapsed.insert(path.into());
        }
        None
    }

    pub(super) fn rows(&self, path: &str, tree: bool) -> Vec<(&Entry, usize)> {
        let mut root = path.to_owned();
        while tree && root != "/" {
            let parent = files::parent(&root);
            if !self
                .directories
                .get(&parent)
                .is_some_and(|children| children.iter().any(|e| e.directory && e.path == root))
            {
                break;
            }
            root = parent;
        }
        let mut rows = Vec::new();
        if let Some(entries) = self.directories.get(&root) {
            let mut pending: Vec<_> = entries.iter().rev().map(|e| (e, 0)).collect();
            while let Some((entry, depth)) = pending.pop() {
                rows.push((entry, depth));
                if tree && entry.directory && self.expanded(&entry.path) {
                    let children = &self.directories[&entry.path];
                    pending.extend(children.iter().rev().map(|e| (e, depth + 1)));
                }
            }
        }
        rows
    }
}
