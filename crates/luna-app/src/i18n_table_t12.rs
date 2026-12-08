//! English → Vietnamese labels added for Task 12 features.

pub(super) fn exact(s: &str) -> Option<&'static str> {
    Some(match s {
        // Git & Trust
        "Allow" => "Cho phép",
        "Don't show" => "Không hiển thị",
        "Git status timed out and was disabled for this repo" => {
            "Trạng thái Git quá thời gian và đã tạm tắt cho kho này"
        }
        "Git: paused (large repo)" => "Git: tạm dừng (kho lớn)",
        "Git" => "Git",
        "Show Git status badges" => "Hiện nhãn trạng thái Git",
        "Display branch, modified and untracked status inside repos" => {
            "Hiển thị nhánh, tệp đã sửa và chưa theo dõi trong kho"
        }
        "Reset Git trust decisions" => "Đặt lại danh sách kho Git tin cậy",
        "Ask again before reading status inside repositories" => {
            "Hỏi lại trước khi đọc trạng thái trong kho Git"
        }
        "Git trust cleared" => "Đã đặt lại kho Git tin cậy",
        // Drives, Network, BitLocker, Eject, Format
        "Drive information" => "Thông tin ổ đĩa",
        "Drive information unavailable" => "Không lấy được thông tin ổ đĩa",
        "Local disk" => "Ổ cục bộ",
        "USB / Removable" => "Ổ USB / Di động",
        "Network drive" => "Ổ đĩa mạng",
        "Optical (CD/DVD)" => "Ổ đĩa quang (CD/DVD)",
        "Drive" => "Ổ đĩa",
        "free" => "trống",
        "BitLocker: Off" => "BitLocker: Tắt",
        "BitLocker: On" => "BitLocker: Bật",
        "BitLocker: Locked" => "BitLocker: Đang khóa",
        "BitLocker: Unknown" => "BitLocker: Không rõ",
        "Type" => "Loại",
        "File system" => "Hệ thống tệp",
        "Cluster size" => "Kích thước cluster",
        "Serial" => "Số sê-ri",
        "Protection" => "Bảo vệ",
        "Unlock" => "Mở khóa",
        "Eject" => "Đẩy ổ đĩa (Eject)",
        "Ejecting\u{2026}" => "Đang ngắt ổ đĩa\u{2026}",
        "Safe to remove" => "An toàn để tháo thiết bị",
        "Drive cannot be ejected" => "Không thể đẩy ổ đĩa này",
        "Open AutoPlay" => "Mở AutoPlay",
        "Unlock BitLocker\u{2026}" => "Mở khóa BitLocker\u{2026}",
        "Format\u{2026}" => "Định dạng\u{2026}",
        "Cannot format system drive" => "Không thể định dạng ổ đĩa hệ thống",
        "Rename network drive\u{2026}" => "Đổi tên ổ mạng\u{2026}",
        "Rename network drive" => "Đổi tên ổ đĩa mạng",
        "Network drive renamed" => "Đã đổi tên ổ mạng",
        "Disconnect" => "Ngắt kết nối",
        "Forget mapped drive" => "Quên ổ đĩa mạng",
        "Network drive disconnected" => "Đã ngắt kết nối ổ mạng",
        "Signed in" => "Đã đăng nhập",
        "Files are open on this network drive" => "Có tệp đang mở trên ổ mạng này",
        "Force disconnecting may close open files unsafely." => {
            "Ngắt kết nối cưỡng bức có thể làm mất dữ liệu tệp đang mở."
        }
        "Force disconnect" => "Ngắt cưỡng bức",
        // Folder Access Explanation actions
        "Open target" => "Mở thư mục đích",
        "Open as administrator" => "Mở với quyền Quản trị viên",
        "Sign in" => "Đăng nhập",
        "Go Up" => "Lên thư mục cha",
        // Context menus, Sidebar pages, Tags, Columns, Split, Terminal
        "Open in other pane" => "Mở ở khung bên kia",
        "Hide from results" => "Ẩn khỏi kết quả",
        "Open in Terminal\u{2026}" => "Mở trong Terminal\u{2026}",
        "Pin to page\u{2026}" => "Ghim vào trang\u{2026}",
        "Pin to Start" => "Ghim vào Start",
        "Pinned to Start" => "Đã ghim vào Start",
        "TortoiseGit\u{2026}" => "TortoiseGit\u{2026}",
        "Size all columns to fit" => "Co giãn tất cả cột cho vừa",
        "Move up" => "Di chuyển lên",
        "Move down" => "Di chuyển xuống",
        "Merge into\u{2026}" => "Gộp vào\u{2026}",
        "Merged into target tag" => "Đã gộp vào thẻ đích",
        "New sidebar page\u{2026}" => "Trang thanh bên mới\u{2026}",
        "New sidebar page" => "Trang thanh bên mới",
        "Rename page\u{2026}" => "Đổi tên trang\u{2026}",
        "Rename sidebar page" => "Đổi tên trang thanh bên",
        "Move page left" => "Chuyển trang sang trái",
        "Move page right" => "Chuyển trang sang phải",
        "Delete page" => "Xóa trang",
        "Pinned to page" => "Đã ghim vào trang",
        "Work" => "Công việc",
        "Swap panes" => "Đổi chỗ hai khung",
        "Close pane" => "Đóng khung",
        // Launcher & Settings
        "Pin to top" => "Ghim lên đầu",
        "Unpin from top" => "Bỏ ghim khỏi đầu",
        "Pinned in Launcher" => "Đã ghim trong Launcher",
        "Unpinned from Launcher" => "Đã bỏ ghim khỏi Launcher",
        "Hidden from Launcher results" => "Đã ẩn khỏi kết quả Launcher",
        "Nothing matches" => "Không có kết quả phù hợp",
        "Hidden Results" => "Kết quả đã ẩn",
        "Hidden launcher results" => "Các mục đã ẩn khỏi Launcher",
        "Restore all hidden apps or folders" => "Khôi phục toàn bộ ứng dụng hoặc thư mục đã ẩn",
        "Restore all" => "Khôi phục tất cả",
        "Hidden from Launcher" => "Đã ẩn khỏi Launcher",
        "Launcher hidden results restored" => "Đã khôi phục các mục ẩn trong Launcher",
        "Administrator Log" => "Nhật ký Quản trị viên",
        "Clear administrator log" => "Xóa nhật ký Quản trị viên",
        "Remove recorded UAC actions from admin_ops.log" => {
            "Xóa lịch sử thao tác UAC khỏi admin_ops.log"
        }
        "Administrator log cleared" => "Đã xóa nhật ký Quản trị viên",
        "Save" => "Lưu",
        "Close" => "Đóng",
        // Address Bar Super Menu
        "Recent" => "Gần đây",
        "Pinned & Favorites" => "Đã ghim & Yêu thích",
        "No recent items" => "Chưa có mục gần đây",
        "No pinned folders" => "Chưa có thư mục đã ghim",
        "No tags yet" => "Chưa có nhãn nào",
        "Open Network" => "Mở Mạng",
        _ => return tools::exact(s),
    })
}

#[path = "i18n_table_tools.rs"]
mod tools;
