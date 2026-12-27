//! Desktop helpers, including an opt-in path for Linux applications running in WSL.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;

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

/// Whether Ramal runs inside WSL, where Windows programs can be started through interop.
pub fn in_wsl() -> bool {
    #[cfg(target_os = "linux")]
    {
        std::env::var_os("WSL_DISTRO_NAME").is_some()
            || std::env::var_os("WSL_INTEROP").is_some()
            || Path::new("/proc/sys/fs/binfmt_misc/WSLInterop").exists()
    }
    #[cfg(not(target_os = "linux"))]
    {
        false
    }
}

/// The path a Windows program uses for a Linux path (`wslpath -w`), e.g. `\\wsl.localhost\…`.
pub fn windows_path(path: &Path) -> Result<PathBuf, String> {
    let output = std::process::Command::new("wslpath")
        .arg("-w")
        .arg(path)
        .output()
        .map_err(|e| format!("Could not run wslpath: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "wslpath failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    Ok(PathBuf::from(text.trim_end()))
}

/// Characters `cmd.exe` reads as syntax even inside a path (quotes, `%` and `!` expand variables).
const CMD_SYNTAX: &[char] = &['&', '|', '<', '>', '^', '%', '!', '"', '\n', '\r'];

/// Refuses a path that `cmd.exe` would split or expand. Such names are rare; opening them from
/// Windows avoids the problem.
fn cmd_safe(value: &OsStr) -> Result<&str, String> {
    let text = value
        .to_str()
        .ok_or_else(|| "The path is not valid text for cmd.exe".to_owned())?;
    if text.contains(CMD_SYNTAX) {
        return Err(format!(
            "cmd.exe cannot pass {text} safely: its name has one of & | < > ^ % ! \" characters. Open it from Windows instead."
        ));
    }
    Ok(text)
}

/// A `cmd.exe /C` command line, started from the Windows drive when there is one. The command
/// comes from the settings; every argument must pass [`cmd_safe`].
fn cmd_exe(command_line: &str, args: &[OsString]) -> Result<std::process::Command, String> {
    for arg in args {
        cmd_safe(arg)?;
    }
    let mut cmd = std::process::Command::new("cmd.exe");
    cmd.arg("/C").arg(command_line).args(args);
    // cmd.exe complains about a Linux or UNC working directory; start it from the Windows drive.
    if Path::new("/mnt/c").is_dir() {
        cmd.current_dir("/mnt/c");
    }
    cmd.stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    Ok(cmd)
}

/// Starts `command` with `args`. The first word of `command` is the program and the rest are its
/// arguments. With `windows` set inside WSL, the program is a Windows one and starts through
/// `cmd.exe`, so `code`, `zed` or `notepad++` resolve on the Windows PATH.
pub fn run_program(command: &str, args: &[OsString], windows: bool) -> Result<(), String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("No program is configured".to_owned());
    }
    let windows = windows && in_wsl();
    #[allow(unused_mut)]
    let mut cmd = if cfg!(windows) || windows {
        cmd_exe(command, args)?
    } else {
        let mut words = command.split_whitespace();
        let program = words.next().unwrap_or(command);
        let mut cmd = std::process::Command::new(program);
        cmd.args(words).args(args);
        crate::shell_path::apply(&mut cmd);
        cmd
    };
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    cmd.spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not run {command}: {e}"))
}

/// An editor offered in "Open with…".
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct ExternalEditor {
    pub name: String,
    /// The program that starts it, with any options.
    pub command: String,
}

/// The editors listed until the user changes the list.
pub fn default_editors() -> Vec<ExternalEditor> {
    [
        ("Visual Studio Code", "code"),
        ("Cursor", "cursor"),
        ("Zed", "zed"),
        ("Sublime Text", "subl"),
        ("Notepad++", "notepad++"),
    ]
    .into_iter()
    .map(|(name, command)| ExternalEditor {
        name: name.to_owned(),
        command: command.to_owned(),
    })
    .collect()
}

/// A rule that opens files of one type with a program of your choice.
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct FileApp {
    /// An extension (`docx`, `.docx`), a MIME type (`application/pdf`) or a family (`image/*`).
    pub pattern: String,
    /// The program that opens the file, with any options, e.g. `libreoffice --calc`.
    pub command: String,
}

/// The MIME type of a file, from its extension, for the usual documents, images and media.
pub fn mime_type(path: &Path) -> Option<&'static str> {
    let extension = path.extension()?.to_str()?.to_ascii_lowercase();
    Some(match extension.as_str() {
        "doc" => "application/msword",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xls" => "application/vnd.ms-excel",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "ppt" => "application/vnd.ms-powerpoint",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        "odt" => "application/vnd.oasis.opendocument.text",
        "ods" => "application/vnd.oasis.opendocument.spreadsheet",
        "odp" => "application/vnd.oasis.opendocument.presentation",
        "pdf" => "application/pdf",
        "rtf" => "application/rtf",
        "csv" => "text/csv",
        "txt" => "text/plain",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "zip" => "application/zip",
        "mp3" => "audio/mpeg",
        "mp4" => "video/mp4",
        _ => return None,
    })
}

/// Whether a rule pattern names the file: an extension, a whole MIME type or a MIME family.
pub fn rule_matches(pattern: &str, path: &Path) -> bool {
    let pattern = pattern.trim().to_ascii_lowercase();
    if pattern.is_empty() {
        return false;
    }
    if pattern.contains('/') {
        let Some(mime) = mime_type(path) else {
            return false;
        };
        return match pattern.strip_suffix("/*") {
            Some(family) => mime.split('/').next() == Some(family),
            None => mime == pattern,
        };
    }
    let wanted = pattern.trim_start_matches('.');
    if wanted.is_empty() {
        return false;
    }
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case(wanted))
}

/// The first rule with a program that matches the file.
pub fn app_for<'a>(rules: &'a [FileApp], path: &Path) -> Option<&'a FileApp> {
    rules
        .iter()
        .find(|rule| !rule.command.trim().is_empty() && rule_matches(&rule.pattern, path))
}

/// Opens a file with the program of its first matching rule. Without one it uses the system's
/// default app for the file's type: the desktop's MIME association, or the Windows association
/// when Ramal runs in WSL with Windows apps enabled.
pub fn open_file(path: &Path, rules: &[FileApp], windows_apps: bool) -> Result<(), String> {
    if let Some(rule) = app_for(rules, path) {
        return run_program(&rule.command, &[path.as_os_str().to_owned()], windows_apps);
    }
    if windows_apps && in_wsl() {
        let shown = windows_path(path)?;
        let text = cmd_safe(shown.as_os_str())?;
        return cmd_exe(&format!("start \"\" \"{text}\""), &[])?
            .spawn()
            .map(|_| ())
            .map_err(|e| format!("Could not start the Windows default app: {e}"));
    }
    open::that_detached(path).map_err(|e| e.to_string())
}

#[cfg(test)]
mod file_app_tests {
    use super::*;

    #[test]
    fn rules_match_extensions_mime_types_and_families() {
        let docx = Path::new("notas/plan.DOCX");
        assert!(rule_matches("docx", docx));
        assert!(rule_matches(".docx", docx));
        assert!(!rule_matches("xlsx", docx));
        assert!(rule_matches(
            "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
            docx
        ));
        assert!(rule_matches("application/*", docx));
        assert!(rule_matches("application/*", Path::new("a.pdf")));
        assert!(rule_matches("image/*", Path::new("foto.jpeg")));
        assert!(!rule_matches("", docx));
        assert!(!rule_matches(".", Path::new("LICENSE")));
        assert!(!rule_matches("pdf", Path::new("sin-extension")));
        assert!(!rule_matches("bin/*", Path::new("archivo.desconocido")));
    }

    #[cfg(unix)]
    #[test]
    fn programs_start_with_their_options_and_the_file() {
        let file = Path::new("/nonexistent-ramal-test/plan.docx");
        assert!(run_program("true --option", &[file.as_os_str().to_owned()], false).is_ok());
        assert!(run_program("   ", &[], false).is_err());
        let rules = vec![FileApp {
            pattern: "docx".into(),
            command: "true".into(),
        }];
        assert!(open_file(file, &rules, false).is_ok());
    }

    #[test]
    fn cmd_refuses_paths_it_would_split_or_expand() {
        assert!(cmd_safe(OsStr::new(r"\\wsl.localhost\Ubuntu\home\mi repo\a.rs:3")).is_ok());
        assert!(cmd_safe(OsStr::new(r"C:\a&b\c.txt")).is_err());
        assert!(cmd_safe(OsStr::new(r"C:\100%\c.txt")).is_err());
        assert!(cmd_safe(OsStr::new("C:\\a^b")).is_err());
        assert!(cmd_safe(OsStr::new("C:\\a!b")).is_err());
    }

    #[test]
    fn first_rule_with_a_program_wins() {
        let rules = vec![
            FileApp {
                pattern: "xlsx".into(),
                command: " ".into(),
            },
            FileApp {
                pattern: "xlsx".into(),
                command: "libreoffice --calc".into(),
            },
            FileApp {
                pattern: "application/*".into(),
                command: "other".into(),
            },
        ];
        let rule = app_for(&rules, Path::new("datos.xlsx"));
        assert_eq!(rule.map(|r| r.command.as_str()), Some("libreoffice --calc"));
        assert!(app_for(&rules, Path::new("notas.md")).is_none());
    }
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
