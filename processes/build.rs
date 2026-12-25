// Embeds the app icon into the window's own exe, so the taskbar and Alt+Tab show it.
// As in the tray app's build.rs, a build without a resource compiler has no icon.

use std::env;
use std::fs;
use std::path::PathBuf;

fn main() {
  println!("cargo:rerun-if-changed=build.rs");
  println!("cargo:rerun-if-changed=../assets/traypulse-toolkit.ico");
  if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
    return;
  }
  let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
  let icon = manifest_dir
    .join("..")
    .join("assets")
    .join("traypulse-toolkit.ico");
  let icon = icon.display().to_string().replace('\\', "\\\\");
  let rc_path = PathBuf::from(env::var("OUT_DIR").unwrap()).join("traypulse-processes.rc");
  fs::write(&rc_path, format!("1 ICON \"{icon}\"\n")).unwrap();

  let result = embed_resource::compile(&rc_path, embed_resource::NONE);
  if let embed_resource::CompilationResult::NotAttempted(_) = result {
    println!("cargo:warning=no app icon embedded ({result})");
  }
  result.manifest_optional().unwrap();
}
