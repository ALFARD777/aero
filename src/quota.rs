use crate::{locale::tr, model::Agent};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Provider {
    Codex,
    Copilot,
    Claude,
}

impl Provider {
    pub fn for_agent(agent: &Agent) -> Option<Self> {
        let preset = crate::model::presets()
            .into_iter()
            .find(|preset| {
                agent.id == preset.id
                    && agent.program == preset.program
                    && agent.args == preset.args
            })?;
        match preset.id.as_str() {
            "codex" => Some(Self::Codex),
            "copilot" => Some(Self::Copilot),
            "claude" => Some(Self::Claude),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Codex => "Codex",
            Self::Copilot => "GitHub Copilot",
            Self::Claude => "Claude Code",
        }
    }

    pub fn usage_url(self) -> &'static str {
        match self {
            Self::Codex => "https://chatgpt.com/codex/settings/usage",
            Self::Copilot => "https://github.com/settings/copilot/features",
            Self::Claude => "https://claude.ai/settings/usage",
        }
    }

    pub fn headline_limit(self, limits: &[Limit]) -> Option<&Limit> {
        match self {
            Self::Copilot => limits.iter().find(|limit| match limit.window {
                Window::AiCredits | Window::Premium => true,
                Window::Chat => matches!(limit.balance, Balance::Percent(_)),
                _ => false,
            }),
            _ => limits.first(),
        }
    }
}

#[derive(Debug, PartialEq)]
pub enum Balance {
    Percent(f64),
    Unlimited,
}

impl Balance {
    fn percent(remaining: f64) -> Option<Self> {
        (0.0..=100.0)
            .contains(&remaining)
            .then_some(Self::Percent(remaining))
    }

    pub fn text(&self) -> String {
        match self {
            Self::Unlimited => tr("Безлимит", "Unlimited").into(),
            Self::Percent(value) if *value > 0.0 && *value < 1.0 => "<1%".into(),
            Self::Percent(value) => format!("{:.0}%", value.floor()),
        }
    }
}

pub enum Window {
    Minutes(u64),
    Weekly(Option<String>),
    AiCredits,
    Premium,
    Chat,
    Completions,
}

pub struct Limit {
    pub bucket: Option<String>,
    pub window: Window,
    pub balance: Balance,
}

impl Limit {
    pub fn label(&self) -> String {
        let window = match &self.window {
            Window::Minutes(300) => tr("5 часов", "5 hours").into(),
            Window::Minutes(10080) | Window::Weekly(None) => tr("Неделя", "Weekly").into(),
            Window::Minutes(minutes) if minutes % 1440 == 0 => {
                format!("{} {}", minutes / 1440, tr("дн.", "d"))
            }
            Window::Minutes(minutes) if minutes % 60 == 0 => {
                format!("{} {}", minutes / 60, tr("ч", "h"))
            }
            Window::Minutes(minutes) => format!("{minutes} {}", tr("мин", "min")),
            Window::Weekly(Some(model)) => format!("{} · {model}", tr("Неделя", "Weekly")),
            Window::AiCredits => tr("Кредиты ИИ", "AI credits").into(),
            Window::Premium => tr("Премиум-лимит", "Premium quota").into(),
            Window::Chat => tr("Чат", "Chat").into(),
            Window::Completions => tr("Автодополнения", "Completions").into(),
        };
        match &self.bucket {
            Some(bucket) => format!("{bucket} · {window}"),
            None => window,
        }
    }
}

pub fn codex(result: &Value) -> Vec<Limit> {
    let mut limits = Vec::new();
    let mut add = |id: &str, bucket: &Value| {
        for key in ["primary", "secondary"] {
            let window = &bucket[key];
            if let Some(minutes) = window["windowDurationMins"].as_u64().filter(|n| *n > 0)
                && let Some(balance) = window["usedPercent"]
                    .as_f64()
                    .and_then(|used| Balance::percent(100.0 - used))
            {
                limits.push(Limit {
                    bucket: (id != "codex")
                        .then(|| bucket["limitName"].as_str().unwrap_or(id).to_owned()),
                    window: Window::Minutes(minutes),
                    balance,
                });
            }
        }
    };
    if let Some(buckets) = result["rateLimitsByLimitId"]
        .as_object()
        .filter(|m| !m.is_empty())
    {
        if let Some(standard) = buckets.get("codex") {
            add("codex", standard);
        }
        for (id, bucket) in buckets.iter().filter(|(id, _)| id.as_str() != "codex") {
            add(id, bucket);
        }
    } else {
        let bucket = &result["rateLimits"];
        add(bucket["limitId"].as_str().unwrap_or("codex"), bucket);
    }
    limits
}

pub fn copilot(result: &Value) -> Vec<Limit> {
    let snapshots = &result["quotaSnapshots"];
    [
        copilot_limit(&snapshots["premium_models"], Window::Premium)
            .or_else(|| copilot_limit(&snapshots["premium_interactions"], Window::Premium)),
        copilot_limit(&snapshots["chat"], Window::Chat),
        copilot_limit(&snapshots["completions"], Window::Completions),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn copilot_limit(quota: &Value, window: Window) -> Option<Limit> {
    let balance = if quota["hasQuota"].as_bool() == Some(false) {
        Balance::Percent(0.0)
    } else if quota["isUnlimitedEntitlement"].as_bool() == Some(true) {
        Balance::Unlimited
    } else {
        Balance::percent(quota["remainingPercentage"].as_f64()?)?
    };
    let window = if matches!(window, Window::Premium)
        && quota["tokenBasedBilling"].as_bool() == Some(true)
    {
        Window::AiCredits
    } else {
        window
    };
    Some(Limit {
        bucket: None,
        window,
        balance,
    })
}

pub fn claude(output: &str) -> Vec<Limit> {
    output
        .lines()
        .skip_while(|line| line.trim() != "### Limits")
        .skip(1)
        .take_while(|line| !line.starts_with('#') && line.trim() != "---")
        .filter_map(|line| {
            let (label, rest) = line.strip_prefix("**")?.split_once("** — **")?;
            let window = match label {
                "5-hour limit" => Window::Minutes(300),
                "Weekly · all models" => Window::Weekly(None),
                _ => Window::Weekly(Some(label.strip_prefix("Weekly · ")?.into())),
            };
            let used = rest.split_once("%**")?.0.parse::<f64>().ok()?;
            let balance = Balance::percent(100.0 - used)?;
            Some(Limit {
                bucket: None,
                window,
                balance,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn codex_uses_account_windows_and_does_not_duplicate_the_legacy_snapshot() {
        let weekly = json!({"primary": {"usedPercent": 32, "windowDurationMins": 10080}});
        let limits = codex(&json!({
            "rateLimits": weekly,
            "rateLimitsByLimitId": {"codex": weekly, "extra": {
                "primary": {"usedPercent": 100, "windowDurationMins": 300},
                "secondary": {"windowDurationMins": 10080}
            }},
            "used": 100, "size": 200
        }));
        assert_eq!(limits.len(), 2);
        assert!(matches!(limits[0].window, Window::Minutes(10080)));
        assert_eq!(limits[0].balance, Balance::Percent(68.0));
        assert_eq!(limits[1].balance, Balance::Percent(0.0));
        assert!(codex(&json!({"used": 100, "size": 200})).is_empty());
    }

    #[test]
    fn copilot_distinguishes_unlimited_exhausted_and_missing() {
        let limits = copilot(&json!({"quotaSnapshots": {
            "premium_interactions": {"remainingPercentage": 0},
            "chat": {"isUnlimitedEntitlement": true, "remainingPercentage": 0},
            "completions": {"entitlementRequests": 500}
        }}));
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].balance, Balance::Percent(0.0));
        assert_eq!(limits[1].balance, Balance::Unlimited);
    }

    #[test]
    fn copilot_prefers_ai_credits_to_legacy_quota_and_unlimited_chat() {
        let limits = copilot(&json!({"quotaSnapshots": {
            "premium_models": {"tokenBasedBilling": true, "remainingPercentage": 72.4},
            "premium_interactions": {"remainingPercentage": 40},
            "chat": {"isUnlimitedEntitlement": true}
        }}));
        assert_eq!(limits.len(), 2);
        let headline = Provider::Copilot.headline_limit(&limits).unwrap();
        assert!(matches!(headline.window, Window::AiCredits));
        assert_eq!(headline.balance, Balance::Percent(72.4));
    }

    #[test]
    fn copilot_reports_exhausted_shared_entitlement_even_if_unlimited_per_user() {
        let limits = copilot(&json!({"quotaSnapshots": {
            "premium_interactions": {
                "tokenBasedBilling": true,
                "isUnlimitedEntitlement": true,
                "hasQuota": false,
                "remainingPercentage": 100
            }
        }}));
        let limit = Provider::Copilot.headline_limit(&limits).unwrap();
        assert!(matches!(limit.window, Window::AiCredits));
        assert_eq!(limit.balance, Balance::Percent(0.0));
    }

    #[test]
    fn copilot_uses_metered_chat_but_not_unlimited_features_for_the_headline() {
        let limits = copilot(&json!({"quotaSnapshots": {
            "chat": {"remainingPercentage": 42},
            "completions": {"isUnlimitedEntitlement": true}
        }}));
        assert_eq!(
            Provider::Copilot.headline_limit(&limits).unwrap().balance,
            Balance::Percent(42.0)
        );
        let limits = copilot(&json!({"quotaSnapshots": {
            "chat": {"isUnlimitedEntitlement": true},
            "completions": {"isUnlimitedEntitlement": true}
        }}));
        assert!(Provider::Copilot.headline_limit(&limits).is_none());
    }

    #[test]
    fn claude_only_reads_the_subscription_section() {
        let limits = claude(
            "## Usage\n### Limits\n**5-hour limit** — **26.5%** · Resets tomorrow\n\
             **Weekly · all models** — **100%**\n---\n\
             ### This session\n**5-hour limit** — **40%**\n",
        );
        assert_eq!(limits.len(), 2);
        assert_eq!(limits[0].balance, Balance::Percent(73.5));
        assert_eq!(limits[1].balance, Balance::Percent(0.0));
        assert!(claude("### This session\n**5-hour limit** — **40%**").is_empty());
    }
}
