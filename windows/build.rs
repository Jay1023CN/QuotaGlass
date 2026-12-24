fn main() {
    println!("cargo:rerun-if-changed=icons/app.ico");
    if std::env::var("CARGO_CFG_WINDOWS").is_ok() {
        let mut resource = winresource::WindowsResource::new();
        resource.set_icon("icons/app.ico").set("FileDescription", "QuotaGlass").set("ProductName", "QuotaGlass");
        resource.compile().expect("could not add the icon");
    }
}
