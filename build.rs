fn main() {
    // ft8_lib (FT8/FT4, MIT) et sa couche d'appel, liés statiquement
    let lib = "native/ft8_lib";
    let mut b = cc::Build::new();
    b.include(lib)
        .file("native/ft8wrap.c")
        .file(format!("{lib}/fft/kiss_fft.c"))
        .file(format!("{lib}/fft/kiss_fftr.c"))
        .file(format!("{lib}/common/monitor.c"))
        .std("c11")
        .opt_level(3)
        .define("NDEBUG", None)
        .define("_CRT_SECURE_NO_WARNINGS", None)
        .warnings(false);
    for f in ["constants", "crc", "decode", "encode", "ldpc", "message", "text"] {
        b.file(format!("{lib}/ft8/{f}.c"));
    }
    b.compile("ft8");
    println!("cargo:rerun-if-changed=native");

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
