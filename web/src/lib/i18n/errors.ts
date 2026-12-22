import { ApiError } from "../api/client";
import type { TestResult } from "../api/types";
import { i18n } from "./index.svelte";

/**
 * What to tell a person about a failed request: the sentence of its code, or
 * one for its status. The text of the server is written in English only, so it
 * is never shown as a sentence of the application.
 */
export function describeError(error: unknown): string {
  const t = i18n.t.errors;
  if (!(error instanceof ApiError)) return t.unknown;
  if (error.status === 0) return t.unreachable;
  if (error.code === "copy_incomplete") return t.incomplete(t.places[error.place ?? ""] ?? t.places.other!);
  const known = explainCode(error.code);
  if (known) return known;
  if (error.status === 429) return t.limited(error.retryAfter);
  if (error.status === 413) return t.tooBig;
  if (error.status === 403) return t.forbidden;
  if (error.status === 404) return t.missing;
  return error.status >= 500 ? t.server : t.unknown;
}

/** The sentence for a stable error name, or null when this version does not know it. */
export function explainCode(code: string | null | undefined): string | null {
  return (code && Object.hasOwn(i18n.t.errors.codes, code) && i18n.t.errors.codes[code]) || null;
}

/**
 * Result of a connection test. Without a known code, the words of the server
 * come along as a quotation: an administrator needs them to repair a setting.
 */
export function describeTest(result: TestResult): { text: string; quote?: string } {
  if (result.ok) return { text: i18n.t.common.testOk };
  const known = explainCode(result.code);
  if (known) return { text: known };
  return result.error ? { text: i18n.t.errors.testFailed, quote: result.error } : { text: i18n.t.errors.testFailed };
}
