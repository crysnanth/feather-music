fn main() {
    if std::env::var("TARGET").unwrap() == "x86_64-pc-windows-gnu" {
        println!("cargo:rerun-if-changed=../Feather/feather.ico");
        println!("cargo:rerun-if-changed=../Feather/feather.rc");
        let obj = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap()).join("icon.o");
        assert!(
            std::process::Command::new("x86_64-w64-mingw32-windres")
                // O ícone é compartilhado com o cliente Spotify.
                .current_dir("../Feather")
                .args(["-i", "feather.rc", "-O", "coff", "-o"])
                .arg(&obj)
                .status()
                .unwrap()
                .success()
        );
        println!("cargo:rustc-link-arg={}", obj.display());
    }
}
