import { listen } from "@tauri-apps/api/event";
import type { Notice } from "./generated/Notice";

export const NOTICE_EVENT = "er://notice";

export type ListenNotices = (
  event: string,
  handler: (event: { payload: Notice }) => void,
) => Promise<() => void>;

const SEEN_LIMIT = 256;

export class NoticeFeed {
  private readonly seen = new Set<number>();
  private readonly order: number[] = [];

  constructor(private readonly show: (notice: Notice) => void) {}

  accept(notice: Notice): boolean {
    if (this.seen.has(notice.seq)) return false;
    this.seen.add(notice.seq);
    this.order.push(notice.seq);
    if (this.order.length > SEEN_LIMIT) this.seen.delete(this.order.shift() ?? notice.seq);
    this.show(notice);
    return true;
  }

  listen(listenTo: ListenNotices = listen<Notice>): Promise<() => void> {
    return listenTo(NOTICE_EVENT, (event) => void this.accept(event.payload));
  }
}
