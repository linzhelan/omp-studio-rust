// zed-async-tar only calls set. The old 0.2 release requires libc::ENOATTR on Linux.
pub use xattr_current::set;
