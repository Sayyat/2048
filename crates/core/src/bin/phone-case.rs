//! Cold-entry latency cases from the phone journal. No phone gestures or RNG access.
use snake2048_core::{Board, apex};
fn main() {
    let args: Vec<_> = std::env::args().collect();
    let values: [u32; 16] =
        serde_json::from_reader(std::fs::File::open(&args[1]).unwrap()).unwrap();
    let board = Board::from_values(values).unwrap();
    let mut controller = apex::Controller::until_game_over();
    let start = std::time::Instant::now();
    let action = controller.decide(board, false, true);
    let seconds = start.elapsed().as_secs_f64();
    #[cfg(feature = "solver-profile")]
    let profile = apex::profiling::report();
    #[cfg(not(feature = "solver-profile"))]
    let profile = serde_json::Value::Null;
    let result = serde_json::json!({"values":values,"action":format!("{action:?}"),
        "controller":format!("{controller:?}"),"seconds":seconds,"profile":profile});
    std::fs::write(&args[2], serde_json::to_vec_pretty(&result).unwrap()).unwrap();
    println!("{seconds:.6}");
}
