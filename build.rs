fn main() {
    println!("cargo:rerun-if-changed=Timer.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("Timer.ico");
        res.set("ProductName", "TimerVisual");
        res.set("FileDescription", "Timer visual");
        if let Err(e) = res.compile() {
            println!("cargo:warning=Falha ao embutir o ícone: {e}");
        }
    }
}
