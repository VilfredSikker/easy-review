export class CommitList {
  #open = $state(true);

  get open(): boolean {
    return this.#open;
  }

  toggle(): void {
    this.#open = !this.#open;
  }
}
