//! Windows' firewall: whether it lets phones reach SendForge, and one button
//! that allows it. Looking needs no rights and changes nothing; allowing asks
//! for the administrator once and makes one rule, for this program and for
//! devices of the same local network only.

use crate::sys::{pcw, wide};
use std::path::Path;
use winreg::enums::{HKEY_LOCAL_MACHINE, KEY_READ};
use winreg::RegKey;

pub const ALLOW: &str = "--allow-in-firewall";
pub const REMOVE: &str = "--remove-from-firewall";
const POLICY: &str = r"SYSTEM\CurrentControlSet\Services\SharedAccess\Parameters\FirewallPolicy";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Verdict {
    Open,
    /// No rule: Windows blocks, or asks when the program starts to listen.
    NoRule,
    /// "Cancel" in Windows' question leaves a rule that blocks.
    Blocked,
    /// The firewall is off for this kind of network.
    Off,
}

/// Decides from Windows' stored rules, for one kind of network.
pub fn judge<'a>(rules: impl Iterator<Item = &'a str>, exe: &str, port: u16, public: bool) -> Verdict {
    let mut found = Verdict::NoRule;
    for r in rules {
        let mut app = false;
        let (mut on, mut incoming, mut fits, mut allow) = (false, false, true, false);
        let (mut profiles, mut has_profile, mut ports, mut has_port) = (false, false, false, false);
        for p in r.split('|') {
            let Some((k, v)) = p.split_once('=') else { continue };
            match k {
                "Active" => on = v.eq_ignore_ascii_case("true"),
                "Dir" => incoming = v.eq_ignore_ascii_case("in"),
                "Action" => allow = v.eq_ignore_ascii_case("allow"),
                "App" => app = expand(v).eq_ignore_ascii_case(exe),
                "Protocol" => fits &= v == "6",
                "Profile" => {
                    has_profile = true;
                    profiles |= v.eq_ignore_ascii_case(if public { "public" } else { "private" });
                }
                "LPort" => {
                    has_port = true;
                    ports |= v.parse() == Ok(port);
                }
                "LPort2_10" => {
                    has_port = true;
                    let mut e = v.splitn(2, '-').filter_map(|x| x.parse::<u16>().ok());
                    ports |= matches!((e.next(), e.next()), (Some(a), Some(b)) if (a..=b).contains(&port));
                }
                _ => {}
            }
        }
        if app && on && incoming && fits && (!has_profile || profiles) && (!has_port || ports) {
            if !allow {
                // Blocking wins over any number of allowing rules.
                return Verdict::Blocked;
            }
            found = Verdict::Open;
        }
    }
    found
}

fn expand(s: &str) -> String {
    let mut out = s.to_string();
    for (name, var) in [
        ("%SystemRoot%", "SystemRoot"),
        ("%ProgramFiles%", "ProgramFiles"),
        ("%LocalAppData%", "LOCALAPPDATA"),
        ("%UserProfile%", "USERPROFILE"),
    ] {
        if out.len() >= name.len() && out.is_char_boundary(name.len()) && out[..name.len()].eq_ignore_ascii_case(name) {
            if let Ok(v) = std::env::var(var) {
                out = v + &out[name.len()..];
            }
        }
    }
    out
}

/// Reads the rules (needs no administrator).
pub fn check(exe: &Path, port: u16, public: bool) -> Verdict {
    let root = RegKey::predef(HKEY_LOCAL_MACHINE);
    let profile = if public { "PublicProfile" } else { "StandardProfile" };
    let off = root
        .open_subkey_with_flags(format!("{POLICY}\\{profile}"), KEY_READ)
        .and_then(|k| k.get_value::<u32, _>("EnableFirewall"))
        .is_ok_and(|v| v == 0);
    if off {
        return Verdict::Off;
    }
    let Ok(k) = root.open_subkey_with_flags(format!("{POLICY}\\FirewallRules"), KEY_READ) else {
        return Verdict::NoRule;
    };
    let rules: Vec<String> = k.enum_values().flatten().map(|v| v.1.to_string()).collect();
    // winreg writes text values with quotes around them.
    judge(
        rules.iter().map(|r| r.trim_matches('"')),
        &exe.to_string_lossy(),
        port,
        public,
    )
}

/// The words for Windows' own tool. `None`: this path cannot be used safely.
pub fn commands(exe: &str, allow: bool) -> Option<Vec<String>> {
    if exe.is_empty() || exe.contains(['"', '\r', '\n', '%']) {
        return None;
    }
    let mut v = vec![format!(
        "advfirewall firewall delete rule name=all dir=in program=\"{exe}\""
    )];
    if allow {
        v.push(format!(
            "advfirewall firewall add rule name=\"SendForge\" dir=in action=allow program=\"{exe}\" protocol=TCP \
             remoteip=localsubnet profile=any enable=yes"
        ));
    }
    Some(v)
}

/// What the copy with administrator rights does; it takes no other words.
pub fn helper(allow: bool) -> i32 {
    use std::os::windows::process::CommandExt;
    let Some(list) = std::env::current_exe()
        .ok()
        .and_then(|e| commands(&e.to_string_lossy(), allow))
    else {
        return 1;
    };
    let tool = system_folder().join("netsh.exe");
    let mut last = false;
    for c in list {
        // Deleting reports an error when there was no rule; only the last counts.
        last = std::process::Command::new(&tool)
            .raw_arg(c)
            .creation_flags(0x0800_0000)
            .status()
            .is_ok_and(|s| s.success());
    }
    i32::from(allow && !last)
}

fn system_folder() -> std::path::PathBuf {
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    let mut b = [0u16; 260];
    // SAFETY: the buffer's length goes with it.
    let n = unsafe { GetSystemDirectoryW(Some(&mut b)) } as usize;
    if n == 0 || n >= b.len() {
        return r"C:\Windows\System32".into();
    }
    String::from_utf16_lossy(&b[..n]).into()
}

/// Starts this program once more as administrator, for the rule only.
/// `Ok(false)`: the user said no.
pub fn ask(allow: bool) -> Result<bool, String> {
    use windows::Win32::Foundation::{CloseHandle, ERROR_CANCELLED};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW};
    let failed =
        || "Windows did not change the firewall. You can allow SendForge in Windows Security yourself.".to_string();
    let exe = std::env::current_exe().map_err(|_| failed())?;
    let (verb, file) = (wide("runas"), wide(&exe.to_string_lossy()));
    let args = wide(if allow { ALLOW } else { REMOVE });
    let mut i = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: pcw(&verb),
        lpFile: pcw(&file),
        lpParameters: pcw(&args),
        ..Default::default()
    };
    // SAFETY: all strings live for the call; the process handle is closed.
    unsafe {
        if let Err(e) = ShellExecuteExW(&mut i) {
            return if e.code() == ERROR_CANCELLED.to_hresult() {
                Ok(false)
            } else {
                Err(failed())
            };
        }
        if i.hProcess.is_invalid() {
            return Err(failed());
        }
        WaitForSingleObject(i.hProcess, 30_000);
        let mut code = 1u32;
        let _ = GetExitCodeProcess(i.hProcess, &mut code);
        let _ = CloseHandle(i.hProcess);
        if code == 0 {
            Ok(true)
        } else {
            Err(failed())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXE: &str = r"C:\Apps\SendForge.exe";

    fn j(rules: &[&str], public: bool) -> Verdict {
        judge(rules.iter().copied(), EXE, 5725, public)
    }

    #[test]
    fn reading_rules() {
        let allow = r"v2.33|Action=Allow|Active=TRUE|Dir=In|Protocol=6|App=c:\apps\sendforge.exe|Name=SendForge|";
        let private = r"v2.33|Action=Allow|Active=TRUE|Dir=In|Profile=Private|App=C:\Apps\SendForge.exe|Name=x|";
        let block =
            r"v2.33|Action=Block|Active=TRUE|Dir=In|Protocol=6|Profile=Public|App=C:\Apps\SendForge.exe|Name=x|";
        let udp = r"v2.33|Action=Block|Active=TRUE|Dir=In|Protocol=17|App=C:\Apps\SendForge.exe|";
        let off = r"v2.33|Action=Allow|Active=FALSE|Dir=In|App=C:\Apps\SendForge.exe|";
        let out = r"v2.33|Action=Allow|Active=TRUE|Dir=Out|App=C:\Apps\SendForge.exe|";
        let port = r"v2.33|Action=Allow|Active=TRUE|Dir=In|LPort=80|LPort2_10=5000-5100|App=C:\Apps\SendForge.exe|";
        let other = r"v2.33|Action=Allow|Active=TRUE|Dir=In|App=C:\Apps\Other.exe|";
        assert_eq!(j(&[], false), Verdict::NoRule);
        assert_eq!(j(&[udp, off, out, port, other, "nonsense"], false), Verdict::NoRule);
        assert_eq!((j(&[allow], false), j(&[allow], true)), (Verdict::Open, Verdict::Open));
        assert_eq!(
            (j(&[private], false), j(&[private], true)),
            (Verdict::Open, Verdict::NoRule)
        );
        assert_eq!(
            (j(&[allow, block], true), j(&[allow, block], false)),
            (Verdict::Blocked, Verdict::Open)
        );
        let range = port.replace("5000-5100", "5700-5800");
        assert_eq!(j(&[&range], false), Verdict::Open);
        // Only that the real rules can be read; nothing is changed.
        assert!(matches!(
            check(Path::new(r"C:\no such\program.exe"), 5725, false),
            Verdict::NoRule | Verdict::Off
        ));
    }

    #[test]
    fn only_this_program_and_this_network() {
        let c = commands(EXE, true).unwrap();
        assert!(c.len() == 2 && c.iter().all(|c| c.contains(&format!("program=\"{EXE}\""))));
        assert!(c[1].contains("remoteip=localsubnet"));
        assert_eq!(commands(EXE, false).unwrap().len(), 1);
        for bad in ["", "C:\\a\" action=allow \"", "C:\\%x%\\a.exe"] {
            assert!(commands(bad, true).is_none());
        }
        assert!(system_folder().join("netsh.exe").is_file());
    }
}
