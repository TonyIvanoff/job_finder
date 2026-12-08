//! The daily scheduled scan (spec §9, plan 7.2).
//!
//! | OS | How |
//! |---|---|
//! | macOS | LaunchAgent `~/Library/LaunchAgents/<label>.plist` (`StartCalendarInterval`), `launchctl bootstrap/bootout` |
//! | Windows | Task Scheduler: `schtasks /Create /SC DAILY /ST HH:MM`, `/Query /XML`, `/Delete` (no console window) |
//! | Linux | systemd user timer `~/.config/systemd/user/<unit>.{service,timer}`; cron fallback |
//!
//! The schedule lives only in the OS scheduler (spec §8): its time is read
//! back from the plist / timer / task XML / crontab line. Everything that
//! builds or parses is pure and takes the [`Os`], so all three OSes are
//! tested on any machine (D28); [`run_steps`] executes a plan.

use crate::constants::{DATA_DIR_ENV, SCHEDULER_SYSTEMD_UNIT, SCHEDULER_TASK_NAME};
use crate::data_dir::Os;
use std::path::{Path, PathBuf};

/// Arguments of the scheduled run (spec §12).
pub const SCAN_ARGS: [&str; 3] = ["scan", "--no-open", "--scheduled"];

/// A daily time, local.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct DailyTime {
    /// 0–23.
    pub hour: u8,
    /// 0–59.
    pub minute: u8,
}

impl DailyTime {
    /// A valid time, else `None`.
    pub fn new(hour: u8, minute: u8) -> Option<Self> {
        (hour < 24 && minute < 60).then_some(Self { hour, minute })
    }

    /// Parse `HH:MM` (one-digit hour allowed).
    pub fn parse(s: &str) -> Option<Self> {
        let (h, m) = s.trim().split_once(':')?;
        if h.is_empty() || h.len() > 2 || m.len() != 2 {
            return None;
        }
        Self::new(h.parse().ok()?, m.parse().ok()?)
    }
}

impl std::fmt::Display for DailyTime {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:02}:{:02}", self.hour, self.minute)
    }
}

/// Which Linux scheduler is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxBackend {
    /// systemd user timer.
    Systemd,
    /// The user's crontab.
    Cron,
}

/// Everything the builders need to know about this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// The OS.
    pub os: Os,
    /// Home folder.
    pub home: PathBuf,
    /// The executable the schedule starts (see [`stable_exe`]).
    pub exe: PathBuf,
    /// macOS user id (for `gui/<uid>`).
    pub uid: Option<u32>,
    /// Linux scheduler.
    pub linux: LinuxBackend,
    /// Label / task / unit name (the constants; tests use their own).
    pub name: String,
    /// `JOBFINDER_HOME` to pass on (macOS, systemd, cron; not Windows, D46).
    pub data_override: Option<PathBuf>,
}

impl Target {
    /// A target with the product's scheduler names.
    pub fn new(os: Os, home: PathBuf, exe: PathBuf) -> Self {
        let name = if os == Os::Linux {
            SCHEDULER_SYSTEMD_UNIT
        } else {
            SCHEDULER_TASK_NAME
        };
        Self {
            os,
            home,
            exe,
            uid: None,
            linux: LinuxBackend::Systemd,
            name: name.to_string(),
            data_override: None,
        }
    }
}

/// One step of a plan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// Write a file (folders created).
    Write {
        /// Path.
        path: PathBuf,
        /// Contents.
        text: String,
    },
    /// Delete a file (missing is fine).
    Remove(PathBuf),
    /// Run a program.
    Run {
        /// Program.
        program: String,
        /// Arguments.
        args: Vec<String>,
        /// Text for its stdin.
        stdin: Option<String>,
        /// A non-zero exit is not an error (e.g. removing what is not there).
        may_fail: bool,
    },
    /// Replace the crontab: read it (`crontab -l`), drop our line, add
    /// `line` if any, write it back (`crontab -`).
    Crontab {
        /// Our new line, or none to remove.
        line: Option<String>,
        /// Tag identifying our line.
        tag: String,
    },
}

/// A program step.
fn run(program: &str, args: &[&str], may_fail: bool) -> Step {
    Step::Run {
        program: program.to_string(),
        args: args.iter().map(|a| a.to_string()).collect(),
        stdin: None,
        may_fail,
    }
}

/// The executable to schedule: on Linux an AppImage's own path
/// (`$APPIMAGE`), not the temporary mount; otherwise the current exe.
pub fn stable_exe(os: Os, current: &Path, env: &dyn Fn(&str) -> Option<String>) -> PathBuf {
    if os == Os::Linux {
        if let Some(a) = env("APPIMAGE").filter(|a| Path::new(a).is_absolute()) {
            return PathBuf::from(a);
        }
    }
    current.to_path_buf()
}

/// XML text escaping.
fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// XML text unescaping (the five entities).
fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

/// The LaunchAgent plist path.
pub fn plist_path(t: &Target) -> PathBuf {
    t.home
        .join("Library")
        .join("LaunchAgents")
        .join(format!("{}.plist", t.name))
}

/// The LaunchAgent plist.
pub fn plist(t: &Target, at: DailyTime) -> String {
    let mut args = format!("    <string>{}</string>\n", xml_escape(&t.exe.to_string_lossy()));
    for a in SCAN_ARGS {
        args.push_str(&format!("    <string>{a}</string>\n"));
    }
    let env = t.data_override.as_ref().map_or(String::new(), |d| {
        format!(
            "  <key>EnvironmentVariables</key>\n  <dict>\n    <key>{DATA_DIR_ENV}</key>\n    <string>{}</string>\n  </dict>\n",
            xml_escape(&d.to_string_lossy())
        )
    });
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{label}</string>
  <key>ProgramArguments</key>
  <array>
{args}  </array>
{env}  <key>StartCalendarInterval</key>
  <dict>
    <key>Hour</key>
    <integer>{h}</integer>
    <key>Minute</key>
    <integer>{m}</integer>
  </dict>
  <key>ProcessType</key>
  <string>Background</string>
</dict>
</plist>
"#,
        label = xml_escape(&t.name),
        h = at.hour,
        m = at.minute,
    )
}

/// The value after `<key>{key}</key>` in a plist (first element's text).
fn plist_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let marker = format!("<key>{key}</key>");
    let rest = &text[text.find(&marker)? + marker.len()..];
    let rest = &rest[rest.find('<')?..];
    let open_end = rest.find('>')? + 1;
    let close = rest[open_end..].find('<')? + open_end;
    Some(rest[open_end..close].trim())
}

/// Read the time and executable back from our plist.
pub fn parse_plist(text: &str) -> Option<(DailyTime, PathBuf)> {
    let at = DailyTime::new(
        plist_value(text, "Hour")?.parse().ok()?,
        plist_value(text, "Minute")?.parse().ok()?,
    )?;
    let rest = &text[text.find("<key>ProgramArguments</key>")?..];
    let s = rest.find("<string>")? + "<string>".len();
    let e = rest[s..].find("</string>")? + s;
    Some((at, PathBuf::from(xml_unescape(&rest[s..e]))))
}

/// systemd unit file paths: (service, timer).
pub fn systemd_paths(t: &Target) -> (PathBuf, PathBuf) {
    let dir = t.home.join(".config").join("systemd").join("user");
    (
        dir.join(format!("{}.service", t.name)),
        dir.join(format!("{}.timer", t.name)),
    )
}

/// A systemd `ExecStart` word: quoted, `\`, `"` escaped, `%` doubled.
fn systemd_word(s: &str) -> String {
    format!(
        "\"{}\"",
        s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%")
    )
}

/// The systemd service unit.
pub fn systemd_service(t: &Target) -> String {
    let env = t.data_override.as_ref().map_or(String::new(), |d| {
        format!(
            "Environment={}\n",
            systemd_word(&format!("{DATA_DIR_ENV}={}", d.to_string_lossy()))
        )
    });
    format!(
        "[Unit]\nDescription=JobFinder daily scan\n\n[Service]\nType=oneshot\n{env}ExecStart={} {}\n",
        systemd_word(&t.exe.to_string_lossy()),
        SCAN_ARGS.join(" ")
    )
}

/// The systemd timer unit.
pub fn systemd_timer(at: DailyTime) -> String {
    format!(
        "[Unit]\nDescription=JobFinder daily scan\n\n[Timer]\nOnCalendar=*-*-* {at}:00\nPersistent=true\n\n[Install]\nWantedBy=timers.target\n"
    )
}

/// Read the time back from our timer.
pub fn parse_timer(text: &str) -> Option<DailyTime> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix("OnCalendar="))?;
    let hm = line.split_whitespace().last()?;
    let mut parts = hm.split(':');
    DailyTime::new(parts.next()?.parse().ok()?, parts.next()?.parse().ok()?)
}

/// Read the executable back from our service.
pub fn parse_service_exe(text: &str) -> Option<PathBuf> {
    let line = text.lines().find_map(|l| l.trim().strip_prefix("ExecStart="))?;
    let rest = line.strip_prefix('"')?;
    let mut out = String::new();
    let mut chars = rest.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.push(chars.next()?),
            '"' => return Some(PathBuf::from(out.replace("%%", "%"))),
            c => out.push(c),
        }
    }
    None
}

/// A POSIX shell single-quoted word.
fn sh_word(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

/// The tag ending our crontab line.
fn cron_tag(t: &Target) -> String {
    format!("# {}", t.name)
}

/// Our crontab line (`%` is special in crontab and is escaped).
pub fn cron_line(t: &Target, at: DailyTime) -> String {
    let env = t.data_override.as_ref().map_or(String::new(), |d| {
        format!("{DATA_DIR_ENV}={} ", sh_word(&d.to_string_lossy()))
    });
    let cmd = format!("{env}{} {}", sh_word(&t.exe.to_string_lossy()), SCAN_ARGS.join(" ")).replace('%', "\\%");
    format!("{} {} * * * {cmd} {}", at.minute, at.hour, cron_tag(t))
}

/// The crontab with our line (tagged `tag`) replaced by `line`, or removed.
pub fn cron_update(existing: &str, line: Option<&str>, tag: &str) -> String {
    let mut out: Vec<&str> = existing.lines().filter(|l| !l.trim_end().ends_with(tag)).collect();
    if let Some(l) = line {
        out.push(l);
    }
    let mut s = out.join("\n");
    if !s.is_empty() {
        s.push('\n');
    }
    s
}

/// Read one shell single-quoted word at the start of `s` (`'\''` = a
/// quote); returns the word and the rest.
fn read_sh_word(s: &str) -> Option<(String, &str)> {
    let mut rest = s.strip_prefix('\'')?;
    let mut word = String::new();
    loop {
        let end = rest.find('\'')?;
        word.push_str(&rest[..end]);
        rest = &rest[end + 1..];
        match rest.strip_prefix("\\''") {
            Some(r) => {
                word.push('\'');
                rest = r;
            }
            None => return Some((word, rest)),
        }
    }
}

/// Our line in a crontab: time and executable.
pub fn parse_cron(crontab: &str, tag: &str) -> Option<(DailyTime, PathBuf)> {
    let line = crontab.lines().find(|l| l.trim_end().ends_with(tag))?;
    let mut f = line.splitn(6, ' ');
    let minute = f.next()?.parse().ok()?;
    let hour = f.next()?.parse().ok()?;
    let at = DailyTime::new(hour, minute)?;
    let mut cmd = f.nth(3)?;
    if let Some(r) = cmd.strip_prefix(&format!("{DATA_DIR_ENV}=")) {
        cmd = read_sh_word(r)?.1.trim_start();
    }
    let (exe, _) = read_sh_word(cmd)?;
    Some((at, PathBuf::from(exe.replace("\\%", "%"))))
}

/// The `/TR` value of the Windows task.
fn schtasks_command(t: &Target) -> String {
    format!("\"{}\" {}", t.exe.to_string_lossy(), SCAN_ARGS.join(" "))
}

/// Read the time and executable back from `schtasks /Query /XML` output.
pub fn parse_schtasks_xml(xml: &str) -> Option<(DailyTime, PathBuf)> {
    let tag = |name: &str| -> Option<String> {
        let s = xml.find(&format!("<{name}>"))? + name.len() + 2;
        let e = xml[s..].find(&format!("</{name}>"))? + s;
        Some(xml_unescape(xml[s..e].trim()))
    };
    let boundary = tag("StartBoundary")?;
    let hm = boundary.split_once('T')?.1;
    let mut p = hm.split(':');
    let at = DailyTime::new(p.next()?.parse().ok()?, p.next()?.parse().ok()?)?;
    Some((at, PathBuf::from(tag("Command")?.trim_matches('"'))))
}

/// Steps to install (or replace) the daily scan at `at`.
pub fn install_steps(t: &Target, at: DailyTime) -> Vec<Step> {
    match t.os {
        Os::Mac => {
            let path = plist_path(t);
            let domain = format!("gui/{}", t.uid.unwrap_or(501));
            let p = path.to_string_lossy().to_string();
            vec![
                run("launchctl", &["bootout", &format!("{domain}/{}", t.name)], true),
                Step::Write {
                    path,
                    text: plist(t, at),
                },
                run("launchctl", &["bootstrap", &domain, &p], false),
            ]
        }
        Os::Windows => vec![run(
            "schtasks",
            &[
                "/Create",
                "/TN",
                &t.name,
                "/SC",
                "DAILY",
                "/ST",
                &at.to_string(),
                "/TR",
                &schtasks_command(t),
                "/F",
            ],
            false,
        )],
        Os::Linux => match t.linux {
            LinuxBackend::Systemd => {
                let (service, timer) = systemd_paths(t);
                let unit = format!("{}.timer", t.name);
                vec![
                    Step::Write {
                        path: service,
                        text: systemd_service(t),
                    },
                    Step::Write {
                        path: timer,
                        text: systemd_timer(at),
                    },
                    run("systemctl", &["--user", "daemon-reload"], false),
                    run("systemctl", &["--user", "enable", "--now", &unit], false),
                ]
            }
            LinuxBackend::Cron => vec![Step::Crontab {
                line: Some(cron_line(t, at)),
                tag: cron_tag(t),
            }],
        },
    }
}

/// Steps to remove the daily scan (nothing there is fine).
pub fn remove_steps(t: &Target) -> Vec<Step> {
    match t.os {
        Os::Mac => vec![
            run(
                "launchctl",
                &["bootout", &format!("gui/{}/{}", t.uid.unwrap_or(501), t.name)],
                true,
            ),
            Step::Remove(plist_path(t)),
        ],
        Os::Windows => vec![run("schtasks", &["/Delete", "/TN", &t.name, "/F"], true)],
        Os::Linux => match t.linux {
            LinuxBackend::Systemd => {
                let (service, timer) = systemd_paths(t);
                vec![
                    run(
                        "systemctl",
                        &["--user", "disable", "--now", &format!("{}.timer", t.name)],
                        true,
                    ),
                    Step::Remove(timer),
                    Step::Remove(service),
                    run("systemctl", &["--user", "daemon-reload"], true),
                ]
            }
            LinuxBackend::Cron => vec![Step::Crontab {
                line: None,
                tag: cron_tag(t),
            }],
        },
    }
}

/// The installed schedule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Installed {
    /// Daily time.
    pub at: DailyTime,
    /// The executable it starts.
    pub exe: PathBuf,
}

/// What a schedule needs re-registering for (spec §9 "self-repair"): the
/// installed executable is not the current one.
pub fn needs_repair(installed: &Installed, current_exe: &Path) -> bool {
    installed.exe != current_exe
}

/// Why a scheduler step failed. `code()` gives the UI code.
#[derive(Debug, thiserror::Error)]
pub enum ScheduleError {
    /// A file could not be written or removed.
    #[error("file error: {0}")]
    Io(#[from] std::io::Error),
    /// A program failed.
    #[error("{program} failed: {detail}")]
    Command {
        /// The program.
        program: String,
        /// Its stderr (first line) or exit status.
        detail: String,
    },
    /// The time is not HH:MM.
    #[error("invalid time")]
    BadTime,
}

impl ScheduleError {
    /// Stable error code for the UI.
    pub fn code(&self) -> &'static str {
        match self {
            Self::BadTime => "BAD_TIME",
            _ => "SCHEDULE_ERROR",
        }
    }
}

/// Run a program; returns stdout. Windows: no console window.
fn exec(program: &str, args: &[String], stdin: Option<&str>) -> Result<(bool, String, String), std::io::Error> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut cmd = Command::new(program);
    cmd.args(args)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// `CREATE_NO_WINDOW`.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = cmd.spawn()?;
    if let (Some(text), Some(mut pipe)) = (stdin, child.stdin.take()) {
        pipe.write_all(text.as_bytes())?;
    }
    let out = child.wait_with_output()?;
    Ok((
        out.status.success(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    ))
}

/// Execute a plan, in order; stops at the first failure.
pub fn run_steps(steps: &[Step]) -> Result<(), ScheduleError> {
    for step in steps {
        match step {
            Step::Write { path, text } => {
                if let Some(dir) = path.parent() {
                    std::fs::create_dir_all(dir)?;
                }
                std::fs::write(path, text)?;
            }
            Step::Remove(path) => match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => {}
            },
            Step::Run {
                program,
                args,
                stdin,
                may_fail,
            } => {
                let (ok, _, err) = exec(program, args, stdin.as_deref())?;
                if !ok && !may_fail {
                    return Err(ScheduleError::Command {
                        program: program.clone(),
                        detail: err.lines().next().unwrap_or("non-zero exit").to_string(),
                    });
                }
            }
            Step::Crontab { line, tag } => {
                // `crontab -l` fails when the user has no crontab yet.
                let current = exec("crontab", &["-l".to_string()], None)
                    .map_or(String::new(), |(ok, out, _)| if ok { out } else { String::new() });
                let next = cron_update(&current, line.as_deref(), tag);
                let (ok, _, err) = exec("crontab", &["-".to_string()], Some(&next))?;
                if !ok {
                    return Err(ScheduleError::Command {
                        program: "crontab".into(),
                        detail: err.lines().next().unwrap_or("non-zero exit").to_string(),
                    });
                }
            }
        }
    }
    Ok(())
}

/// The installed schedule on this machine, if any.
pub fn installed(t: &Target) -> Option<Installed> {
    let found = match t.os {
        Os::Mac => parse_plist(&std::fs::read_to_string(plist_path(t)).ok()?),
        Os::Windows => {
            let (ok, xml, _) = exec(
                "schtasks",
                &["/Query".into(), "/TN".into(), t.name.clone(), "/XML".into()],
                None,
            )
            .ok()?;
            if !ok {
                return None;
            }
            parse_schtasks_xml(&xml)
        }
        Os::Linux => match t.linux {
            LinuxBackend::Systemd => {
                let (service, timer) = systemd_paths(t);
                let at = parse_timer(&std::fs::read_to_string(timer).ok()?)?;
                let exe = parse_service_exe(&std::fs::read_to_string(service).ok()?)?;
                Some((at, exe))
            }
            LinuxBackend::Cron => {
                let (ok, out, _) = exec("crontab", &["-l".into()], None).ok()?;
                if !ok {
                    return None;
                }
                parse_cron(&out, &cron_tag(t))
            }
        },
    };
    found.map(|(at, exe)| Installed { at, exe })
}

/// Self-repair at startup (spec §9): if a schedule exists for another
/// executable path, register it again for this one at the same time.
/// Returns whether it was repaired.
pub fn repair(t: &Target) -> Result<bool, ScheduleError> {
    match installed(t) {
        Some(i) if needs_repair(&i, &t.exe) => {
            run_steps(&install_steps(t, i.at))?;
            Ok(true)
        }
        _ => Ok(false),
    }
}

/// The Linux backend available here: systemd if `systemctl --user` answers.
pub fn detect_linux_backend() -> LinuxBackend {
    match exec("systemctl", &["--user".into(), "show-environment".into()], None) {
        Ok((true, _, _)) => LinuxBackend::Systemd,
        _ => LinuxBackend::Cron,
    }
}

/// This user's numeric id on macOS (`id -u`).
pub fn current_uid() -> Option<u32> {
    let (ok, out, _) = exec("id", &["-u".into()], None).ok()?;
    if ok { out.trim().parse().ok() } else { None }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;

    /// A target for `os` with an awkward exe path.
    fn target(os: Os) -> Target {
        let (home, exe) = match os {
            Os::Mac => (
                "/Users/ann",
                "/Applications/Job Finder & Co.app/Contents/MacOS/jobfinder",
            ),
            Os::Windows => ("C:\\Users\\ann", "C:\\Program Files\\JobFinder\\jobfinder.exe"),
            Os::Linux => ("/home/ann", "/home/ann/Apps/Job's 100%.AppImage"),
        };
        let mut t = Target::new(os, home.into(), exe.into());
        t.uid = Some(502);
        t
    }

    /// 07:05.
    fn at() -> DailyTime {
        DailyTime::new(7, 5).unwrap()
    }

    #[test]
    fn daily_time() {
        assert_eq!(DailyTime::parse("7:05"), Some(at()));
        assert_eq!(DailyTime::parse(" 23:59 ").unwrap().to_string(), "23:59");
        for bad in ["24:00", "12:60", "12", "12:5", ":30", "123:00", "ab:cd"] {
            assert_eq!(DailyTime::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn mac_plist_round_trip() {
        let mut t = target(Os::Mac);
        t.data_override = Some("/tmp/jf".into());
        let steps = install_steps(&t, at());
        assert_eq!(
            steps[0],
            run("launchctl", &["bootout", "gui/502/app.jobfinder.daily"], true)
        );
        let Step::Write { path, text } = &steps[1] else {
            panic!()
        };
        assert_eq!(
            path,
            &PathBuf::from("/Users/ann/Library/LaunchAgents/app.jobfinder.daily.plist")
        );
        assert!(text.contains("Job Finder &amp; Co.app"));
        assert!(text.contains("<string>--scheduled</string>"));
        assert!(text.contains("<key>JOBFINDER_HOME</key>\n    <string>/tmp/jf</string>"));
        assert_eq!(parse_plist(text), Some((at(), t.exe.clone())));
        assert_eq!(
            steps[2],
            run(
                "launchctl",
                &[
                    "bootstrap",
                    "gui/502",
                    "/Users/ann/Library/LaunchAgents/app.jobfinder.daily.plist"
                ],
                false
            )
        );
        assert_eq!(remove_steps(&t)[1], Step::Remove(path.clone()));
        assert!(!plist(&target(Os::Mac), at()).contains("EnvironmentVariables"));
    }

    #[test]
    fn windows_schtasks() {
        let t = target(Os::Windows);
        let Step::Run { program, args, .. } = &install_steps(&t, at())[0] else {
            panic!()
        };
        assert_eq!(program, "schtasks");
        assert_eq!(
            args,
            &[
                "/Create",
                "/TN",
                "app.jobfinder.daily",
                "/SC",
                "DAILY",
                "/ST",
                "07:05",
                "/TR",
                "\"C:\\Program Files\\JobFinder\\jobfinder.exe\" scan --no-open --scheduled",
                "/F"
            ]
        );
        assert_eq!(
            remove_steps(&t),
            [run("schtasks", &["/Delete", "/TN", "app.jobfinder.daily", "/F"], true)]
        );
        let xml = r#"<?xml version="1.0" encoding="UTF-16"?><Task><Triggers><CalendarTrigger>
            <StartBoundary>2026-12-08T07:05:00</StartBoundary></CalendarTrigger></Triggers>
            <Actions><Exec><Command>"C:\Program Files\JobFinder\jobfinder.exe"</Command>
            <Arguments>scan --no-open --scheduled</Arguments></Exec></Actions></Task>"#;
        assert_eq!(parse_schtasks_xml(xml), Some((at(), t.exe.clone())));
    }

    #[test]
    fn linux_systemd_round_trip() {
        let mut t = target(Os::Linux);
        t.data_override = Some("/tmp/j f".into());
        let steps = install_steps(&t, at());
        let Step::Write { path, text: service } = &steps[0] else {
            panic!()
        };
        assert_eq!(
            path,
            &PathBuf::from("/home/ann/.config/systemd/user/jobfinder-daily.service")
        );
        assert!(service.contains("ExecStart=\"/home/ann/Apps/Job's 100%%.AppImage\" scan --no-open --scheduled"));
        assert!(service.contains("Environment=\"JOBFINDER_HOME=/tmp/j f\""));
        assert_eq!(parse_service_exe(service), Some(t.exe.clone()));
        let Step::Write { text: timer, .. } = &steps[1] else {
            panic!()
        };
        assert!(timer.contains("OnCalendar=*-*-* 07:05:00") && timer.contains("Persistent=true"));
        assert_eq!(parse_timer(timer), Some(at()));
        assert_eq!(
            steps[3],
            run(
                "systemctl",
                &["--user", "enable", "--now", "jobfinder-daily.timer"],
                false
            )
        );
        assert_eq!(remove_steps(&t).len(), 4);
    }

    #[test]
    fn linux_cron_round_trip() {
        let mut t = target(Os::Linux);
        t.linux = LinuxBackend::Cron;
        let line = cron_line(&t, at());
        assert_eq!(
            line,
            "5 7 * * * '/home/ann/Apps/Job'\\''s 100\\%.AppImage' scan --no-open --scheduled # jobfinder-daily"
        );
        let tab = cron_update("MAILTO=x\n0 1 * * * backup\n", Some(&line), "# jobfinder-daily");
        assert_eq!(tab, format!("MAILTO=x\n0 1 * * * backup\n{line}\n"));
        assert_eq!(parse_cron(&tab, "# jobfinder-daily"), Some((at(), t.exe.clone())));
        let moved = cron_update(&tab, Some("1 2 * * * x # jobfinder-daily"), "# jobfinder-daily");
        assert_eq!(moved.matches("jobfinder-daily").count(), 1);
        assert_eq!(
            cron_update(&tab, None, "# jobfinder-daily"),
            "MAILTO=x\n0 1 * * * backup\n"
        );
        assert_eq!(cron_update("", None, "# x"), "");
        t.data_override = Some("/tmp/jf".into());
        let with_env = cron_line(&t, at());
        assert!(with_env.starts_with("5 7 * * * JOBFINDER_HOME='/tmp/jf' '/home"));
        assert_eq!(
            parse_cron(&with_env, "# jobfinder-daily").map(|x| x.1),
            Some(t.exe.clone())
        );
    }

    #[test]
    fn exe_and_repair() {
        let env = |k: &str| (k == "APPIMAGE").then(|| "/home/a/JobFinder.AppImage".to_string());
        let none = |_: &str| None;
        let cur = Path::new("/tmp/.mount_x/jobfinder");
        assert_eq!(
            stable_exe(Os::Linux, cur, &env),
            PathBuf::from("/home/a/JobFinder.AppImage")
        );
        assert_eq!(stable_exe(Os::Linux, cur, &none), cur);
        assert_eq!(stable_exe(Os::Mac, cur, &env), cur);
        let i = Installed {
            at: at(),
            exe: "/Applications/Old.app/Contents/MacOS/jobfinder".into(),
        };
        assert!(needs_repair(
            &i,
            Path::new("/Applications/JobFinder.app/Contents/MacOS/jobfinder")
        ));
        assert!(!needs_repair(&i, &i.exe));
    }

    #[test]
    fn steps_run_files() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("a/b.txt");
        run_steps(&[Step::Write {
            path: p.clone(),
            text: "x".into(),
        }])
        .unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "x");
        run_steps(&[Step::Remove(p.clone()), Step::Remove(p.clone())]).unwrap();
        assert!(!p.exists());
        assert!(run_steps(&[run("false", &[], true)]).is_ok());
        assert_eq!(
            run_steps(&[run("false", &[], false)]).unwrap_err().code(),
            "SCHEDULE_ERROR"
        );
    }

    /// Registers a real LaunchAgent under a test label, reads it back and
    /// removes it. Run by hand: `cargo test -p jf-platform -- --ignored`.
    #[test]
    #[ignore = "touches the real launchd"]
    #[cfg(target_os = "macos")]
    fn real_launchd_round_trip() {
        let home = PathBuf::from(std::env::var("HOME").unwrap());
        let mut t = Target::new(Os::Mac, home, "/usr/bin/true".into());
        t.name = "app.jobfinder.test".into();
        t.uid = current_uid();
        run_steps(&install_steps(&t, DailyTime::new(3, 33).unwrap())).unwrap();
        let (ok, _, _) = exec(
            "launchctl",
            &["print".into(), format!("gui/{}/app.jobfinder.test", t.uid.unwrap())],
            None,
        )
        .unwrap();
        assert!(ok, "launchd knows the job");
        assert_eq!(installed(&t).map(|i| i.at), DailyTime::new(3, 33));
        run_steps(&remove_steps(&t)).unwrap();
        assert!(installed(&t).is_none());
        let (ok, _, _) = exec(
            "launchctl",
            &["print".into(), format!("gui/{}/app.jobfinder.test", t.uid.unwrap())],
            None,
        )
        .unwrap();
        assert!(!ok, "launchd forgot the job");
    }
}
