//! Report only numbers supplied by a provider. Chat Completions reports
//! prompt/completion tokens, while the CLIs and Messages use input/output.
use super::{AgentEvent, Value, mpsc};

pub(super) fn report(events: &mpsc::UnboundedSender<AgentEvent>, usage: &Value, cost: Option<f64>) {
    let tokens = |field: &str| usage.get(field).and_then(Value::as_u64);
    let input = tokens("prompt_tokens").or_else(|| tokens("input_tokens"));
    let output = tokens("completion_tokens").or_else(|| tokens("output_tokens"));
    let cost_usd = cost
        .or_else(|| usage.get("cost_usd").and_then(Value::as_f64))
        .filter(|n| n.is_finite() && *n >= 0.0);
    if input.is_none() && output.is_none() && cost_usd.is_none() {
        return;
    }
    // Messages reports cache reads and writes separately. Codex's
    // cached_input_tokens is a subset of its input_tokens and isn't added.
    let input_tokens = input
        .unwrap_or_default()
        .saturating_add(tokens("cache_read_input_tokens").unwrap_or_default())
        .saturating_add(tokens("cache_creation_input_tokens").unwrap_or_default());
    let _ = events.send(AgentEvent::Usage {
        input_tokens,
        output_tokens: output.unwrap_or_default(),
        cost_usd,
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reports_only_measured_usage_and_never_counts_codex_cache_twice() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        report(&tx, &json!({"total_tokens":20}), Some(f64::NAN));
        assert!(rx.try_recv().is_err());
        for (fields, cost, expected) in [
            (json!({"prompt_tokens":12, "completion_tokens":8}), None, 12),
            (
                json!({"input_tokens":10, "cached_input_tokens":9, "output_tokens":8}),
                None,
                10,
            ),
            (
                json!({"input_tokens":10, "cache_read_input_tokens":9,
                    "cache_creation_input_tokens":2,"output_tokens":8}),
                Some(0.01),
                21,
            ),
        ] {
            report(&tx, &fields, cost);
            assert!(matches!(rx.try_recv(), Ok(AgentEvent::Usage {
                input_tokens, output_tokens: 8, cost_usd
            }) if input_tokens == expected && cost_usd == cost));
        }
    }
}
