#![cfg_attr(
    not(any(windows, target_os = "linux", target_os = "macos")),
    allow(dead_code)
)]

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

pub const POLL_INTERVAL: Duration = Duration::from_secs(15);

const UPDATE_DIRECTORY: &str = "update";
#[cfg(windows)]
const EXE_NAME: &str = "teams.exe";
#[cfg(windows)]
const OLD_EXE_NAME: &str = "teams.old.exe";
#[cfg(not(windows))]
const EXE_NAME: &str = "teams";
#[cfg(not(windows))]
const OLD_EXE_NAME: &str = "teams.old";
const PDB_NAME: &str = "teams.pdb";
const VERSION_FILE_NAME: &str = "version.txt";
pub const RELAUNCH_ENV: &str = "RUSTY_TEAMS_RELAUNCH";
const CLEANUP_ATTEMPTS: u32 = 30;
const CLEANUP_INTERVAL: Duration = Duration::from_secs(1);
const QUIT_GRACE: Duration = Duration::from_secs(3);
const PREVIOUS_EXIT_TIMEOUT: Duration = Duration::from_secs(30);

pub fn running_version() -> &'static str {
    crate::version::build_version()
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UpdateStatus {
    UpToDate,
    Available { tag: String },
    Downloading { tag: String, percent: u8 },
    Ready,
    Installing,
    Failed(String),
}

#[derive(Debug, Clone, Copy)]
pub struct IdleInputs {
    pub window_active: bool,
    pub composer_empty: bool,
    pub send_in_flight: bool,
    pub in_call: bool,
}

pub fn is_idle(inputs: IdleInputs) -> bool {
    !inputs.window_active && inputs.composer_empty && !inputs.send_in_flight && !inputs.in_call
}

pub fn update_is_ready(running: &str, published: Option<&str>, update_exe_exists: bool) -> bool {
    update_exe_exists
        && published.is_some_and(|version| {
            let version = version.trim();
            !version.is_empty() && version != running
        })
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UpdatePaths {
    pub exe: PathBuf,
    pub old_exe: PathBuf,
    pub update_exe: PathBuf,
    pub version_file: PathBuf,
    pub pdb: PathBuf,
    pub update_pdb: PathBuf,
}

/// Returns `<Name>.app` when `exe` is `<Name>.app/Contents/MacOS/<binary>`.
pub fn macos_app_bundle(exe: &Path) -> Option<PathBuf> {
    let macos_dir = exe.parent()?;
    if macos_dir.file_name()?.to_str()? != "MacOS" {
        return None;
    }
    let contents_dir = macos_dir.parent()?;
    if contents_dir.file_name()?.to_str()? != "Contents" {
        return None;
    }
    let app_bundle = contents_dir.parent()?;
    if app_bundle.extension()?.to_str()? != "app" {
        return None;
    }
    Some(app_bundle.to_path_buf())
}

/// Hidden sibling path used as the atomic rollback backup during `.app` replacement.
pub fn macos_backup_bundle(app_bundle: &Path) -> Option<PathBuf> {
    let name = app_bundle.file_name()?.to_str()?;
    let parent = app_bundle.parent()?;
    Some(parent.join(format!(".{name}.old")))
}

impl UpdatePaths {
    pub fn beside(exe: &Path) -> UpdatePaths {
        #[cfg(target_os = "macos")]
        if let Some(app_bundle) = macos_app_bundle(exe) {
            let update_directory = std::env::temp_dir().join("rusty-teams-update");
            let old_exe = macos_backup_bundle(&app_bundle).unwrap_or_else(|| {
                exe.parent()
                    .unwrap_or_else(|| Path::new("."))
                    .join(OLD_EXE_NAME)
            });
            return UpdatePaths {
                exe: exe.to_owned(),
                old_exe,
                update_exe: update_directory.join("teams-macos.zip"),
                version_file: update_directory.join(VERSION_FILE_NAME),
                pdb: update_directory.join(PDB_NAME),
                update_pdb: update_directory.join(PDB_NAME),
            };
        }
        let directory = exe.parent().unwrap_or_else(|| Path::new("."));
        let update_directory = directory.join(UPDATE_DIRECTORY);
        UpdatePaths {
            exe: exe.to_owned(),
            old_exe: directory.join(OLD_EXE_NAME),
            update_exe: update_directory.join(EXE_NAME),
            version_file: update_directory.join(VERSION_FILE_NAME),
            pdb: directory.join(PDB_NAME),
            update_pdb: update_directory.join(PDB_NAME),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileOperation {
    RemoveIfExists(PathBuf),
    Rename { from: PathBuf, to: PathBuf },
    ReplaceIfPresent { from: PathBuf, to: PathBuf },
}

pub trait FileSystem {
    fn exists(&self, path: &Path) -> bool;
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
}

pub struct RealFileSystem;

impl FileSystem for RealFileSystem {
    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        std::fs::rename(from, to)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)
    }
}

pub fn swap_plan(paths: &UpdatePaths) -> Vec<FileOperation> {
    vec![
        FileOperation::RemoveIfExists(paths.old_exe.clone()),
        FileOperation::Rename {
            from: paths.exe.clone(),
            to: paths.old_exe.clone(),
        },
        FileOperation::Rename {
            from: paths.update_exe.clone(),
            to: paths.exe.clone(),
        },
        FileOperation::ReplaceIfPresent {
            from: paths.update_pdb.clone(),
            to: paths.pdb.clone(),
        },
        FileOperation::RemoveIfExists(paths.version_file.clone()),
    ]
}

fn apply_operation(files: &dyn FileSystem, operation: &FileOperation) -> io::Result<()> {
    match operation {
        FileOperation::RemoveIfExists(path) => {
            if files.exists(path) {
                files.remove_file(path)?;
            }
            Ok(())
        }
        FileOperation::Rename { from, to } => files.rename(from, to),
        FileOperation::ReplaceIfPresent { from, to } => {
            if files.exists(from) {
                if files.exists(to) {
                    let _ = files.remove_file(to);
                }
                let _ = files.rename(from, to);
            }
            Ok(())
        }
    }
}

/// Runs the plan. On failure undoes the completed renames and returns the error.
pub fn apply_plan(
    files: &dyn FileSystem,
    plan: &[FileOperation],
) -> Result<Vec<FileOperation>, String> {
    let mut completed = Vec::new();
    for operation in plan {
        if let Err(error) = apply_operation(files, operation) {
            roll_back(files, &completed);
            return Err(format!("{operation:?}: {error}"));
        }
        completed.push(operation.clone());
    }
    Ok(completed)
}

pub fn roll_back(files: &dyn FileSystem, completed: &[FileOperation]) {
    for operation in completed.iter().rev() {
        if let FileOperation::Rename { from, to } = operation {
            let _ = files.rename(to, from);
        }
    }
}

const DISABLE_VARIABLE: &str = "RUSTY_TEAMS_DISABLE_UPDATES";

/// Set by IT to keep the installed version: no release checks, no downloads, no swaps.
pub fn updates_disabled() -> bool {
    std::env::var_os(DISABLE_VARIABLE).is_some_and(|value| !value.is_empty() && value != "0")
}

pub fn check(paths: &UpdatePaths) -> bool {
    if updates_disabled() {
        return false;
    }
    let published = std::fs::read_to_string(&paths.version_file).ok();
    update_is_ready(
        running_version(),
        published.as_deref(),
        paths.update_exe.exists(),
    ) && crate::release_signature::verify_file(&paths.update_exe).is_ok()
}

pub fn current_paths() -> Option<UpdatePaths> {
    std::env::current_exe()
        .ok()
        .map(|exe| UpdatePaths::beside(&exe))
}

#[cfg(target_os = "macos")]
fn find_extracted_app(stage_dir: &Path) -> Result<PathBuf, String> {
    let entries = std::fs::read_dir(stage_dir)
        .map_err(|error| format!("Cannot read extracted update: {error}"))?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        if path.file_name().and_then(|name| name.to_str()) == Some("__MACOSX") {
            continue;
        }
        if path.extension().and_then(|ext| ext.to_str()) == Some("app")
            && path.join("Contents/MacOS/teams").is_file()
        {
            return Ok(path);
        }
    }
    Err("Update archive does not contain a valid Rusty Teams.app bundle".to_owned())
}

#[cfg(target_os = "macos")]
fn swap_macos_bundle(
    app_bundle: &Path,
    zip_path: &Path,
    version_file: &Path,
) -> Result<PathBuf, String> {
    if !zip_path.is_file() {
        return Err("Staged macOS update archive is missing".to_owned());
    }
    let parent = app_bundle
        .parent()
        .ok_or_else(|| "App bundle has no parent directory".to_owned())?;
    let backup = macos_backup_bundle(app_bundle)
        .ok_or_else(|| "Cannot determine backup path for app bundle".to_owned())?;
    let stage_dir = parent.join(format!(".rusty-teams-update-{}", std::process::id()));
    if stage_dir.exists() {
        let _ = std::fs::remove_dir_all(&stage_dir);
    }
    std::fs::create_dir_all(&stage_dir).map_err(|error| {
        format!(
            "Cannot write to {} ({error}). Move {} to a writable folder such as ~/Applications.",
            parent.display(),
            app_bundle
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("Rusty Teams.app")
        )
    })?;

    let extract_result = Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(zip_path)
        .arg(&stage_dir)
        .output();
    match extract_result {
        Ok(output) if output.status.success() => {}
        Ok(output) => {
            let _ = std::fs::remove_dir_all(&stage_dir);
            let detail = String::from_utf8_lossy(&output.stderr).trim().to_owned();
            return Err(format!("Failed to extract update archive: {detail}"));
        }
        Err(error) => {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(format!("Failed to run ditto: {error}"));
        }
    }

    let extracted_app = match find_extracted_app(&stage_dir) {
        Ok(path) => path,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&stage_dir);
            return Err(error);
        }
    };

    let _ = Command::new("/usr/bin/xattr")
        .args(["-dr", "com.apple.quarantine"])
        .arg(&extracted_app)
        .status();

    if backup.exists()
        && let Err(error) = std::fs::remove_dir_all(&backup)
    {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!("Cannot clear previous backup: {error}"));
    }
    if let Err(error) = std::fs::rename(app_bundle, &backup) {
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!("Cannot replace existing app bundle: {error}"));
    }
    if let Err(error) = std::fs::rename(&extracted_app, app_bundle) {
        let _ = std::fs::rename(&backup, app_bundle);
        let _ = std::fs::remove_dir_all(&stage_dir);
        return Err(format!("Cannot move new app bundle into place: {error}"));
    }

    let _ = std::fs::remove_dir_all(&stage_dir);
    let _ = std::fs::remove_file(zip_path);
    let _ = std::fs::remove_file(version_file);
    Ok(backup)
}

#[cfg(target_os = "macos")]
const MACOS_RELAUNCH_SCRIPT: &str = r#"pid="$1"
backup="$2"
app="$3"
shift 3
i=0
while kill -0 "$pid" 2>/dev/null && [ "$i" -lt 300 ]; do
  sleep 0.1
  i=$((i + 1))
done
rm -rf "$backup"
if [ "$#" -gt 0 ]; then
  exec /usr/bin/open -a "$app" --args "$@"
else
  exec /usr/bin/open -a "$app"
fi"#;

#[cfg(target_os = "macos")]
fn install_macos_bundle_and_relaunch(
    app_bundle: &Path,
    paths: &UpdatePaths,
) -> Result<(), String> {
    use std::process::Stdio;

    let backup = swap_macos_bundle(app_bundle, &paths.update_exe, &paths.version_file)?;
    let restart_args = crate::start_flags::current_restart_arguments();
    let mut cmd = Command::new("/bin/sh");
    cmd.args(["-c", MACOS_RELAUNCH_SCRIPT, "rusty-teams-relaunch"])
        .arg(std::process::id().to_string())
        .arg(&backup)
        .arg(app_bundle)
        .args(&restart_args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    match cmd.spawn() {
        Ok(_) => Ok(()),
        Err(error) => {
            let _ = std::fs::remove_dir_all(app_bundle);
            let _ = std::fs::rename(&backup, app_bundle);
            Err(format!("Failed to schedule updated app relaunch: {error}"))
        }
    }
}

pub fn install_and_relaunch(paths: &UpdatePaths) -> Result<(), String> {
    crate::release_signature::verify_file(&paths.update_exe)?;
    #[cfg(target_os = "macos")]
    if let Some(app_bundle) = macos_app_bundle(&paths.exe) {
        return install_macos_bundle_and_relaunch(&app_bundle, paths);
    }
    let files = RealFileSystem;
    let completed = apply_plan(&files, &swap_plan(paths))?;
    match Command::new(&paths.exe)
        .args(crate::start_flags::current_restart_arguments())
        .env(RELAUNCH_ENV, std::process::id().to_string())
        .spawn()
    {
        Ok(_) => Ok(()),
        Err(error) => {
            roll_back(&files, &completed);
            Err(format!("Start: {error}"))
        }
    }
}

pub fn previous_process_id(relaunch_value: &str) -> Option<u32> {
    relaunch_value.trim().parse().ok()
}

pub fn wait_for_previous_exit(relaunch_value: &str) {
    if let Some(process_id) = previous_process_id(relaunch_value) {
        platform::wait_for_exit(process_id, PREVIOUS_EXIT_TIMEOUT);
    }
}

pub fn exit_after_grace() {
    std::thread::spawn(|| {
        std::thread::sleep(QUIT_GRACE);
        exit_now();
    });
}

/// Skips DLL unload, which takes seconds with WebRTC and WebView2 loaded and keeps the database locked.
pub fn exit_now() -> ! {
    platform::terminate_current();
    std::process::exit(0)
}

#[cfg(windows)]
mod platform {
    use std::time::Duration;

    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Threading::{
        GetCurrentProcess, OpenProcess, PROCESS_SYNCHRONIZE, TerminateProcess, WaitForSingleObject,
    };

    pub fn terminate_current() {
        let _ = unsafe { TerminateProcess(GetCurrentProcess(), 0) };
    }

    pub fn wait_for_exit(process_id: u32, timeout: Duration) {
        let Ok(handle) = (unsafe { OpenProcess(PROCESS_SYNCHRONIZE, false, process_id) }) else {
            return;
        };
        unsafe {
            WaitForSingleObject(handle, timeout.as_millis() as u32);
            let _ = CloseHandle(handle);
        }
    }
}

#[cfg(unix)]
mod platform {
    use std::time::{Duration, Instant};

    const POLL_INTERVAL: Duration = Duration::from_millis(50);

    pub fn wait_for_exit(process_id: u32, timeout: Duration) {
        if process_id == 0 || process_id > i32::MAX as u32 {
            return;
        }
        let pid = process_id as libc::pid_t;
        let started = Instant::now();
        while started.elapsed() < timeout {
            let alive = unsafe { libc::kill(pid, 0) };
            if alive != 0 {
                let err = std::io::Error::last_os_error().raw_os_error();
                if err == Some(libc::ESRCH) || err == Some(libc::EPERM) {
                    return;
                }
            }
            std::thread::sleep(POLL_INTERVAL);
        }
    }

    pub fn terminate_current() {}
}

#[cfg(not(any(windows, unix)))]
mod platform {
    use std::time::Duration;

    pub fn wait_for_exit(_process_id: u32, _timeout: Duration) {}

    pub fn terminate_current() {}
}

/// Whether this build may replace itself from GitHub releases.
/// Windows swaps its `.exe` in place, macOS replaces its `.app` bundle when running
/// from inside one, and Linux updates copies installed under `~/.local/share/rusty-teams`.
pub fn self_update_allowed() -> bool {
    #[cfg(target_os = "linux")]
    {
        return std::env::current_exe().is_ok_and(|executable| {
            crate::linux_desktop::Layout::current()
                .is_some_and(|layout| crate::linux_desktop::is_installed(&executable, &layout))
        });
    }
    #[cfg(windows)]
    {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        return std::env::current_exe()
            .ok()
            .and_then(|executable| macos_app_bundle(&executable))
            .is_some();
    }
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        false
    }
}

/// Reading the new exe once lets the virus scanner finish before the restart, which otherwise blocks process start for seconds.
pub fn prescan(update_exe: &Path) {
    if let Ok(mut file) = std::fs::File::open(update_exe) {
        let _ = io::copy(&mut file, &mut io::sink());
    }
}

pub fn clean_up_old_binary() {
    let Some(paths) = current_paths() else {
        return;
    };
    if !paths.old_exe.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..CLEANUP_ATTEMPTS {
            let removed = if paths.old_exe.is_dir() {
                std::fs::remove_dir_all(&paths.old_exe).is_ok()
            } else {
                std::fs::remove_file(&paths.old_exe).is_ok()
            };
            if removed || !paths.old_exe.exists() {
                return;
            }
            std::thread::sleep(CLEANUP_INTERVAL);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn idle() -> IdleInputs {
        IdleInputs {
            window_active: false,
            composer_empty: true,
            send_in_flight: false,
            in_call: false,
        }
    }

    #[test]
    fn idle_needs_all_conditions_and_no_call() {
        assert!(is_idle(idle()));
        assert!(!is_idle(IdleInputs {
            window_active: true,
            ..idle()
        }));
        assert!(!is_idle(IdleInputs {
            composer_empty: false,
            ..idle()
        }));
        assert!(!is_idle(IdleInputs {
            send_in_flight: true,
            ..idle()
        }));
        assert!(!is_idle(IdleInputs {
            in_call: true,
            ..idle()
        }));
    }

    #[test]
    fn update_needs_a_different_version_and_an_exe() {
        assert!(update_is_ready("a-1", Some("b-2\n"), true));
        assert!(!update_is_ready("a-1", Some("a-1\n"), true));
        assert!(!update_is_ready("a-1", Some("b-2"), false));
        assert!(!update_is_ready("a-1", None, true));
        assert!(!update_is_ready("a-1", Some("  \n"), true));
    }

    #[test]
    fn plan_lists_the_operations_in_order() {
        let paths = UpdatePaths::beside(&Path::new("/app").join(EXE_NAME));
        assert_eq!(paths.update_exe, Path::new("/app/update").join(EXE_NAME));
        let plan = swap_plan(&paths);
        assert_eq!(plan.len(), 5);
        assert_eq!(
            plan[1],
            FileOperation::Rename {
                from: paths.exe.clone(),
                to: paths.old_exe.clone()
            }
        );
        assert_eq!(
            plan[2],
            FileOperation::Rename {
                from: paths.update_exe.clone(),
                to: paths.exe.clone()
            }
        );
    }

    fn install(directory: &Path) -> UpdatePaths {
        let paths = UpdatePaths::beside(&directory.join(EXE_NAME));
        fs::create_dir_all(paths.update_exe.parent().unwrap()).unwrap();
        fs::write(&paths.exe, "old").unwrap();
        fs::write(&paths.update_exe, "new").unwrap();
        fs::write(&paths.version_file, "b-2").unwrap();
        paths
    }

    #[cfg(unix)]
    #[test]
    fn a_keyless_build_installs_a_locally_staged_executable() {
        use std::os::unix::fs::PermissionsExt as _;

        assert!(!crate::release_signature::required());
        let directory = tempfile::tempdir().unwrap();
        let paths = install(directory.path());
        fs::write(&paths.update_exe, "#!/bin/sh\nexit 0\n").unwrap();
        fs::set_permissions(&paths.update_exe, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(check(&paths));
        install_and_relaunch(&paths).unwrap();
        assert_eq!(
            fs::read_to_string(&paths.exe).unwrap(),
            "#!/bin/sh\nexit 0\n"
        );
        assert_eq!(fs::read_to_string(&paths.old_exe).unwrap(), "old");
        assert!(!paths.update_exe.exists());
        assert!(!paths.version_file.exists());
    }

    #[test]
    fn swap_replaces_the_exe_and_keeps_the_old_one() {
        let directory = tempfile::tempdir().unwrap();
        let paths = install(directory.path());
        apply_plan(&RealFileSystem, &swap_plan(&paths)).unwrap();
        assert_eq!(fs::read_to_string(&paths.exe).unwrap(), "new");
        assert_eq!(fs::read_to_string(&paths.old_exe).unwrap(), "old");
        assert!(!paths.update_exe.exists());
        assert!(!paths.version_file.exists());
    }

    #[test]
    fn swap_moves_the_symbols_along_and_works_without_them() {
        let directory = tempfile::tempdir().unwrap();
        let paths = install(directory.path());
        apply_plan(&RealFileSystem, &swap_plan(&paths)).unwrap();
        assert!(!paths.pdb.exists());
        let paths = install(directory.path());
        fs::write(&paths.pdb, "old symbols").unwrap();
        fs::write(&paths.update_pdb, "new symbols").unwrap();
        apply_plan(&RealFileSystem, &swap_plan(&paths)).unwrap();
        assert_eq!(fs::read_to_string(&paths.pdb).unwrap(), "new symbols");
        assert!(!paths.update_pdb.exists());
    }

    #[test]
    fn swap_replaces_a_leftover_old_exe() {
        let directory = tempfile::tempdir().unwrap();
        let paths = install(directory.path());
        fs::write(&paths.old_exe, "stale").unwrap();
        apply_plan(&RealFileSystem, &swap_plan(&paths)).unwrap();
        assert_eq!(fs::read_to_string(&paths.old_exe).unwrap(), "old");
    }

    struct FailingRename {
        fail_on: PathBuf,
    }

    impl FileSystem for FailingRename {
        fn exists(&self, path: &Path) -> bool {
            path.exists()
        }

        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            if from == self.fail_on {
                return Err(io::Error::other("locked"));
            }
            std::fs::rename(from, to)
        }

        fn remove_file(&self, path: &Path) -> io::Result<()> {
            std::fs::remove_file(path)
        }
    }

    #[test]
    fn failed_step_rolls_back_so_teams_exe_survives() {
        let directory = tempfile::tempdir().unwrap();
        let paths = install(directory.path());
        let files = FailingRename {
            fail_on: paths.update_exe.clone(),
        };
        let error = apply_plan(&files, &swap_plan(&paths)).unwrap_err();
        assert!(error.contains("locked"));
        assert_eq!(fs::read_to_string(&paths.exe).unwrap(), "old");
        assert!(!paths.old_exe.exists());
        assert_eq!(fs::read_to_string(&paths.update_exe).unwrap(), "new");
        assert!(paths.version_file.exists());
    }

    #[test]
    fn relaunch_value_carries_the_previous_process_id() {
        assert_eq!(previous_process_id("4242"), Some(4242));
        assert_eq!(previous_process_id(""), None);
    }

    #[test]
    fn running_version_is_set() {
        assert!(!running_version().is_empty());
    }

    #[test]
    fn macos_app_bundle_detects_bundle_root_and_ignores_plain_binary() {
        let exe = Path::new("/Applications/Rusty Teams.app/Contents/MacOS/teams");
        assert_eq!(
            macos_app_bundle(exe),
            Some(PathBuf::from("/Applications/Rusty Teams.app"))
        );
        assert_eq!(
            macos_backup_bundle(Path::new("/Applications/Rusty Teams.app")),
            Some(PathBuf::from("/Applications/.Rusty Teams.app.old"))
        );
        assert_eq!(macos_app_bundle(Path::new("/app/teams")), None);
        assert_eq!(
            macos_app_bundle(Path::new("/tmp/target/debug/teams")),
            None
        );
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_bundle_swap_extracts_zip_and_replaces_app_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let app = dir.path().join("Rusty Teams.app");
        fs::create_dir_all(app.join("Contents/MacOS")).unwrap();
        fs::write(app.join("Contents/MacOS/teams"), "old-binary").unwrap();

        let source_dir = tempfile::tempdir().unwrap();
        let new_app = source_dir.path().join("Rusty Teams.app");
        fs::create_dir_all(new_app.join("Contents/MacOS")).unwrap();
        fs::write(new_app.join("Contents/MacOS/teams"), "new-binary").unwrap();

        let zip_path = dir.path().join("teams-macos.zip");
        let version_file = dir.path().join("version.txt");
        fs::write(&version_file, "v0.9.0-improved.2").unwrap();
        let status = Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&new_app)
            .arg(&zip_path)
            .status()
            .unwrap();
        assert!(status.success());

        let backup = swap_macos_bundle(&app, &zip_path, &version_file).unwrap();
        assert_eq!(backup, dir.path().join(".Rusty Teams.app.old"));
        assert_eq!(
            fs::read_to_string(app.join("Contents/MacOS/teams")).unwrap(),
            "new-binary"
        );
        assert_eq!(
            fs::read_to_string(backup.join("Contents/MacOS/teams")).unwrap(),
            "old-binary"
        );
        assert!(!zip_path.exists());
        assert!(!version_file.exists());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn macos_relaunch_script_avoids_duplicate_dock_instance() {
        assert!(MACOS_RELAUNCH_SCRIPT.contains("kill -0"));
        assert!(MACOS_RELAUNCH_SCRIPT.contains("rm -rf \"$backup\""));
        assert!(MACOS_RELAUNCH_SCRIPT.contains("/usr/bin/open -a \"$app\""));
        assert!(!MACOS_RELAUNCH_SCRIPT.contains("open -n"));
    }

    #[cfg(unix)]
    #[test]
    fn wait_for_exit_returns_promptly_for_finished_child() {
        let mut child = Command::new("/usr/bin/true").spawn().unwrap();
        let pid = child.id();
        let _ = child.wait();
        let started = std::time::Instant::now();
        platform::wait_for_exit(pid, Duration::from_secs(2));
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
