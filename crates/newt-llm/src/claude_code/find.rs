//! Finding the user's Claude Code, asking it whether it is signed in with a
//! plan, and the environment it is run in.

use std::ffi::OsString;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{env, thread};

use serde_json::Value;

/// How long each program the check runs may take.
const TIME_LIMIT: Duration = Duration::from_secs(10);

/// What [`check`] found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    NotInstalled,
    /// Installed, but signed out or signed in without a Claude plan.
    NotSignedIn(PathBuf),
    /// Signed in with a plan.
    Ready(PathBuf),
}

/// Looks for Claude Code and asks it whether it is signed in with a Claude
/// plan. `path` is the file the user picked, if any; when there is no file
/// there, the usual places are searched. Sends nothing to Anthropic.
///
/// Blocks for as long as the programs it runs, so never call it on the UI
/// thread.
pub fn check(path: Option<PathBuf>) -> Found {
    check_in(path, &Places::of_this_computer())
}

/// Where to look for Claude Code.
struct Places {
    files: Vec<PathBuf>,
    /// The user's login shell, asked last: an app opened from the Dock doesn't
    /// get the terminal's `PATH`.
    shell: Option<PathBuf>,
}

impl Places {
    fn of_this_computer() -> Places {
        let mut files = Vec::new();
        let home = env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" });
        if let Some(home) = home {
            let name = if cfg!(windows) {
                "claude.exe"
            } else {
                "claude"
            };
            files.push(PathBuf::from(home).join(".local").join("bin").join(name));
        }
        if !cfg!(windows) {
            files.push(PathBuf::from("/opt/homebrew/bin/claude"));
            files.push(PathBuf::from("/usr/local/bin/claude"));
        }
        let shell = env::var_os("SHELL")
            .filter(|_| !cfg!(windows))
            .map(PathBuf::from);
        Places { files, shell }
    }
}

fn check_in(chosen: Option<PathBuf>, places: &Places) -> Found {
    let program = chosen
        .into_iter()
        .chain(places.files.iter().cloned())
        .find(|file| file.is_file())
        .or_else(|| places.shell.as_deref().and_then(ask_shell));
    match program {
        None => Found::NotInstalled,
        Some(program) if sign_in(&program) == SignIn::Plan => Found::Ready(program),
        Some(program) => Found::NotSignedIn(program),
    }
}

fn ask_shell(shell: &Path) -> Option<PathBuf> {
    let mut command = Command::new(shell);
    command.args(["-lc", "command -v claude"]);
    let output = run(command)?;
    // The shell's start-up files may print lines of their own.
    output
        .lines()
        .rev()
        .map(|line| PathBuf::from(line.trim()))
        .find(|path| path.is_absolute() && path.is_file())
}

/// What `claude auth status` says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SignIn {
    Plan,
    /// Signed out, or signed in some other way.
    NoPlan,
    /// It answered with something else, as an old version does.
    NotUnderstood,
    /// It couldn't be run, or took too long.
    NoAnswer,
}

pub(super) fn sign_in(program: &Path) -> SignIn {
    let mut command = command(program);
    // Without the user's settings, as the chat runs, so that a key or another
    // provider set there doesn't count.
    command.args(["--setting-sources", "", "auth", "status", "--json"]);
    let Some(output) = run(command) else {
        return SignIn::NoAnswer;
    };
    let status = serde_json::from_str::<Value>(&output).unwrap_or_default();
    if !status["loggedIn"].is_boolean() {
        return SignIn::NotUnderstood;
    }
    let plan = status["loggedIn"] == true
        && status["authMethod"] == "claude.ai"
        && matches!(status["apiProvider"].as_str(), None | Some("firstParty"));
    if plan { SignIn::Plan } else { SignIn::NoPlan }
}

/// Runs a program and returns what it printed, whatever its exit code, or
/// `None` if it can't be run or takes longer than [`TIME_LIMIT`].
fn run(mut command: Command) -> Option<String> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = spawn(&mut command).ok()?;
    let mut stdout = child.stdout.take()?;
    let printed = Arc::new(Mutex::new(Vec::new()));
    let kept = printed.clone();
    let reader = thread::spawn(move || {
        let mut chunk = [0u8; 1024];
        while let Ok(read @ 1..) = stdout.read(&mut chunk) {
            let mut kept = kept.lock().unwrap_or_else(PoisonError::into_inner);
            // Far more than either command prints.
            if kept.len() < 1 << 20 {
                kept.extend_from_slice(&chunk[..read]);
            }
        }
    });
    let deadline = Instant::now() + TIME_LIMIT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(Duration::from_millis(20)),
            _ => {
                kill(&mut child);
                return None;
            }
        }
    }
    // Something the program started may still hold the pipe open: don't wait
    // for its end longer than this.
    let patience = Instant::now() + Duration::from_secs(1);
    while !reader.is_finished() && Instant::now() < patience {
        thread::sleep(Duration::from_millis(10));
    }
    let printed = printed.lock().unwrap_or_else(PoisonError::into_inner);
    Some(String::from_utf8_lossy(&printed).into_owned())
}

/// Kills a program started from [`command`], with anything it started: a
/// `claude` that is a wrapper script would otherwise leave the real one
/// running.
pub(super) fn kill(child: &mut Child) {
    #[cfg(unix)]
    if matches!(child.try_wait(), Ok(None))
        && let Ok(group) = libc::pid_t::try_from(child.id())
    {
        // SAFETY: `killpg` only sends a signal. The child leads its own group
        // and hasn't been waited for, so the number is still its own.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Starts a program, trying again for a moment if its file is being written,
/// as when Claude Code is updating itself.
pub(super) fn spawn(command: &mut Command) -> std::io::Result<Child> {
    let mut tries = 0;
    loop {
        match command.spawn() {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 50 => {
                tries += 1;
                thread::sleep(Duration::from_millis(20));
            }
            result => return result,
        }
    }
}

/// A command for Claude Code with only the environment NeWT gives it.
pub(super) fn command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.env_clear().envs(child_env(program, env::vars_os()));
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
}

/// The only variables of NeWT's own environment that reach Claude Code: the
/// user's name and folders, the path, the language, the temporary folder and
/// the proxy settings. No key or sign-in variable is among them.
const PASSED: &[&str] = &[
    "HOME",
    // Claude Code finds its sign-in in the macOS Keychain by the user's name.
    "USER",
    "LOGNAME",
    "PATH",
    "LANG",
    "LC_ALL",
    "LC_CTYPE",
    "TMPDIR",
    "TEMP",
    "TMP",
    "HTTP_PROXY",
    "HTTPS_PROXY",
    "ALL_PROXY",
    "NO_PROXY",
    "NODE_EXTRA_CA_CERTS",
    // Windows.
    "USERNAME",
    "USERPROFILE",
    "HOMEDRIVE",
    "HOMEPATH",
    "APPDATA",
    "LOCALAPPDATA",
    "ProgramData",
    "ProgramFiles",
    "SystemRoot",
    "windir",
    "ComSpec",
    "PATHEXT",
];

/// Settings NeWT always gives Claude Code.
const SET: &[(&str, &str)] = &[
    ("CLAUDE_CODE_DISABLE_CLAUDE_MDS", "1"),
    ("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1"),
    ("CLAUDE_CODE_DISABLE_ARTIFACT", "1"),
    ("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1"),
    // Without these, an "@/some/file" in a pasted statement would make Claude
    // Code read that file and send it.
    ("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1"),
    ("CLAUDE_CODE_DISABLE_FILE_MENTIONS", "1"),
    // Keeps the working folder and system details out of requests.
    ("CLAUDE_CODE_DISABLE_ENVIRONMENT_INFO", "1"),
    // A model the plan doesn't offer is reported, not swapped for another.
    ("CLAUDE_CODE_DISABLE_MODEL_ACCESS_FALLBACK", "1"),
    ("ENABLE_CLAUDEAI_MCP_SERVERS", "false"),
    // NeWT's lookups are offered whole, and their answers reach the model
    // whole.
    ("ENABLE_TOOL_SEARCH", "false"),
    ("CLAUDE_CODE_MAX_MCP_DESCRIPTION_LENGTH", "100000"),
    ("MAX_MCP_OUTPUT_TOKENS", "200000"),
    // A stream that fails is a failure: a retry without streaming can end a
    // half reply as if it were whole.
    ("CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK", "1"),
    // A chat too long to send is reported, never summarised without saying so.
    ("DISABLE_AUTO_COMPACT", "1"),
    // No log of what a lookup answered is left on disk.
    ("CLAUDE_CODE_SKIP_MCP_DEBUG_LOG_FILES", "1"),
    // So that an unreachable network is reported in seconds.
    ("CLAUDE_CODE_MAX_RETRIES", "2"),
];

fn child_env(
    program: &Path,
    own: impl Iterator<Item = (OsString, OsString)>,
) -> Vec<(OsString, OsString)> {
    let same = |a: &str, b: &str| {
        if cfg!(windows) {
            a.eq_ignore_ascii_case(b)
        } else {
            // Proxy variables are also written in lower case.
            a == b || (b.ends_with("_PROXY") && a == b.to_ascii_lowercase())
        }
    };
    let mut env: Vec<(OsString, OsString)> = own
        .filter(|(name, _)| {
            name.to_str()
                .is_some_and(|name| PASSED.iter().any(|passed| same(name, passed)))
        })
        .collect();

    // An npm install of Claude Code needs `node`, which sits beside it.
    let mut path: Vec<PathBuf> = program
        .parent()
        .map(Path::to_path_buf)
        .into_iter()
        .collect();
    env.retain(|(name, value)| {
        let is_path = name.to_str().is_some_and(|name| same(name, "PATH"));
        if is_path {
            path.extend(env::split_paths(value));
        }
        !is_path
    });
    if let Ok(path) = env::join_paths(path) {
        env.push(("PATH".into(), path));
    }

    // The lookup server is on this computer: never through a proxy. Claude
    // Code prefers the lower-case name, so both get the whole list.
    let no_proxy = |name: &OsString| {
        name.to_str()
            .is_some_and(|name| name.eq_ignore_ascii_case("NO_PROXY"))
    };
    let mut list: Vec<String> = Vec::new();
    for (_, value) in env.iter().filter(|(name, _)| no_proxy(name)) {
        let value = value.to_string_lossy();
        if !value.is_empty() && !list.iter().any(|kept| *kept == value) {
            list.push(value.into_owned());
        }
    }
    list.push("127.0.0.1,localhost".to_string());
    env.retain(|(name, _)| !no_proxy(name));
    env.push(("NO_PROXY".into(), list.join(",").into()));
    if !cfg!(windows) {
        env.push(("no_proxy".into(), list.join(",").into()));
    }

    env.extend(SET.iter().map(|(n, v)| (n.into(), v.into())));
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(list: &[(&str, &str)]) -> impl Iterator<Item = (OsString, OsString)> {
        let list: Vec<(OsString, OsString)> =
            list.iter().map(|(n, v)| (n.into(), v.into())).collect();
        list.into_iter()
    }

    fn value<'a>(env: &'a [(OsString, OsString)], name: &str) -> Option<&'a str> {
        env.iter()
            .find(|(n, _)| n == name)
            .and_then(|(_, v)| v.to_str())
    }

    #[test]
    fn no_key_or_sign_in_variable_reaches_claude_code() {
        let env = child_env(
            Path::new("/opt/tools/claude"),
            vars(&[
                ("HOME", "/h"),
                ("ANTHROPIC_API_KEY", "k"),
                ("ANTHROPIC_AUTH_TOKEN", "t"),
                ("ANTHROPIC_BASE_URL", "http://example.invalid"),
                ("CLAUDE_CODE_OAUTH_TOKEN", "t"),
                ("CLAUDE_CODE_USE_BEDROCK", "1"),
                ("AWS_SECRET_ACCESS_KEY", "s"),
                ("https_proxy", "http://proxy.invalid"),
                ("NO_PROXY", "intranet.invalid"),
            ]),
        );
        assert_eq!(value(&env, "HOME"), Some("/h"));
        assert!(env.iter().all(|(name, _)| {
            let name = name.to_str().unwrap();
            !name.starts_with("ANTHROPIC_")
                && !name.starts_with("AWS_")
                && !name.contains("TOKEN_")
                && name != "CLAUDE_CODE_OAUTH_TOKEN"
                && name != "CLAUDE_CODE_USE_BEDROCK"
        }));
        if !cfg!(windows) {
            assert_eq!(value(&env, "https_proxy"), Some("http://proxy.invalid"));
            assert_eq!(
                value(&env, "NO_PROXY"),
                Some("intranet.invalid,127.0.0.1,localhost")
            );
            assert_eq!(
                value(&env, "no_proxy"),
                Some("intranet.invalid,127.0.0.1,localhost")
            );
            assert_eq!(value(&env, "PATH"), Some("/opt/tools"));
        }
        assert_eq!(value(&env, "CLAUDE_CODE_DISABLE_FILE_MENTIONS"), Some("1"));
    }

    #[test]
    fn nothing_installed() {
        let places = Places {
            files: vec![PathBuf::from("/nowhere/claude")],
            shell: None,
        };
        assert_eq!(check_in(None, &places), Found::NotInstalled);
    }

    #[cfg(unix)]
    mod with_stand_ins {
        use super::*;
        use crate::claude_code::testing::script;

        fn claude(dir: &Path, status: &str, code: i32) -> PathBuf {
            script(dir, "claude", &format!("echo '{status}'\nexit {code}\n"))
        }

        fn only(file: &Path) -> Places {
            Places {
                files: vec![file.to_path_buf()],
                shell: None,
            }
        }

        #[test]
        fn a_plan_sign_in_is_ready() {
            let dir = tempfile::tempdir().unwrap();
            let status = r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"firstParty"}"#;
            let program = claude(dir.path(), status, 0);
            assert_eq!(check_in(None, &only(&program)), Found::Ready(program));
        }

        #[test]
        fn signed_out_or_without_a_plan_is_not_signed_in() {
            for status in [
                r#"{"loggedIn":false,"authMethod":"none"}"#,
                r#"{"loggedIn":true,"authMethod":"api_key"}"#,
                r#"{"loggedIn":true,"authMethod":"claude.ai","apiProvider":"bedrock"}"#,
                "error: unknown command",
            ] {
                let dir = tempfile::tempdir().unwrap();
                let program = claude(dir.path(), status, 1);
                assert_eq!(
                    check_in(None, &only(&program)),
                    Found::NotSignedIn(program),
                    "{status}"
                );
            }
        }

        #[test]
        fn the_picked_file_comes_first_and_the_login_shell_last() {
            let dir = tempfile::tempdir().unwrap();
            let picked = claude(dir.path(), "{}", 0);
            let none = Places {
                files: Vec::new(),
                shell: None,
            };
            assert_eq!(
                check_in(Some(picked.clone()), &none),
                Found::NotSignedIn(picked.clone())
            );
            let shell = script(
                dir.path(),
                "shell",
                &format!("echo 'Welcome'\necho '{}'\n", picked.display()),
            );
            let asked = Places {
                files: Vec::new(),
                shell: Some(shell),
            };
            assert_eq!(
                check_in(Some(dir.path().join("gone")), &asked),
                Found::NotSignedIn(picked)
            );
        }
    }
}
