use serde::Serialize;
use thiserror::Error;
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_BAD_NETPATH, ERROR_BAD_PATHNAME,
    ERROR_DIRECTORY, ERROR_FILE_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_INVALID_NAME, ERROR_NOT_READY,
    ERROR_PATH_NOT_FOUND,
};

/// Application error type mapped to user-friendly Vietnamese messages.
#[derive(Debug, Error)]
pub enum AppError {
    #[error("Không có quyền truy cập: {0}")]
    AccessDenied(String),

    #[error("Không tìm thấy đường dẫn: {0}")]
    NotFound(String),

    #[error("Đường dẫn không phải là thư mục: {0}")]
    NotADirectory(String),

    #[error("Đường dẫn không hợp lệ: {0}")]
    InvalidPath(String),

    #[error("Thiết bị hoặc ổ đĩa chưa sẵn sàng: {0}")]
    DeviceNotReady(String),

    #[error("Lỗi hệ thống Windows (mã {code}) khi truy cập: {path}")]
    Win32 { code: u32, path: String },

    #[error("Lỗi truyền dữ liệu: {0}")]
    Channel(String),

    #[error("Thao tác quá thời gian chờ: {0}")]
    Timeout(String),

    #[error("Chức năng chưa được hỗ trợ: {0}")]
    Unsupported(String),

    #[error("Tên không hợp lệ: {0}")]
    InvalidName(String),

    #[error("Mục này đã tồn tại: {0}")]
    AlreadyExists(String),

    #[error("Đã hủy thao tác")]
    Cancelled,

    #[error("Lỗi hệ thống nội bộ: {0}")]
    Internal(String),
}

impl AppError {
    /// Returns a stable machine-readable error code.
    pub fn code(&self) -> &'static str {
        match self {
            Self::AccessDenied(_) => "ACCESS_DENIED",
            Self::NotFound(_) => "NOT_FOUND",
            Self::NotADirectory(_) => "NOT_A_DIRECTORY",
            Self::InvalidPath(_) => "INVALID_PATH",
            Self::DeviceNotReady(_) => "DEVICE_NOT_READY",
            Self::Win32 { .. } => "WIN32_ERROR",
            Self::Channel(_) => "CHANNEL_ERROR",
            Self::Timeout(_) => "TIMEOUT",
            Self::Unsupported(_) => "UNSUPPORTED",
            Self::InvalidName(_) => "INVALID_NAME",
            Self::AlreadyExists(_) => "ALREADY_EXISTS",
            Self::Cancelled => "CANCELLED",
            Self::Internal(_) => "INTERNAL_ERROR",
        }
    }

    /// Maps a Win32 error code (or `HRESULT_FROM_WIN32`) and associated path to an `AppError`.
    pub fn from_win32_code(code: u32, path: &str) -> Self {
        let normalized = if (code & 0xFFFF_0000) == 0x8007_0000 {
            code & 0xFFFF
        } else {
            code
        };
        let target = path.to_owned();
        match normalized {
            c if c == ERROR_ACCESS_DENIED.0 => Self::AccessDenied(target),
            c if c == ERROR_FILE_NOT_FOUND.0
                || c == ERROR_PATH_NOT_FOUND.0
                || c == ERROR_BAD_NETPATH.0 =>
            {
                Self::NotFound(target)
            }
            c if c == ERROR_DIRECTORY.0 => Self::NotADirectory(target),
            c if c == ERROR_INVALID_NAME.0 || c == ERROR_BAD_PATHNAME.0 => {
                Self::InvalidPath(target)
            }
            c if c == ERROR_ALREADY_EXISTS.0 || c == ERROR_FILE_EXISTS.0 => {
                Self::AlreadyExists(target)
            }
            c if c == ERROR_NOT_READY.0 => Self::DeviceNotReady(target),
            _ => Self::Win32 {
                code: normalized,
                path: target,
            },
        }
    }
}

#[derive(Serialize)]
struct SerializedError {
    code: &'static str,
    message: String,
}

impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        SerializedError {
            code: self.code(),
            message: self.to_string(),
        }
        .serialize(serializer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_win32_codes_to_friendly_errors() {
        let denied = AppError::from_win32_code(ERROR_ACCESS_DENIED.0, "C:\\Secret");
        assert!(matches!(denied, AppError::AccessDenied(_)));
        assert!(denied.to_string().contains("Không có quyền truy cập"));

        let missing = AppError::from_win32_code(ERROR_PATH_NOT_FOUND.0, "C:\\Missing");
        assert!(matches!(missing, AppError::NotFound(_)));
        assert!(missing.to_string().contains("Không tìm thấy"));

        let not_dir = AppError::from_win32_code(ERROR_DIRECTORY.0, "C:\\file.txt");
        assert!(matches!(not_dir, AppError::NotADirectory(_)));

        let unready = AppError::from_win32_code(ERROR_NOT_READY.0, "D:\\");
        assert!(matches!(unready, AppError::DeviceNotReady(_)));

        let hr_denied = AppError::from_win32_code(0x8007_0005, "C:\\Secret");
        assert!(matches!(hr_denied, AppError::AccessDenied(_)));

        let hr_hwnd = AppError::from_win32_code(0x8007_0578, "C:\\Users\\test");
        assert!(matches!(hr_hwnd, AppError::Win32 { code: 1400, .. }));
    }

    #[test]
    fn serializes_with_code_and_message() {
        let err = AppError::NotFound("C:\\Missing".to_owned());
        let json = serde_json::to_value(&err).expect("serialize error");
        assert_eq!(json["code"], "NOT_FOUND");
        assert_eq!(json["message"], "Không tìm thấy đường dẫn: C:\\Missing");

        assert_eq!(AppError::Timeout("shell".into()).code(), "TIMEOUT");
        assert_eq!(AppError::Unsupported("copy".into()).code(), "UNSUPPORTED");
        assert_eq!(AppError::InvalidName("bad".into()).code(), "INVALID_NAME");
    }
}
