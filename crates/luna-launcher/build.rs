#[path = "../../assets/winres.rs"]
mod winres;

fn main() {
    winres::embed("Luna Explorer Quick Launcher", "luna-launcher.exe", false);
}
