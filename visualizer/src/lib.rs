mod app;
mod collector;
mod domain;
mod graph;
mod reducer;
mod rpc;

pub use app::VisualizerApp;
pub use domain::*;
pub use reducer::NetworkState;

#[cfg(not(target_arch = "wasm32"))]
pub fn run_native() {
    let options = eframe::NativeOptions::default();
    let result = eframe::run_native(
        "Besu QBFT Visualizer",
        options,
        Box::new(|cc| Ok(Box::new(VisualizerApp::new(cc)))),
    );
    if let Err(error) = result {
        eprintln!("failed to start visualizer: {error}");
    }
}

#[cfg(target_arch = "wasm32")]
pub fn run_web() {
    use wasm_bindgen::{JsCast, JsValue};

    console_error_panic_hook::set_once();
    tracing_wasm::set_as_global_default();
    wasm_bindgen_futures::spawn_local(async {
        let result = async {
            let window = web_sys::window()
                .ok_or_else(|| JsValue::from_str("Besu visualizer requires a browser Window"))?;
            let document = window.document().ok_or_else(|| {
                JsValue::from_str("Besu visualizer could not access the browser Document")
            })?;
            let element = document
                .get_element_by_id("besu-visualizer")
                .ok_or_else(|| {
                    JsValue::from_str("Besu visualizer canvas #besu-visualizer was not found")
                })?;
            let canvas = element
                .dyn_into::<web_sys::HtmlCanvasElement>()
                .map_err(|_| JsValue::from_str("Element #besu-visualizer is not an HTML canvas"))?;

            eframe::WebRunner::new()
                .start(
                    canvas,
                    eframe::WebOptions::default(),
                    Box::new(|cc| Ok(Box::new(VisualizerApp::new(cc)))),
                )
                .await
        }
        .await;

        if let Err(error) = result {
            web_sys::console::error_2(
                &JsValue::from_str("Failed to start Besu visualizer:"),
                &error,
            );
        }
    });
}

pub use collector::{CollectorClient, parse_snapshot, parse_stream_message};
