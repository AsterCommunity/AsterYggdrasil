fn main() {
    println!("{}\n{}\n{}\n{}", env!("ASTER_BUILD_REVISION"), env!("ASTER_BUILD_DIRTY"), env!("ASTER_BUILD_FEATURES"),
        if include_str!("../frontend-panel/dist/index.html").contains("Frontend Not Built") { "fallback" } else { "real" });
}
