const DAY_MS: i64 = 86_400_000;

/// Comparison operator used by `size:` search filters.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CmpOp {
    Gt,
    Ge,
    Lt,
    Le,
    Eq,
}

/// Structured byte-size predicate parsed from `size:<op><value><unit>`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SizeFilter {
    pub op: CmpOp,
    pub bytes: u64,
}

/// Structured modification-date predicate parsed from `dm:<spec>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DateFilter {
    Today,
    Yesterday,
    Week,
    Month,
    AfterMs(i64),
    BeforeMs(i64),
    OnDayMs(i64, i64),
}

/// Parsed search expression separating fuzzy text from structured filters.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ParsedQuery {
    pub text: String,
    pub exts: Vec<String>,
    pub sizes: Vec<SizeFilter>,
    pub dates: Vec<DateFilter>,
}

impl ParsedQuery {
    /// Returns `true` when the query has neither fuzzy text nor any structured filter.
    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
            && self.exts.is_empty()
            && self.sizes.is_empty()
            && self.dates.is_empty()
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> Option<i64> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    let y = year - i64::from(month <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * m + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn parse_iso_day_start_ms(raw: &str) -> Option<i64> {
    let mut parts = raw.split('-');
    let y = parts.next()?.parse::<i64>().ok()?;
    let m = parts.next()?.parse::<i64>().ok()?;
    let d = parts.next()?.parse::<i64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    days_from_civil(y, m, d)?.checked_mul(DAY_MS)
}

fn parse_size_filter(raw: &str) -> Option<SizeFilter> {
    let s = raw.trim().to_ascii_lowercase();
    let (op, rest) = if let Some(r) = s.strip_prefix(">=") {
        (CmpOp::Ge, r)
    } else if let Some(r) = s.strip_prefix("<=") {
        (CmpOp::Le, r)
    } else if let Some(r) = s.strip_prefix('>') {
        (CmpOp::Gt, r)
    } else if let Some(r) = s.strip_prefix('<') {
        (CmpOp::Lt, r)
    } else if let Some(r) = s.strip_prefix('=') {
        (CmpOp::Eq, r)
    } else {
        (CmpOp::Ge, s.as_str())
    };
    let split = rest
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(rest.len());
    let num = rest[..split].parse::<f64>().ok()?;
    if !num.is_finite() || num < 0.0 {
        return None;
    }
    let mult: f64 = match rest[split..].trim() {
        "" | "b" => 1.0,
        "k" | "kb" => 1024.0,
        "m" | "mb" => 1024.0 * 1024.0,
        "g" | "gb" => 1024.0 * 1024.0 * 1024.0,
        "t" | "tb" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some(SizeFilter {
        op,
        bytes: (num * mult).round() as u64,
    })
}

fn parse_date_filter(raw: &str) -> Option<DateFilter> {
    let s = raw.trim().to_ascii_lowercase();
    match s.as_str() {
        "today" => Some(DateFilter::Today),
        "yesterday" => Some(DateFilter::Yesterday),
        "week" | "lastweek" => Some(DateFilter::Week),
        "month" | "lastmonth" => Some(DateFilter::Month),
        _ => {
            if let Some(rest) = s.strip_prefix(">=").or_else(|| s.strip_prefix('>')) {
                return Some(DateFilter::AfterMs(parse_iso_day_start_ms(rest)?));
            }
            if let Some(rest) = s.strip_prefix("<=").or_else(|| s.strip_prefix('<')) {
                return Some(DateFilter::BeforeMs(parse_iso_day_start_ms(rest)?));
            }
            let start = parse_iso_day_start_ms(&s)?;
            Some(DateFilter::OnDayMs(start, start.saturating_add(DAY_MS)))
        }
    }
}

/// Parses a search string into fuzzy terms and `ext:` / `size:` / `dm:` filters.
pub fn parse_search_query(raw: &str) -> ParsedQuery {
    let mut parsed = ParsedQuery::default();
    let mut terms = Vec::new();
    for tok in raw.split_whitespace() {
        let lower = tok.to_ascii_lowercase();
        if let Some(val) = lower.strip_prefix("ext:") {
            for part in val.split(',') {
                let clean = part.trim().trim_start_matches('.');
                if !clean.is_empty() {
                    parsed.exts.push(clean.to_owned());
                }
            }
        } else if let Some(val) = lower.strip_prefix("size:") {
            if let Some(sf) = parse_size_filter(val) {
                parsed.sizes.push(sf);
            }
        } else if let Some(val) = lower.strip_prefix("dm:") {
            if let Some(df) = parse_date_filter(val) {
                parsed.dates.push(df);
            }
        } else {
            terms.push(tok);
        }
    }
    parsed.text = terms.join(" ");
    parsed
}

pub(crate) fn ext_from_name(name: &str, is_dir: bool) -> String {
    if is_dir {
        return String::new();
    }
    match name.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < name.len() => name[dot + 1..].to_ascii_lowercase(),
        _ => String::new(),
    }
}

pub(crate) fn matches_filters(
    ext: &str,
    size: u64,
    modified_ms: i64,
    is_dir: bool,
    parsed: &ParsedQuery,
    now_ms: i64,
) -> bool {
    if !parsed.exts.is_empty() && (is_dir || !parsed.exts.iter().any(|e| e == ext)) {
        return false;
    }
    for sf in &parsed.sizes {
        if is_dir {
            return false;
        }
        let ok = match sf.op {
            CmpOp::Gt => size > sf.bytes,
            CmpOp::Ge => size >= sf.bytes,
            CmpOp::Lt => size < sf.bytes,
            CmpOp::Le => size <= sf.bytes,
            CmpOp::Eq => size == sf.bytes,
        };
        if !ok {
            return false;
        }
    }
    let day_start = now_ms - now_ms.rem_euclid(DAY_MS);
    for df in &parsed.dates {
        let ok = match *df {
            DateFilter::Today => modified_ms >= day_start,
            DateFilter::Yesterday => modified_ms >= day_start - DAY_MS && modified_ms < day_start,
            DateFilter::Week => modified_ms >= now_ms - 7 * DAY_MS,
            DateFilter::Month => modified_ms >= now_ms - 30 * DAY_MS,
            DateFilter::AfterMs(t) => modified_ms >= t,
            DateFilter::BeforeMs(t) => modified_ms > 0 && modified_ms < t,
            DateFilter::OnDayMs(s, e) => modified_ms >= s && modified_ms < e,
        };
        if !ok {
            return false;
        }
    }
    true
}
