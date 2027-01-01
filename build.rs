use std::{env, fs, path::PathBuf};

fn main() {
    println!("cargo:rerun-if-changed=assets/app-icon.ico");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed=GITHUB_SHA");
    let sha = env::var("GITHUB_SHA")
        .ok()
        .filter(|s| {
            s.len() == 40
                && s.bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=OMP_STUDIO_BUILD_SHA={sha}");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let root = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("package directory"));
    let path = |name: &str| root.join(name).to_string_lossy().replace('\\', "/");
    let icon = path("assets/app-icon.ico");
    let major = env!("CARGO_PKG_VERSION_MAJOR");
    let minor = env!("CARGO_PKG_VERSION_MINOR");
    let patch = env!("CARGO_PKG_VERSION_PATCH");
    let dotted = env!("CARGO_PKG_VERSION");
    let rc = format!(
        r#"
1 ICON "{icon}"
1 VERSIONINFO
 FILEVERSION {major},{minor},{patch},0
 PRODUCTVERSION {major},{minor},{patch},0
 FILEFLAGSMASK 0x3fL
 FILEFLAGS 0x0L
 FILEOS 0x40004L
 FILETYPE 0x1L
 FILESUBTYPE 0x0L
 BEGIN
  BLOCK "StringFileInfo"
  BEGIN
   BLOCK "040904b0"
   BEGIN
    VALUE "FileDescription", "OMP Studio Rust\0"
    VALUE "ProductName", "OMP Studio Rust\0"
    VALUE "FileVersion", "{dotted}\0"
    VALUE "ProductVersion", "{dotted}\0"
    VALUE "OriginalFilename", "omp-studio.exe\0"
    VALUE "InternalName", "omp-studio\0"
   END
  END
  BLOCK "VarFileInfo"
  BEGIN
   VALUE "Translation", 0x409, 1200
  END
 END
"#
    );
    let out = PathBuf::from(env::var_os("OUT_DIR").expect("build output")).join("omp-studio.rc");
    fs::write(&out, rc).expect("write Windows resources");
    embed_resource::compile(&out, embed_resource::NONE)
        .manifest_optional()
        .expect("embed Windows icon and version information (GPUI owns DPI manifest)");
}
