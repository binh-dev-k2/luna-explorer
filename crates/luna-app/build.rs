#[path = "../../assets/winres.rs"]
mod winres;

fn main() {
    winres::embed("Luna Explorer", "luna.exe", false);
}
