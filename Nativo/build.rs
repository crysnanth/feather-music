fn main() {
    let style = slint_build::CompilerConfiguration::new().with_style("fluent-dark".into());
    slint_build::compile_with_config("ui/feather.slint", style).unwrap();
    if std::env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu" {
        println!("cargo:rerun-if-changed=../Feather/feather.ico");
        println!("cargo:rerun-if-changed=../Feather/feather.rc");
        let obj = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.o");
        assert!(
            std::process::Command::new("x86_64-w64-mingw32-windres")
                // O ícone é compartilhado com o cliente atual.
                .current_dir("../Feather")
                .arg(format!(
                    "-DVERSAO={}",
                    std::env::var("CARGO_PKG_VERSION")
                        .unwrap()
                        .replace('.', ",")
                ))
                .args(["-i", "feather.rc", "-O", "coff", "-o"])
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-arg={}", obj.display());
    }
}
