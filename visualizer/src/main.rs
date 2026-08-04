fn main() {
    #[cfg(not(target_arch = "wasm32"))]
    besu_visualizer::run_native();

    #[cfg(target_arch = "wasm32")]
    besu_visualizer::run_web();
}
