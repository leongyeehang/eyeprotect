//! What a newer version is and where it comes from. Nothing here touches the network.
use std::fmt;

/// The project's own page. Updates come from nowhere else.
pub const HOST: &str = "github.com";
pub const LATEST: &str = "/leongyeehang/eyeprotect/releases/latest";
const TAGS: &str = "https://github.com/leongyeehang/eyeprotect/releases/tag/v";
pub const SETUP: &str = "eyeprotect-setup.exe";

/// Three whole numbers, each below 1024 so that all fit in an exit code.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(u16, u16, u16);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let mut parts = text.split('.').map(|part| {
            let digits = !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
            part.parse().ok().filter(|n| digits && *n < 1024)
        });
        let version = Version(parts.next()??, parts.next()??, parts.next()??);
        parts.next().is_none().then_some(version)
    }

    /// The version of this program.
    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0))
    }

    /// The version named by the address that the "latest release" page leads to.
    pub fn from_release_page(address: &str) -> Option<Version> {
        Version::parse(address.strip_prefix(TAGS)?)
    }

    /// The path of the installer, or of its checksum with `.sha256` added.
    pub fn setup_path(self) -> String {
        format!("/leongyeehang/eyeprotect/releases/download/v{self}/{SETUP}")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0, self.1, self.2)
    }
}

/// Marks an exit code that holds a version. Windows never uses it for crashes.
const NEWER: i32 = 1 << 30;

/// The answer of the helper process that looks for a newer version.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Answer {
    Newest,
    Newer(Version),
    Failed,
}

impl Answer {
    pub fn to_code(self) -> i32 {
        match self {
            Answer::Newest => 0,
            Answer::Failed => 1,
            Answer::Newer(Version(a, b, c)) => {
                NEWER | i32::from(a) << 20 | i32::from(b) << 10 | i32::from(c)
            }
        }
    }

    /// Anything unexpected, such as a crash, counts as a failure.
    pub fn from_code(code: u32) -> Answer {
        let part = |shift: u32| (code >> shift & 1023) as u16;
        match code >> 30 {
            0 if code == 0 => Answer::Newest,
            1 => Answer::Newer(Version(part(20), part(10), part(0))),
            _ => Answer::Failed,
        }
    }
}

/// Whether a `.sha256` file, as written by the packaging script, lists this checksum.
pub fn checksum_matches(file: &str, sha256: &[u8]) -> bool {
    let hex: String = sha256.iter().map(|b| format!("{b:02x}")).collect();
    let mut words = file.split_whitespace();
    words.next() == Some(hex.as_str()) && words.next() == Some(SETUP)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn versions_are_compared_as_numbers() {
        assert!(v("0.1.10") > v("0.1.9") && v("0.2.0") > v("0.1.99") && v("1.0.0") > v("0.9.9"));
        assert_eq!(v("0.1.3").to_string(), "0.1.3");
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
        for bad in ["", "1", "1.2", "1.2.3.4", "1.2.x", "1.2.3-beta", "1.2.+3", "0.0.1024", "1..2"]
        {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_this_projects_release_pages_count() {
        let page = "https://github.com/leongyeehang/eyeprotect/releases/tag/v0.2.0";
        assert_eq!(Version::from_release_page(page), Some(v("0.2.0")));
        for bad in [
            "https://github.com/leongyeehang/eyeprotect/releases",
            "https://github.com/someone/eyeprotect/releases/tag/v9.0.0",
            "http://github.com/leongyeehang/eyeprotect/releases/tag/v9.0.0",
            "https://github.com/leongyeehang/eyeprotect/releases/tag/v9.0.0/../../x",
        ] {
            assert_eq!(Version::from_release_page(bad), None, "{bad}");
        }
    }

    #[test]
    fn answers_survive_the_exit_code() {
        for answer in [
            Answer::Newest,
            Answer::Failed,
            Answer::Newer(v("0.1.3")),
            Answer::Newer(v("1023.1023.1023")),
        ] {
            assert_eq!(Answer::from_code(answer.to_code() as u32), answer);
        }
        for crash in [2, 101, 0xC000_0005] {
            assert_eq!(Answer::from_code(crash), Answer::Failed, "{crash:x}");
        }
    }

    #[test]
    fn checksum_must_be_for_the_installer() {
        let hash = [0xAB; 32];
        let hex = "ab".repeat(32);
        assert!(checksum_matches(&format!("{hex}  eyeprotect-setup.exe\r\n"), &hash));
        assert!(!checksum_matches(&format!("{hex}  other.exe\r\n"), &hash));
        assert!(!checksum_matches(&format!("{}  eyeprotect-setup.exe", "ac".repeat(32)), &hash));
        for bad in ["", "Not Found", &hex[..10]] {
            assert!(!checksum_matches(bad, &hash), "{bad}");
        }
    }
}
