//! Scoreboard objective display auto-update against vanilla ScoreAccess.set.
use pumpkin_core::world::scoreboard::{NoTarget, Scoreboard, ScoreboardObjective};
use pumpkin_protocol::java::client::play::RenderType;
use pumpkin_util::text::TextComponent;
use std::io::Write;

const OBJECTIVE: &str = "objective";
const HOLDER: &str = "holder";

fn snapshot(scoreboard: &Scoreboard) -> String {
    let score = scoreboard
        .get_score(HOLDER, OBJECTIVE)
        .expect("the scoreboard probe always creates a score");
    let display = score.display_name.clone().map(TextComponent::get_text);
    let display = serde_json::to_string(&display).expect("serialize score display");
    let auto = scoreboard
        .get_objective(OBJECTIVE)
        .expect("the scoreboard probe always creates an objective")
        .display_auto_update;
    format!(
        "{{\"value\":{},\"display\":{display},\"auto\":{auto}}}",
        score.value.0
    )
}

pub fn run(corpus: &str, out: &mut impl Write) {
    for line in corpus.lines().filter(|line| !line.trim().is_empty()) {
        let tokens: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(tokens.len() % 2, 0, "scoreboard sequence requires operation/value pairs");

        let mut scoreboard = Scoreboard::new();
        scoreboard.add_objective(
            &NoTarget,
            ScoreboardObjective::new(
                OBJECTIVE,
                TextComponent::text("Objective"),
                RenderType::Integer,
                None,
                "dummy",
            ),
        );
        // Vanilla creates the ScoreAccess before this sequence. The objective's default is false,
        // so creating the matching zero score must not attach the holder's current display name.
        scoreboard.set_score_value_with_display_name(
            &NoTarget,
            HOLDER,
            OBJECTIVE,
            0,
            None,
        );
        let mut holder_display_name: Option<TextComponent> = None;
        let mut snapshots = Vec::with_capacity(tokens.len() / 2);

        for pair in tokens.chunks_exact(2) {
            let operation = pair[0];
            let value = pair[1];
            match operation {
                "auto" => {
                    let mut objective = scoreboard.get_objective(OBJECTIVE).unwrap().clone();
                    objective.display_auto_update = value.parse().expect("auto bool");
                    scoreboard.update_objective(&NoTarget, objective);
                }
                "holder" => {
                    holder_display_name = if value == "-" {
                        None
                    } else {
                        Some(TextComponent::text(value.to_string()))
                    };
                }
                "set" => scoreboard.set_score_value_with_display_name(
                    &NoTarget,
                    HOLDER,
                    OBJECTIVE,
                    value.parse().expect("score value"),
                    holder_display_name.clone(),
                ),
                "add" => {
                    scoreboard.add_score_with_display_name(
                        &NoTarget,
                        HOLDER,
                        OBJECTIVE,
                        value.parse().expect("score delta"),
                        holder_display_name.clone(),
                    );
                }
                "display" => {
                    let mut score = scoreboard.get_score(HOLDER, OBJECTIVE).unwrap().clone();
                    score.display_name = if value == "-" {
                        None
                    } else {
                        Some(TextComponent::text(value.to_string()))
                    };
                    scoreboard.update_score(&NoTarget, score);
                }
                "read" => {
                    let _ = scoreboard.get_score_value(HOLDER, OBJECTIVE);
                }
                _ => panic!("unknown scoreboard operation {operation}"),
            }
            snapshots.push(snapshot(&scoreboard));
        }
        writeln!(out, "{}", snapshots.join(";")).unwrap();
    }
}
