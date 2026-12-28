const CEFR_NAMES = ["A1", "A2", "B1", "B2", "C1", "C2"];

/**
 * Format continuous CEFR value [0.0, 6.0] into `{ cefr, pct, label }`.
 */
export function formatContinuousCefr(val) {
  const num = Number(val);
  const clamped = Number.isFinite(num) ? Math.max(0, Math.min(6, num)) : 0;
  if (clamped >= 6) {
    return { cefr: "C2", pct: 100, label: "C2 · 100%" };
  }
  const idx = Math.min(5, Math.floor(clamped));
  const frac = Math.max(0, Math.min(0.9999, clamped - idx));
  const pct = Math.min(99, Math.round(frac * 100));
  const cefr = CEFR_NAMES[idx] || "A1";
  return { cefr, pct, label: `${cefr} · ${pct}%` };
}

export function formatSkillAbility(skill) {
  if (!skill) return { cefr: "A1", pct: 0, label: "A1 · 0%" };
  const cefr = skill.cefr || formatContinuousCefr(skill.continuous_level).cefr;
  const pct = Number.isFinite(skill.progress_pct)
    ? skill.progress_pct
    : formatContinuousCefr(skill.continuous_level).pct;
  return { cefr, pct, label: `${cefr} · ${pct}%` };
}

export function normalizeSpanishText(s) {
  return String(s || "")
    .toLowerCase()
    .replace(/[¿?¡!.,;:()"'«»]/g, " ")
    .replace(/\s+/g, " ")
    .trim();
}

export function stripSpanishAccents(s) {
  return normalizeSpanishText(s)
    .normalize("NFD")
    .replace(/[\u0300-\u036f]/g, "");
}

/**
 * Compare user dictation input against target Spanish sentence.
 * Returns `{ score, exactMatch, accentOnlyDiff }`.
 */
export function gradeDictationInput(userText, targetSentence) {
  const uNorm = normalizeSpanishText(userText);
  const tNorm = normalizeSpanishText(targetSentence);
  if (!uNorm || !tNorm) {
    return { score: 0.1, exactMatch: false, accentOnlyDiff: false };
  }
  if (uNorm === tNorm) {
    return { score: 1.0, exactMatch: true, accentOnlyDiff: false };
  }
  const uPlain = stripSpanishAccents(userText);
  const tPlain = stripSpanishAccents(targetSentence);
  if (uPlain === tPlain) {
    return { score: 0.88, exactMatch: false, accentOnlyDiff: true };
  }
  const uWords = uPlain.split(" ").filter(Boolean);
  const tWords = tPlain.split(" ").filter(Boolean);
  // Word-level Longest Common Subsequence preserves word order unlike bag-of-words Set F1
  const m = uWords.length;
  const n = tWords.length;
  const dp = Array.from({ length: m + 1 }, () => new Uint16Array(n + 1));
  for (let i = 1; i <= m; i++) {
    for (let j = 1; j <= n; j++) {
      if (uWords[i - 1] === tWords[j - 1]) {
        dp[i][j] = dp[i - 1][j - 1] + 1;
      } else {
        dp[i][j] = dp[i - 1][j] >= dp[i][j - 1] ? dp[i - 1][j] : dp[i][j - 1];
      }
    }
  }
  const lcs = dp[m][n];
  const recall = lcs / Math.max(1, n);
  const precision = lcs / Math.max(1, m);
  const f1 = recall + precision > 0 ? (2 * recall * precision) / (recall + precision) : 0;
  return {
    score: Math.max(0.15, Math.min(0.8, Number(f1.toFixed(2)))),
    exactMatch: false,
    accentOnlyDiff: false,
  };
}
