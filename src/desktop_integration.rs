//! Desktop helpers, including an opt-in path for Linux applications running in WSL.

use std::path::{Path, PathBuf};

/// Windows shell applications expect ordinary UNC and drive paths, not verbatim paths.
pub fn desktop_path(path: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::{OsStrExt, OsStringExt};
        let value: Vec<u16> = path.as_os_str().encode_wide().collect();
        let unc: Vec<u16> = r"\\?\UNC\".encode_utf16().collect();
        let drive: Vec<u16> = r"\\?\".encode_utf16().collect();
        if value.len() >= unc.len()
            && value[..unc.len()].iter().zip(&unc).all(|(a, b)| {
                *a == *b || (*a <= 127 && *b <= 127 && (*a as u8).eq_ignore_ascii_case(&(*b as u8)))
            })
        {
            let mut plain: Vec<u16> = r"\\".encode_utf16().collect();
            plain.extend_from_slice(&value[unc.len()..]);
            return PathBuf::from(std::ffi::OsString::from_wide(&plain));
        }
        if value.starts_with(&drive) && value.get(5) == Some(&(b':' as u16)) {
            return PathBuf::from(std::ffi::OsString::from_wide(&value[drive.len()..]));
        }
    }
    path.to_path_buf()
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn desktop_paths_remove_only_supported_verbatim_prefixes() {
        for (input, expected) in [
            (
                r"\\?\UNC\wsl.localhost\Ubuntu\home\josemi\mi repo",
                r"\\wsl.localhost\Ubuntu\home\josemi\mi repo",
            ),
            (r"\\?\unc\wsl$\Ubuntu\home", r"\\wsl$\Ubuntu\home"),
            (r"\\?\C:\mi repo", r"C:\mi repo"),
            (
                r"\\wsl.localhost\Ubuntu\home",
                r"\\wsl.localhost\Ubuntu\home",
            ),
            (r"\\?\Volume{abc}\folder", r"\\?\Volume{abc}\folder"),
        ] {
            assert_eq!(desktop_path(Path::new(input)), PathBuf::from(expected));
        }
    }
}

pub fn open_url(url: &str, wsl_integration: bool) -> std::io::Result<()> {
    #[cfg(target_os = "linux")]
    if wsl_integration {
        return open::with_detached(url, "xdg-open");
    }
    let _ = wsl_integration;
    open::that_detached(url)
}

fn initial_folder(path: Option<&Path>) -> Option<PathBuf> {
    path.filter(|path| path.is_dir()).map(desktop_path)
}

pub fn pick_folder(
    title: &str,
    wsl_integration: bool,
    initial: Option<&Path>,
) -> Result<Option<PathBuf>, String> {
    let initial = initial_folder(initial);
    #[cfg(target_os = "linux")]
    if wsl_integration {
        use std::os::unix::ffi::OsStringExt;
        let mut command = std::process::Command::new("zenity");
        command.env("GTK_USE_PORTAL", "0").args([
            "--file-selection",
            "--directory",
            "--title",
            title,
        ]);
        if let Some(path) = &initial {
            // GTK treats a trailing separator as a directory to open, not a selected filename.
            let mut directory = path.clone();
            directory.push("");
            command.arg("--filename").arg(directory);
        }
        let output = command
            .output()
            .map_err(|e| format!("Could not start zenity: {e}. Install zenity in Linux."))?;
        if output.status.code() == Some(1) {
            return Ok(None);
        }
        if !output.status.success() {
            return Err(format!(
                "Folder selector failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            ));
        }
        let mut path = output.stdout;
        if path.last() == Some(&b'\n') {
            path.pop();
        }
        return if path.is_empty() {
            Err("Folder selector returned an empty path".to_owned())
        } else {
            Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(path))))
        };
    }
    let _ = wsl_integration;
    let mut dialog = rfd::FileDialog::new().set_title(title);
    if let Some(path) = initial {
        dialog = dialog.set_directory(path);
    }
    Ok(dialog.pick_folder())
}

/// Pick a patch file to open, or a destination for a new patch.
pub fn pick_patch(save: bool, wsl_integration: bool) -> Result<Option<PathBuf>, String> {
    let title = crate::i18n::tr(if save { "Save patch" } else { "Apply patch" });
    #[cfg(target_os = "linux")]
    if wsl_integration {
        use std::os::unix::ffi::OsStringExt;
        let mut cmd = std::process::Command::new("zenity");
        cmd.env("GTK_USE_PORTAL", "0")
            .args(["--file-selection", "--title", title]);
        if save {
            cmd.args([
                "--save",
                "--confirm-overwrite",
                "--filename",
                "changes.patch",
            ]);
        }
        let out = cmd
            .output()
            .map_err(|e| format!("Could not start zenity: {e}. Install zenity in Linux."))?;
        if out.status.code() == Some(1) {
            return Ok(None);
        }
        if !out.status.success() {
            return Err(format!(
                "File selector failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        let mut path = out.stdout;
        if path.last() == Some(&b'\n') {
            path.pop();
        }
        return if path.is_empty() {
            Err("File selector returned an empty path".into())
        } else {
            Ok(Some(PathBuf::from(std::ffi::OsString::from_vec(path))))
        };
    }
    let _ = wsl_integration;
    let dialog = rfd::FileDialog::new()
        .set_title(title)
        .add_filter("Patch", &["patch", "diff"]);
    Ok(if save {
        dialog.set_file_name("changes.patch").save_file()
    } else {
        dialog.pick_file()
    })
}

#[cfg(test)]
mod folder_tests {
    use super::*;

    #[test]
    fn initial_folder_ignores_missing_paths() {
        let existing = std::env::temp_dir();
        assert_eq!(
            initial_folder(Some(&existing)),
            Some(desktop_path(&existing))
        );
        assert_eq!(initial_folder(None), None);
        assert_eq!(
            initial_folder(Some(
                &existing.join("ramal-nonexistent-folder-for-picker-test")
            )),
            None
        );
    }
}
