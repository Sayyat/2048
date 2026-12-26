use std::io::{self, BufRead};
fn main() {
    for line in io::stdin().lock().lines() {
        match line {
            Ok(line) => match snake2048_core::protocol::solve_json(&line) {
                Ok(reply) => println!("{reply}"),
                Err(error) => println!("{}", serde_json::json!({"error":error})),
            },
            Err(_) => break,
        }
    }
}
