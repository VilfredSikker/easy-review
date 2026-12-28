export class ConfirmGate {
  private timer: ReturnType<typeof setTimeout> | undefined;
  private on = false;

  constructor(
    private readonly windowMs: number,
    private readonly onChange: (armed: boolean) => void = () => {},
  ) {}

  get armed(): boolean {
    return this.on;
  }

  arm() {
    this.reset();
    this.set(true);
    this.timer = setTimeout(() => this.set(false), this.windowMs);
  }

  reset() {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.set(false);
  }

  private set(value: boolean) {
    if (this.on === value) return;
    this.on = value;
    this.onChange(value);
  }
}
