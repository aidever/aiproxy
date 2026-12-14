//! Local, review-only routing proposals. Neither a profile nor a provider secret
//! is serializable. Only the host can publish rules, after explicit confirmation.
mod error;
mod provider;
mod rules;
#[cfg(feature = "siwc")]
pub mod siwc;
mod types;

pub use error::AiError;
pub use types::*;

use provider::{ApiProvider, Provider};
use rules::Plan;
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(10 * 60);
type Providers = BTreeMap<String, Arc<dyn Provider>>;

#[derive(Default)]
pub struct Engine {
    providers: Mutex<Providers>,
    generation: AtomicUsize,
    pending: Mutex<HashMap<String, (Instant, usize, Proposal)>>,
}

fn ticket() -> Result<String, AiError> {
    let mut nonce = [0u8; 24];
    getrandom::fill(&mut nonce).map_err(|_| AiError::unavailable())?;
    Ok(nonce.iter().map(|b| format!("{b:02x}")).collect())
}

impl Engine {
    // A provider ID is reusable across logins. A pending review must not be.
    pub fn invalidate_reviews(&self) {
        self.generation.fetch_add(1, Ordering::SeqCst);
    }

    pub fn from_env() -> Self {
        let engine = Self::default();
        if let (Ok(model), Ok(api_key)) = (std::env::var("VERGE_AI_MODEL"), std::env::var("VERGE_AI_API_KEY")) {
            let _ = engine.configure_provider(ProviderConfig {
                provider_id: "default".to_owned(),
                base_url: std::env::var("VERGE_AI_BASE_URL").unwrap_or_else(|_| "https://api.openai.com/v1".to_owned()),
                model,
                api_key: Some(api_key),
            });
        }
        engine
    }

    pub fn configure_provider(&self, config: ProviderConfig) -> Result<ProviderInfo, AiError> {
        let mut providers = self.providers.lock().map_err(|_| AiError::unavailable())?;
        let previous = providers.get(&config.provider_id);
        if providers.len() >= 16 && previous.is_none() {
            return Err(AiError::invalid());
        }
        let provider = ApiProvider::configure(config, previous.map(Arc::as_ref))?;
        let info = provider.info();
        providers.insert(info.provider_id.clone(), Arc::new(provider));
        self.invalidate_reviews();
        drop(providers);
        Ok(info)
    }

    pub async fn preview(&self, host: &impl Host, _: PreviewRequest) -> Result<Preview, AiError> {
        let snapshot = host.snapshot().await?;
        snapshot.check(&snapshot.profile_id, &snapshot.revision)?;
        let providers = self
            .providers
            .lock()
            .map_err(|_| AiError::unavailable())?
            .values()
            .map(|provider| provider.info())
            .collect();
        Ok(snapshot.view(providers))
    }

    pub async fn propose(&self, host: &impl Host, request: ProposeRequest) -> Result<Proposal, AiError> {
        let generation = self.generation.load(Ordering::SeqCst);
        let provider = self
            .providers
            .lock()
            .map_err(|_| AiError::unavailable())?
            .get(&request.provider_id)
            .cloned()
            .ok_or_else(AiError::provider)?;
        let view = {
            let snapshot = host.snapshot().await?;
            snapshot.check(&request.profile_id, &request.revision)?;
            snapshot.view(Vec::new())
        };
        let input = view.input(&request.instruction, request.include_endpoints)?;
        let raw = provider.complete(input.clone()).await?;
        let plan = Plan::parse(&raw, &view, &input)?;
        let current = host.snapshot().await?;
        current.check(&request.profile_id, &request.revision)?;
        let diff = current.diff(&plan.rules)?;
        let mut warnings = Vec::new();
        if diff.before_count > 0 {
            warnings.push("New rules take precedence over existing matches.".to_owned());
        }
        if plan.rules.iter().any(|r| matches!(r.kind, Kind::DstPort)) {
            warnings.push("Destination port rules affect all hosts.".to_owned());
        }
        let proposal = Proposal {
            proposal_id: ticket()?,
            profile_id: request.profile_id,
            revision: request.revision,
            summary: plan.summary,
            rules: plan.rules,
            warnings,
            diff,
        };
        let mut pending = self.pending.lock().map_err(|_| AiError::unavailable())?;
        if generation != self.generation.load(Ordering::SeqCst) {
            return Err(AiError::conflict());
        }
        pending.retain(|_, (at, epoch, _)| *epoch == generation && at.elapsed() < TTL);
        if pending.len() >= 64 {
            return Err(AiError::unavailable());
        }
        pending.insert(
            proposal.proposal_id.clone(),
            (Instant::now(), generation, proposal.clone()),
        );
        drop(pending);
        Ok(proposal)
    }

    pub async fn apply(&self, host: &impl Host, request: ApplyRequest) -> Result<Applied, AiError> {
        let (at, generation, proposal) = self
            .pending
            .lock()
            .map_err(|_| AiError::unavailable())?
            .remove(&request.proposal_id)
            .ok_or_else(AiError::conflict)?;
        if at.elapsed() >= TTL || proposal.profile_id != request.profile_id || proposal.revision != request.revision {
            return Err(AiError::conflict());
        }
        let current = host.snapshot().await?;
        current.check(&proposal.profile_id, &proposal.revision)?;
        if current.diff(&proposal.rules)?.added != proposal.diff.added
            || generation != self.generation.load(Ordering::SeqCst)
        {
            return Err(AiError::conflict());
        }
        host.apply_rules(&proposal.profile_id, &proposal.revision, &proposal.diff.added)
            .await
    }

    pub async fn rollback(&self, host: &impl Host, request: RollbackRequest) -> Result<Reverted, AiError> {
        let current = host.snapshot().await?;
        current.check(&request.profile_id, &request.revision)?;
        host.rollback(&request.profile_id, &request.revision, &request.rollback_id)
            .await
    }
}
