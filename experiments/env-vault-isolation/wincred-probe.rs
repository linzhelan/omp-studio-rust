//! Windows-only disposable negative security experiment. This is NOT a
//! production provider vault or a credential importer. It owns one random
//! synthetic target and proves a different same-user process can read it.
#[cfg(not(windows))]
fn main() {
    eprintln!("Windows-only disposable Credential Manager probe");
    std::process::exit(1);
}
#[cfg(windows)]
mod windows_probe {
    use std::{
        ffi::c_void,
        process::{Command, Stdio},
        ptr,
        sync::atomic::{Ordering, compiler_fence},
    };
    const PREFIX: &str = "OMPStudio-EnvVault-Disposable-Probe-v1/";
    const TYPE_GENERIC: u32 = 1;
    const PERSIST_LOCAL_MACHINE: u32 = 2;
    const ERROR_NOT_FOUND: u32 = 1168;
    const RNG_SYSTEM_PREFERRED: u32 = 2;
    #[repr(C)]
    struct FileTime {
        low: u32,
        high: u32,
    }
    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target_name: *mut u16,
        comment: *mut u16,
        last_written: FileTime,
        blob_size: u32,
        blob: *mut u8,
        persist: u32,
        attribute_count: u32,
        attributes: *mut c_void,
        target_alias: *mut u16,
        user_name: *mut u16,
    }
    #[link(name = "Advapi32")]
    unsafe extern "system" {
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredReadW(
            target: *const u16,
            kind: u32,
            flags: u32,
            credential: *mut *mut Credential,
        ) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *mut c_void);
    }
    #[link(name = "Kernel32")]
    unsafe extern "system" {
        fn GetLastError() -> u32;
    }
    #[link(name = "Bcrypt")]
    unsafe extern "system" {
        fn BCryptGenRandom(algorithm: *mut c_void, buffer: *mut u8, len: u32, flags: u32) -> i32;
        fn BCryptOpenAlgorithmProvider(
            algorithm: *mut *mut c_void,
            id: *const u16,
            implementation: *const u16,
            flags: u32,
        ) -> i32;
        fn BCryptHash(
            algorithm: *mut c_void,
            secret: *mut u8,
            secret_size: u32,
            input: *const u8,
            input_size: u32,
            output: *mut u8,
            output_size: u32,
        ) -> i32;
        fn BCryptCloseAlgorithmProvider(algorithm: *mut c_void, flags: u32) -> i32;
    }
    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(Some(0)).collect()
    }
    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }
    fn random<const N: usize>() -> [u8; N] {
        let mut bytes = [0; N];
        let result = unsafe {
            BCryptGenRandom(
                ptr::null_mut(),
                bytes.as_mut_ptr(),
                N as u32,
                RNG_SYSTEM_PREFERRED,
            )
        };
        assert_eq!(result, 0, "system random generation failed");
        bytes
    }
    fn wipe(bytes: &mut [u8]) {
        for byte in bytes {
            unsafe {
                ptr::write_volatile(byte, 0);
            }
        }
        compiler_fence(Ordering::SeqCst);
    }
    struct Synthetic([u8; 32]);
    impl Drop for Synthetic {
        fn drop(&mut self) {
            wipe(&mut self.0);
        }
    }
    fn sha256(input: &[u8]) -> [u8; 32] {
        let mut alg = ptr::null_mut();
        let status = unsafe {
            BCryptOpenAlgorithmProvider(&mut alg, wide("SHA256").as_ptr(), ptr::null(), 0)
        };
        assert_eq!(status, 0, "SHA256 provider open failed");
        let mut output = [0; 32];
        let result = unsafe {
            BCryptHash(
                alg,
                ptr::null_mut(),
                0,
                input.as_ptr(),
                input.len() as u32,
                output.as_mut_ptr(),
                32,
            )
        };
        unsafe {
            BCryptCloseAlgorithmProvider(alg, 0);
        }
        assert_eq!(result, 0, "digest calculation failed");
        output
    }
    fn valid_target(target: &str) -> bool {
        target
            .strip_prefix(PREFIX)
            .is_some_and(|s| s.len() == 32 && s.bytes().all(|b| b.is_ascii_hexdigit()))
    }
    /// Check existence without examining a credential blob. A collision is
    /// never overwritten, even though the ID uses a random 128-bit nonce.
    fn absent(target: &[u16]) -> bool {
        let mut credential = ptr::null_mut();
        if unsafe { CredReadW(target.as_ptr(), TYPE_GENERIC, 0, &mut credential) } != 0 {
            unsafe {
                CredFree(credential.cast());
            }
            return false;
        }
        assert_eq!(
            unsafe { GetLastError() },
            ERROR_NOT_FOUND,
            "Credential Manager read failed for disposable slot"
        );
        true
    }
    struct Slot {
        target: Vec<u16>,
        armed: bool,
    }
    impl Slot {
        fn new(target: &str) -> Self {
            assert!(valid_target(target), "invalid disposable target");
            let target = wide(target);
            assert!(absent(&target), "disposable name already exists; refused");
            Self {
                target,
                armed: false,
            }
        }
        fn write(&mut self, secret: &mut Synthetic) {
            let mut user = wide("synthetic-probe-only");
            let credential = Credential {
                flags: 0,
                kind: TYPE_GENERIC,
                target_name: self.target.as_mut_ptr(),
                comment: ptr::null_mut(),
                last_written: FileTime { low: 0, high: 0 },
                blob_size: 32,
                blob: secret.0.as_mut_ptr(),
                persist: PERSIST_LOCAL_MACHINE,
                attribute_count: 0,
                attributes: ptr::null_mut(),
                target_alias: ptr::null_mut(),
                user_name: user.as_mut_ptr(),
            };
            assert_ne!(
                unsafe { CredWriteW(&credential, 0) },
                0,
                "Credential Manager disposable write failed"
            );
            self.armed = true;
        }
        fn delete(&mut self) {
            assert_ne!(
                unsafe { CredDeleteW(self.target.as_ptr(), TYPE_GENERIC, 0) },
                0,
                "disposable slot delete failed"
            );
            self.armed = false;
            assert!(absent(&self.target), "disposable slot still exists");
        }
    }
    impl Drop for Slot {
        fn drop(&mut self) {
            if self.armed {
                unsafe {
                    CredDeleteW(self.target.as_ptr(), TYPE_GENERIC, 0);
                }
            }
        }
    }
    /// Only a fresh test-namespaced slot may be read. OS-owned copy is
    /// zeroed before CredFree. The returned value is a SYNTHETIC digest.
    fn read_synthetic_hash(target: &str) -> [u8; 32] {
        assert!(valid_target(target), "invalid disposable target");
        let target = wide(target);
        let mut credential = ptr::null_mut();
        assert_ne!(
            unsafe { CredReadW(target.as_ptr(), TYPE_GENERIC, 0, &mut credential) },
            0,
            "disposable slot read failed"
        );
        assert!(!credential.is_null(), "credential pointer missing");
        let digest = unsafe {
            let row = &mut *credential;
            if row.kind != TYPE_GENERIC || row.blob_size != 32 || row.blob.is_null() {
                CredFree(credential.cast());
                panic!("unexpected disposable blob shape");
            }
            let bytes = std::slice::from_raw_parts_mut(row.blob, 32);
            let hash = sha256(bytes);
            wipe(bytes);
            CredFree(credential.cast());
            hash
        };
        digest
    }
    pub fn run() {
        let args: Vec<_> = std::env::args().collect();
        if args.len() == 3 && args[1] == "--read-disposable-probe" {
            // Child receives only the randomly generated TARGET NAME, never
            // the fake value via argv, stdin, file, or environment.
            println!("{}", hex(&read_synthetic_hash(&args[2])));
            return;
        }
        assert_eq!(args.len(), 1, "invalid probe command");
        let target = format!("{PREFIX}{}", hex(&random::<16>()));
        let mut slot = Slot::new(&target);
        let mut synthetic = Synthetic(random::<32>());
        let expected = sha256(&synthetic.0);
        slot.write(&mut synthetic);
        assert!(
            read_synthetic_hash(&target) == expected,
            "same-process round trip failed"
        );
        // Distinct process runs under the same OS user; Windows generic
        // credentials are namespaced, not private to the writer application.
        let mut child = Command::new(std::env::current_exe().expect("probe executable"));
        child
            .args(["--read-disposable-probe", &target])
            .env_clear()
            .stdin(Stdio::null());
        // The synthetic key is deliberately NOT inherited. The reader relies
        // only on the operating-system credential store and the target name.
        for key in ["SystemRoot", "WINDIR"] {
            if let Some(v) = std::env::var_os(key) {
                child.env(key, v);
            }
        }
        let output = child.output().expect("same-user child read probe");
        assert!(output.status.success(), "same-user child read failed");
        assert!(
            std::str::from_utf8(&output.stdout).unwrap_or("").trim() == hex(&expected),
            "different same-user process did not read exact synthetic data"
        );
        // Do not print synthetic bytes, digest, or target.
        drop(synthetic);
        slot.delete();
        println!("PASS: unique synthetic Windows generic credential written/read/deleted.");
        println!(
            "FAIL APP ISOLATION: different same-user child read exact synthetic credential using namespace target only."
        );
        println!("No existing OMP vault slot was read, created, replaced, or migrated.");
    }
}
#[cfg(windows)]
fn main() {
    windows_probe::run();
}
