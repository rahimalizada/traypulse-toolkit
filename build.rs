// Embeds the app icon (assets/traypulse-toolkit.ico) and version info into the exe, so
// Explorer, Start and Task Manager show "TrayPulse Toolkit", its publisher and its icon.
// Needs a resource compiler: RC.EXE (MSVC, found in the Windows SDK) or windres
// (GNU). Without one the build still succeeds, with no icon and a warning.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=assets/traypulse-toolkit.ico");
  if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
    return;
  }

  let version = env::var("CARGO_PKG_VERSION").unwrap();
  let numbers = ["MAJOR", "MINOR", "PATCH"]
    .map(|part| env::var(format!("CARGO_PKG_VERSION_{part}")).unwrap())
    .join(",");
  let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
  let icon = manifest_dir.join("assets").join("traypulse-toolkit.ico");
  let icon = icon.display().to_string().replace('\\', "\\\\");

  let rc = format!(
    r#"1 ICON "{icon}"
1 VERSIONINFO
FILEVERSION {numbers},0
PRODUCTVERSION {numbers},0
FILEOS 0x40004
FILETYPE 0x1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "CompanyName", "Rahim Alizada"
      VALUE "FileDescription", "TrayPulse Toolkit"
      VALUE "FileVersion", "{version}"
      VALUE "InternalName", "traypulse-toolkit"
      VALUE "LegalCopyright", "MIT License"
      VALUE "OriginalFilename", "traypulse-toolkit.exe"
      VALUE "ProductName", "TrayPulse Toolkit"
      VALUE "ProductVersion", "{version}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x409, 1200
  END
END
"#
  );
  let rc_path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("traypulse-toolkit.rc");
  fs::write(&rc_path, rc).unwrap();

  let result = embed_resource::compile(&rc_path, embed_resource::NONE);
  if let embed_resource::CompilationResult::NotAttempted(_) = result {
    println!("cargo:warning=no app icon or version info embedded ({result})");
  }
  result.manifest_optional().unwrap();
}
