#[path = "../../assets/winres.rs"]
mod winres;

fn main() {
    winres::embed("Luna Explorer Elevation Helper", "luna-admin.exe", false);
}
