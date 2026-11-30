use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use std::time::{SystemTime, UNIX_EPOCH};

const SOURCE: &str = "https://open.er-api.com/v6/latest/USD";
const MAX_AGE_SECS: u64 = 12 * 60 * 60;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Rates {
    pub fetched_at: u64,
    pub per_usd: HashMap<String, f64>,
}

impl Rates {
    pub fn convert(&self, amount: f64, from: &str, to: &str) -> Option<f64> {
        let from_rate = self.per_usd.get(from)?;
        let to_rate = self.per_usd.get(to)?;
        Some(amount / from_rate * to_rate)
    }
}

impl fend_core::ExchangeRateFnV2 for Rates {
    fn relative_to_base_currency(
        &self,
        currency: &str,
        _options: &fend_core::ExchangeRateFnV2Options,
    ) -> Result<f64, Box<dyn std::error::Error + Send + Sync + 'static>> {
        self.per_usd
            .get(currency)
            .copied()
            .ok_or_else(|| format!("no exchange rate for {currency}").into())
    }
}

#[derive(Deserialize)]
struct ApiResponse {
    result: String,
    rates: HashMap<String, f64>,
}

#[derive(Clone)]
pub struct RateStore {
    current: Arc<RwLock<Option<Rates>>>,
    cache_path: PathBuf,
}

pub fn now_secs() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl RateStore {
    pub fn load(cache_path: PathBuf) -> Self {
        let cached = std::fs::read_to_string(&cache_path)
            .ok()
            .and_then(|raw| serde_json::from_str::<Rates>(&raw).ok());
        RateStore { current: Arc::new(RwLock::new(cached)), cache_path }
    }

    pub fn get(&self) -> Option<Rates> {
        self.current.read().ok()?.clone()
    }

    pub fn is_stale(&self) -> bool {
        self.get().is_none_or(|rates| now_secs().saturating_sub(rates.fetched_at) > MAX_AGE_SECS)
    }

    pub fn refresh(&self) -> Result<(), String> {
        let response: ApiResponse = crate::net::get_json(SOURCE)?;
        if response.result != "success" || !response.rates.contains_key("EUR") {
            return Err("unexpected exchange-rate response".into());
        }
        let per_usd: HashMap<String, f64> = response
            .rates
            .into_iter()
            .filter(|(code, rate)| code.len() == 3 && rate.is_finite() && *rate > 0.0)
            .collect();
        let rates = Rates { fetched_at: now_secs(), per_usd };
        if let Some(dir) = self.cache_path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(raw) = serde_json::to_string(&rates) {
            let _ = std::fs::write(&self.cache_path, raw);
        }
        if let Ok(mut slot) = self.current.write() {
            *slot = Some(rates);
        }
        Ok(())
    }
}
