use std::env::var;
use std::error::Error;
use std::fs::{File, read_to_string};
use std::path::PathBuf;
use std::sync::LazyLock;

use serde_json::{Value, to_writer};
use json5::{self, from_str};

fn main() {
    build_default_config().expect("build default config")
}

static OUT_DIR: LazyLock<PathBuf> = LazyLock::new(|| {
    var("OUT_DIR").expect("OUT_DIR set").into()
});
static ROOT: LazyLock<PathBuf> = LazyLock::new(|| {
    var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR set").into()
});

fn build_default_config() -> Result<(), Box<dyn Error + Send + Sync>> {
    let ver = [5,4]
        .into_iter()
        .filter_map(|n| {
            var(format!("CARGO_FEATURE_V1_{n}"))
                .ok()
                .map(|_| format!("v1_{n}"))
        })
        .next().expect("configuration default version feature set");

    let p = ROOT.join(format!("embed/config/default.{ver}.json5"));
    eprintln!("input: {}", p.display());
    let buf = read_to_string(p)?;
    let cfg: Value = from_str(&buf)?;

    let p = OUT_DIR.join("embed_default_config.json");
    eprintln!("output: {}", p.display());
    let out = File::create(p)?;
    to_writer(out, &cfg)?;

    Ok(())
}
