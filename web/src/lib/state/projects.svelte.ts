import { projects as api } from "../api/endpoints";
import type { Project } from "../api/types";

/** The projects open to this person, for the pages and for the conversations placed in one. */
class Projects {
  /** Undefined until the server answered, null when it has no projects. */
  list = $state.raw<Project[] | null | undefined>(undefined);
  error = $state.raw<unknown>(null);

  async load(): Promise<void> {
    this.error = null;
    try {
      this.list = await api.list();
    } catch (error) {
      this.error = error;
      this.list ??= null;
    }
  }

  get offered(): boolean | null {
    return this.list === undefined ? null : this.list !== null;
  }

  find(id: number | null | undefined): Project | undefined {
    return this.list?.find((project) => project.id === id);
  }

  /** The conversation is in a project that is not open to this person any more. */
  isClosed(id: number | null | undefined): boolean {
    return Boolean(id && this.list && !this.find(id));
  }
}

export const projects = new Projects();
