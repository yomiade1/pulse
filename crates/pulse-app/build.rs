fn main() {
    // The Tauri context (icons, CSP, embedded frontend) exists only for the Windows app; other targets build a
    // stub that runs the portable unit tests.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        tauri_build::build();
    }
}
