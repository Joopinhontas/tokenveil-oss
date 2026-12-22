import { ApiError } from "../api/client";
import { describeError } from "../i18n/errors";

export interface Toast {
  id: number;
  text: string;
  kind: "info" | "error";
}

class Toasts {
  list = $state<Toast[]>([]);
  #next = 1;

  show(text: string, kind: Toast["kind"] = "info"): void {
    const id = this.#next++;
    this.list.push({ id, text, kind });
    setTimeout(() => this.close(id), kind === "error" ? 8000 : 3500);
  }

  /** A 401 already sends the person to the sign-in page. */
  fail(error: unknown): void {
    if (error instanceof ApiError && error.status === 401) return;
    this.show(describeError(error), "error");
  }

  close(id: number): void {
    this.list = this.list.filter((toast) => toast.id !== id);
  }
}

export const toasts = new Toasts();
