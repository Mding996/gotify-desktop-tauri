const ZH_KEYWORDS = [
  '验证码',
  '校验码',
  '动态码',
  '动态密码',
  '确认码',
  '安全码',
  '登录码',
  '短信码',
  '一次性密码'
];

const EN_KEYWORDS = [
  'verification code',
  'verify code',
  'security code',
  'auth code',
  'login code',
  'one-time password',
  'passcode',
  'otp',
  '2fa',
  'pin code',
  'confirmation code'
];

function hasOtpKeyword(text: string): boolean {
  if (ZH_KEYWORDS.some((k) => text.includes(k))) return true;
  const lower = text.toLowerCase();
  return EN_KEYWORDS.some((k) => lower.includes(k));
}

function isCleanSpan(haystack: string, start: number, end: number): boolean {
  const prev = start > 0 ? haystack[start - 1] : undefined;
  const prevPrev = start > 1 ? haystack[start - 2] : undefined;
  const next = end < haystack.length ? haystack[end] : undefined;
  const nextNext = end + 1 < haystack.length ? haystack[end + 1] : undefined;

  if (prev && /[+年月日\d]/.test(prev)) return false;
  if (prev && /[-:./]/.test(prev) && prevPrev && /\d/.test(prevPrev)) return false;
  if (next && /[年月日\d]/.test(next)) return false;
  if (next && /[-:./]/.test(next) && nextNext && /\d/.test(nextNext)) return false;

  const slice = haystack.slice(start, end);
  if (slice.length === 4 && (slice.startsWith('20') || slice.startsWith('19'))) return false;
  if (next && /[元分秒次个件]/.test(next)) return false;
  return true;
}

export function extractOtp(title: string, message: string): string | null {
  const combined = title.trim() ? `${title}\n${message}` : message;
  if (!hasOtpKeyword(combined)) return null;

  const googleMatch = /\bG-(\d{6})\b/.exec(combined);
  if (googleMatch) return googleMatch[1];

  const afterKwRe =
    /(?:验证码|校验码|动态码|动态密码|确认码|安全码|登录码|短信码|一次性密码|verification\s*code|verify\s*code|security\s*code|auth\s*code|login\s*code|passcode|otp|pin\s*code|confirmation\s*code)\s*(?:为|是|:|：|is|=)?\s*[:：\s【\[]*([A-Za-z0-9]{4,8})/gi;
  for (const match of combined.matchAll(afterKwRe)) {
    const val = match[1];
    const idx = (match.index ?? 0) + match[0].lastIndexOf(val);
    if (/\d/.test(val) && isCleanSpan(combined, idx, idx + val.length)) {
      return val;
    }
  }

  const beforeKwRe =
    /(?:^|[\s【\[：:，,])(?:G-)?(\d{4,8})\s*(?:是您的|为您的|is\s+your)\s*(?:[^\n]{0,20})?(?:验证码|校验码|动态码|verification\s*code|security\s*code|passcode|otp)/gi;
  for (const match of combined.matchAll(beforeKwRe)) {
    const val = match[1];
    const idx = (match.index ?? 0) + match[0].indexOf(val);
    if (isCleanSpan(combined, idx, idx + val.length)) {
      return val;
    }
  }

  for (const line of combined.split('\n')) {
    if (!hasOtpKeyword(line)) continue;
    for (const match of line.matchAll(/\b(\d{4,8})\b/g)) {
      const val = match[1];
      const idx = match.index ?? 0;
      if (isCleanSpan(line, idx, idx + val.length)) {
        return val;
      }
    }
  }

  return null;
}
