// A disposable CI-only native executable. No shell, network, or actual IDE.
use std::{env, fs, path::PathBuf};

fn main() -> std::io::Result<()> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    assert_eq!(args.len(), 1);
    let supplied = PathBuf::from(&args[0]);
    assert!(supplied.is_absolute());
    let exe = env::current_exe()?.canonicalize()?;
    let install = exe.parent().expect("fixture directory");
    assert_eq!(env::current_dir()?.canonicalize()?, install);
    let expected = install
        .parent()
        .expect("fixture root")
        .join("project")
        .join("你好 - space ; file.rs");
    assert_eq!(supplied.canonicalize()?, expected.canonicalize()?);
    assert_eq!(fs::read(&supplied)?, b"fn main() {}\n");
    assert!(env::var_os("OMP_STUDIO_EDITOR_SYNTHETIC_SECRET").is_none());
    let proof = if cfg!(replacement_fixture) {
        b"replacement unexpectedly launched\n".as_slice()
    } else {
        b"exact native argument, content, working directory and clean environment\n".as_slice()
    };
    // Publish only a fixed marker, never arguments or environment values.
    let pending = install.join("fixture.pending");
    fs::write(&pending, proof)?;
    fs::rename(pending, install.join("fixture.proof"))?;
    Ok(())
}
