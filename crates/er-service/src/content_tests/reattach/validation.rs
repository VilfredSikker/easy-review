use er_core::identity::finding_key;
use er_core::validation::ValidationReview;

use super::*;

const VALIDATED_LINE: u64 = 7;

fn write_shifted_validation(er_dir: &Path, id: &str) {
    write_sidecar_json::<ValidationReview>(
        er_dir,
        json!({ "version": 1, "diff_hash": er_core::hash::compute_diff_hash(AFTER),
            "review_created_at": "t0", "created_at": "t1",
            "outcomes": [{ "key": finding_key("src/a.rs", Some(3), None, id), "result": "shifted",
                "file": "src/a.rs", "patch": { "line_start": VALIDATED_LINE } }] }),
    );
}

fn placed_after_validation(content: &str) -> anyhow::Result<(Option<u64>, String, usize)> {
    let mut placed = None;
    with_root(|repo| {
        let handle = actor_over(git(AFTER));
        let key = TabKey::next();
        load(&handle, key, repo)?;
        let er_dir = loaded_bucket(&handle, key)?;
        write_review(
            &er_dir,
            OLD_HEAD,
            vec![finding_row("general", OLD_LINE, content)],
        );
        write_shifted_validation(&er_dir, "general");

        handle.send_and_wait_with(refresh(key), WAIT)?;

        let ai = wire_of(&*content_of(&handle.view(), key)?);
        let f = ai
            .findings
            .iter()
            .find(|f| f.id == "general")
            .ok_or_else(|| anyhow::anyhow!("the validated row is not projected"))?;
        placed = Some((f.line, f.place.clone(), ai.detached.len()));
        Ok(())
    })?;
    placed.ok_or_else(|| anyhow::anyhow!("the test body did not run"))
}

#[test]
fn a_shifted_row_stays_on_the_validated_line_when_its_old_text_is_elsewhere() -> anyhow::Result<()>
{
    assert_eq!(
        placed_after_validation(ANCHORED)?,
        (Some(VALIDATED_LINE), "original".to_string(), 0),
        "the old line text must not pull the row off the line validation named"
    );
    Ok(())
}

#[test]
fn a_shifted_row_whose_old_text_is_gone_is_not_detached() -> anyhow::Result<()> {
    assert_eq!(
        placed_after_validation("edited away")?,
        (Some(VALIDATED_LINE), "original".to_string(), 0)
    );
    Ok(())
}
