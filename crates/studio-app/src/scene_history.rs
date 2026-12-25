//! Scene revisions are scoped to the same live editor ticket as saves.
//! No scene, source settings, local paths or account details leave this IPC.
use super::*;
use sha2::{Digest, Sha256};

// UI numbers round-trip through a JavaScript double. A bare "1" is
// equivalent to "1.0", but large exact integers must never alias.
fn same_view(before: &Value, after: &Value) -> bool {
    match (before, after) {
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len()
                && x.iter()
                    .all(|(k, v)| y.get(k).is_some_and(|o| same_view(v, o)))
        }
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(u, v)| same_view(u, v))
        }
        (Value::Number(x), Value::Number(y)) if x.is_f64() || y.is_f64() => {
            x == y
                || x.as_f64()
                    .zip(y.as_f64())
                    .is_some_and(|(u, v)| u == v && u.abs() < 9007199254740992.)
        }
        _ => before == after,
    }
}
impl Inner {
    pub(super) fn scene_history_request(
        &mut self,
        action: &str,
        args: Value,
    ) -> StudioResult<Value> {
        let scene = args["scene"].as_str().unwrap_or_default();
        let key = args["key"].as_str().unwrap_or_default();
        let c = &mut self.server.controller;
        if action == "removed_scenes" {
            return Ok(c.removed_scenes());
        }
        if action == "review_scene" {
            let expected: SceneInfo = serde_json::from_value(args["expected"].clone())
                .map_err(|_| "Reload the selected scene and try again.")?;
            let review = c.review_scene_removal(scene).map_err(|e| e.to_string())?;
            if !same_view(&redact(review["scene"].clone()), &json!(expected)) {
                return Err("The composition changed. Review the scene before removing it.".into());
            }
            let content = serde_json::to_vec(&[&review["scene"], &review["meta"]])
                .map_err(|e| e.to_string())?;
            let digest = format!("{:x}", Sha256::digest(content));
            return Ok(
                json!({"scene":scene,"key":review["key"],"digest":digest,"name":expected.name,"layers":expected.items.len()}),
            );
        }
        let program = c
            .program_id()
            .ok_or("Select Program before changing the scene list.")?
            .to_owned();
        let result = match action {
            "remove_scene" => {
                let status = self
                    .layer_motion
                    .request(c, json!({"action":"status"}))
                    .map_err(|e| e.to_string())?;
                if status["active"] == true && status["scene"] == scene {
                    return Err("Stop this scene’s motion preview first.".into());
                }
                if let Backend::Native(b) = c.backend() {
                    if c.scenes()
                        .iter()
                        .find(|s| s.id == scene)
                        .is_some_and(|s| b.isolated_scene_in_use(s))
                    {
                        return Err("Finish the separate recording for this scene first.".into());
                    }
                }
                if self.design_view.as_ref().is_some_and(|v| v.owner == scene) {
                    self.design_view.take();
                }
                // Release preview views before the backend checks for
                // active output references. Program is never detached.
                self.board_view.take();
                self.camera_wall.take();
                self.scene_preview.take();
                c.remove_reviewed_scene(scene, key)
                    .map_err(|e| e.to_string())?
            }
            "restore_scene" => {
                let restored = c.restore_removed_scene(key).map_err(|e| e.to_string())?;
                json!({"scene":restored.id,"name":restored.name,"layers":restored.items.len()})
            }
            _ => return Err("Choose a scene history command.".into()),
        };
        // Removing an earlier scene shifts the Program index. Recompute
        // from its stable ID without requesting another transition.
        if let Some(index) = c.scenes().iter().position(|s| s.id == program) {
            self.active = index;
        }
        Ok(result)
    }
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    #[test]
    fn numeric_equivalence_retains_sensitive_differences() {
        assert!(same_view(
            &json!([{"a":1.0,"z":-0.0}]),
            &json!([{"a":1,"z":0}])
        ));
        assert!(!same_view(&json!({"a":0}), &json!({"b":0.0})));
        assert!(!same_view(
            &json!(9007199254740993u64),
            &json!(9007199254740992.0)
        ));
    }
    #[test]
    fn restoring_a_scene_before_program_keeps_the_same_live_picture_and_blocks_stale_undo() {
        let home = tempfile::tempdir().unwrap();
        let studio = StudioState::mock().unwrap();
        let gateway = Phase6::new(studio.clone(), home.path().into());
        let request = |action: &str, args: Value| gateway.production_request(action, args);
        studio.create_scene("Early".into()).unwrap();
        studio.create_scene("On air".into()).unwrap();
        studio.execute(|i| i.select("On air")).unwrap();
        let scenes = studio.list_scenes().unwrap();
        let prior = scenes["scenes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == "Early")
            .unwrap()
            .clone();
        let check = || {
            let current = studio.list_scenes().unwrap();
            assert_eq!(current["active_scene"], "On air");
            let index = current["active_scene_index"].as_u64().unwrap() as usize;
            assert_eq!(current["scenes"][index]["name"], "On air");
        };
        let mut review = json!({"scene":prior["id"],"expected":prior});
        review["expected"]["name"] = json!("Another");
        assert!(request("review_scene", review.clone()).is_err());
        review["expected"] = prior.clone();
        let remove = || {
            let grant = request("review_scene", review.clone()).unwrap();
            assert!(grant.get("items").is_none());
            let undo = request("remove_scene", grant).unwrap();
            check();
            undo
        };
        let key = remove();
        request("restore_scene", key).unwrap();
        check();
        let stale = remove();
        let next = request("new", json!({})).unwrap();
        assert!(request("restore_scene", stale.clone()).is_err());
        request("activate", json!({"open":next["open"]})).unwrap();
        assert!(request(
            "restore_scene",
            json!({"open":next["open"],"key":stale["key"]})
        )
        .is_err());
        assert_eq!(
            request("removed_scenes", json!({"open":next["open"]})).unwrap(),
            json!([])
        );
    }
}
