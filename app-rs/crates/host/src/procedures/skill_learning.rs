//! `skillLearning.*`: how agents learn skills from their chats (phase 19 step 11), and the owner's
//! yes to one that a review offered. The review itself is `memory::learning`.

use serde_json::json;

use super::agent_profiles::{self, Outcome};
use super::{Answer, Caller, Ctx};
use crate::memory::learning;
use crate::trpc::Call;

fn refused(text: String) -> Outcome {
    Outcome::Refused("CONFLICT", text)
}

pub async fn mode(ctx: Ctx, call: Call, write: bool) -> Answer {
    let Some(home) = ctx.app_home().filter(|_| !ctx.paths_not_unicode) else {
        return Answer::Original;
    };
    let chosen = if write {
        let input = super::input::object(&call);
        let mode = input.as_ref().and_then(|input| input.get("mode")?.as_str());
        match mode.and_then(learning::known_mode) {
            Some(mode) => Some(mode),
            None => return Answer::Original,
        }
    } else {
        None
    };
    let done = tokio::task::spawn_blocking(move || {
        let home = std::path::Path::new(&home);
        if let Some(chosen) = chosen
            && let Err(error) = learning::set_mode(home, chosen)
        {
            return refused(format!("The choice could not be saved: {error}"));
        }
        Outcome::Value(json!({"mode": learning::mode(home)}))
    })
    .await;
    agent_profiles::answer(done.ok(), &call.path)
}

pub async fn save(call: Call, caller: Caller) -> Answer {
    let input = super::input::object(&call);
    let text = |key: &str| Some(input.as_ref()?.get(key)?.as_str()?.to_owned());
    let (Some(session), Some(item), Some(native)) =
        (text("sessionId"), text("itemId"), caller.native)
    else {
        return Answer::Original;
    };
    // A caller that leaves must not leave a saved skill without its notice.
    let saved = tokio::spawn(async move { native.save_skill(&session, &item).await }).await;
    let outcome = match saved {
        Ok(Ok(skill)) => Outcome::Value(skill),
        Ok(Err(error)) => refused(format!("{error:#}")),
        Err(error) => refused(error.to_string()),
    };
    agent_profiles::answer(Some(outcome), &call.path)
}
