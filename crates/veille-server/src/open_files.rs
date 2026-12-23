//! How many files and connections the program may hold.
use nix::sys::resource::{Resource, getrlimit, setrlimit};

/// Fifty applications take about 600 files, next to several hundred connections. macOS accepts no more than 10,240.
const NEEDED: u64 = 4096;

/// Many systems start a program with a low limit that it may raise: 256 on macOS, 1,024 on Linux. When it cannot, Veille
/// starts all the same: most installations need less.
pub fn allow_many() {
    if let Ok((soft, hard)) = getrlimit(Resource::RLIMIT_NOFILE)
        && soft < NEEDED
    {
        let _ = setrlimit(Resource::RLIMIT_NOFILE, NEEDED.min(hard), hard);
    }
}
