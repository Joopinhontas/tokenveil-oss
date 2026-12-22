export interface Candidate {
  term: string;
  label: string;
  source: string;
  suggested: boolean;
}

/** Reads the file made by tools/scan_infra.py, or a plain list of terms. Null when it is something else. */
export function readCandidates(json: string): Candidate[] | null {
  let data: unknown;
  try {
    data = JSON.parse(json);
  } catch {
    return null;
  }
  const list = data && typeof data === "object" && "candidates" in data ? data.candidates : data;
  if (!Array.isArray(list)) return null;
  const seen = new Set<string>();
  const candidates: Candidate[] = [];
  for (const item of list as unknown[]) {
    const entry = (typeof item === "string" ? { term: item } : item) as Record<string, unknown> | null;
    const term = typeof entry?.term === "string" ? entry.term.trim() : "";
    if (!term || seen.has(term)) continue;
    seen.add(term);
    candidates.push({
      term,
      label: String(entry?.default_label ?? entry?.label ?? "CUSTOM_TERM"),
      source: String(entry?.source ?? ""),
      suggested: entry?.suggested !== false,
    });
  }
  return candidates.length ? candidates : null;
}
