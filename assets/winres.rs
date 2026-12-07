use std::path::{Path, PathBuf};
use std::process::Command;

/// Compiles `assets/luna.ico` + `VS_VERSION_INFO` into `$OUT_DIR/app.res` and links it to `[[bin]]` targets.
#[allow(dead_code)]
pub fn embed(file_desc: &str, orig_name: &str, with_manifest: bool) {
    if std::env::var_os("CARGO_CFG_WINDOWS").is_none() {
        return;
    }
    let manifest_dir = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let ico = manifest_dir
        .join("..")
        .join("..")
        .join("assets")
        .join("luna.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!(
        "cargo:rerun-if-changed={}",
        manifest_dir
            .join("..")
            .join("..")
            .join("assets")
            .join("winres.rs")
            .display()
    );

    let out_dir = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let rc_path = out_dir.join("app.rc");
    let res_path = out_dir.join("app.res");
    let ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.2.0".into());
    let ver_commas = parse_ver_commas(&ver);
    let ico_slash = ico.to_string_lossy().replace('\\', "/");

    let mut rc = format!(
        "1 ICON \"{ico_slash}\"\n\
         1 VERSIONINFO\n\
         FILEVERSION {ver_commas}\n\
         PRODUCTVERSION {ver_commas}\n\
         FILEFLAGSMASK 0x3fL\n\
         FILEFLAGS 0x0L\n\
         FILEOS 0x40004L\n\
         FILETYPE 0x1L\n\
         FILESUBTYPE 0x0L\n\
         BEGIN\n\
           BLOCK \"StringFileInfo\"\n\
           BEGIN\n\
             BLOCK \"040904B0\"\n\
             BEGIN\n\
               VALUE \"CompanyName\", \"Luna\"\n\
               VALUE \"FileDescription\", \"{file_desc}\"\n\
               VALUE \"FileVersion\", \"{ver}\"\n\
               VALUE \"InternalName\", \"{orig_name}\"\n\
               VALUE \"OriginalFilename\", \"{orig_name}\"\n\
               VALUE \"ProductName\", \"Luna Explorer\"\n\
               VALUE \"ProductVersion\", \"{ver}\"\n\
             END\n\
           END\n\
           BLOCK \"VarFileInfo\"\n\
           BEGIN\n\
             VALUE \"Translation\", 0x409, 1200\n\
           END\n\
         END\n"
    );

    if with_manifest {
        let man_path = out_dir.join("app.manifest");
        std::fs::write(&man_path, setup_manifest(&ver)).expect("write app.manifest");
        let man_slash = man_path.to_string_lossy().replace('\\', "/");
        rc.push_str(&format!("1 24 \"{man_slash}\"\n"));
    }

    std::fs::write(&rc_path, rc).expect("write app.rc");
    let rc_exe = find_rc_exe().expect("Windows SDK rc.exe not found");
    let out = Command::new(&rc_exe)
        .args(["/nologo", "/fo"])
        .arg(&res_path)
        .arg(&rc_path)
        .output()
        .expect("run rc.exe");
    if !out.status.success() {
        panic!(
            "rc.exe failed: {}{}",
            String::from_utf8_lossy(&out.stdout),
            String::from_utf8_lossy(&out.stderr)
        );
    }
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
}

fn parse_ver_commas(ver: &str) -> String {
    let mut parts = ver
        .split(['.', '-'])
        .filter_map(|p| p.parse::<u16>().ok())
        .collect::<Vec<_>>();
    while parts.len() < 4 {
        parts.push(0);
    }
    format!("{},{},{},{}", parts[0], parts[1], parts[2], parts[3])
}

fn find_rc_exe() -> Option<PathBuf> {
    if let Ok(out) = Command::new("rc.exe").arg("/?").output() {
        if out.status.code().is_some() {
            return Some(PathBuf::from("rc.exe"));
        }
    }
    if let (Some(dir), Some(ver)) = (
        std::env::var_os("WindowsSdkDir"),
        std::env::var_os("WindowsSDKVersion"),
    ) {
        let p = PathBuf::from(dir)
            .join("bin")
            .join(ver.to_string_lossy().trim_end_matches('\\'))
            .join("x64")
            .join("rc.exe");
        if p.is_file() {
            return Some(p);
        }
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(kits)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .collect();
    dirs.sort();
    dirs.reverse();
    for d in dirs {
        for arch in ["x64", "x86"] {
            let p = d.join(arch).join("rc.exe");
            if p.is_file() {
                return Some(p);
            }
        }
    }
    None
}

fn setup_manifest(ver: &str) -> String {
    let mut parts = ver
        .split(['.', '-'])
        .filter_map(|p| p.parse::<u16>().ok())
        .collect::<Vec<_>>();
    while parts.len() < 4 {
        parts.push(0);
    }
    let v4 = format!("{}.{}.{}.{}", parts[0], parts[1], parts[2], parts[3]);
    format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <assemblyIdentity version="{v4}" processorArchitecture="*" name="Luna.Setup" type="win32"/>
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0" processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#
    )
}
