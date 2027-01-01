//! Which organization a command acts on (`lib/resolve-org.ts`).

use organon_host_client::CliError;
use serde_json::Value;

use crate::Failure;
use crate::context::Context;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Org {
    pub id: String,
    pub name: String,
    pub slug: String,
}

impl Org {
    fn from_value(value: &Value) -> Self {
        let field = |key: &str| {
            value
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        Self {
            id: field("id"),
            name: field("name"),
            slug: field("slug"),
        }
    }

    fn label(&self) -> String {
        format!("{} ({})", self.name, self.slug)
    }
}

/// `resolveOrganization`: never guesses when it is ambiguous.
pub fn resolve(orgs: &[Org], option: Option<&str>, active: Option<&str>) -> Result<Org, CliError> {
    let available = || {
        format!(
            "Available: {}",
            orgs.iter().map(Org::label).collect::<Vec<_>>().join(", ")
        )
    };
    let [first, ..] = orgs else {
        return Err(CliError::new(
            "No organizations",
            Some("Check the Organon app is running"),
        ));
    };
    if let Some(needle) = option.filter(|o| !o.is_empty()) {
        let needle = needle.trim().to_lowercase();
        return orgs
            .iter()
            .find(|o| {
                [&o.id, &o.slug, &o.name]
                    .iter()
                    .any(|v| v.to_lowercase() == needle)
            })
            .cloned()
            .ok_or_else(|| {
                CliError::new(
                    format!("No organization matches \"{}\"", option.unwrap_or_default()),
                    Some(&available()),
                )
            });
    }
    if orgs.len() == 1 {
        return Ok(first.clone());
    }
    if let Some(found) = active.and_then(|id| orgs.iter().find(|o| o.id == id)) {
        return Ok(found.clone());
    }
    // shortcut: no interactive picker on a terminal; the local API serves one organization.
    Err(CliError::new(
        "Multiple organizations — pass --org <id|slug|name>",
        Some(&available()),
    ))
}

/// `user.myOrganizations` from the API.
pub async fn memberships(ctx: &Context) -> Result<Vec<Org>, Failure> {
    let answer = ctx.api.query("user.myOrganizations", None, None).await?;
    Ok(answer
        .as_ref()
        .and_then(Value::as_array)
        .map(|orgs| orgs.iter().map(Org::from_value).collect())
        .unwrap_or_default())
}

/// `resolveOrganizationFromContext`: defaults to the stored active organization.
pub async fn from_context(ctx: &Context, option: Option<&str>) -> Result<Org, Failure> {
    let orgs = memberships(ctx).await?;
    Ok(resolve(&orgs, option, ctx.organization_id.as_deref())?)
}

/// `user.myOrganization`: the active one, `None` when there is none.
pub async fn active(ctx: &Context) -> Result<Option<Org>, Failure> {
    let answer = ctx.api.query("user.myOrganization", None, None).await?;
    Ok(answer
        .filter(Value::is_object)
        .map(|org| Org::from_value(&org)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn org(id: &str) -> Org {
        Org {
            id: id.into(),
            name: format!("Name {id}"),
            slug: format!("slug-{id}"),
        }
    }

    #[test]
    fn picks_by_option_single_or_active_and_refuses_to_guess() {
        let two = [org("a"), org("b")];
        assert_eq!(resolve(&two, Some(" SLUG-B "), None).unwrap().id, "b");
        assert_eq!(resolve(&two[..1], None, None).unwrap().id, "a");
        assert_eq!(resolve(&two, None, Some("b")).unwrap().id, "b");
        let error = resolve(&two, None, None).unwrap_err();
        assert_eq!(
            error.message,
            "Multiple organizations — pass --org <id|slug|name>"
        );
        assert_eq!(
            error.hint.as_deref(),
            Some("Available: Name a (slug-a), Name b (slug-b)")
        );
        assert_eq!(
            resolve(&two, Some("zz"), None).unwrap_err().message,
            "No organization matches \"zz\""
        );
        assert_eq!(
            resolve(&[], None, None).unwrap_err().message,
            "No organizations"
        );
    }
}
