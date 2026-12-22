/** Something read from the server, with its loading and error states. */
export class Resource<T> {
  value = $state.raw<T | undefined>(undefined);
  error = $state.raw<unknown>(null);
  readonly #read: () => Promise<T>;

  constructor(read: () => Promise<T>) {
    this.#read = read;
    void this.load();
  }

  async load(): Promise<void> {
    this.error = null;
    try {
      this.value = await this.#read();
    } catch (error) {
      this.error = error;
    }
  }
}
