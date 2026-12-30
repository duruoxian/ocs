use crate::model::Session;
use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

pub fn normalized(path: &str) -> String {
    let mut p = if cfg!(windows) || path.as_bytes().get(1) == Some(&b':') {
        path.replace('\\', "/")
    } else {
        path.to_owned()
    };
    if let Some(rest) = p.strip_prefix("//?/") {
        p = rest.to_owned();
    }
    if cfg!(windows) || p.as_bytes().get(1) == Some(&b':') {
        p = p.to_lowercase();
    }
    while p.ends_with('/') && p.len() > 1 && !p.ends_with(":/") {
        p.pop();
    }
    p
}

pub fn under(path: &str, parent: &str) -> bool {
    if path.is_empty() || parent.is_empty() {
        return false;
    }
    Path::new(&normalized(path)).starts_with(normalized(parent))
}

fn git_root(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| p.join(".git").exists())
}

pub fn focus_dir(cwd: &Path, by_git: bool) -> String {
    let root = if by_git {
        git_root(cwd).unwrap_or(cwd)
    } else {
        cwd
    };
    root.to_string_lossy().into_owned()
}

pub fn assign(rows: &mut [Session], by_git: bool) {
    let mut groups = HashMap::new();
    let mut roots = HashMap::new();
    for s in rows {
        let dir = if s.directory.is_empty() {
            &s.worktree
        } else {
            &s.directory
        };
        let path = if dir.is_empty() {
            "?".to_owned()
        } else if by_git {
            roots
                .entry((dir.clone(), s.worktree.clone()))
                .or_insert_with(|| {
                    let dir = PathBuf::from(dir);
                    if let Some(root) = git_root(&dir) {
                        root.to_string_lossy().into_owned()
                    } else if s.worktree.len() > 1 && under(&s.directory, &s.worktree) {
                        s.worktree.clone()
                    } else {
                        dir.to_string_lossy().into_owned()
                    }
                })
                .clone()
        } else {
            dir.clone()
        };
        s.group = groups.entry(normalized(&path)).or_insert(path).clone();
    }
}

/// Stable grouping preserves the first (highest-ranked) appearance of each project.
pub fn grouped<T>(rows: &[Session], items: Vec<T>, index: impl Fn(&T) -> usize) -> Vec<T> {
    let mut positions = HashMap::new();
    let mut groups: Vec<Vec<T>> = Vec::new();
    for item in items {
        let group = &rows[index(&item)].group;
        let i = *positions.entry(group).or_insert_with(|| {
            groups.push(vec![]);
            groups.len() - 1
        });
        groups[i].push(item);
    }
    groups.into_iter().flatten().collect()
}

pub fn jsonl_files(root: &Path, claude: bool) -> std::io::Result<Vec<PathBuf>> {
    let mut dirs = vec![root.to_path_buf()];
    let mut files = Vec::new();
    let mut visited = HashSet::new();
    while let Some(dir) = dirs.pop() {
        let real = dir.canonicalize()?;
        if !visited.insert(real) {
            continue;
        }
        for entry in dir.read_dir()? {
            let entry = entry?;
            let ty = entry.file_type()?;
            if ty.is_dir() && !(claude && entry.file_name() == "subagents") {
                dirs.push(entry.path());
            } else if ty.is_file() && entry.path().extension().is_some_and(|e| e == "jsonl") {
                files.push(entry.path());
            }
        }
    }
    files.sort();
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn merges_non_adjacent_groups_and_git_subdirs() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("repo");
        std::fs::create_dir_all(root.join(".git")).unwrap();
        let mut rows = ["repo/a", "repo2", "repo/b"].map(|p| Session {
            directory: tmp.path().join(p).display().to_string(),
            ..Default::default()
        });
        assign(&mut rows, true);
        assert_eq!(grouped(&rows, vec![0, 1, 2], |i| *i), [0, 2, 1]);
        assert!(!under(&rows[1].directory, &rows[0].group));
        assign(&mut rows, false);
        assert_ne!(rows[0].group, rows[2].group);
    }
}
