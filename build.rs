fn main() {
    println!("cargo:rerun-if-changed=swaga.ico");
    winresource::WindowsResource::new()
        .set_icon("swaga.ico")
        .compile()
        .unwrap();
}
