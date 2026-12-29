use std::path::{Path, PathBuf};
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=assets/app.ico");
    println!("cargo:rerun-if-env-changed=RC");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows")
        || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc")
    {
        return;
    }
    let Some(rc) = find_rc() else {
        println!("cargo:warning=rc.exe not found; RustySteam.exe gets no embedded icon");
        return;
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set by Cargo"));
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("app.ico");
    let script = out.join("app-icon.rc");
    let resource = out.join("app-icon.res");
    let text = format!("1 ICON \"{}\"\n", icon.display());
    if std::fs::write(&script, text).is_err() {
        println!("cargo:warning=could not write app-icon.rc");
        return;
    }
    match Command::new(&rc).arg("/nologo").arg("/fo").arg(&resource).arg(&script).status() {
        Ok(status) if status.success() => println!("cargo:rustc-link-arg={}", resource.display()),
        _ => println!("cargo:warning=rc.exe could not compile the application icon"),
    }
}

fn find_rc() -> Option<PathBuf> {
    if let Some(path) = std::env::var_os("RC").map(PathBuf::from) {
        if path.is_file() {
            return Some(path);
        }
    }
    if let Ok(output) = Command::new("rc.exe").arg("/?").output() {
        if output.status.success() || !output.stdout.is_empty() || !output.stderr.is_empty() {
            return Some(PathBuf::from("rc.exe"));
        }
    }
    let mut candidates: Vec<PathBuf> = Vec::new();
    for var in ["ProgramFiles(x86)", "ProgramFiles"] {
        let Some(dir) = std::env::var_os(var) else {
            continue;
        };
        let root = PathBuf::from(dir).join("Windows Kits").join("10").join("bin");
        let Ok(entries) = std::fs::read_dir(&root) else {
            continue;
        };
        for entry in entries.flatten() {
            let base = entry.path();
            for arch in ["x86", "x64"] {
                let rc = base.join(arch).join("rc.exe");
                if rc.is_file() {
                    candidates.push(rc);
                }
            }
        }
    }
    candidates.sort();
    candidates.pop()
}
