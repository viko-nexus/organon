//! Turns the role agents of earlier versions (phase 4, D-20) into agents, once (phase 20 step 6a,
//! D-98). A role was a `claude --agent <key>` row under a provider in `host_agent_configs`, with its
//! text in `<claude>/agents/<key>.md` and its permission rules in
//! `<claude>/roles/<key>.settings.json`. Its agent gets both; the rows go. The files and the
//! `host_roles` table stay, so `claude --agent <key>` still runs by hand.

use std::path::Path;

use anyhow::{Context, Result, ensure};
use rusqlite::{Connection, TransactionBehavior};
use serde_json::{Map, Value, json};

use super::agent_profiles::{self, DEFAULT_ID, Outcome};

const SKILLS_MARKS: [&str; 2] = ["<!-- organon:skills -->", "<!-- /organon:skills -->"];

/// Moves every role that has rows. One whose files cannot be read keeps its rows, which nothing
/// lists any more, and is tried again at the next start: it must not become an agent without its
/// rules. Returns how many moved.
pub fn adopt(db: &Path, claude: &Path) -> Result<usize> {
    let mut conn = crate::db::open_read_write(db)?;
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    // A role's provider is the first one it ran on.
    let roles: Vec<(String, String, String)> = tx
        .prepare(
            "select r.key, r.label, (select c.parent_id from host_agent_configs c
                 where c.role_key = r.key and c.parent_id is not null
                 order by c.display_order limit 1) as provider
             from host_roles r where provider is not null order by r.display_order",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    // Two roles may share a name: one must not be taken for the agent just made from the other.
    let agents = agent_profiles::list_all(&tx)?;
    let mut moved = 0;
    for (key, label, provider) in &roles {
        let saved = match role(claude, key) {
            Ok(fields) => save(&tx, &agents, label, provider, fields),
            Err(error) => Err(error),
        };
        if let Err(error) = saved {
            eprintln!("[front-door] role {key} was not made an agent: {error:#}");
            continue;
        }
        tx.execute(
            "delete from host_agent_configs where role_key = ?1 and parent_id is not null",
            [key],
        )?;
        moved += 1;
    }
    tx.commit()?;
    Ok(moved)
}

/// The instructions and rules in a role's files, as agent fields.
fn role(claude: &Path, key: &str) -> Result<Map<String, Value>> {
    ensure!(!key.contains(['/', '\\']), "Not a role name");
    let file = claude.join("agents").join(format!("{key}.md"));
    let text =
        std::fs::read_to_string(&file).with_context(|| format!("Could not read {file:?}"))?;
    let file = claude.join("roles").join(format!("{key}.settings.json"));
    let settings =
        std::fs::read_to_string(&file).with_context(|| format!("Could not read {file:?}"))?;
    let settings: Value =
        serde_json::from_str(&settings).with_context(|| format!("Could not read {file:?}"))?;
    let list = |name: &str| match &settings["permissions"][name] {
        Value::Null => json!([]),
        list => list.clone(),
    };
    let fields = json!({
        "instructions": body(&text),
        "rules": { "ask": list("ask"), "deny": list("deny") },
    });
    fields
        .as_object()
        .and_then(agent_profiles::fields)
        .context("Its text or rules do not fit an agent")
}

/// An agent file without its frontmatter and the marks around its skills.
fn body(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let body = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(text.as_str(), |(_, body)| body);
    let lines: Vec<&str> = body
        .lines()
        .filter(|line| !SKILLS_MARKS.contains(line))
        .collect();
    lines.join("\n").trim().to_owned()
}

/// Gives the agent that has the role's name or title what it lacks, or makes one.
fn save(
    conn: &Connection,
    listed: &Value,
    label: &str,
    provider: &str,
    mut fields: Map<String, Value>,
) -> Result<()> {
    let now = super::agent_configs::now_ms();
    let named = |agent: &&Value, key: &str| {
        agent["id"] != DEFAULT_ID
            && agent[key]
                .as_str()
                .is_some_and(|name| name.trim().to_lowercase() == label.trim().to_lowercase())
    };
    let agents = listed["agents"].as_array().map_or(&[][..], Vec::as_slice);
    let own = agents
        .iter()
        .find(|agent| named(agent, "name"))
        .or_else(|| agents.iter().find(|agent| named(agent, "title")));
    let outcome = match own {
        Some(agent) => {
            fields.retain(|key, _| match &agent[key.as_str()] {
                Value::Null => true,
                Value::String(text) => text.is_empty(),
                _ => false,
            });
            let id = agent["id"].as_str().unwrap_or_default();
            agent_profiles::update(conn, id, fields, now)?
        }
        None => {
            fields.insert("name".into(), json!(label));
            fields.insert("provider".into(), json!(provider));
            agent_profiles::create(conn, fields, now)?
        }
    };
    match outcome {
        Outcome::Value(_) => Ok(()),
        Outcome::Refused(_, message) => anyhow::bail!(message),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roles_become_agents_once_and_keep_what_the_owner_wrote() {
        let dir = tempfile::tempdir().expect("dir");
        let db = dir.path().join("host.db");
        let conn = Connection::open(&db).expect("open");
        conn.execute_batch(concat!(
            include_str!("../../../../../app/packages/host-service/drizzle/0044_add_agent_profiles.sql"),
            "create table host_roles (key text primary key, label text, display_order integer);
             create table host_agent_configs (id text, parent_id text, role_key text, display_order integer);
             insert into host_roles values ('analyst','Business Analyst',0), ('product','Product',1),
                 ('deployer','Deployer',2), ('tester','Tester',3), ('unused','Unused',4),
                 ('twin','Deployer',5);
             insert into host_agent_configs values ('claude',null,null,0), ('router',null,null,1),
                 ('a','claude','analyst',2), ('p','claude','product',3), ('t','claude','tester',4),
                 ('d2','router','deployer',6), ('d1','claude','deployer',5),
                 ('w','claude','twin',7);",
        ))
        .expect("tables");
        let agent = |name: &str, more: Value| {
            let mut fields = more.as_object().expect("object").clone();
            fields.insert("name".into(), json!(name));
            agent_profiles::create(&conn, fields, 1).expect("agent");
        };
        agent("Business", json!({ "title": "business analyst" }));
        agent(
            "Product",
            json!({ "instructions": "Mine.", "model": "opus" }),
        );

        let claude = dir.path().join("claude");
        std::fs::create_dir_all(claude.join("agents")).expect("agents");
        std::fs::create_dir_all(claude.join("roles")).expect("roles");
        for key in ["analyst", "product", "deployer", "tester", "twin"] {
            std::fs::write(
                claude.join(format!("agents/{key}.md")),
                format!("---\nname: {key}\n---\n\nYou are {key}.\n\n<!-- organon:skills -->\n## Skills\n<!-- /organon:skills -->\n"),
            )
            .expect("text");
            if key != "tester" {
                std::fs::write(
                    claude.join(format!("roles/{key}.settings.json")),
                    r#"{"permissions":{"ask":["Bash(gh pr merge *)"]}}"#,
                )
                .expect("rules");
            }
        }

        assert_eq!(adopt(&db, &claude).expect("adopt"), 4);
        let listed = agent_profiles::list_all(&conn).expect("list");
        let found = |name: &str| {
            listed["agents"]
                .as_array()
                .and_then(|agents| agents.iter().find(|a| a["name"] == name))
                .cloned()
                .unwrap_or_default()
        };
        let rules = json!({ "ask": ["Bash(gh pr merge *)"], "deny": [] });
        assert_eq!(
            found("Business")["instructions"],
            "You are analyst.\n\n## Skills"
        );
        assert_eq!(found("Business")["rules"], rules);
        assert_eq!(found("Product")["instructions"], "Mine.");
        assert_eq!(
            (&found("Product")["rules"], &found("Product")["model"]),
            (&rules, &json!("opus"))
        );
        assert_eq!(
            (&found("Deployer")["provider"], &found("Deployer")["rules"]),
            (&json!("claude"), &rules)
        );
        // Two roles of one name are two agents.
        let agents = listed["agents"].as_array().expect("agents");
        assert!(
            agents
                .iter()
                .any(|a| a["instructions"] == "You are twin.\n\n## Skills")
        );
        // Its rules are missing, so it waits with its row.
        assert_eq!(found("Tester"), Value::Null);
        let left: String = conn
            .query_row("select group_concat(id) from host_agent_configs", [], |r| {
                r.get(0)
            })
            .expect("rows");
        assert_eq!(left, "claude,router,t");
        assert_eq!(adopt(&db, &claude).expect("again"), 0);
    }
}
