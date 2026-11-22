//! host-service procedures answered in Rust. Everything else goes to the original.

use std::sync::{Arc, RwLock};

use futures_util::future::BoxFuture;
use serde_json::{Value, json};

use crate::trpc::{Call, Output};

/// What the procedures read about this host.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// The original host-service's version, read from it; `None` until known.
    original_version: Arc<RwLock<Option<String>>>,
    pub install_source: String,
    /// A relay or sandbox host registers with the cloud; the original keeps that state.
    pub registers_with_cloud: bool,
}

impl Ctx {
    pub fn from_env(get: impl Fn(&str) -> Option<String>) -> Self {
        const INSTALL_SOURCES: [&str; 4] = ["desktop", "cli", "dev", "unknown"];
        let install_source = get("ORGANON_HOST_INSTALL_SOURCE")
            .filter(|v| INSTALL_SOURCES.contains(&v.as_str()))
            .unwrap_or_else(|| "unknown".into());
        Self {
            original_version: Arc::default(),
            install_source,
            registers_with_cloud: get("RELAY_URL").is_some()
                || get("ORGANON_HOST_RUN_MODE").as_deref() == Some("sandbox"),
        }
    }

    pub fn original_version(&self) -> Option<String> {
        self.original_version.read().ok().and_then(|v| v.clone())
    }

    pub fn set_original_version(&self, version: String) {
        if let Ok(mut slot) = self.original_version.write() {
            *slot = Some(version);
        }
    }

    /// The original is restarting or gone: its next version is not known yet.
    pub fn forget_original_version(&self) {
        if let Ok(mut slot) = self.original_version.write() {
            *slot = None;
        }
    }
}

pub type Answer = Result<Output, Value>;

pub struct Procedure {
    /// `protectedProcedure` in host-service: needs the pre-shared secret.
    pub protected: bool,
    pub run: fn(Ctx, Call) -> BoxFuture<'static, Answer>,
}

/// The Rust procedure for `path`, if this host answers it.
pub fn lookup(path: &str, ctx: &Ctx) -> Option<Procedure> {
    match path {
        "health.check" if !ctx.registers_with_cloud && ctx.original_version().is_some() => {
            Some(Procedure {
                protected: false,
                run: |ctx, _| Box::pin(async move { Ok(health_check(&ctx)) }),
            })
        }
        _ => None,
    }
}

/// `health.check` (health.ts): on a laptop host there is no cloud registration and no sandbox boot.
/// The version is the original's, which the desktop compares with the one it installed.
fn health_check(ctx: &Ctx) -> Output {
    Output::json(json!({
        "status": "ok",
        "pid": std::process::id(),
        "version": ctx.original_version(),
        "installSource": ctx.install_source,
        "cloudRegistered": false,
        "registrationError": null,
        "sandboxBoot": null,
    }))
    .with_undefined("sandboxBoot")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ctx(pairs: &[(&str, &str)]) -> Ctx {
        let map: std::collections::HashMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).into(), (*v).into()))
            .collect();
        Ctx::from_env(|key| map.get(key).cloned())
    }

    #[test]
    fn install_source_is_one_of_the_known_values() {
        assert_eq!(
            ctx(&[("ORGANON_HOST_INSTALL_SOURCE", "desktop")]).install_source,
            "desktop"
        );
        assert_eq!(
            ctx(&[("ORGANON_HOST_INSTALL_SOURCE", "brew")]).install_source,
            "unknown"
        );
        assert_eq!(ctx(&[]).install_source, "unknown");
    }

    #[test]
    fn health_check_stays_with_the_original_until_its_version_is_known() {
        let ctx = ctx(&[]);
        assert!(lookup("health.check", &ctx).is_none());
        ctx.set_original_version("2.0.9".into());
        assert!(lookup("health.check", &ctx).is_some());
        assert_eq!(health_check(&ctx).json_value()["version"], "2.0.9");
        ctx.forget_original_version();
        assert!(lookup("health.check", &ctx).is_none());
    }

    #[test]
    fn health_check_stays_with_the_original_when_it_registers_with_the_cloud() {
        let ctx = |pairs: &[(&str, &str)]| {
            let ctx = super::tests::ctx(pairs);
            ctx.set_original_version("2.0.9".into());
            ctx
        };
        assert!(lookup("health.check", &ctx(&[])).is_some());
        assert!(lookup("health.check", &ctx(&[("RELAY_URL", "https://relay")])).is_none());
        assert!(
            lookup(
                "health.check",
                &ctx(&[("ORGANON_HOST_RUN_MODE", "sandbox")])
            )
            .is_none()
        );
        assert!(lookup("git.status", &ctx(&[])).is_none());
    }
}
