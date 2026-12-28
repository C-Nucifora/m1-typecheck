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
    for file in files {
        // Leave missing inputs to the source reader so other files still
        // produce diagnostics and the invocation exits unsuccessfully.
        let Ok(path) = file.canonicalize() else {
            continue;
        };
        let Some(owner) = path.parent().and_then(m1_workspace::find_project_file) else {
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
            discovered = Some(owner);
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
        return m1_workspace::find_project_file(&cwd)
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
    fn at(path: &Path, error: io::Error) -> io::Error {
        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
    }
    let mut files = ProjectFiles::default();
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).map_err(|e| at(&dir, e))? {
            let entry = entry.map_err(|e| at(&dir, e))?;
            let path = entry.path();
            let kind = entry.file_type().map_err(|e| at(&path, e))?;
            if kind.is_dir() {
                let marker = path.join(PROJECT_FILE);
                match marker.symlink_metadata() {
                    Ok(meta) if meta.is_file() => continue,
                    Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(at(&marker, e)),
                    _ => pending.push(path),
                }
            } else if kind.is_file() {
                match path.extension().and_then(|x| x.to_str()) {
                    Some(SCRIPT_EXT) => files.scripts.push(path),
                    Some(DBC_EXT) => files.dbcs.push(path),
                    _ => {}
                }
            }
        }
    }
    files.scripts.sort();
    files.dbcs.sort();
    Ok(files)
}

#[derive(Default)]
pub struct Scripts {
    /// Complete input for cross-script analyses.
    pub all: Vec<(String, String)>,
    /// Original path and index into `all` for each requested file, in CLI order.
    pub requested: Vec<(PathBuf, usize)>,
    pub unreadable: bool,
}

impl Scripts {
    /// Read each file once. Use the same text for the global solve and any
    /// per-file checks, even when the selected paths are relative.
    pub fn load(project: &[PathBuf], requested: &[PathBuf]) -> Self {
        let mut scripts = Scripts::default();
        let mut indices = HashMap::new();
        let mut read = |path: &Path| match m1_workspace::read_text(path) {
            Ok(text) => {
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let index = scripts.all.len();
                scripts.all.push((name, text));
                Some(index)
            }
            Err(error) => {
                eprintln!("m1-typecheck: {}: {error}", path.display());
                scripts.unreadable = true;
                None
            }
        };
        for path in project {
            indices.insert(path.clone(), read(path));
        }
        for path in requested {
            let key = path.canonicalize().unwrap_or_else(|_| path.clone());
            if let Some(index) = *indices.entry(key).or_insert_with(|| read(path)) {
                scripts.requested.push((path.clone(), index));
            }
        }
        scripts
    }
}
