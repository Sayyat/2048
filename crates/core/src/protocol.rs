//! Values-based JSON advisor for the single Apex strategy.
use crate::{Board, apex};
use serde::Deserialize;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    tiles: [u32; 16],
    #[serde(default = "depth")]
    depth: u8,
    #[serde(default = "width")]
    beam_width: usize,
}
fn depth() -> u8 {
    6
}
fn width() -> usize {
    128
}
pub fn solve_json(input: &str) -> Result<String, String> {
    let r: Request = serde_json::from_str(input).map_err(|e| e.to_string())?;
    if !(1..=12).contains(&r.depth) || !(1..=512).contains(&r.beam_width) {
        return Err("depth must be 1..12; beam_width must be 1..512".into());
    }
    let board = Board::from_values(r.tiles).map_err(str::to_string)?;
    let choice = apex::plan(board, r.beam_width, usize::from(r.depth));
    Ok(serde_json::json!({"strategy":"apex","action":choice.map_or("STOP",|c|c.direction.name()),"depth":r.depth,"beam_width":r.beam_width,"wanted":choice.map(|c|serde_json::json!({"cell":c.cell,"row":c.cell/4+1,"column":c.cell%4+1,"tile":1u32<<c.exponent}))}).to_string())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rejects_bad_input() {
        assert!(solve_json("{}").is_err());
        assert!(solve_json(r#"{"tiles":[3,0,0,0,0,0,0,0,0,0,0,0,0,0,0,0]}"#).is_err());
        assert!(
            solve_json(r#"{"tiles":[0,0,0,0,0,0,0,0,0,0,0,0,2,2,4,8],"beam_width":0}"#).is_err()
        );
    }
    #[test]
    fn advisor_is_apex_and_can_explain_the_requested_spawn() {
        let v: serde_json::Value = serde_json::from_str(
            &solve_json(r#"{"tiles":[0,0,0,0,0,0,0,0,0,0,0,0,0,2,2,0]}"#).unwrap(),
        )
        .unwrap();
        assert_eq!(v["strategy"], "apex");
        assert_eq!(v["depth"], 6);
        assert_eq!(v["beam_width"], 128);
        assert_eq!(v["wanted"]["tile"], 4);
    }
}
