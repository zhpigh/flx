//! Shared `#[inline(never)]` boxed async helpers on [`DaemonRuntime`] to prevent
//! dozens of RPC handler state machines from duplicating `ControlPlane` lock/clone/drop glue.

use std::future::Future;
use std::pin::Pin;

use flx_core::{
    Actor, GuardrailError, OutboundNode, PlaneContext, RoutingSnapshot, StatusView, UserRouteRule,
};
use flx_i18n::{LocaleCatalog, ResponseEnvelope};
use serde_json::Value;

use crate::handlers::err_env;
use crate::handlers_util::parse_trusted_ctx;
use crate::handlers_wave31_circle_group::dto::check_trusted_read;
use crate::runtime::DaemonRuntime;
use crate::sync_pipe::rpc_parse::validate_actor_kind;

pub(crate) type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub(crate) type BoxOptEnvFut<'a> =
    Pin<Box<dyn Future<Output = Option<ResponseEnvelope>> + Send + 'a>>;
pub(crate) type BoxGuardFut<'a> =
    Pin<Box<dyn Future<Output = Result<(Actor, PlaneContext), Box<ResponseEnvelope>>> + Send + 'a>>;

impl DaemonRuntime {
    /// Fetch only the monotonic `state_version` through one shared boxed future (zero clones).
    #[inline(never)]
    pub(crate) fn state_version(&self) -> BoxFut<'_, u64> {
        Box::pin(async move { self.cp.state_version().await })
    }

    /// Fetch full `ControlPlane` status through one shared boxed future.
    #[inline(never)]
    pub(crate) fn cp_status(&self) -> BoxFut<'_, StatusView> {
        Box::pin(async move { self.cp.status().await })
    }

    /// Fetch profile nodes through one shared boxed future.
    #[inline(never)]
    pub(crate) fn list_nodes(&self) -> BoxFut<'_, Vec<OutboundNode>> {
        Box::pin(async move { self.cp.list_nodes().await })
    }

    /// Fetch compiled routing snapshot through one shared boxed future.
    #[inline(never)]
    pub(crate) fn routing_snapshot(&self) -> BoxFut<'_, RoutingSnapshot> {
        Box::pin(async move { self.cp.routing_snapshot().await })
    }

    /// Fetch user routing rules through one shared boxed future.
    #[inline(never)]
    pub(crate) fn list_user_rules(&self) -> BoxFut<'_, Vec<UserRouteRule>> {
        Box::pin(async move { self.cp.list_user_rules().await })
    }

    /// Fetch local mesh peer ID through one shared boxed future.
    #[inline(never)]
    pub(crate) fn local_peer_id(&self) -> BoxFut<'_, String> {
        Box::pin(async move { self.mesh.read().await.identity().node_id().to_string() })
    }

    /// Record an audited mutation through one shared boxed future across all mutating handlers.
    #[inline(never)]
    pub(crate) fn audit_mutation<'a>(
        &'a self,
        actor: &'a Actor,
        action: &'a str,
        reason: &'a str,
        detail: String,
        ctx: &'a PlaneContext,
    ) -> BoxFut<'a, Result<u64, GuardrailError>> {
        Box::pin(async move {
            self.cp
                .record_audited_mutation(actor, action, reason, detail, ctx)
                .await
        })
    }

    /// Shared boxed fail-closed actor_kind + trusted plane guard for RPC handlers.
    #[inline(never)]
    pub(crate) fn guard_trusted<'a>(
        &'a self,
        cat: &'a LocaleCatalog,
        loc: &'a str,
        step: &'static str,
        p: &'a Value,
        deny_detail: &'static str,
    ) -> BoxGuardFut<'a> {
        Box::pin(async move {
            if let Err(err) = validate_actor_kind(p) {
                return Err(Box::new(err_env(cat, loc, step, err)));
            }
            parse_trusted_ctx(self, cat, loc, p, (step, step), deny_detail)
                .await
                .map_err(Box::new)
        })
    }

    /// Shared boxed fail-closed read-only guard (`validate_actor_kind` + `check_trusted_read`).
    #[inline(never)]
    pub(crate) fn guard_trusted_read<'a>(
        &'a self,
        cat: &'a LocaleCatalog,
        loc: &'a str,
        step: &'static str,
        p: &'a Value,
    ) -> BoxOptEnvFut<'a> {
        Box::pin(async move {
            if let Err(err) = validate_actor_kind(p) {
                return Some(err_env(cat, loc, step, err));
            }
            check_trusted_read(self, cat, loc, step, p).await
        })
    }
}
