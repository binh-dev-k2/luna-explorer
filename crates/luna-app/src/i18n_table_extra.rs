//! Additional English → Vietnamese translations for Settings v2, Preview, Index, and Launcher.

pub(super) fn exact(s: &str) -> Option<&'static str> {
    Some(match s {
        // Tabs & section headers
        "Preview" => "Xem trước",
        "Launcher" => "Mở nhanh",
        "Startup & Layout" => "Khởi động & Bố cục",
        "Layout & Folder Memory" => "Bố cục & Nhớ theo thư mục",
        "Visibility & Status" => "Hiển thị & Trạng thái",
        "Thumbnails & Cache" => "Ảnh thu nhỏ & Bộ nhớ đệm",
        "Files, Context Menu & Deletion" => "Tệp, Menu chuột phải & Xoá",
        "Quick Preview & Pane" => "Xem nhanh & Khung xem trước",
        "Text, Code & Media" => "Văn bản, Mã nguồn & Phương tiện",
        "Sidebar Organization" => "Sắp xếp thanh bên",
        "History & Suggestions" => "Lịch sử & Gợi ý",
        "Quick Launcher" => "Trình mở nhanh",
        "Luna Explorer" => "Luna Explorer",
        // Density & motion
        "Spacious" => "Rộng rãi",
        "Smooth scrolling" => "Cuộn mượt",
        "Animate wheel scrolling smoothly" => "Làm mượt chuyển động khi cuộn chuột",
        "Reduce motion" => "Giảm chuyển động",
        "Turn off UI transitions and spring effects" => {
            "Tắt hiệu ứng chuyển tiếp và lò xo trên giao diện"
        }
        // Group A & B & Appearance
        "When Luna starts" => "Khi Luna khởi động",
        "Ignored when opening a specific folder from shell or CLI" => {
            "Bỏ qua khi mở trực tiếp một thư mục từ Explorer hoặc dòng lệnh"
        }
        "Last" => "Lần cuối",
        "Address bar position" => "Vị trí thanh địa chỉ",
        "Place toolbar and address bar at top or bottom" => {
            "Đặt thanh công cụ và thanh địa chỉ ở trên hoặc dưới"
        }
        "Top" => "Trên",
        "Bottom" => "Dưới",
        "Recent items on Home" => "Mục gần đây ở Trang chủ",
        "Show recently used files and folders on Home page" => {
            "Hiển thị tệp và thư mục mở gần đây trên Trang chủ"
        }
        "Tags in sidebar" => "Nhãn ở thanh bên",
        "Show color tag filters in the navigation sidebar" => {
            "Hiển thị bộ lọc nhãn màu ở thanh điều hướng bên trái"
        }
        "Columns" => "Cột",
        "Sort & group mode" => "Chế độ sắp xếp & nhóm",
        "Share one rule globally or remember per folder" => {
            "Dùng chung một kiểu hoặc nhớ riêng cho từng thư mục"
        }
        "Global" => "Toàn cục",
        "Per folder" => "Theo thư mục",
        "Remember view per folder" => "Nhớ kiểu xem theo thư mục",
        "Keep Details, Grid or Columns mode separately per folder" => {
            "Lưu riêng kiểu Chi tiết, Lưới hoặc Cột cho mỗi thư mục"
        }
        // Group C display & caches
        "Cloud sync badges" => "Huy hiệu đồng bộ đám mây",
        "Show OneDrive/cloud status badges from file attributes" => {
            "Hiển thị biểu tượng trạng thái OneDrive từ thuộc tính tệp"
        }
        "Auto-compute folder sizes" => "Tự tính dung lượng thư mục",
        "Calculate subfolder sizes in background for Details view" => {
            "Tính dung lượng thư mục con ở nền trong kiểu Chi tiết"
        }
        "Saved folder sizes" => "Dung lượng thư mục đã lưu",
        "Remove cached subfolder sizes from disk and memory" => {
            "Xoá bộ nhớ đệm dung lượng thư mục khỏi đĩa và RAM"
        }
        "Clear" => "Xoá",
        "Save thumbnails to disk" => "Lưu ảnh thu nhỏ xuống đĩa",
        "Speed up revisiting media folders (LRU eviction)" => {
            "Tăng tốc khi mở lại thư mục ảnh/video (tự dọn cũ nhất)"
        }
        "Thumbnail cache limit" => "Giới hạn bộ nhớ đệm ảnh thu nhỏ",
        "Oldest cached thumbnails are removed past this size" => {
            "Ảnh thu nhỏ cũ nhất sẽ bị xoá khi vượt mức này"
        }
        "Clear thumbnail cache" => "Xoá bộ nhớ đệm ảnh thu nhỏ",
        "On-disk cache is empty" => "Bộ nhớ đệm trên đĩa đang trống",
        "Folder size cache cleared" => "Đã xoá bộ nhớ đệm dung lượng thư mục",
        "Thumbnail disk cache cleared" => "Đã xoá bộ nhớ đệm ảnh thu nhỏ",
        // Group D & E
        "Browse ZIP in Luna" => "Duyệt tệp ZIP trong Luna",
        "Off opens .zip archives with the default Windows app" => {
            "Tắt để mở tệp .zip bằng ứng dụng mặc định của Windows"
        }
        "Third-party menu items" => "Mục menu của bên thứ ba",
        "Show 'Show more options' and shell extensions in right-click" => {
            "Hiện 'Hiện thêm tuỳ chọn' và phần mở rộng shell khi chuột phải"
        }
        "Quick actions in menu" => "Thao tác nhanh trong menu",
        "Show Copy path, Open in Terminal and Run as admin" => {
            "Hiện Sao chép đường dẫn, Mở Terminal và Chạy với quyền Admin"
        }
        "Run as administrator" => "Chạy với quyền Quản trị viên",
        "Linux" => "Linux",
        "Linux (WSL)" => "Linux (WSL)",
        "Requires WSL (wsl.exe not detected)" => "Cần WSL (không phát hiện thấy wsl.exe)",
        "Toggle visibility or move up" => "Bật/tắt hiển thị hoặc đưa lên",
        "Open folders, drives and Win+E in Luna (HKCU only)" => {
            "Mở thư mục, ổ đĩa và Win+E bằng Luna (chỉ HKCU)"
        }
        "Restore" => "Khôi phục",
        "Intercept 'Show in folder'" => "Chặn mở 'Show in folder'",
        "Another app already handles opening folders; 'Show in folder' was left alone" => {
            "Một app khác đang xử lý việc mở thư mục; Luna không thay đổi 'Show in folder'"
        }
        "Handle Explorer explore verb via HKCU when Default FM is ON" => {
            "Xử lý lệnh explore của Explorer qua HKCU khi là trình quản lý mặc định"
        }
        // Group F preview
        "Quick Preview with Space" => "Xem nhanh bằng phím Space",
        "Press Space on an item to open floating preview" => {
            "Nhấn Space trên mục đang chọn để mở cửa sổ xem nhanh"
        }
        "Auto-open Preview Pane" => "Tự mở khung xem trước",
        "Open side preview automatically when selecting one file" => {
            "Tự động mở khung xem bên phải khi chọn một tệp"
        }
        "Office preview handlers" => "Trình xem trước Office",
        "Use installed out-of-process Word/Excel/PowerPoint handlers" => {
            "Dùng trình xem trước Word/Excel/PowerPoint đã cài (tiến trình riêng)"
        }
        "Internet PDF thumbnails" => "Ảnh thu nhỏ PDF từ Internet",
        "Allow thumbnails/previews for PDFs marked ZoneId >= 3 (MotW)" => {
            "Cho phép tạo ảnh thu nhỏ/xem trước PDF tải từ Internet (ZoneId >= 3)"
        }
        "Code & text font size" => "Cỡ chữ văn bản & mã nguồn",
        "Text size inside Preview Pane and Quick Preview" => {
            "Cỡ chữ trong khung xem trước và cửa sổ Xem nhanh"
        }
        "Small" => "Nhỏ",
        "Medium" => "Vừa",
        "Large" => "Lớn",
        "Pretty print JSON & XML" => "Định dạng đẹp JSON & XML",
        "Format minified JSON/XML cleanly when previewing" => {
            "Tự thụt dòng JSON/XML thu gọn khi xem trước"
        }
        "Rich Markdown preview" => "Xem trước Markdown dễ đọc",
        "Render Markdown headings, lists and code blocks cleanly" => {
            "Hiển thị tiêu đề, danh sách và khối mã Markdown rõ ràng"
        }
        "Mute video preview" => "Tắt tiếng khi xem trước video",
        "Start video previews muted by default" => "Mặc định tắt tiếng khi xem trước video",
        // Group G search index & history
        "Index system & cache folders" => "Lập chỉ mục thư mục hệ thống & bộ nhớ đệm",
        "Include Windows\\WinSxS, Temp and AppData caches" => {
            "Bao gồm Windows\\WinSxS, Temp và bộ nhớ đệm AppData"
        }
        "Pause indexing" => "Tạm dừng lập chỉ mục",
        "Temporarily halt index updates (keeps current data)" => {
            "Tạm ngừng cập nhật chỉ mục (giữ dữ liệu hiện có)"
        }
        "Rebuild index" => "Tạo lại chỉ mục",
        "Rescan all fixed NTFS drives now" => "Quét lại toàn bộ ổ NTFS cố định ngay",
        "Rebuild" => "Tạo lại",
        "Clear index & turn off" => "Xoá chỉ mục & tắt",
        "Delete saved index database and disable indexing" => {
            "Xoá tệp dữ liệu chỉ mục và tắt lập chỉ mục"
        }
        "Exclude folder from index" => "Loại trừ thư mục khỏi chỉ mục",
        "Pick a folder to omit from search index results" => {
            "Chọn thư mục không đưa vào kết quả tìm kiếm"
        }
        "Browse" => "Chọn\u{2026}",
        "Reset exclusions & rebuild" => "Đặt lại loại trừ & quét lại",
        "Remove all custom folder exclusions and rebuild" => {
            "Xoá mọi thư mục loại trừ tuỳ chỉnh và quét lại chỉ mục"
        }
        "Excluded from search index" => "Đã loại trừ khỏi chỉ mục tìm kiếm",
        "Add back" => "Bỏ loại trừ",
        "Paused automatically while Battery Saver is active" => {
            "Tự động tạm dừng khi Windows bật Tiết kiệm pin"
        }
        "Updating NTFS index in background\u{2026}" => "Đang cập nhật chỉ mục NTFS ở nền\u{2026}",
        "NTFS index (off by default)" => "Chỉ mục NTFS (mặc định tắt)",
        "Index paused" => "Chỉ mục tạm dừng",
        "Index paused (Battery Saver)" => "Chỉ mục tạm dừng (Tiết kiệm pin)",
        "Incomplete index" => "Chỉ mục chưa đầy đủ",
        "Indexing paused" => "Đã tạm dừng lập chỉ mục",
        "Indexing resumed" => "Đã tiếp tục lập chỉ mục",
        "Rebuilding search index\u{2026}" => "Đang tạo lại chỉ mục tìm kiếm\u{2026}",
        "Search index cleared" => "Đã xoá chỉ mục tìm kiếm",
        "Remember path & search history" => "Ghi nhớ lịch sử đường dẫn & tìm kiếm",
        "Off stops saving new items and clears dropdown suggestions" => {
            "Tắt để ngừng lưu mục mới và ẩn gợi ý thả xuống"
        }
        "Typed path history" => "Lịch sử đường dẫn đã gõ",
        "Clear saved addresses from address bar suggestions" => {
            "Xoá các địa chỉ đã lưu khỏi gợi ý thanh địa chỉ"
        }
        "Search query history" => "Lịch sử từ khoá tìm kiếm",
        "Clear saved keywords from search suggestions" => {
            "Xoá các từ khoá đã lưu khỏi gợi ý tìm kiếm"
        }
        "Typed history cleared" => "Đã xoá lịch sử đường dẫn",
        "Search history cleared" => "Đã xoá lịch sử tìm kiếm",
        // Group H launcher
        "Run lightweight background helper at sign-in" => {
            "Chạy trình nền siêu nhẹ khi đăng nhập Windows"
        }
        "Global launcher hotkey" => "Phím tắt Mở nhanh toàn hệ thống",
        "Allow hotkey from any app (off = Ctrl+K inside Luna only)" => {
            "Cho phép gọi từ bất kỳ ứng dụng nào (tắt = chỉ Ctrl+K trong Luna)"
        }
        "Launcher shortcut" => "Phím tắt Mở nhanh",
        "Press keys\u{2026}" => "Nhấn phím\u{2026}",
        "Requires Ctrl, Alt or Win + key (Backspace clears)" => {
            "Cần Ctrl, Alt hoặc Win + phím (Backspace để đặt lại)"
        }
        "Press shortcut (Esc cancel, Backspace reset)" => {
            "Nhấn tổ hợp phím mới (Esc huỷ, Backspace đặt lại)"
        }
        "Launcher shortcut reset" => "Đã đặt lại phím tắt Mở nhanh",
        "Hotkey already used by another app" => "Phím tắt này đã bị ứng dụng khác chiếm",
        "Include Ctrl, Alt, or Win" => "Phải có phím Ctrl, Alt hoặc Win",
        "Ctrl+Space may conflict with IME input switching" => {
            "Ctrl+Space có thể trùng phím chuyển bộ gõ IME"
        }
        "Slow shell menu extension" => "Menu mở rộng shell phản hồi chậm",
        "Unsupported trigger key" => "Phím kích hoạt không được hỗ trợ",
        "Reserved standard Ctrl shortcut" => "Trùng phím tắt Ctrl chuẩn của hệ thống",
        "Reserved Windows Alt shortcut" => "Trùng phím tắt Alt của Windows",
        "Reserved Windows Win shortcut" => "Trùng phím tắt Win của Windows",
        "Previous folder is unavailable; opened Home" => {
            "Thư mục trước không còn truy cập được; đã mở Trang chủ"
        }
        "Portable Device" => "Thiết bị di động",
        "Portable device disconnected" => "Thiết bị di động đã ngắt kết nối",
        "Device transfer already in progress" => "Đang có quá trình truyền dữ liệu với thiết bị",
        "Transferring" => "Đang truyền",
        "Esc to cancel" => "Nhấn Esc để huỷ",
        "Cancelling\u{2026}" => "Đang huỷ\u{2026}",
        "Copied" => "Đã sao chép",
        "Opened read-only copy from device" => "Đã mở bản sao chỉ đọc từ thiết bị",
        "Delete permanently from device" => "Xoá vĩnh viễn khỏi thiết bị",
        "This folder" => "Thư mục này",
        "This folder & subfolders" => "Thư mục này và thư mục con",
        "Everywhere" => "Mọi nơi",
        "Everywhere (enable Search index in Settings)" => {
            "Mọi nơi (bật Chỉ mục tìm kiếm trong Cài đặt)"
        }
        "Enable Search index in Settings" => "Bật Chỉ mục tìm kiếm trong Cài đặt",
        "Name matches" => "Khớp theo tên",
        "Other matches" => "Kết quả khác",
        "Open containing folder" => "Mở thư mục chứa",
        "Hide from results" => "Ẩn khỏi kết quả",
        "Copy all paths" => "Sao chép tất cả đường dẫn",
        "Export results\u{2026}" => "Xuất kết quả\u{2026}",
        "New text file" => "Tệp văn bản mới",
        "New folder with selection" => "Tạo thư mục cho mục đã chọn",
        "Replace or skip file?" => "Thay thế hay bỏ qua tệp?",
        "Destination already has" => "Thư mục đích đã có",
        "New file (source)" => "Tệp mới (nguồn)",
        "Existing file (destination)" => "Tệp hiện có (đích)",
        "Apply to all remaining items" => "Áp dụng cho tất cả mục còn lại",
        "Replace" => "Thay thế",
        "Replace permanently" => "Thay thế vĩnh viễn",
        "Drive has no Recycle Bin" => "Ổ đĩa không có Thùng rác",
        "Delete permanently and replace" => "Xoá vĩnh viễn và thay thế",
        "Skip" => "Bỏ qua",
        "Keep both" => "Giữ cả hai",
        "Favorites" => "Yêu thích",
        "Add to Favorites" => "Thêm vào Yêu thích",
        "Remove from Favorites" => "Bỏ khỏi Yêu thích",
        "Added to Favorites" => "Đã thêm vào Yêu thích",
        "Removed from Favorites" => "Đã bỏ khỏi Yêu thích",
        "Remove from list" => "Xoá khỏi danh sách",
        "Removed from list" => "Đã xoá khỏi danh sách",
        "Missing" => "Không tồn tại",
        "Item no longer exists" => "Mục không còn tồn tại",
        "No network devices found" => "Không tìm thấy thiết bị mạng nào",
        "No Linux distributions installed" => "Chưa cài đặt bản phân phối Linux nào",
        "Network device" => "Thiết bị mạng",
        "Network share" => "Thư mục chia sẻ mạng",
        "Partial preview" => "Xem trước một phần",
        "Normal" => "Thường",
        "Hex" => "Hex",
        "Loading media\u{2026}" => "Đang tải phương tiện\u{2026}",
        "Space: Play/Pause \u{2022} \u{2190}/\u{2192}: \u{00B1}5s" => {
            "Space: Phát/Dừng \u{2022} \u{2190}/\u{2192}: Tua \u{00B1}5 giây"
        }
        "Valid Authenticode Signature" => "Chữ ký Authenticode hợp lệ",
        "Valid (Windows Catalog)" => "Hợp lệ (Windows Catalog)",
        "Not Digitally Signed" => "Không có chữ ký số",
        "Invalid Signature" => "Chữ ký không hợp lệ",
        "Certificate Revoked" => "Chứng chỉ đã bị thu hồi",
        "Untrusted Root Certificate" => "Chuỗi chứng chỉ gốc không tin cậy",
        "Verification Error" => "Lỗi xác minh chữ ký",
        "Downloaded from Internet (ZoneId >= 3)" => "Tải từ Internet (ZoneId >= 3)",
        "Local / Intranet zone" => "Tệp nội bộ / mạng LAN",
        "No Mark of the Web" => "Không có đánh dấu tải từ Internet",
        "Architecture" => "Kiến trúc",
        "Origin" => "Nguồn gốc",
        "Product" => "Sản phẩm",
        "Company" => "Nhà phát hành",
        "Version" => "Phiên bản",
        "Calculate SHA-256" => "Tính SHA-256",
        "Cancel" => "Huỷ",
        "Lookup Hash Online" => "Tra cứu hash trực tuyến",
        "Family" => "Họ phông",
        "Style" => "Kiểu chữ",
        "Glyphs" => "Số glyph",
        "Scripts" => "Bộ chữ",
        "Foundry" => "Nhà sản xuất",
        "items" => "mục",
        "Ratio" => "Tỉ lệ nén",
        "Txt" => "Văn bản",
        _ => return t12::exact(s),
    })
}

#[path = "i18n_table_t12.rs"]
mod t12;
