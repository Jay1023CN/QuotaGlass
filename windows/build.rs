/// What this version changed. The whole history would only make the program larger.
fn own_changes() {
    println!("cargo:rerun-if-changed=../CHANGELOG.md");
    let version = std::env::var("CARGO_PKG_VERSION").unwrap();
    let mut numbers = version.split('.');
    let (year, day, serial) = (numbers.next().unwrap(), numbers.next().unwrap(), numbers.next().unwrap());
    let heading = format!("## {year}.{day:0>4}.{serial}");
    let all = std::fs::read_to_string("../CHANGELOG.md").expect("no CHANGELOG.md");
    let is_own = |line: &str| line.strip_prefix(&heading).is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_digit()));
    let mut own = String::new();
    for line in all.split_inclusive('\n') {
        if line.starts_with("## ") && !own.is_empty() {
            break;
        }
        if !own.is_empty() || is_own(line) {
            own.push_str(line);
        }
    }
    let to = std::path::Path::new(&std::env::var("OUT_DIR").unwrap()).join("changes.md");
    std::fs::write(to, own).expect("could not write the changes");
}

fn main() {
    own_changes();
    // The C library is part of Windows 10 and 11. Only the compiler's own small runtime has to come along.
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rustc-link-arg-bins=/NODEFAULTLIB:libucrt.lib");
        println!("cargo:rustc-link-arg-bins=/DEFAULTLIB:ucrt.lib");
    }
    println!("cargo:rerun-if-changed=icons/app.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("icons/app.ico").set("FileDescription", "QuotaGlass").set("ProductName", "QuotaGlass");
        resource.compile().expect("could not add the icon");
    }
}
