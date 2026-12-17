//! `accountPools.*`: which logins of a provider its chats share, and how (phase 19 step 12). The
//! pick itself is `native_chat::pools`.

use serde_json::Value;

use super::agent_profiles::{self, Outcome};
use super::{Answer, Caller};
use crate::native_chat::Pool;
use crate::trpc::Call;

/// More folders than anyone has.
const MAX_LEFT_OUT: usize = 64;

fn chosen(input: &serde_json::Map<String, Value>) -> Option<(String, Pool)> {
    let provider = input.get("provider")?.as_str()?;
    let spread = match input.get("strategy")?.as_str()? {
        "spread" => true,
        "fillFirst" => false,
        _ => return None,
    };
    let left_out = input
        .get("leftOut")?
        .as_array()
        .filter(|folders| folders.len() <= MAX_LEFT_OUT)?
        .iter()
        .map(|folder| folder.as_str().map(str::to_owned))
        .collect::<Option<Vec<_>>>()?;
    let pool = Pool {
        enabled: input.get("enabled")?.as_bool()?,
        spread,
        left_out,
    };
    matches!(provider, "claude" | "codex").then(|| (provider.to_owned(), pool))
}

pub async fn get(call: Call, caller: Caller) -> Answer {
    let Some(native) = caller.native else {
        return Answer::Original;
    };
    agent_profiles::answer(Some(Outcome::Value(native.pools().await)), &call.path)
}

pub async fn set(call: Call, caller: Caller) -> Answer {
    let input = super::input::object(&call);
    let (Some((provider, pool)), Some(native)) = (input.as_ref().and_then(chosen), caller.native)
    else {
        return Answer::Original;
    };
    let outcome = match native.set_pool(provider, pool).await {
        Ok(pools) => Outcome::Value(pools),
        Err(error) => Outcome::Refused(
            "CONFLICT",
            format!("The choice could not be saved: {error:#}"),
        ),
    };
    agent_profiles::answer(Some(outcome), &call.path)
}
