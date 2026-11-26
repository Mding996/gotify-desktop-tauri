use regex::Regex;
use std::sync::OnceLock;

fn has_otp_keyword(text: &str) -> bool {
    let lower = text.to_lowercase();
    let zh_keywords = [
        "验证码",
        "校验码",
        "动态码",
        "动态密码",
        "确认码",
        "安全码",
        "登录码",
        "短信码",
        "一次性密码",
    ];
    if zh_keywords.iter().any(|k| text.contains(k)) {
        return true;
    }
    let en_keywords = [
        "verification code",
        "verify code",
        "security code",
        "auth code",
        "login code",
        "one-time password",
        "passcode",
        "otp",
        "2fa",
        "pin code",
        "confirmation code",
    ];
    en_keywords.iter().any(|k| lower.contains(k))
}

fn is_clean_code_span(haystack: &str, start: usize, end: usize) -> bool {
    let mut prev_chars = haystack[..start].chars().rev();
    let prev = prev_chars.next();
    let prev_prev = prev_chars.next();

    let mut next_chars = haystack[end..].chars();
    let next = next_chars.next();
    let next_next = next_chars.next();

    if prev.is_some_and(|c| c.is_ascii_digit() || matches!(c, '+' | '年' | '月' | '日')) {
        return false;
    }
    if prev.is_some_and(|c| matches!(c, '-' | ':' | '.' | '/'))
        && prev_prev.is_some_and(|c| c.is_ascii_digit())
    {
        return false;
    }
    if next.is_some_and(|c| c.is_ascii_digit() || matches!(c, '年' | '月' | '日')) {
        return false;
    }
    if next.is_some_and(|c| matches!(c, '-' | ':' | '.' | '/'))
        && next_next.is_some_and(|c| c.is_ascii_digit())
    {
        return false;
    }

    let slice = &haystack[start..end];
    if slice.len() == 4 && (slice.starts_with("20") || slice.starts_with("19")) {
        return false;
    }
    if matches!(next, Some('元' | '分' | '秒' | '次' | '个' | '件')) {
        return false;
    }
    true
}

/// Extract an SMS / email OTP verification code when the message clearly contains OTP keywords.
pub fn extract_otp(title: &str, message: &str) -> Option<String> {
    let combined = if title.trim().is_empty() {
        message.to_string()
    } else {
        format!("{title}\n{message}")
    };

    if !has_otp_keyword(&combined) {
        return None;
    }

    static GOOGLE_RE: OnceLock<Regex> = OnceLock::new();
    let google_re = GOOGLE_RE.get_or_init(|| Regex::new(r"\bG-(\d{6})\b").unwrap());
    if let Some(cap) = google_re.captures(&combined) {
        return Some(cap[1].to_string());
    }

    static AFTER_KW_RE: OnceLock<Regex> = OnceLock::new();
    let after_kw_re = AFTER_KW_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:验证码|校验码|动态码|动态密码|确认码|安全码|登录码|短信码|一次性密码|verification\s*code|verify\s*code|security\s*code|auth\s*code|login\s*code|passcode|otp|pin\s*code|confirmation\s*code)\s*(?:为|是|:|：|is|=)?\s*[:：\s【\[]*([A-Za-z0-9]{4,8})").unwrap()
    });
    for cap in after_kw_re.captures_iter(&combined) {
        if let Some(m) = cap.get(1) {
            let val = m.as_str();
            if val.chars().any(|c| c.is_ascii_digit())
                && is_clean_code_span(&combined, m.start(), m.end())
            {
                return Some(val.to_string());
            }
        }
    }

    static BEFORE_KW_RE: OnceLock<Regex> = OnceLock::new();
    let before_kw_re = BEFORE_KW_RE.get_or_init(|| {
        Regex::new(r"(?i)(?:^|[\s【\[：:，,])(?:G-)?(\d{4,8})\s*(?:是您的|为您的|is\s+your)\s*(?:[^\n]{0,20})?(?:验证码|校验码|动态码|verification\s*code|security\s*code|passcode|otp)").unwrap()
    });
    for cap in before_kw_re.captures_iter(&combined) {
        if let Some(m) = cap.get(1) {
            if is_clean_code_span(&combined, m.start(), m.end()) {
                return Some(m.as_str().to_string());
            }
        }
    }

    // Fallback: standalone 4-8 digit number on any line that contains an OTP keyword
    static DIGIT_RE: OnceLock<Regex> = OnceLock::new();
    let digit_re = DIGIT_RE.get_or_init(|| Regex::new(r"\b(\d{4,8})\b").unwrap());
    for line in combined.lines() {
        if !has_otp_keyword(line) {
            continue;
        }
        for cap in digit_re.captures_iter(line) {
            if let Some(m) = cap.get(1) {
                if is_clean_code_span(line, m.start(), m.end()) {
                    return Some(m.as_str().to_string());
                }
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_extract_otp_cases() {
        assert_eq!(
            extract_otp(
                "1068282251016229",
                "【智谱华章】您的验证码为：250284，该验证码5分钟内有效，请勿泄露于他人！\nSIM2_中国电信_+8615391845589\n2026-11-25 23:11:53"
            ),
            Some("250284".to_string())
        );

        assert_eq!(
            extract_otp(
                "106933812014835",
                "【谷歌信息技术】G-181243 是您的 Google 验证码，请勿与任何人分享此码。2026-11-25 20:34:01"
            ),
            Some("181243".to_string())
        );

        assert_eq!(
            extract_otp("Security", "Your verification code is 492810. Valid for 10 min."),
            Some("492810".to_string())
        );

        assert_eq!(
            extract_otp(
                "11850118505",
                "【菜鸟驿站】您有2个包裹在杭州同仁家园西区店，取件码为47-3-4128、23-3-5093等"
            ),
            None
        );

        assert_eq!(
            extract_otp(
                "95555",
                "【招商银行】您账户4478于11月26日00:09在GOOGLE*GOOGLE ONE预授权冻结JPY720.00"
            ),
            None
        );
    }
}
