fn main() {
    println!("cargo:rerun-if-changed=assets/aero.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        if let Err(error) = winresource::WindowsResource::new()
            .set_icon("assets/aero.ico")
            .compile()
        {
            println!("cargo:warning=could not embed the Aero icon: {error}");
        }
    }
}
