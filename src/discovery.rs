//! CLI project selection and input collection.
use m1_workspace::{DBC_EXT, PROJECT_FILE, SCRIPT_EXT};
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

/// Positional scripts must agree on a project. An explicit model can also
/// check standalone scripts or use a custom filename in its own directory.
pub fn select_project(
    files: &[PathBuf],
    explicit: Option<PathBuf>,
    whole_project: bool,
) -> Result<Option<PathBuf>, String> {
    let selected = explicit
        .map(|path| {
            path.canonicalize()
                .map_err(|e| format!("project {}: {e}", path.display()))
        })
        .transpose()?;
    if let Some(path) = selected.as_ref().filter(|path| !path.is_file()) {
        return Err(format!("project {} is not a file", path.display()));
    }
    let mut discovered = None;
    let mut loose = None;
    let mut owners = HashMap::new();
    for file in files {
        // Leave missing inputs to the source reader so other files still
        // produce diagnostics and the invocation exits unsuccessfully.
        let Ok(path) = file.canonicalize() else {
            continue;
        };
        let Some(owner) = path.parent().and_then(|dir| {
            owners
                .entry(dir.to_path_buf())
                .or_insert_with(|| m1_typecheck::Project::discover_path(dir))
                .as_ref()
        }) else {
            loose = Some(file);
            continue;
        };
        if let Some(project) = selected.as_ref().or(discovered.as_ref()) {
            // A custom project in a subdirectory can have a canonical project
            // above it. Its own directory wins for files in that subtree.
            let selected_root = project.parent().unwrap();
            let owner_root = owner.parent().unwrap();
            if selected_root != owner_root
                && !(path.starts_with(selected_root) && selected_root.starts_with(owner_root))
            {
                return Err(format!(
                    "{} belongs to {}, incompatible with {}. Check each project separately",
                    file.display(),
                    owner.display(),
                    project.display()
                ));
            }
        } else {
            discovered = Some(owner.clone());
        }
    }
    if let (Some(project), Some(file)) = (&discovered, loose) {
        return Err(format!(
            "{} has no project while other scripts belong to {}. Check separately or specify --project",
            file.display(),
            project.display()
        ));
    }
    if whole_project && selected.is_none() {
        let cwd = std::env::current_dir().map_err(|e| e.to_string())?;
        return m1_typecheck::Project::discover_path(&cwd)
            .map(Some)
            .ok_or_else(|| "--whole-project needs a Project.m1prj or --project PATH".into());
    }
    Ok(selected.or(discovered))
}

// Compatibility with m1-workspace v0.14.1. Replace this adapter and its
// result type with m1_workspace::discover_project_files after its release.
#[derive(Default)]
pub struct ProjectFiles {
    pub scripts: Vec<PathBuf>,
    pub dbcs: Vec<PathBuf>,
}

pub fn discover_project_files(root: &Path) -> io::Result<ProjectFiles> {
    let mut files = ProjectFiles::default();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        // Check the entire directory for a marker before accepting any file.
        let entries = std::fs::read_dir(&dir)
            .and_then(|entries| entries.collect::<io::Result<Vec<_>>>())
            .map_err(|e| at_path(&dir, e))?;
        if dir != root && nested_project(&entries)? {
            continue;
        }
        for entry in entries {
            if entry.file_name().eq_ignore_ascii_case(".git") {
                continue;
            }
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| at_path(&path, e))?;
            if kind.is_dir() {
                pending.push(path);
            } else if kind.is_file()
                && let Some(ext) = path.extension()
            {
                if ext.eq_ignore_ascii_case(SCRIPT_EXT) {
                    files.scripts.push(path);
                } else if ext.eq_ignore_ascii_case(DBC_EXT) {
                    files.dbcs.push(path);
                }
            }
        }
    }
    files.scripts.sort();
    files.dbcs.sort();
    Ok(files)
}

fn at_path(path: &Path, error: io::Error) -> io::Error {
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn nested_project(entries: &[std::fs::DirEntry]) -> io::Result<bool> {
    for entry in entries {
        if entry.file_name().eq_ignore_ascii_case(PROJECT_FILE)
            && entry
                .file_type()
                .map_err(|e| at_path(&entry.path(), e))?
                .is_file()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[derive(Default)]
pub struct Scripts {
    // The project walk fills the prefix. Requested standalone files follow it
    // so they can be checked without changing the project's inferred types.
    sources: Vec<(String, String)>,
    analysis_len: usize,
    requested: Vec<(PathBuf, usize)>,
    pub unreadable: bool,
}

impl Scripts {
    /// Read each file once. A project with no scripts still has an empty
    /// analysis set. Only projectless queries use the positional files instead.
    pub fn load(project: Option<&[PathBuf]>, requested: &[PathBuf]) -> Self {
        let mut scripts = Scripts::default();
        let mut indices = HashMap::new();
        for path in project.unwrap_or_default() {
            indices.insert(path.clone(), scripts.read(path));
        }
        let owned = scripts.sources.len();
        for path in requested {
            let key = path.canonicalize().unwrap_or_else(|_| path.clone());
            if let Some(index) = *indices.entry(key).or_insert_with(|| scripts.read(path)) {
                scripts.requested.push((path.clone(), index));
            }
        }
        scripts.analysis_len = if project.is_some() {
            owned
        } else {
            scripts.sources.len()
        };
        scripts
    }

    pub fn analysis_sources(&self) -> &[(String, String)] {
        &self.sources[..self.analysis_len]
    }

    /// Preserve the user's path spelling and CLI order for file diagnostics.
    pub fn requested(&self) -> impl Iterator<Item = (&Path, &str)> {
        self.requested
            .iter()
            .map(|(path, index)| (path.as_path(), self.sources[*index].1.as_str()))
    }

    fn read(&mut self, path: &Path) -> Option<usize> {
        match m1_workspace::read_text(path) {
            Ok(text) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let index = self.sources.len();
                self.sources.push((name, text));
                Some(index)
            }
            Err(error) => {
                eprintln!("m1-typecheck: {}: {error}", path.display());
                self.unreadable = true;
                None
            }
        }
    }
}
