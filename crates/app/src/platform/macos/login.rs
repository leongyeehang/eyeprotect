//! Start at login, through a launch agent of the current user.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

const LABEL: &str = "io.github.leongyeehang.eyeprotect";

fn file() -> io::Result<PathBuf> {
    let home = env::var_os("HOME").ok_or(io::Error::other("HOME is not set"))?;
    Ok(PathBuf::from(home).join("Library/LaunchAgents").join(format!("{LABEL}.plist")))
}

pub fn plist(exe: &Path) -> String {
    let exe = exe.to_string_lossy();
    let exe = exe.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{LABEL}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{exe}</string>
	</array>
	<key>RunAtLoad</key>
	<true/>
	<key>ProcessType</key>
	<string>Interactive</string>
</dict>
</plist>
"#
    )
}

/// True only if the file starts this copy of the program.
pub fn enabled() -> bool {
    let found = file().and_then(fs::read_to_string);
    matches!((found, env::current_exe()), (Ok(found), Ok(exe)) if found == plist(&exe))
}

/// macOS reads the file at the next login, so nothing else is started now.
pub fn set(on: bool) -> io::Result<()> {
    let file = file()?;
    if on {
        fs::create_dir_all(file.parent().unwrap_or(Path::new("/")))?;
        return fs::write(file, plist(&env::current_exe()?));
    }
    match fs::remove_file(file) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    /// Asks macOS itself to read the file.
    #[test]
    fn any_program_path_survives() {
        for exe in ["/Applications/eye protect/eyeprotect", "/tmp/a & b <c>/\"d\"/eyeprotect"] {
            let name = format!("eyeprotect-{}.plist", std::process::id());
            let path = env::temp_dir().join(name);
            fs::write(&path, plist(Path::new(exe))).unwrap();
            let read = Command::new("/usr/bin/plutil")
                .args(["-extract", "ProgramArguments.0", "raw", "-o", "-"])
                .arg(&path)
                .output()
                .unwrap();
            let _ = fs::remove_file(path);
            assert_eq!(String::from_utf8_lossy(&read.stdout).trim_end(), exe);
        }
    }
}
