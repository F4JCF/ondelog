fn main() {
    // Icône de l'exécutable Windows
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/ondelog.ico");
        res.set("ProductName", "OndeLog");
        res.set("FileDescription", "OndeLog - carnet de trafic radioamateur");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icône non intégrée : {e}");
        }
    }
}
