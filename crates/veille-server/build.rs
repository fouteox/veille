//! Puts the compiled dashboard in the program, when there is one.
use std::{env, error::Error, path::Path};

const DASHBOARD: &str = "../../dashboard/build";

fn main() -> Result<(), Box<dyn Error>> {
    println!("cargo::rustc-check-cfg=cfg(dashboard)");
    println!("cargo::rerun-if-changed={DASHBOARD}");
    if Path::new(DASHBOARD).join("index.html").exists() {
        println!("cargo::rustc-cfg=dashboard");
    } else if env::var("PROFILE")? == "release" {
        return Err(
            "the dashboard is missing: run \"npm run build\" in the folder dashboard".into(),
        );
    }
    Ok(())
}
