pub fn adjusted(score: i32, delta: i32) -> Result<i32, String> {
    score
        .checked_add(delta)
        .ok_or_else(|| "Puls overflow".into())
}
