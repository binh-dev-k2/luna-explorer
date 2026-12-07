use std::fmt;

/// Errors surfaced to the UI, with a user-presentable message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CoreError {
    InvalidPath(String),
    NotFound(String),
    NotADirectory(String),
    AccessDenied(String),
    AuthFailed(String),
    NetworkUnavailable(String),
    WslUnavailable(String),
    Win32 { code: u32, path: String },
}

impl CoreError {
    /// Maps a Win32 error code for `path` to the closest variant.
    pub fn from_win32(code: u32, path: &str) -> Self {
        const ERROR_FILE_NOT_FOUND: u32 = 2;
        const ERROR_PATH_NOT_FOUND: u32 = 3;
        const ERROR_ACCESS_DENIED: u32 = 5;
        const ERROR_DIRECTORY: u32 = 267;
        let path = path.to_owned();
        match code {
            ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => Self::NotFound(path),
            ERROR_ACCESS_DENIED => Self::AccessDenied(path),
            ERROR_DIRECTORY => Self::NotADirectory(path),
            86 | 1219 | 1311 | 1326 | 1385 | 2202 => {
                if crate::shell_ns::is_wsl_path(&path) {
                    Self::WslUnavailable(path)
                } else {
                    Self::AuthFailed(path)
                }
            }
            51 | 53 | 55 | 67 | 121 | 1203 | 1222 | 1231 | 1232 => {
                if crate::shell_ns::is_wsl_path(&path) {
                    Self::WslUnavailable(path)
                } else {
                    Self::NetworkUnavailable(path)
                }
            }
            _ => Self::Win32 { code, path },
        }
    }
}

impl fmt::Display for CoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath(p) => write!(f, "Invalid path: {p}"),
            Self::NotFound(p) => write!(f, "Not found: {p}"),
            Self::NotADirectory(p) => write!(f, "Not a folder: {p}"),
            Self::AccessDenied(p) => write!(f, "Access denied: {p}"),
            Self::AuthFailed(p) => write!(f, "Network sign-in failed: {p}"),
            Self::NetworkUnavailable(p) => write!(f, "Network path unreachable: {p}"),
            Self::WslUnavailable(p) => {
                write!(f, "WSL distribution is stopped or unavailable: {p}")
            }
            Self::Win32 { code, path } => write!(f, "Windows error {code}: {path}"),
        }
    }
}

impl std::error::Error for CoreError {}

#[cfg(test)]
mod tests {
    use super::CoreError;

    #[test]
    fn maps_common_win32_codes() {
        assert_eq!(
            CoreError::from_win32(5, "x"),
            CoreError::AccessDenied("x".into())
        );
        assert_eq!(
            CoreError::from_win32(3, "x"),
            CoreError::NotFound("x".into())
        );
        for code in [53, 67, 1231] {
            assert_eq!(
                CoreError::from_win32(code, r"\\srv\sh"),
                CoreError::NetworkUnavailable(r"\\srv\sh".into())
            );
        }
        for code in [1326, 1219] {
            assert_eq!(
                CoreError::from_win32(code, r"\\srv\sh"),
                CoreError::AuthFailed(r"\\srv\sh".into())
            );
        }
        assert!(matches!(
            CoreError::from_win32(87, "x"),
            CoreError::Win32 { code: 87, .. }
        ));
        assert_eq!(
            CoreError::NotFound(r"C:\a".into()).to_string(),
            r"Not found: C:\a"
        );
        assert_eq!(
            CoreError::NetworkUnavailable(r"\\srv\sh".into()).to_string(),
            r"Network path unreachable: \\srv\sh"
        );
        assert_eq!(
            CoreError::AuthFailed(r"\\srv\sh".into()).to_string(),
            r"Network sign-in failed: \\srv\sh"
        );
        for code in [53, 1326] {
            assert_eq!(
                CoreError::from_win32(code, r"\\wsl.localhost\docker-desktop"),
                CoreError::WslUnavailable(r"\\wsl.localhost\docker-desktop".into())
            );
        }
        assert_eq!(
            CoreError::WslUnavailable(r"\\wsl$\Ubuntu".into()).to_string(),
            r"WSL distribution is stopped or unavailable: \\wsl$\Ubuntu"
        );
    }
}
