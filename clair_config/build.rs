//! Build script.
//!
//! This builds and links the config wrapper at `go/`.

use std::{
    env,
    error::Error,
    fs::File,
    io::BufReader,
    path::{Path, PathBuf},
    process::Command,
    time::{Duration, SystemTime},
};

use jsonschema::{Retrieve, Uri};
use serde_json::{Value, to_writer};

fn main() {
    build_go().expect("build go package");
    build_jsonschema().expect("build jsonschema");
}

fn build_go() -> Result<(), Box<dyn Error + Send + Sync>> {
    // The generated header is created after the stdout capture file, and so will _always_ mark
    // this crate as needing to be rebuilt. Capturing the start time means the script can back-date
    // the mtime after successfully running.
    let start = SystemTime::now();
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let src_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let go_src = src_dir.join("go");

    for f in &["go.sum", "main.go"] {
        println!("cargo:rerun-if-changed={}", go_src.join(f).display(),);
    }
    println!("cargo:rustc-link-lib=static=config");
    println!("cargo:rustc-link-search=native={}", out_dir.display());

    let mut cmd = Command::new("go");
    cmd.current_dir(&go_src)
        .envs([
            ("GOOS", env::var("CARGO_CFG_TARGET_OS")?),
            (
                "GOARCH",
                map_platform(env::var("CARGO_CFG_TARGET_ARCH")?).into(),
            ),
        ])
        .args([
            "build",
            "-ldflags=-s -w",
            "-trimpath",
            "-buildmode=c-archive",
            &format!("-o={}", out_dir.join("libconfig.a").to_string_lossy()),
            ".",
        ]);
    cmd.status().inspect_err(|e| eprintln!("{e}"))?;

    let header = out_dir.join("libconfig.h");
    let cb = Box::new(bindgen::CargoCallbacks::new());
    let bindings = bindgen::Builder::default()
        .header(header.to_string_lossy())
        .parse_callbacks(cb)
        .generate()?;
    bindings.write_to_file(out_dir.join("bindings.rs"))?;

    let t = start
        .checked_sub(Duration::from_secs(1))
        .ok_or("unable to set time to before build.rs start")?;
    let f = File::open(&header)?;
    f.set_modified(t)?;

    Ok(())
}

fn build_jsonschema() -> Result<(), Box<dyn Error + Send + Sync>> {
    let dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?).join("schema");
    let schema = load_json(dir.join("config.json"))?;

    let b = jsonschema::options()
        .with_retriever(Loader::new(dir))
        .bundle(&schema)?;
    let out_path = PathBuf::from(env::var("OUT_DIR")?).join("schema.json");
    let out_file = File::create(out_path)?;

    to_writer(out_file, &b)?;
    Ok(())
}

fn map_platform<S: AsRef<str>>(p: S) -> &'static str {
    match p.as_ref() {
        "aarch64" => "arm64",
        "powerpc64" => "ppc64",
        "x86" => "386",
        "x86_64" => "amd64",
        _ => panic!("unhandled platform: {}", p.as_ref()),
    }
}

/// Load a file, then emit a "rerun" directive for the file.
fn load_json<P: AsRef<Path>>(p: P) -> Result<Value, Box<dyn Error + Send + Sync>> {
    let f = File::open(p.as_ref())?;
    let r = BufReader::new(f);
    let v = serde_json::from_reader(r)?;
    println!("cargo:rerun-if-changed={}", p.as_ref().display());
    Ok(v)
}

/// Hook for `jsonschema` to load files from the local schema directory.
struct Loader {
    root: PathBuf,
}

impl Loader {
    fn new<P: Into<PathBuf>>(p: P) -> Self {
        Loader { root: p.into() }
    }
}

impl Retrieve for Loader {
    fn retrieve(&self, uri: &Uri<String>) -> Result<Value, Box<dyn Error + Send + Sync>> {
        static PREFIX: &str = "https://clairproject.org/schema/config/v1/";
        let s = uri.as_str();
        let p = s
            .strip_prefix(PREFIX)
            .ok_or_else(|| format!("unexpected URI: {uri}"))
            .map(|n| self.root.join(n))?;
        load_json(p)
    }
}
